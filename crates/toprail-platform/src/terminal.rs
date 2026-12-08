//! Cross-platform terminal focusing (parent-PID walking) and multi-terminal session resume.

use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};
use toprail_core::SpawnSpec;

use crate::PlatformError;

/// Supported terminal emulators for cross-platform session resume & focus.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalApp {
    MacOsTerminal,
    ITerm2,
    Otty,
    Ghostty,
    Kitty,
    Alacritty,
    WezTerm,
    WindowsTerminal,
    PowerShell,
    GnomeTerminal,
    Konsole,
    Custom(String),
}

impl TerminalApp {
    pub fn from_name(name: &str) -> Self {
        let lower = name.trim().to_ascii_lowercase();
        match lower.as_str() {
            "terminal" | "macos_terminal" | "apple_terminal" => Self::MacOsTerminal,
            "iterm" | "iterm2" | "i_term2" => Self::ITerm2,
            "otty" => Self::Otty,
            "ghostty" => Self::Ghostty,
            "kitty" => Self::Kitty,
            "alacritty" => Self::Alacritty,
            "wezterm" | "wez_term" => Self::WezTerm,
            "wt" | "wt.exe" | "windows_terminal" | "windows terminal" => Self::WindowsTerminal,
            "pwsh" | "powershell" | "power_shell" => Self::PowerShell,
            "gnome-terminal" | "gnome_terminal" => Self::GnomeTerminal,
            "konsole" => Self::Konsole,
            other => Self::Custom(other.to_string()),
        }
    }
}

/// Options controlling terminal focusing behavior.
#[derive(Debug, Clone, Default)]
pub struct TerminalFocusOptions {
    /// macOS only: opt-in AppleScript tab-by-TTY focus for Terminal.app / iTerm2 / Otty.
    /// Defaults to `false` to avoid unexpected Automation permission prompts until opted in.
    pub allow_applescript_tab_focus: bool,
}

/// Focuses the host terminal/IDE window owning an active coding-agent session.
pub fn focus_session_terminal(pid: Option<u32>, cwd: Option<&str>) -> Result<(), PlatformError> {
    focus_session_terminal_with_options(pid, cwd, &TerminalFocusOptions::default())
}

pub fn focus_session_terminal_with_options(
    pid: Option<u32>,
    _cwd: Option<&str>,
    opts: &TerminalFocusOptions,
) -> Result<(), PlatformError> {
    #[cfg(target_os = "macos")]
    {
        crate::macos::focus_session_terminal_macos(pid, opts)
    }
    #[cfg(target_os = "windows")]
    {
        let _ = opts;
        crate::windows::focus_session_terminal_windows(pid)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = opts;
        crate::linux::focus_session_terminal_linux(pid)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (pid, opts);
        Err(PlatformError::Unsupported)
    }
}

/// Walks the process ancestor chain starting at `pid` up to `max_depth` hops.
pub fn walk_parent_pids(pid: u32, max_depth: usize) -> Vec<u32> {
    #[cfg(target_os = "macos")]
    {
        crate::macos::walk_parent_pids_macos(pid, max_depth)
    }
    #[cfg(target_os = "windows")]
    {
        crate::windows::walk_parent_pids_windows(pid, max_depth)
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::walk_parent_pids_linux(pid, max_depth)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (pid, max_depth);
        Vec::new()
    }
}

/// Detects installed terminal emulators on the current OS in preference order.
pub fn detect_installed_terminals() -> Vec<TerminalApp> {
    let mut found = Vec::new();

    #[cfg(target_os = "macos")]
    {
        let app_checks = [
            ("/Applications/Ghostty.app", TerminalApp::Ghostty),
            ("/Applications/iTerm.app", TerminalApp::ITerm2),
            ("/Applications/Otty.app", TerminalApp::Otty),
            ("/Applications/WezTerm.app", TerminalApp::WezTerm),
            ("/Applications/kitty.app", TerminalApp::Kitty),
            ("/Applications/Alacritty.app", TerminalApp::Alacritty),
            (
                "/System/Applications/Utilities/Terminal.app",
                TerminalApp::MacOsTerminal,
            ),
        ];
        for (path, app) in app_checks {
            if Path::new(path).exists() {
                found.push(app);
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        if which::which("wt.exe").is_ok() {
            found.push(TerminalApp::WindowsTerminal);
        }
        if which::which("pwsh.exe").is_ok() || which::which("powershell.exe").is_ok() {
            found.push(TerminalApp::PowerShell);
        }
        if which::which("wezterm.exe").is_ok() {
            found.push(TerminalApp::WezTerm);
        }
        if which::which("alacritty.exe").is_ok() {
            found.push(TerminalApp::Alacritty);
        }
    }

    #[cfg(target_os = "linux")]
    {
        let bin_checks = [
            ("ghostty", TerminalApp::Ghostty),
            ("kitty", TerminalApp::Kitty),
            ("alacritty", TerminalApp::Alacritty),
            ("wezterm", TerminalApp::WezTerm),
            ("gnome-terminal", TerminalApp::GnomeTerminal),
            ("konsole", TerminalApp::Konsole),
        ];
        for (bin, app) in bin_checks {
            if which::which(bin).is_ok() {
                found.push(app);
            }
        }
    }

    found
}

/// POSIX single-quote escaping safe for interactive terminal command strings.
pub fn shell_quote_posix(arg: &str) -> String {
    if arg.is_empty() {
        return "''".to_string();
    }
    if arg
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | ':' | '=' | '@'))
    {
        return arg.to_string();
    }
    format!("'{}'", arg.replace('\'', "'\\''"))
}

/// Escapes a string literal for embedding inside an AppleScript `"..."` string.
pub fn escape_applescript_string(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Builds a safe, structured [`SpawnSpec`] that launches `resume_spec` inside `terminal`.
///
/// Uses direct `argv` passing wherever the terminal supports `-e` / `--` / `start`, and
/// strict single-quote + AppleScript escaping for macOS `do script` terminals.
pub fn build_terminal_resume_spawn(terminal: &TerminalApp, resume_spec: &SpawnSpec) -> SpawnSpec {
    let cwd = resume_spec.cwd.clone();
    let env = resume_spec.env.clone();

    let build_posix_cmdline = || -> String {
        let mut parts = Vec::new();
        if let Some(ref dir) = cwd {
            parts.push(format!("cd {} &&", shell_quote_posix(dir)));
        }
        parts.push(shell_quote_posix(&resume_spec.program));
        for arg in &resume_spec.args {
            parts.push(shell_quote_posix(arg));
        }
        parts.join(" ")
    };

    match terminal {
        TerminalApp::MacOsTerminal => {
            let cmd = escape_applescript_string(&build_posix_cmdline());
            let script = format!(
                "tell application id \"com.apple.Terminal\"\n\
                 do script \"{cmd}\"\n\
                 activate\n\
                 end tell"
            );
            SpawnSpec {
                program: "/usr/bin/osascript".into(),
                args: vec!["-e".into(), script],
                cwd: None,
                env,
            }
        }
        TerminalApp::ITerm2 => {
            let cmd = escape_applescript_string(&build_posix_cmdline());
            let script = format!(
                "tell application id \"com.googlecode.iterm2\"\n\
                 create window with default profile command \"{cmd}\"\n\
                 activate\n\
                 end tell"
            );
            SpawnSpec {
                program: "/usr/bin/osascript".into(),
                args: vec!["-e".into(), script],
                cwd: None,
                env,
            }
        }
        TerminalApp::Otty => {
            let cmd = escape_applescript_string(&build_posix_cmdline());
            let script = format!(
                "tell application \"Otty\"\n\
                 do script \"{cmd}\"\n\
                 activate\n\
                 end tell"
            );
            SpawnSpec {
                program: "/usr/bin/osascript".into(),
                args: vec!["-e".into(), script],
                cwd: None,
                env,
            }
        }
        TerminalApp::Ghostty => {
            let mut args = Vec::new();
            if let Some(ref dir) = cwd {
                args.push(format!("--working-directory={dir}"));
            }
            args.push("-e".into());
            args.push(resume_spec.program.clone());
            args.extend(resume_spec.args.clone());
            SpawnSpec {
                program: "ghostty".into(),
                args,
                cwd,
                env,
            }
        }
        TerminalApp::Kitty => {
            let mut args = Vec::new();
            if let Some(ref dir) = cwd {
                args.push("--directory".into());
                args.push(dir.clone());
            }
            args.push(resume_spec.program.clone());
            args.extend(resume_spec.args.clone());
            SpawnSpec {
                program: "kitty".into(),
                args,
                cwd,
                env,
            }
        }
        TerminalApp::Alacritty => {
            let mut args = Vec::new();
            if let Some(ref dir) = cwd {
                args.push("--working-directory".into());
                args.push(dir.clone());
            }
            args.push("-e".into());
            args.push(resume_spec.program.clone());
            args.extend(resume_spec.args.clone());
            SpawnSpec {
                program: "alacritty".into(),
                args,
                cwd,
                env,
            }
        }
        TerminalApp::WezTerm => {
            let mut args = vec!["start".into()];
            if let Some(ref dir) = cwd {
                args.push("--cwd".into());
                args.push(dir.clone());
            }
            args.push("--".into());
            args.push(resume_spec.program.clone());
            args.extend(resume_spec.args.clone());
            SpawnSpec {
                program: "wezterm".into(),
                args,
                cwd,
                env,
            }
        }
        TerminalApp::WindowsTerminal => {
            let mut args = Vec::new();
            if let Some(ref dir) = cwd {
                args.push("-d".into());
                args.push(dir.clone());
            }
            args.push("--".into());
            args.push(resume_spec.program.clone());
            args.extend(resume_spec.args.clone());
            SpawnSpec {
                program: "wt.exe".into(),
                args,
                cwd,
                env,
            }
        }
        TerminalApp::PowerShell => {
            let mut args = vec!["-NoExit".into(), "-Command".into()];
            let mut cmd_parts = vec![format!("& '{}'", resume_spec.program.replace('\'', "''"))];
            for a in &resume_spec.args {
                cmd_parts.push(format!("'{}'", a.replace('\'', "''")));
            }
            args.push(cmd_parts.join(" "));
            SpawnSpec {
                program: if which::which("pwsh.exe").is_ok() {
                    "pwsh.exe".into()
                } else {
                    "powershell.exe".into()
                },
                args,
                cwd,
                env,
            }
        }
        TerminalApp::GnomeTerminal => {
            let mut args = Vec::new();
            if let Some(ref dir) = cwd {
                args.push(format!("--working-directory={dir}"));
            }
            args.push("--".into());
            args.push(resume_spec.program.clone());
            args.extend(resume_spec.args.clone());
            SpawnSpec {
                program: "gnome-terminal".into(),
                args,
                cwd,
                env,
            }
        }
        TerminalApp::Konsole => {
            let mut args = Vec::new();
            if let Some(ref dir) = cwd {
                args.push("--workdir".into());
                args.push(dir.clone());
            }
            args.push("-e".into());
            args.push(resume_spec.program.clone());
            args.extend(resume_spec.args.clone());
            SpawnSpec {
                program: "konsole".into(),
                args,
                cwd,
                env,
            }
        }
        TerminalApp::Custom(bin) => {
            let mut args = vec!["-e".into(), resume_spec.program.clone()];
            args.extend(resume_spec.args.clone());
            SpawnSpec {
                program: bin.clone(),
                args,
                cwd,
                env,
            }
        }
    }
}

/// Spawns a historical session resume command in the requested (or first detected) terminal.
pub fn spawn_resume_in_terminal(
    preferred: Option<&TerminalApp>,
    resume_spec: &SpawnSpec,
) -> Result<(), PlatformError> {
    let terminal = preferred
        .cloned()
        .or_else(|| detect_installed_terminals().into_iter().next())
        .ok_or_else(|| PlatformError::Failed {
            detail: "no_supported_terminal_installed".into(),
        })?;

    let launch = build_terminal_resume_spawn(&terminal, resume_spec);
    let mut cmd = Command::new(&launch.program);
    cmd.args(&launch.args);
    if let Some(ref dir) = launch.cwd {
        if Path::new(dir).is_dir() {
            cmd.current_dir(dir);
        }
    }
    for (k, v) in &launch.env {
        cmd.env(k, v);
    }
    cmd.spawn().map_err(PlatformError::Io)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_resume() -> SpawnSpec {
        SpawnSpec {
            program: "claude".into(),
            args: vec!["--resume".into(), "sess-123".into()],
            cwd: Some("/tmp/my project's dir".into()),
            env: Default::default(),
        }
    }

    #[test]
    fn posix_shell_quote_escapes_spaces_and_single_quotes() {
        assert_eq!(shell_quote_posix("simple-arg"), "simple-arg");
        assert_eq!(shell_quote_posix("/tmp/a b"), "'/tmp/a b'");
        assert_eq!(shell_quote_posix("it's;rm -rf /"), "'it'\\''s;rm -rf /'");
    }

    #[test]
    fn build_terminal_resume_spawns_all_major_terminals_cleanly() {
        let spec = sample_resume();

        let ghostty = build_terminal_resume_spawn(&TerminalApp::Ghostty, &spec);
        assert_eq!(ghostty.program, "ghostty");
        assert!(ghostty
            .args
            .contains(&"--working-directory=/tmp/my project's dir".to_string()));
        assert!(ghostty.args.ends_with(&[
            "-e".into(),
            "claude".into(),
            "--resume".into(),
            "sess-123".into()
        ]));

        let wez = build_terminal_resume_spawn(&TerminalApp::WezTerm, &spec);
        assert_eq!(wez.program, "wezterm");
        assert_eq!(wez.args[0], "start");
        assert!(wez.args.contains(&"--".to_string()));

        let wt = build_terminal_resume_spawn(&TerminalApp::WindowsTerminal, &spec);
        assert_eq!(wt.program, "wt.exe");
        assert_eq!(wt.args[0], "-d");
        assert_eq!(
            TerminalApp::from_name("Windows Terminal"),
            TerminalApp::WindowsTerminal
        );
        assert_eq!(
            TerminalApp::from_name("PowerShell"),
            TerminalApp::PowerShell
        );

        let gnome = build_terminal_resume_spawn(&TerminalApp::GnomeTerminal, &spec);
        assert_eq!(gnome.program, "gnome-terminal");
        assert!(gnome.args.contains(&"--".to_string()));

        let konsole = build_terminal_resume_spawn(&TerminalApp::Konsole, &spec);
        assert_eq!(konsole.program, "konsole");
        assert_eq!(konsole.args[0], "--workdir");

        let mac_term = build_terminal_resume_spawn(&TerminalApp::MacOsTerminal, &spec);
        assert_eq!(mac_term.program, "/usr/bin/osascript");
        assert!(mac_term.args[1].contains("com.apple.Terminal"));
        assert!(mac_term.args[1].contains("claude --resume sess-123"));
    }

    #[test]
    fn current_process_parent_walk_returns_self() {
        let pid = std::process::id();
        let chain = walk_parent_pids(pid, 4);
        assert!(!chain.is_empty());
        assert_eq!(chain[0], pid);
    }
}
