use std::fs;
use std::path::{Path, PathBuf};

use toprail_core::{config_dir, runtime_file_path, RuntimeConnectionInfo};

/// Resolves the Toprail config directory, honoring `TOPRAIL_CONFIG_DIR` for isolated testing.
pub fn resolve_config_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("TOPRAIL_CONFIG_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    config_dir()
}

/// Resolves the path to `runtime.json`, honoring `TOPRAIL_RUNTIME_FILE` or `TOPRAIL_CONFIG_DIR`.
pub fn resolve_runtime_path() -> PathBuf {
    if let Ok(override_path) = std::env::var("TOPRAIL_RUNTIME_FILE") {
        let trimmed = override_path.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(override_dir) = std::env::var("TOPRAIL_CONFIG_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("runtime.json");
        }
    }
    runtime_file_path()
}

/// Loads [`RuntimeConnectionInfo`] from `path`, returning `None` if absent or unreadable.
pub fn load_runtime_info(path: &Path) -> Option<RuntimeConnectionInfo> {
    let raw = fs::read(path).ok()?;
    serde_json::from_slice::<RuntimeConnectionInfo>(&raw).ok()
}

/// Inspects file permissions on `runtime.json`.
///
/// On Unix, returns `(Some("0600"), true)` only when group and world permission bits are zero.
/// On Windows, returns `(None, true)` since the file resides in the current user's profile dir.
pub fn inspect_runtime_permissions(path: &Path) -> (Option<String>, bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        match fs::metadata(path) {
            Ok(meta) => {
                let mode = meta.permissions().mode() & 0o777;
                let ok = (mode & 0o077) == 0;
                (Some(format!("{mode:04o}")), ok)
            }
            Err(_) => (None, false),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        (None, path.exists())
    }
}

/// Detects the parent process ID cross-platform without spawning any subprocesses.
///
/// Honors `TOPRAIL_PARENT_PID` when explicitly provided (e.g., from wrapper shells or tests).
pub fn detect_parent_pid() -> Option<u32> {
    if let Ok(raw) = std::env::var("TOPRAIL_PARENT_PID") {
        if let Ok(pid) = raw.trim().parse::<u32>() {
            if pid > 0 {
                return Some(pid);
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Some(pid) = read_linux_ppid() {
            return Some(pid);
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(pid) = read_windows_ppid() {
            return Some(pid);
        }
    }

    #[cfg(unix)]
    {
        extern "C" {
            fn getppid() -> i32;
        }
        // SAFETY: POSIX `getppid()` is always safe to call and never fails.
        let ppid = unsafe { getppid() };
        if ppid > 0 {
            return Some(ppid as u32);
        }
    }

    None
}

#[cfg(target_os = "windows")]
fn read_windows_ppid() -> Option<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;

    let self_pid = unsafe { GetCurrentProcessId() };
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap.is_null() || snap == INVALID_HANDLE_VALUE {
        return None;
    }

    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

    let mut ppid = None;
    if unsafe { Process32FirstW(snap, &mut entry) != 0 } {
        loop {
            if entry.th32ProcessID == self_pid {
                if entry.th32ParentProcessID > 0 {
                    ppid = Some(entry.th32ParentProcessID);
                }
                break;
            }
            if unsafe { Process32NextW(snap, &mut entry) == 0 } {
                break;
            }
        }
    }

    unsafe {
        CloseHandle(snap);
    }
    ppid
}

#[cfg(target_os = "linux")]
fn read_linux_ppid() -> Option<u32> {
    let stat = fs::read_to_string("/proc/self/stat").ok()?;
    let after_comm = stat.rsplit_once(')')?.1;
    // Fields after `)`: state (0), ppid (1)
    let ppid_str = after_comm.split_whitespace().nth(1)?;
    ppid_str.parse::<u32>().ok().filter(|&p| p > 0)
}

/// Resolves the user's home directory without adding extra crates to `toprail-hook-cli`.
pub fn resolve_home_dir() -> Option<PathBuf> {
    if let Ok(override_home) = std::env::var("TOPRAIL_HOME_OVERRIDE") {
        let trimmed = override_home.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    #[cfg(windows)]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            if !profile.trim().is_empty() {
                return Some(PathBuf::from(profile));
            }
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            return Some(PathBuf::from(home));
        }
    }
    None
}

/// Lightweight cross-platform executable lookup across `$PATH` without spawning `which`.
pub fn find_binary_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let candidates: Vec<String> = {
        #[cfg(windows)]
        {
            vec![
                name.to_string(),
                format!("{name}.exe"),
                format!("{name}.cmd"),
                format!("{name}.bat"),
            ]
        }
        #[cfg(not(windows))]
        {
            vec![name.to_string()]
        }
    };

    for dir in std::env::split_paths(&path_var) {
        for cand in &candidates {
            let full = dir.join(cand);
            if full.is_file() {
                return Some(full);
            }
        }
    }
    None
}
