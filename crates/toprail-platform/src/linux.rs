//! Linux platform integration (Wayland `gtk-layer-shell` on wlroots/KDE, X11 EWMH + XShape,
//! honest `TrayPopoverFallback` on GNOME Mutter Wayland).

use toprail_core::{BuiltinAppRole, SpawnSpec};

use crate::clipboard_guard::ClipboardInspection;
use crate::WindowingCapability;

pub fn detect_capability() -> WindowingCapability {
    let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    if is_wayland {
        // Stage 2B probes `gtk_layer_shell::is_supported()` at GTK init time;
        // GNOME Mutter reports unsupported and switches cleanly to TrayPopoverFallback.
        let desktop = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_ascii_lowercase();
        if desktop.contains("gnome") {
            WindowingCapability::TrayPopoverFallback
        } else {
            WindowingCapability::LinuxWaylandLayerShell
        }
    } else {
        WindowingCapability::LinuxX11Overlay
    }
}

pub fn inspect_clipboard_concealment() -> ClipboardInspection {
    ClipboardInspection::default()
}

pub fn resolve_builtin_role(role: BuiltinAppRole) -> Option<SpawnSpec> {
    let (program, args) = match role {
        BuiltinAppRole::Terminal => (
            std::env::var("TERMINAL").unwrap_or_else(|_| "x-terminal-emulator".into()),
            Vec::new(),
        ),
        BuiltinAppRole::FileManager => ("xdg-open".into(), vec![".".into()]),
        BuiltinAppRole::Browser => ("xdg-open".into(), vec!["https://toprail.dev".into()]),
        BuiltinAppRole::SystemMonitor => ("gnome-system-monitor".into(), Vec::new()),
        BuiltinAppRole::Editor => ("code".into(), Vec::new()),
    };
    Some(SpawnSpec {
        program,
        args,
        cwd: None,
        env: Default::default(),
    })
}
