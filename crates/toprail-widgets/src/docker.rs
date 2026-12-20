use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use bollard::container::{
    ListContainersOptions, RestartContainerOptions, StartContainerOptions, StopContainerOptions,
};
use bollard::models::ContainerSummary;
use bollard::{Docker, API_DEFAULT_VERSION};
use chrono::Utc;
use tokio::time::timeout;
use toprail_core::{CoreError, DockerContainer, DockerSnapshot};

/// Short discovery/query timeout so missing or stalled container daemons never hang the HUD.
pub const DEFAULT_DOCKER_QUERY_TIMEOUT: Duration = Duration::from_secs(3);

/// Lifecycle operation timeout (start / stop / restart).
pub const DEFAULT_DOCKER_ACTION_TIMEOUT: Duration = Duration::from_secs(15);

/// Candidate endpoint for connecting to a local container daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockerEndpointCandidate {
    pub runtime_kind: &'static str,
    pub address: String,
}

/// Container runtime widget speaking directly to Docker / OrbStack / Colima / Podman sockets
/// via `bollard` (Unix sockets on macOS/Linux, named pipes on Windows — zero `docker` CLI spawns).
#[derive(Debug, Clone)]
pub struct DockerWidgetService {
    query_timeout: Duration,
    action_timeout: Duration,
    custom_endpoint: Option<String>,
}

impl Default for DockerWidgetService {
    fn default() -> Self {
        Self {
            query_timeout: DEFAULT_DOCKER_QUERY_TIMEOUT,
            action_timeout: DEFAULT_DOCKER_ACTION_TIMEOUT,
            custom_endpoint: None,
        }
    }
}

impl DockerWidgetService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_endpoint(endpoint: impl Into<String>) -> Self {
        Self {
            custom_endpoint: Some(endpoint.into()),
            ..Self::default()
        }
    }

    pub fn with_timeouts(query_timeout: Duration, action_timeout: Duration) -> Self {
        Self {
            query_timeout,
            action_timeout,
            custom_endpoint: None,
        }
    }

    /// Lists all containers (running and stopped) from the first reachable local container daemon.
    ///
    /// Gracefully returns `DockerSnapshot { daemon_available: false, .. }` without hanging
    /// when no container runtime is installed or running.
    pub async fn snapshot(&self) -> Result<DockerSnapshot, CoreError> {
        let Some((docker, runtime_kind)) = self.connect_first_available().await else {
            return Ok(DockerSnapshot {
                daemon_available: false,
                runtime_kind: None,
                containers: Vec::new(),
                updated_at: Some(Utc::now()),
            });
        };

        let options = Some(ListContainersOptions::<String> {
            all: true,
            ..Default::default()
        });

        let listed = match timeout(self.query_timeout, docker.list_containers(options)).await {
            Ok(Ok(items)) => items,
            Ok(Err(_)) | Err(_) => {
                return Ok(DockerSnapshot {
                    daemon_available: false,
                    runtime_kind: None,
                    containers: Vec::new(),
                    updated_at: Some(Utc::now()),
                });
            }
        };

        let mut containers: Vec<DockerContainer> =
            listed.into_iter().map(map_container_summary).collect();
        containers.sort_by(|a, b| {
            b.running.cmp(&a.running).then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
        });

        Ok(DockerSnapshot {
            daemon_available: true,
            runtime_kind: Some(runtime_kind),
            containers,
            updated_at: Some(Utc::now()),
        })
    }

    pub async fn start_container(&self, id: &str) -> Result<(), CoreError> {
        let id = validate_container_id(id)?;
        let (docker, _) = self.require_connection().await?;
        timeout(
            self.action_timeout,
            docker.start_container(id, None::<StartContainerOptions<String>>),
        )
        .await
        .map_err(|_| timeout_error("docker_start_timeout"))?
        .map_err(map_bollard_error)
    }

    pub async fn stop_container(&self, id: &str) -> Result<(), CoreError> {
        let id = validate_container_id(id)?;
        let (docker, _) = self.require_connection().await?;
        let opts = Some(StopContainerOptions { t: 10 });
        timeout(self.action_timeout, docker.stop_container(id, opts))
            .await
            .map_err(|_| timeout_error("docker_stop_timeout"))?
            .map_err(map_bollard_error)
    }

    pub async fn restart_container(&self, id: &str) -> Result<(), CoreError> {
        let id = validate_container_id(id)?;
        let (docker, _) = self.require_connection().await?;
        let opts = Some(RestartContainerOptions { t: 10 });
        timeout(self.action_timeout, docker.restart_container(id, opts))
            .await
            .map_err(|_| timeout_error("docker_restart_timeout"))?
            .map_err(map_bollard_error)
    }

    async fn require_connection(&self) -> Result<(Docker, String), CoreError> {
        self.connect_first_available()
            .await
            .ok_or_else(|| CoreError::NotFound {
                resource: "docker_daemon".into(),
            })
    }

    async fn connect_first_available(&self) -> Option<(Docker, String)> {
        let timeout_secs = self.query_timeout.as_secs().max(1);

        if let Some(custom) = &self.custom_endpoint {
            if let Some(client) = connect_endpoint(custom, timeout_secs) {
                if ping_with_timeout(&client, self.query_timeout).await {
                    return Some((client, infer_runtime_kind(custom).to_string()));
                }
            }
            return None;
        }

        // 1. Explicit DOCKER_HOST environment variable (if set).
        if let Ok(docker_host) = std::env::var("DOCKER_HOST") {
            let trimmed = docker_host.trim();
            if !trimmed.is_empty() {
                if let Some(client) = connect_endpoint(trimmed, timeout_secs) {
                    if ping_with_timeout(&client, self.query_timeout).await {
                        return Some((client, infer_runtime_kind(trimmed).to_string()));
                    }
                }
            }
        }

        // 2. Local OS defaults + OrbStack / Colima / Rancher Desktop / Podman fallbacks.
        let home = user_home_dir();
        let xdg_runtime = std::env::var("XDG_RUNTIME_DIR").ok();
        let candidates = discover_local_candidates(home.as_deref(), xdg_runtime.as_deref());

        for candidate in candidates {
            if let Some(client) = connect_endpoint(&candidate.address, timeout_secs) {
                if ping_with_timeout(&client, self.query_timeout).await {
                    return Some((client, candidate.runtime_kind.to_string()));
                }
            }
        }

        None
    }
}

/// Builds the ordered list of local socket / named-pipe candidates for the current OS.
pub fn discover_local_candidates(
    home_dir: Option<&std::path::Path>,
    xdg_runtime_dir: Option<&str>,
) -> Vec<DockerEndpointCandidate> {
    #[cfg(unix)]
    {
        let mut out = Vec::new();
        let mut push_unix = |runtime_kind: &'static str, path: PathBuf| {
            let addr = format!("unix://{}", path.to_string_lossy());
            if !out
                .iter()
                .any(|c: &DockerEndpointCandidate| c.address == addr)
            {
                out.push(DockerEndpointCandidate {
                    runtime_kind,
                    address: addr,
                });
            }
        };

        // Standard Docker daemon socket
        push_unix("docker", PathBuf::from("/var/run/docker.sock"));

        if let Some(home) = home_dir {
            // OrbStack (macOS)
            push_unix("orbstack", home.join(".orbstack/run/docker.sock"));
            // Colima (macOS/Linux)
            push_unix("colima", home.join(".colima/default/docker.sock"));
            push_unix("colima", home.join(".colima/docker.sock"));
            // Docker Desktop rootless user socket
            push_unix("docker_desktop", home.join(".docker/run/docker.sock"));
            // Rancher Desktop
            push_unix("rancher_desktop", home.join(".rd/docker.sock"));
            // Podman Desktop / machine sockets
            push_unix(
                "podman",
                home.join(".local/share/containers/podman/machine/podman.sock"),
            );
            push_unix(
                "podman",
                home.join(".local/share/containers/podman/machine/qemu/podman.sock"),
            );
        }

        if let Some(xdg) = xdg_runtime_dir.filter(|s| !s.trim().is_empty()) {
            push_unix("podman", PathBuf::from(xdg).join("podman/podman.sock"));
            push_unix("docker", PathBuf::from(xdg).join("docker.sock"));
        }

        push_unix("podman", PathBuf::from("/run/podman/podman.sock"));
        push_unix("podman", PathBuf::from("/var/run/podman/podman.sock"));

        out
    }

    #[cfg(windows)]
    {
        let _ = (home_dir, xdg_runtime_dir);
        vec![
            DockerEndpointCandidate {
                runtime_kind: "docker",
                address: "npipe:////./pipe/docker_engine".to_string(),
            },
            DockerEndpointCandidate {
                runtime_kind: "podman",
                address: "npipe:////./pipe/podman-machine-default".to_string(),
            },
        ]
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = (home_dir, xdg_runtime_dir);
        Vec::new()
    }
}

/// Infers a structured lowercase runtime identifier from a socket/pipe/URL endpoint.
pub fn infer_runtime_kind(endpoint: &str) -> &'static str {
    let lower = endpoint.to_ascii_lowercase();
    if lower.contains("orbstack") {
        "orbstack"
    } else if lower.contains("colima") {
        "colima"
    } else if lower.contains("podman") {
        "podman"
    } else if lower.contains(".rd/") || lower.contains("rancher") {
        "rancher_desktop"
    } else if lower.contains(".docker/run") {
        "docker_desktop"
    } else if lower.contains("docker") {
        "docker"
    } else {
        "custom"
    }
}

fn connect_endpoint(endpoint: &str, timeout_secs: u64) -> Option<Docker> {
    if endpoint.starts_with("unix://") || endpoint.starts_with('/') {
        #[cfg(unix)]
        {
            return Docker::connect_with_unix(endpoint, timeout_secs, API_DEFAULT_VERSION).ok();
        }
        #[cfg(not(unix))]
        {
            let _ = timeout_secs;
            return None;
        }
    }

    if endpoint.starts_with("npipe://") || endpoint.starts_with("//./pipe/") {
        #[cfg(windows)]
        {
            return Docker::connect_with_named_pipe(endpoint, timeout_secs, API_DEFAULT_VERSION)
                .ok();
        }
        #[cfg(not(windows))]
        {
            let _ = timeout_secs;
            return None;
        }
    }

    if endpoint.starts_with("http://") || endpoint.starts_with("tcp://") {
        return Docker::connect_with_http(endpoint, timeout_secs, API_DEFAULT_VERSION).ok();
    }

    if endpoint.is_empty() {
        return Docker::connect_with_local_defaults().ok();
    }

    None
}

async fn ping_with_timeout(docker: &Docker, limit: Duration) -> bool {
    matches!(timeout(limit, docker.ping()).await, Ok(Ok(_)))
}

/// Maps a `bollard` [`ContainerSummary`] into Toprail's canonical [`DockerContainer`] DTO.
pub fn map_container_summary(summary: ContainerSummary) -> DockerContainer {
    let id = summary.id.unwrap_or_default();
    let name = summary
        .names
        .as_ref()
        .and_then(|names| names.first())
        .map(|n| n.trim_start_matches('/').to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| id.chars().take(12).collect());

    let state = summary
        .state
        .unwrap_or_else(|| "unknown".to_string())
        .to_ascii_lowercase();
    let running = state == "running";

    let mut ports = BTreeSet::new();
    if let Some(port_list) = summary.ports {
        for p in port_list {
            if let Some(pub_port) = p.public_port {
                if pub_port > 0 {
                    ports.insert(pub_port);
                }
            }
        }
    }

    DockerContainer {
        id,
        name,
        image: summary.image.unwrap_or_default(),
        state,
        running,
        ports: ports.into_iter().collect(),
    }
}

fn validate_container_id(id: &str) -> Result<&str, CoreError> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c == '/' || c == '\\' || c.is_whitespace())
    {
        return Err(CoreError::InvalidConfig {
            detail: "invalid_container_id".into(),
        });
    }
    Ok(trimmed)
}

fn timeout_error(msg: &str) -> CoreError {
    CoreError::Io(std::io::Error::new(std::io::ErrorKind::TimedOut, msg))
}

fn map_bollard_error(err: bollard::errors::Error) -> CoreError {
    CoreError::Io(std::io::Error::other(err.to_string()))
}

fn user_home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bollard::models::Port;

    #[test]
    fn discovers_expected_unix_socket_candidates_and_runtimes() {
        #[cfg(unix)]
        {
            let home = std::path::Path::new("/Users/dev");
            let candidates = discover_local_candidates(Some(home), Some("/run/user/1000"));

            assert!(
                candidates
                    .iter()
                    .any(|c| c.runtime_kind == "docker"
                        && c.address.ends_with("/var/run/docker.sock"))
            );
            assert!(candidates.iter().any(|c| {
                c.runtime_kind == "orbstack" && c.address.contains(".orbstack/run/docker.sock")
            }));
            assert!(candidates.iter().any(|c| {
                c.runtime_kind == "colima" && c.address.contains(".colima/default/docker.sock")
            }));
            assert!(candidates
                .iter()
                .any(|c| c.runtime_kind == "podman" && c.address.contains("podman.sock")));
        }

        assert_eq!(
            infer_runtime_kind("unix:///Users/a/.orbstack/run/docker.sock"),
            "orbstack"
        );
        assert_eq!(
            infer_runtime_kind("unix:///Users/a/.colima/default/docker.sock"),
            "colima"
        );
        assert_eq!(
            infer_runtime_kind("unix:///run/podman/podman.sock"),
            "podman"
        );
        assert_eq!(infer_runtime_kind("unix:///var/run/docker.sock"), "docker");
    }

    #[test]
    fn maps_container_summary_cleanly() {
        let summary = ContainerSummary {
            id: Some("abcdef1234567890".into()),
            names: Some(vec!["/postgres-dev".into()]),
            image: Some("postgres:16-alpine".into()),
            state: Some("Running".into()),
            ports: Some(vec![
                Port {
                    ip: Some("0.0.0.0".into()),
                    private_port: 5432,
                    public_port: Some(5432),
                    typ: None,
                },
                Port {
                    ip: Some("::".into()),
                    private_port: 5432,
                    public_port: Some(5432),
                    typ: None,
                },
                Port {
                    ip: None,
                    private_port: 8000,
                    public_port: None,
                    typ: None,
                },
            ]),
            ..Default::default()
        };

        let container = map_container_summary(summary);
        assert_eq!(container.name, "postgres-dev");
        assert_eq!(container.image, "postgres:16-alpine");
        assert_eq!(container.state, "running");
        assert!(container.running);
        assert_eq!(container.ports, vec![5432]);
    }

    #[tokio::test]
    async fn unavailable_socket_returns_daemon_unavailable_without_hanging() {
        #[cfg(windows)]
        let endpoint = "npipe:////./pipe/nonexistent-toprail-docker-test";
        #[cfg(not(windows))]
        let endpoint = "unix:///tmp/nonexistent-toprail-docker-test.sock";

        let svc = DockerWidgetService::with_endpoint(endpoint);
        let snap = svc.snapshot().await.expect("must return graceful snapshot");
        assert!(!snap.daemon_available);
        assert!(snap.containers.is_empty());
        assert!(snap.runtime_kind.is_none());
        assert!(snap.updated_at.is_some());
    }

    #[tokio::test]
    async fn validates_container_id_before_lifecycle_calls() {
        let svc =
            DockerWidgetService::with_endpoint("unix:///tmp/nonexistent-toprail-docker-test.sock");
        assert!(svc.start_container("").await.is_err());
        assert!(svc.stop_container("../evil").await.is_err());
        assert!(svc.restart_container("bad id").await.is_err());
    }
}
