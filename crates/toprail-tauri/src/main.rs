#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Before GTK, Tauri or any worker threads. This only affects this process.
    #[cfg(target_os = "linux")]
    {
        let present = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let wayland = present("WAYLAND_DISPLAY")
            || std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v.eq_ignore_ascii_case("wayland"));
        if toprail_platform::linux::prefer_xwayland(
            &desktop,
            wayland,
            present("DISPLAY"),
            present("GDK_BACKEND"),
        ) {
            std::env::set_var("GDK_BACKEND", "x11,wayland");
        }
    }
    toprail_tauri_lib::run();
}
