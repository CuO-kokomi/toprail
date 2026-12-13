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
- `crates/toprail-platform/src/windows.rs` — Win32 HUD window (fixed full-envelope, dynamic `WS_EX_TRANSPARENT` click-through, `WS_POPUP`/`WM_NCACTIVATE` subclass, ~83Hz hover, dark menus, clipboard, OCR).
- `crates/toprail-platform/src/windows_backdrop.rs` — Windows 10/11 DirectComposition (`Windows.UI.Composition` `HostBackdropBrush` + `D2D1GaussianBlur` + `D2D1Saturation` + `CompositionRoundedRectangleGeometry`) behind-window rounded Acrylic blur host.
- `crates/toprail-platform/src/macos.rs` — NSPanel, vibrancy mask, coordinate conversion.
- `crates/toprail-tauri/src/runtime.rs` — window assembly + native HUD context menu events.
- `crates/toprail-tauri/src/commands.rs` — Tauri commands + native context menu construction.
- `apps/desktop/src/components/HudShell.tsx` — island layout/sizing/animations, `syncActiveRect`.
- `apps/desktop/src/views/SettingsView.tsx` — settings UI.
- `apps/desktop/src/index.css` — glass tokens (`obsidian` / `frosted` / `clear`).
- `crates/toprail-core/src/config.rs` — `AppSettings`, `GlassTheme` (snake_case serde).

## Hard-won invariants (do not regress)
1. **Windows HUD uses a fixed full-envelope transparent HWND + DirectComposition sibling backdrop**
   (parity with macOS `NSWindow` + `NSVisualEffectView`). Never call `SetWindowPos` on every
   animation frame — per-frame HWND resizes cause WebView2 DXGI swapchain black flashes, flex
   misalignment, and shadow clipping. Instead, `hud` stays fixed at `HudEnvelope` bounds with
   `WS_EX_TRANSPARENT` toggled dynamically by ~83Hz hit-testing against `ActiveRect`, while the
   click-through `WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT` backdrop HWND (`windows_backdrop.rs`) sits immediately
   beneath it (`SetWindowPos(backdrop, hud, ...)`), updating only 6 `Windows.UI.Composition` visual
   floats per frame. (`WS_EX_LAYERED` is mandatory alongside `WS_EX_TRANSPARENT` for cross-process
   click-through on DirectComposition HWNDs.)
2. **Frontend reports the actual `getBoundingClientRect()` every frame** so native vibrancy masks
   (macOS `NSVisualEffectView`, Windows DirectComposition `CompositionRoundedRectangleGeometry`)
   and hit-test regions follow spring animations 1:1. The island element must stay `shrink-0`.
3. **Do not swap island content with `AnimatePresence` exit delays.** The size animation and the
   content swap are independent; a delayed exit leaves expanded content squeezed inside a shrunken
   island. Content must switch instantly with `expanded`.
4. **Windows behind-window rounded Acrylic uses `Windows.UI.Composition` `HostBackdropBrush` +
   `ACCENT_ENABLE_HOSTBACKDROP` (`5`) + `D2D1GaussianBlur`/`D2D1Saturation` clipped by
   `CompositionRoundedRectangleGeometry`.** Standard DWM `DWMWA_SYSTEMBACKDROP_TYPE` /
   `ACCENT_ENABLE_ACRYLICBLURBEHIND` ignores `SetWindowRgn` (fixed ~8px/square corners), so `hud`
   itself keeps `DWMSBT_NONE`, `DWMWCP_DONOTROUND`, `DWMWA_BORDER_COLOR = NONE`, `WS_POPUP`, and a
   `WM_NCCALCSIZE`/`WM_NCPAINT`/`WM_NCACTIVATE` subclass (without the subclass, activating `hud`
   for `popup_menu` or keyboard focus causes Win11 DWM/`tao` to paint a 28px translucent white bar
   across `y = 0..28`). The `overlay` window keeps native Win11 `DWMSBT_TRANSIENTWINDOW` +
   `DWMWCP_ROUND` with matching 8px CSS radius on `[data-platform="windows"]`.
   Collapsing while a native context menu is open strands hover state, so the HUD ignores hover
   exits while the menu is up and the backend emits `toprail://hud-menu-closed` once `popup_menu`
   returns. Native dark Win32 `#32768` menus are enabled at startup via `uxtheme.dll` ordinals 135
   (`SetPreferredAppMode(ForceDark)`) and 136 (`FlushMenuThemes`).
5. **macOS vibrancy frame must equal the island rect** — no 0.5pt inset, or a desktop hairline shows
   above the flush-top island.
6. Keep platform code behind `#[cfg(...)]` and `[data-platform="windows"]`; never break the
   macOS/Linux paths when fixing Windows.
