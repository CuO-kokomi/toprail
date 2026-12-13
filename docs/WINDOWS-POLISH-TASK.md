# Windows Native Experience Parity Task (`ddba3ee`+)

> **Baseline**: `ddba3ee` (macOS side verified 100% green: `cargo fmt`, `clippy -D warnings`, 137/137 tests, 10/10 locales / 456 keys, `typecheck`, `vite build`).
> **Context**: First read `CLAUDE.md` and `docs/WINDOWS-DEBUG.md`.
> **Hard Rule**: Keep ALL Windows-specific changes strictly isolated behind `#[cfg(windows)]` and `[data-platform="windows"]`. Never regress macOS or Linux behavior.

## Goal

Windows currently works functionally, but the visual craft and tactile feel still lag far behind native macOS (silky Liquid Glass behind-window blur, 120Hz zero-stutter spring morphing, native dark context menu, crisp instant shortcuts & OCR).

Start `npm --prefix apps/desktop run tauri dev` on Windows, inspect every item live on-screen, and bring the Windows experience up to macOS-grade craft in priority order below.

---

## P0: Replace the Opaque Dark Slab with True Rounded Frosted Glass + Soft Depth

Currently the Windows HUD fell back to `rgba(14, 16, 22, 0.95)` near-opaque solid dark fill with all outer shadows removed because Win11 DWM `ACCENT_ENABLE_ACRYLICBLURBEHIND` / `DWMWA_SYSTEMBACKDROP_TYPE` ignores `SetWindowRgn` custom 17px/24px corner radii.

Evaluate and verify on real Windows 11:

1. **Preferred architecture (true parity with macOS `NSVisualEffectView`)**:
   - Use Windows 11 native **DirectComposition** (`IDCompositionDevice` / `Windows.UI.Composition` `DesktopAcrylicController` or `HostBackdropBrush` clipped by `CompositionRoundedRectangleGeometry`) mounted below WebView2 so real GPU-accelerated behind-window Acrylic blur clips cleanly to **arbitrary 17px / 24px (and square-top + rounded-bottom) silhouettes** with zero 8px DWM corner restriction and zero 6px caption strip.
2. **Fallback if DirectComposition + WebView2 composition hits an OS blocker**:
   - Verify the **`overlay` window** (Translator / Settings / Cost / Sessions — already a standard rounded rectangle!) genuinely renders native Win11 `DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_TRANSIENTWINDOW` (Acrylic) + `DWMWCP_ROUND`. Note: `overlay` can enable `data-native-vibrancy="true"` independently of `hud` so the popped-out panel always gets real native Acrylic blur!
   - Refine Windows `hud` CSS glass depth (subtle top specular highlight, crisp inner rim, tasteful translucency) and restore soft outer drop shadow without corner clipping (see P1).

---

## P1: Eliminate Expand/Collapse Window Resize Stutter & Shadow Clipping

Currently the Windows HUD calls `SetWindowPos` on every animation frame while WebView2 simultaneously re-layouts/repaints, causing slight frame-to-frame edge jitter compared to macOS's static transparent envelope, and tight HWND bounds clip outer shadows into grey wedges.

- **Option A (Best if paired with P0 DirectComposition)**: Use a **fixed transparent full-envelope HWND** (just like macOS `NSWindow`) with `WM_NCHITTEST` `HTTRANSPARENT` / per-pixel pass-through outside `ActiveRect` and DirectComposition rounded Acrylic clipped to `ActiveRect`. Zero `SetWindowPos` during hover morphs -> 120Hz butter-smooth spring animation + natural outer drop shadow + real rounded blur!
- **Option B (If staying with dynamic HWND sizing)**: Reserve transparent outer shadow padding (e.g. 12–16px left/right/bottom) around the island inside the HWND while computing hover hit-test against the inner island rect, eliminating clipped shadow wedges and restoring soft floating depth.
- Measure frame smoothness live on Windows and verify zero edge tearing, zero flicker, zero white hairline, and zero ghost artifacts.

---

## P2: Native Dark Mode Context Menu (Eliminate Bright White Win32 Popup)

Currently the native Win32 `#32768` right-click menu renders bright white, clashing sharply with the dark HUD.

- First try enabling Win11 native dark context menus at process startup via `uxtheme.dll` (`SetPreferredAppMode(AllowDark)` ordinal `135` + `FlushMenuThemes()` ordinal `136`, combined with `DWMWA_USE_IMMERSIVE_DARK_MODE`).
- If the OS still renders a light menu, switch Windows HUD right-click to our existing dark frosted glass custom popover menu (ensuring enough window space so the menu is never clipped).

---

## P3: Interactive Tactile Polish & Live Verification

Test every single flow hands-on on Windows and fix any rough edges:

1. **Hover & Startup**:
   - Fix the sticky `cursor_inside` bug when the app launches with the cursor already inside the HUD rect.
   - Make hover enter/exit snappy (e.g. 60Hz or `WM_MOUSEMOVE` + `TrackMouseEvent(TME_LEAVE)` instead of sluggish 30Hz polling), never stealing foreground focus on plain hover-expand.
2. **Global Shortcuts (`Alt+A`, `Alt+D`, `Alt+S`)**:
   - `Alt+A`: Press from Chrome / VS Code / Terminal — verify the Translator overlay pops up immediately and accepts typing **without needing an extra mouse click**.
   - `Alt+D`: Highlight Chinese & English text in Chrome / VS Code — verify it grabs the selection, auto-translates cleanly, and **restores the previous clipboard contents intact**.
   - `Alt+S`: Verify interactive screenshot region crosshair aligns accurately at 125% / 150% DPI, local `Windows.Media.Ocr` recognizes Chinese + English accurately and quickly, `Esc` cancels cleanly, and zero console black windows flash.
3. **Clipboard, Typography, Tray & Multi-Monitor**:
   - Verify Chinese & emoji clipboard history capture/copy has zero mojibake and zero console flashes.
   - Check Windows font rendering (`Segoe UI Variable` / `Microsoft YaHei UI`) at 125% / 150% DPI for crispness and zero card text clipping.
   - Verify Windows tray icon visibility & left/right click behavior on both Light and Dark taskbars.
   - Re-verify multi-monitor / resolution / DPI switching if a second display is available.

---

## Delivery & Verification Gates

- Make small, focused commits per fix category and update `docs/WINDOWS-DEBUG.md` with empirical Windows verification notes.
- Before pushing, run ALL gates:
  ```powershell
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  node scripts/check-i18n.ts --require-all
  npm --prefix apps/desktop run typecheck
  npm --prefix apps/desktop run build
  ```
- Push to `origin/main` and summarize what changed + what was verified live on Windows so the macOS side can pull and run macOS regression checks.
