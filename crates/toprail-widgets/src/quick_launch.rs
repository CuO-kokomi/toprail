use toprail_core::{BuiltinAppRole, QuickLaunchSlot, QuickLaunchTarget};

/// Allowed URL schemes for Quick Launch URL slots (prevents arbitrary command-scheme execution).
pub const ALLOWED_URL_SCHEMES: &[&str] = &["https", "http", "vscode", "cursor", "zed"];

/// Default cross-platform 4-slot Quick Launch preset (editable up to 8 slots in UI).
pub fn default_quick_launch_slots() -> Vec<QuickLaunchSlot> {
    vec![
        QuickLaunchSlot {
            id: "builtin-terminal".into(),
            label: None,
            icon_key: "terminal".into(),
            accent_token: "accent-emerald".into(),
            target: QuickLaunchTarget::BuiltinRole {
                role: BuiltinAppRole::Terminal,
            },
        },
        QuickLaunchSlot {
            id: "builtin-browser".into(),
            label: None,
            icon_key: "globe".into(),
            accent_token: "accent-sky".into(),
            target: QuickLaunchTarget::BuiltinRole {
                role: BuiltinAppRole::Browser,
            },
        },
        QuickLaunchSlot {
            id: "builtin-files".into(),
            label: None,
            icon_key: "folder".into(),
            accent_token: "accent-cyan".into(),
            target: QuickLaunchTarget::BuiltinRole {
                role: BuiltinAppRole::FileManager,
            },
        },
        QuickLaunchSlot {
            id: "builtin-monitor".into(),
            label: None,
            icon_key: "activity".into(),
            accent_token: "accent-violet".into(),
            target: QuickLaunchTarget::BuiltinRole {
                role: BuiltinAppRole::SystemMonitor,
            },
        },
    ]
}

pub fn is_allowed_url(url: &str) -> bool {
    let trimmed = url.trim();
    ALLOWED_URL_SCHEMES.iter().any(|scheme| {
        trimmed
            .get(..scheme.len() + 3)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(&format!("{scheme}://")))
    })
}
