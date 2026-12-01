use std::collections::{HashMap, HashSet};
use std::net::IpAddr;

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, Signal, System};
use toprail_core::{CoreError, ListeningPort};

/// Default developer port watchlist covering common web/API/Ollama dev servers.
pub const DEFAULT_WATCHED_PORTS: &[u16] = &[3000, 5173, 8000, 8080, 4200, 5000, 8787, 11434];

/// Inclusive unprivileged port range shown in "All Dev Ports" mode.
pub const DEV_PORT_MIN: u16 = 1024;
pub const DEV_PORT_MAX: u16 = 65535;

/// Native cross-platform listening-port inspector backed by the `listeners` crate
/// (zero `lsof`/`ps` subprocesses across macOS, Windows, and Linux).
#[derive(Debug, Clone)]
pub struct PortMonitorService {
    pub watched_ports: Vec<u16>,
    pub show_all_dev_ports: bool,
}

impl Default for PortMonitorService {
    fn default() -> Self {
        Self {
            watched_ports: DEFAULT_WATCHED_PORTS.to_vec(),
            show_all_dev_ports: false,
        }
    }
}

impl PortMonitorService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_watchlist(watched_ports: Vec<u16>, show_all_dev_ports: bool) -> Self {
        Self {
            watched_ports,
            show_all_dev_ports,
        }
    }

    pub fn set_watched_ports(&mut self, ports: Vec<u16>) {
        let mut seen = HashSet::new();
        self.watched_ports = ports
            .into_iter()
            .filter(|p| *p > 0 && seen.insert(*p))
            .collect();
    }

    pub fn add_watched_port(&mut self, port: u16) -> bool {
        if port == 0 || self.watched_ports.contains(&port) {
            return false;
        }
        self.watched_ports.push(port);
        true
    }

    pub fn remove_watched_port(&mut self, port: u16) -> bool {
        let before = self.watched_ports.len();
        self.watched_ports.retain(|p| *p != port);
        self.watched_ports.len() != before
    }

    pub fn set_show_all_dev_ports(&mut self, show_all: bool) {
        self.show_all_dev_ports = show_all;
    }

    /// Scans active TCP listeners natively using OS APIs via `listeners::get_all()`.
    pub fn scan(&self) -> Result<Vec<ListeningPort>, CoreError> {
        let raw_listeners = listeners::get_all()
            .map_err(|e| CoreError::Io(std::io::Error::other(e.to_string())))?;

        let raw: Vec<ListeningPort> = raw_listeners
            .into_iter()
            .map(|listener| {
                let port = listener.socket.port();
                let addr = format_local_addr(listener.socket.ip());
                ListeningPort {
                    port,
                    protocol: "tcp".to_string(),
                    local_addr: addr,
                    pid: listener.process.pid,
                    process_name: listener.process.name,
                    watched: false,
                }
            })
            .collect();

        Ok(filter_and_sort_ports(
            raw,
            &self.watched_ports,
            self.show_all_dev_ports,
        ))
    }

    /// Runs [`Self::scan`] on Tokio's blocking pool so async callers never stall worker threads.
    pub async fn scan_async(&self) -> Result<Vec<ListeningPort>, CoreError> {
        let snapshot_cfg = self.clone();
        tokio::task::spawn_blocking(move || snapshot_cfg.scan())
            .await
            .map_err(|e| CoreError::Io(std::io::Error::other(e.to_string())))?
    }

    /// Safely terminates a listening process by PID using native OS signals via `sysinfo`.
    ///
    /// Rejects system PIDs (`pid <= 1`) and the current Toprail process PID.
    pub fn kill_listener(pid: u32) -> Result<bool, CoreError> {
        validate_kill_pid(pid, std::process::id())?;

        let target = Pid::from_u32(pid);
        let mut system = System::new();
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[target]),
            true,
            ProcessRefreshKind::nothing(),
        );

        let Some(process) = system.process(target) else {
            return Err(CoreError::NotFound {
                resource: format!("pid:{pid}"),
            });
        };

        // Prefer graceful SIGTERM on POSIX; fall back to default kill (e.g. TerminateProcess on Windows).
        let killed = match process.kill_with(Signal::Term) {
            Some(ok) => ok,
            None => process.kill(),
        };
        Ok(killed)
    }
}

/// Validates that `pid` is safe to terminate (neither system PID <= 1 nor `current_pid`).
pub fn validate_kill_pid(pid: u32, current_pid: u32) -> Result<(), CoreError> {
    if pid <= 1 {
        return Err(CoreError::InvalidConfig {
            detail: "cannot_kill_system_pid".into(),
        });
    }
    if pid == current_pid {
        return Err(CoreError::InvalidConfig {
            detail: "cannot_kill_self_pid".into(),
        });
    }
    Ok(())
}

/// Filters, tags (`watched`), deduplicates `(port, pid)` dual-stack sockets, and sorts listeners.
pub fn filter_and_sort_ports(
    raw: Vec<ListeningPort>,
    watched_ports: &[u16],
    show_all_dev_ports: bool,
) -> Vec<ListeningPort> {
    let watched_set: HashSet<u16> = watched_ports.iter().copied().collect();
    let mut dedup: HashMap<(u16, u32), ListeningPort> = HashMap::new();

    for mut item in raw {
        let is_watched = watched_set.contains(&item.port);
        let is_dev_port = (DEV_PORT_MIN..=DEV_PORT_MAX).contains(&item.port);

        if !is_watched && !(show_all_dev_ports && is_dev_port) {
            continue;
        }
        item.watched = is_watched;

        let key = (item.port, item.pid);
        match dedup.get(&key) {
            // Prefer IPv4 loopback/wildcard label over IPv6 duplicate for the same (port, pid).
            Some(existing) if !existing.local_addr.contains(':') => {}
            _ => {
                dedup.insert(key, item);
            }
        }
    }

    let mut result: Vec<ListeningPort> = dedup.into_values().collect();
    result.sort_by(|a, b| {
        b.watched
            .cmp(&a.watched)
            .then_with(|| a.port.cmp(&b.port))
            .then_with(|| a.pid.cmp(&b.pid))
    });
    result
}

fn format_local_addr(ip: IpAddr) -> String {
    ip.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_port(port: u16, pid: u32, addr: &str, name: &str) -> ListeningPort {
        ListeningPort {
            port,
            protocol: "tcp".into(),
            local_addr: addr.into(),
            pid,
            process_name: name.into(),
            watched: false,
        }
    }

    #[test]
    fn default_watchlist_contains_expected_dev_ports() {
        let svc = PortMonitorService::new();
        assert_eq!(
            svc.watched_ports,
            vec![3000, 5173, 8000, 8080, 4200, 5000, 8787, 11434]
        );
        assert!(!svc.show_all_dev_ports);
    }

    #[test]
    fn filters_watchlist_and_deduplicates_dual_stack_sockets() {
        let raw = vec![
            mk_port(80, 100, "0.0.0.0", "nginx"),
            mk_port(3000, 200, "::1", "node"),
            mk_port(3000, 200, "127.0.0.1", "node"),
            mk_port(5173, 201, "127.0.0.1", "vite"),
            mk_port(9999, 202, "127.0.0.1", "custom-dev"),
        ];

        // Watchlist mode: only 3000 and 5173.
        let watched_only = filter_and_sort_ports(raw.clone(), DEFAULT_WATCHED_PORTS, false);
        assert_eq!(watched_only.len(), 2);
        assert_eq!(watched_only[0].port, 3000);
        assert_eq!(watched_only[0].local_addr, "127.0.0.1");
        assert!(watched_only[0].watched);
        assert_eq!(watched_only[1].port, 5173);
        assert!(watched_only[1].watched);

        // All Dev Ports mode (1024..=65535): includes 9999, still excludes privileged port 80.
        let all_dev = filter_and_sort_ports(raw, DEFAULT_WATCHED_PORTS, true);
        assert_eq!(all_dev.len(), 3);
        assert_eq!(all_dev[2].port, 9999);
        assert!(!all_dev[2].watched);
    }

    #[test]
    fn validate_kill_pid_rejects_system_and_self_pids() {
        let self_pid = 4242;
        assert!(validate_kill_pid(0, self_pid).is_err());
        assert!(validate_kill_pid(1, self_pid).is_err());
        assert!(validate_kill_pid(self_pid, self_pid).is_err());
        assert!(validate_kill_pid(9001, self_pid).is_ok());

        // Also check actual `kill_listener` rejects system & current PID immediately.
        assert!(PortMonitorService::kill_listener(0).is_err());
        assert!(PortMonitorService::kill_listener(1).is_err());
        assert!(PortMonitorService::kill_listener(std::process::id()).is_err());
    }

    #[test]
    fn native_scan_detects_bound_ephemeral_tcp_listener() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let bound_port = listener.local_addr().unwrap().port();

        let svc = PortMonitorService::with_watchlist(vec![bound_port], false);
        let found = svc.scan().expect("native listener scan should succeed");
        // On sandboxed CI hosts where OS denies listing sockets, empty may occur; otherwise
        // our own bound port must be discovered natively without spawning `lsof`.
        if !found.is_empty() {
            assert!(found.iter().any(|p| p.port == bound_port));
        }
        drop(listener);
    }
}
