//! macOS platform integration (AppKit `NSPanel`, `StatusBar` level, Spaces,
//! zero-Accessibility `NSEvent` mouse monitors, `NSPasteboard` concealment inspection).

use toprail_core::{BuiltinAppRole, SpawnSpec};

use crate::clipboard_guard::ClipboardInspection;

/// Inspects `NSPasteboard` types for `org.nspasteboard.ConcealedType` / `TransientType`.
/// Stage 2B binds `objc2-app-kit` `NSPasteboard::generalPasteboard().types()`.
pub fn inspect_pasteboard_concealment() -> ClipboardInspection {
    ClipboardInspection::default()
}

pub fn resolve_builtin_role(role: BuiltinAppRole) -> Option<SpawnSpec> {
    let (program, args) = match role {
        BuiltinAppRole::Terminal => ("open", vec!["-a".into(), "Terminal".into()]),
        BuiltinAppRole::FileManager => ("open", vec!["-a".into(), "Finder".into()]),
        BuiltinAppRole::Browser => ("open", vec!["https://toprail.dev".into()]),
        BuiltinAppRole::SystemMonitor => ("open", vec!["-a".into(), "Activity Monitor".into()]),
        BuiltinAppRole::Editor => ("open", vec!["-a".into(), "Visual Studio Code".into()]),
    };
    Some(SpawnSpec {
        program: program.into(),
        args,
        cwd: None,
        env: Default::default(),
    })
}
