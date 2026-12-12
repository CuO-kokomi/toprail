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
- `crates/toprail-platform/src/windows.rs` — Win32 HUD window (tight bounds, DWM setup, hover, clipboard, OCR).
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
4. **The island's silhouette belongs to CSS on Windows; no native material follows it.** DWM
   composites both the accent-policy Acrylic and `DWMWA_SYSTEMBACKDROP_TYPE` *outside* the window
   region, and `DWMWA_WINDOW_CORNER_PREFERENCE` only offers fixed ~8px / square corners. Measured on
   Win11 build 26300 / 125%: `SetWindowRgn` clips only app-painted pixels (plain, layered, colorkey-
   layered, and `DWM_BB_BLURREGION` windows all kept square 0.72-alpha accent corners), so a native
   frost layer can only be square or 8px — never the island's 17/24px CSS radius. The HUD therefore
   draws no native behind-window material: the glass comes from the CSS tokens via
   `[data-native-vibrancy="false"]` (the same opaque fallback Linux uses), `App.tsx` reserves
   `usesNativeVibrancy` for macOS, and the Windows controller keeps the HUD transparent, unclipped
   and blur-free (`DWMSBT_NONE`, `DWMWCP_DONOTROUND`, `DWMWA_BORDER_COLOR = NONE`, no caption).
   Because the window is exactly the island rect, an outer CSS `box-shadow` can only paint inside
   the transparent corner cutouts and then stops on the window's square corner — a hard wedge/line
   at all four corners — so `index.css` drops outer shadows on `[data-platform="windows"]` and keeps
   only the inset rim; Windows has no native panel shadow to replace it.
   Collapsing while a native context menu is open strands the island's native geometry, so the HUD
   ignores hover exits while the menu is up and the backend emits `toprail://hud-menu-closed` once
   `popup_menu` returns.
5. **macOS vibrancy frame must equal the island rect** — no 0.5pt inset, or a desktop hairline shows
   above the flush-top island.
6. Keep platform code behind `#[cfg(...)]`; never break the macOS/Linux paths when fixing Windows.
