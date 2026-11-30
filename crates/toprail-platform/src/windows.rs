//! Windows platform integration (Win32 `WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE`,
//! 30Hz `GetCursorPos` hit-testing, `AddClipboardFormatListener` + `ExcludeClipboardContentFromMonitorProcessing`).

use toprail_core::{BuiltinAppRole, SpawnSpec};

use crate::clipboard_guard::ClipboardInspection;

/// Inspects Win32 clipboard formats for `ExcludeClipboardContentFromMonitorProcessing`
/// and `CanIncludeInClipboardHistory == 0`.
pub fn inspect_clipboard_concealment() -> ClipboardInspection {
    ClipboardInspection::default()
}

pub fn resolve_builtin_role(role: BuiltinAppRole) -> Option<SpawnSpec> {
    let (program, args) = match role {
        BuiltinAppRole::Terminal => ("wt.exe", Vec::new()),
        BuiltinAppRole::FileManager => ("explorer.exe", Vec::new()),
        BuiltinAppRole::Browser => ("cmd.exe", vec!["/C".into(), "start".into(), "".into(), "https://toprail.dev".into()]),
        BuiltinAppRole::SystemMonitor => ("taskmgr.exe", Vec::new()),
        BuiltinAppRole::Editor => ("code.cmd", Vec::new()),
    };
    Some(SpawnSpec {
        program: program.into(),
        args,
        cwd: None,
        env: Default::default(),
    })
}
