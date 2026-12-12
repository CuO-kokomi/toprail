# Toprail — agent notes

Cross-platform top-edge Dynamic Island HUD (Rust + Tauri v2 + React/Vite).
Primary platforms: macOS (NSPanel + NSVisualEffectView), Windows (Win32 + DWM), Linux.

## Commands
```bash
# frontend dev (Tauri dev server + app)
cd apps/desktop && npm run tauri dev

# frontend only
npm --prefix apps/desktop run build
npm --prefix apps/desktop run typecheck

# gates (must pass before commit)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node scripts/check-i18n.ts --require-all
```

Windows release bundle (native Windows): `npm --prefix apps/desktop run tauri -- build --bundles nsis`
(CI also builds msi; require a Windows host).

## Windows-native debugging
See `docs/WINDOWS-DEBUG.md` for environment setup, the current Windows TODO list, and the
Win32/DWM debugging playbook. Keep this file in sync when platform invariants change.

## Architecture map
- `crates/toprail-platform/src/windows.rs` — Win32 HUD window (tight bounds, DWM Acrylic, hover, clipboard, OCR).
- `crates/toprail-platform/src/macos.rs` — NSPanel, vibrancy mask, coordinate conversion.
- `crates/toprail-tauri/src/runtime.rs` — window assembly + native HUD context menu events.
- `crates/toprail-tauri/src/commands.rs` — Tauri commands + native context menu construction.
- `apps/desktop/src/components/HudShell.tsx` — island layout/sizing/animations, `syncActiveRect`.
- `apps/desktop/src/views/SettingsView.tsx` — settings UI.
- `apps/desktop/src/index.css` — glass tokens (`obsidian` / `frosted` / `clear`).
- `crates/toprail-core/src/config.rs` — `AppSettings`, `GlassTheme` (snake_case serde).

## Hard-won invariants (do not regress)
1. **Windows HUD HWND must tightly match `ActiveRect`** (top-centered, DPI-scaled). DWM Acrylic is a
   window-level effect and ignores `SetWindowRgn`; a giant transparent window gets entirely frosted.
2. **Frontend reports the actual `getBoundingClientRect()` every frame** so the window follows spring
   animations. The island element must stay `shrink-0` — a flex child with `overflow-hidden` collapses
   to the container height otherwise, and the window can never grow.
3. **Do not swap island content with `AnimatePresence` exit delays.** The size animation and the
   content swap are independent; a delayed exit leaves expanded content squeezed inside a shrunken
   island. Content must switch instantly with `expanded`.
4. **The HUD's Acrylic is the composition-attribute path, not a DWM backdrop.** The HUD is a
   `WS_EX_LAYERED` transparent WebView2 window: `DWMWA_SYSTEMBACKDROP_TYPE` reports success there
   but never paints behind it, and the `DwmExtendFrameIntoClientArea(-1)` frame it requires leaves
   a light caption band on the flush top edge. Use `SetWindowCompositionAttribute`
   (`ACCENT_ENABLE_ACRYLICBLURBEHIND`) with frame margins cleared and a `SWP_FRAMECHANGED` pass,
   then clip the window-level frost to the island silhouette with `SetWindowRgn` (round rect,
   squared top ORed in for collapsed flush-top). Strip `WS_CAPTION | WS_SYSMENU` + `SWP_FRAMECHANGED`
   (tao keeps `WS_SYSMENU`, which makes DWM draw a stray close X), and set
   `DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE` to kill the 1px white border.
5. **macOS vibrancy frame must equal the island rect** — no 0.5pt inset, or a desktop hairline shows
   above the flush-top island.
6. Keep platform code behind `#[cfg(...)]`; never break the macOS/Linux paths when fixing Windows.
