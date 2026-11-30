use crate::PlatformError;

/// Focuses the host terminal/IDE window owning an active coding-agent session.
///
/// Stage 2B fills in OS-specific process-tree traversal (`libproc` / ToolHelp / `/proc`)
/// and optional opt-in tab focus.
pub fn focus_session_terminal(pid: Option<u32>, cwd: Option<&str>) -> Result<(), PlatformError> {
    let _ = (pid, cwd);
    Ok(())
}
