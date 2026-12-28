//! Shared installation evidence for native Hook diagnostics and the command line.
use crate::AgentId;
use std::path::{Path, PathBuf};

/// A leftover configuration directory, database, or even our own Hook file is not
/// evidence that an agent is still installed. Only inspect executable locations;
/// do not launch the agent. The override is authoritative (including a missing file).
pub fn detected_agent(
    id: &AgentId,
    binary_override: Option<&Path>,
    resolved: Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(path) = binary_override {
        return executable_or_bundle(path).then(|| path.to_owned());
    }
    if let Some(path) = resolved.filter(|p| executable_or_bundle(p)) {
        return Some(path);
    }

    // Finder, desktop entries and Windows GUI launches often inherit a limited PATH.
    let (names, apps): (&[&str], &[&str]) = match id {
        AgentId::ClaudeCode => (&["claude"], &[]),
        AgentId::Codex => (&["codex"], &["Codex"]),
        AgentId::GeminiCli => (&["gemini"], &[]),
        AgentId::Antigravity => (&["agy", "antigravity"], &["Antigravity"]),
        AgentId::OpenCode => (&["opencode"], &["OpenCode"]),
        AgentId::WorkBuddy => (
            &["workbuddy", "codebuddy"],
            &["WorkBuddy", "WorkBuddy AI", "CodeBuddy"],
        ),
        AgentId::Cursor => (&["cursor", "cursor-agent"], &["Cursor"]),
        AgentId::Kiro => (&["kiro-cli", "kiro"], &["Kiro"]),
        _ => return None,
    };
    let mut dirs = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path).filter(|p| p.is_absolute()));
    }
    if let Some(home) = dirs::home_dir() {
        for subdir in [
            ".local/bin",
            ".bun/bin",
            ".volta/bin",
            ".npm-global/bin",
            ".local/share/pnpm",
        ] {
            dirs.push(home.join(subdir));
        }
        #[cfg(target_os = "macos")]
        dirs.push(home.join("Library/pnpm"));
        if *id == AgentId::OpenCode {
            dirs.push(home.join(".opencode/bin"));
        }
        if *id == AgentId::Antigravity {
            dirs.push(home.join(".gemini/antigravity/bin"));
        }
        if *id == AgentId::ClaudeCode {
            dirs.push(home.join(".claude/local"));
        }
    }
    #[cfg(unix)]
    dirs.extend(
        [
            "/usr/local/bin",
            "/usr/bin",
            "/opt/homebrew/bin",
            "/snap/bin",
        ]
        .map(PathBuf::from),
    );
    #[cfg(windows)]
    if let Some(path) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(path).join("npm"));
    }
    for dir in dirs {
        for name in names {
            for ext in if cfg!(windows) {
                &[".exe", ".cmd"][..]
            } else {
                &[""][..]
            } {
                let path = dir.join(format!("{name}{ext}"));
                if executable_or_bundle(&path) {
                    return Some(path);
                }
            }
        }
    }
    for name in apps {
        #[cfg(target_os = "macos")]
        for dir in std::iter::once(PathBuf::from("/Applications"))
            .chain(dirs::home_dir().map(|home| home.join("Applications")))
        {
            let app = dir.join(format!("{name}.app"));
            if executable_or_bundle(&app) {
                return Some(app);
            }
        }
        #[cfg(windows)]
        for dir in ["LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)"]
            .iter()
            .filter_map(std::env::var_os)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
        {
            for parent in [dir.join("Programs"), dir] {
                let file = parent.join(name).join(format!("{name}.exe"));
                if file.is_file() {
                    return Some(file);
                }
            }
        }
        #[cfg(target_os = "linux")]
        for folder in [name.to_string(), name.to_lowercase()] {
            let file = PathBuf::from("/opt").join(folder).join(name.to_lowercase());
            if executable_or_bundle(&file) {
                return Some(file);
            }
        }
    }
    None
}

fn executable_or_bundle(path: &Path) -> bool {
    #[cfg(target_os = "macos")]
    if path.extension().is_some_and(|ext| ext == "app") && path.is_dir() {
        return path.join("Contents/Info.plist").is_file()
            && std::fs::read_dir(path.join("Contents/MacOS"))
                .is_ok_and(|entries| entries.flatten().any(|e| executable_file(&e.path())));
    }
    executable_file(path)
}

pub fn executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}
