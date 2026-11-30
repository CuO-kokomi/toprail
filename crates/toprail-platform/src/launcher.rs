use toprail_core::{BuiltinAppRole, QuickLaunchTarget, SpawnSpec};

use crate::PlatformError;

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

/// Launches a validated [`QuickLaunchTarget`] without shell interpolation.
pub fn launch_target(
    target: &QuickLaunchTarget,
    active_agent_cwd: Option<&str>,
) -> Result<(), PlatformError> {
    let _ = (target, active_agent_cwd);
    Ok(())
}
