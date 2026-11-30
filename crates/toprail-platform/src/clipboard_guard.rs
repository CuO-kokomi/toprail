use serde::{Deserialize, Serialize};

/// Result of inspecting OS-level clipboard concealment metadata BEFORE reading clipboard text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ClipboardInspection {
    pub is_concealed: bool,
    pub is_transient: bool,
    pub source_app: Option<String>,
}

/// Default password-manager & sensitive-app identifiers excluded from opt-in clipboard history.
pub const DEFAULT_EXCLUDED_APPS: &[&str] = &[
    "1Password",
    "Bitwarden",
    "KeePassXC",
    "Keychain Access",
    "Passwords",
    "com.1password.1password",
    "com.bitwarden.desktop",
    "org.keepassxc.keepassxc",
    "com.apple.Passwords",
    "com.apple.keychainaccess",
];

/// Inspects current OS clipboard metadata for concealed/password-manager markers.
pub fn inspect_current_clipboard() -> ClipboardInspection {
    #[cfg(target_os = "macos")]
    {
        crate::macos::inspect_pasteboard_concealment()
    }
    #[cfg(target_os = "windows")]
    {
        crate::windows::inspect_clipboard_concealment()
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::inspect_clipboard_concealment()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        ClipboardInspection::default()
    }
}
