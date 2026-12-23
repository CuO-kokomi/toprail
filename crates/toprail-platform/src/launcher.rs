//! Cross-platform Quick Launch resolver and safe process/URL opener (zero shell interpolation).

use std::path::Path;
use std::process::Command;

use toprail_core::{BuiltinAppRole, QuickLaunchTarget, SpawnSpec};

use crate::PlatformError;

/// Strict URL scheme allowlist for Quick Launch URL slots.
pub const ALLOWED_URL_SCHEMES: &[&str] = &["https", "http", "vscode", "cursor", "zed"];

/// Validates that a Quick Launch URL uses an allowlisted scheme and has no control chars.
pub fn validate_launch_url(url: &str) -> Result<(), PlatformError> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return Err(PlatformError::InvalidArgument {
            detail: "invalid_launch_url".into(),
        });
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(PlatformError::InvalidArgument {
            detail: "url_missing_scheme".into(),
        });
    };
    if rest.trim().is_empty() {
        return Err(PlatformError::InvalidArgument {
            detail: "url_missing_authority".into(),
        });
    }
    if ALLOWED_URL_SCHEMES
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(scheme))
    {
        Ok(())
    } else {
        Err(PlatformError::InvalidArgument {
            detail: format!("disallowed_url_scheme:{scheme}"),
        })
    }
}

/// Resolves a semantic cross-platform [`BuiltinAppRole`] to a safe [`SpawnSpec`].
pub fn resolve_builtin_role(role: BuiltinAppRole) -> Option<SpawnSpec> {
    #[cfg(target_os = "macos")]
    {
        crate::macos::resolve_builtin_role(role)
    }
    #[cfg(target_os = "windows")]
    {
        crate::windows::resolve_builtin_role(role)
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::resolve_builtin_role(role)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = role;
        None
    }
}

/// Resolves opening a local directory with an optional [`BuiltinAppRole`] (e.g. Terminal or Editor).
pub fn build_open_directory_spec(
    dir: &str,
    open_with: Option<BuiltinAppRole>,
) -> Result<SpawnSpec, PlatformError> {
    let trimmed = dir.trim().trim_matches(|c| c == '"' || c == '\'');
    let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
        dirs::home_dir()
            .map(|h| h.join(rest).to_string_lossy().into_owned())
            .unwrap_or_else(|| trimmed.to_string())
    } else if trimmed == "~" {
        dirs::home_dir()
            .map(|h| h.to_string_lossy().into_owned())
            .unwrap_or_else(|| trimmed.to_string())
    } else {
        trimmed.to_string()
    };
    let dir = expanded.as_str();
    if !Path::new(dir).exists() {
        return Err(PlatformError::InvalidArgument {
            detail: "directory_does_not_exist".into(),
        });
    }

    #[cfg(target_os = "macos")]
    {
        let args = match open_with {
            Some(BuiltinAppRole::Terminal) => vec!["-a".into(), "Terminal".into(), dir.into()],
            Some(BuiltinAppRole::Editor) => {
                vec!["-a".into(), "Visual Studio Code".into(), dir.into()]
            }
            _ => vec![dir.into()],
        };
        Ok(SpawnSpec {
            program: "/usr/bin/open".into(),
            args,
            cwd: None,
            env: Default::default(),
        })
    }

    #[cfg(target_os = "windows")]
    {
        let (program, args) = match open_with {
            Some(BuiltinAppRole::Terminal) if which::which("wt.exe").is_ok() => {
                ("wt.exe".into(), vec!["-d".into(), dir.into()])
            }
            Some(BuiltinAppRole::Editor) => ("code.cmd".into(), vec![dir.into()]),
            _ => ("explorer.exe".into(), vec![dir.into()]),
        };
        Ok(SpawnSpec {
            program,
            args,
            cwd: Some(dir.into()),
            env: Default::default(),
        })
    }

    #[cfg(target_os = "linux")]
    {
        let (program, args) = match open_with {
            Some(BuiltinAppRole::Editor) => ("code".into(), vec![dir.into()]),
            Some(BuiltinAppRole::Terminal) => {
                let term =
                    std::env::var("TERMINAL").unwrap_or_else(|_| "x-terminal-emulator".into());
                (term, Vec::new())
            }
            _ => ("xdg-open".into(), vec![dir.into()]),
        };
        Ok(SpawnSpec {
            program,
            args,
            cwd: Some(dir.into()),
            env: Default::default(),
        })
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = open_with;
        Err(PlatformError::Unsupported)
    }
}

/// Builds a validated, shell-injection-free [`SpawnSpec`] for any [`QuickLaunchTarget`].
pub fn build_launch_spec(
    target: &QuickLaunchTarget,
    active_agent_cwd: Option<&str>,
) -> Result<SpawnSpec, PlatformError> {
    match target {
        QuickLaunchTarget::BuiltinRole { role } => {
            resolve_builtin_role(*role).ok_or(PlatformError::Unsupported)
        }
        QuickLaunchTarget::App { path_or_id, args } => {
            let trimmed = path_or_id.trim();
            if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
                return Err(PlatformError::InvalidArgument {
                    detail: "empty_app_target".into(),
                });
            }
            #[cfg(target_os = "macos")]
            if trimmed.ends_with(".app") || !trimmed.contains('/') {
                let mut open_args = vec!["-a".into(), trimmed.to_string()];
                if !args.is_empty() {
                    open_args.push("--args".into());
                    open_args.extend(args.clone());
                }
                return Ok(SpawnSpec {
                    program: "/usr/bin/open".into(),
                    args: open_args,
                    cwd: None,
                    env: Default::default(),
                });
            }
            Ok(SpawnSpec {
                program: trimmed.to_string(),
                args: args.clone(),
                cwd: None,
                env: Default::default(),
            })
        }
        QuickLaunchTarget::Url { url } => {
            validate_launch_url(url)?;
            #[cfg(target_os = "macos")]
            let (program, args) = ("/usr/bin/open".into(), vec![url.trim().to_string()]);
            #[cfg(target_os = "windows")]
            let (program, args) = (url.trim().to_string(), Vec::new());
            #[cfg(target_os = "linux")]
            let (program, args) = ("xdg-open".into(), vec![url.trim().to_string()]);
            #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
            return Err(PlatformError::Unsupported);

            Ok(SpawnSpec {
                program,
                args,
                cwd: None,
                env: Default::default(),
            })
        }
        QuickLaunchTarget::ProjectDir { path, open_with } => {
            build_open_directory_spec(path, *open_with)
        }
        QuickLaunchTarget::ActiveAgentCwd { open_with } => {
            let dir = active_agent_cwd.ok_or_else(|| PlatformError::InvalidArgument {
                detail: "no_active_agent_cwd".into(),
            })?;
            build_open_directory_spec(dir, Some(*open_with))
        }
    }
}

/// Launches a validated [`QuickLaunchTarget`] cleanly via OS-native launchers.
pub fn launch_target(
    target: &QuickLaunchTarget,
    active_agent_cwd: Option<&str>,
) -> Result<(), PlatformError> {
    let spec = build_launch_spec(target, active_agent_cwd)?;

    // On Windows, prefer ShellExecuteW so `.lnk` shortcuts, UAC-elevated utilities
    // (`taskmgr.exe`), UWP aliases (`wt.exe`), folders, and URLs all launch reliably
    // without os error 193 / 740 / 1920 or flashing console windows.
    #[cfg(windows)]
    if spec.env.is_empty() {
        let params = if spec.args.is_empty() {
            None
        } else {
            Some(
                spec.args
                    .iter()
                    .map(|a| {
                        if a.contains(' ') || a.contains('\t') {
                            format!("\"{}\"", a.replace('"', "\\\""))
                        } else {
                            a.clone()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        };
        return crate::windows::shell_execute_open(
            &spec.program,
            params.as_deref(),
            spec.cwd.as_deref(),
        );
    }

    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args);
    if let Some(ref cwd) = spec.cwd {
        cmd.current_dir(cwd);
    }
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    cmd.spawn().map_err(PlatformError::Io)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation_enforces_scheme_allowlist() {
        assert!(validate_launch_url("https://github.com/toprail-dev/toprail").is_ok());
        assert!(validate_launch_url("vscode://file/tmp/app").is_ok());
        assert!(validate_launch_url("cursor://file/tmp/app").is_ok());
        assert!(validate_launch_url("zed://file/tmp/app").is_ok());

        assert!(validate_launch_url("javascript:alert(1)").is_err());
        assert!(validate_launch_url("file:///etc/passwd").is_err());
        assert!(validate_launch_url("data:text/html,hi").is_err());
        assert!(validate_launch_url("https://").is_err());
        assert!(validate_launch_url("https://example.com\nrm -rf /").is_err());
    }

    #[test]
    fn builtin_roles_resolve_on_host_os() {
        for role in [
            BuiltinAppRole::Terminal,
            BuiltinAppRole::FileManager,
            BuiltinAppRole::Browser,
            BuiltinAppRole::SystemMonitor,
            BuiltinAppRole::Editor,
        ] {
            let spec = resolve_builtin_role(role).expect("role should resolve");
            assert!(!spec.program.is_empty());
        }
    }

    #[test]
    fn active_agent_cwd_requires_existing_dir() {
        let target = QuickLaunchTarget::ActiveAgentCwd {
            open_with: BuiltinAppRole::Terminal,
        };
        assert!(build_launch_spec(&target, None).is_err());
        assert!(build_launch_spec(&target, Some("/nonexistent/toprail/path")).is_err());

        let tmp = std::env::temp_dir();
        let tmp_str = tmp.to_string_lossy();
        let spec = build_launch_spec(&target, Some(&tmp_str)).expect("temp dir should build");
        assert!(!spec.program.is_empty());
    }
}
