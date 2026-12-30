# Changelog

All notable changes to **Toprail** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [1.4.2] — 2026-12-30

- macOS: match the workbench's glass background to all four corners on standard and Retina displays. Resizing the window no longer reveals a second curve on 1× screens.
- macOS: keep the close button's hover and keyboard focus indicators inside the red dot without shrinking its click target.
- Regression coverage: check the rendered corner pixels at 1× and 2× and exercise the focused close button in WebKit with both wide and narrow sidebars.

## [1.4.1] — 2026-12-30

- Windows: clip both the island and its blur window to the island bounds so transparent space does not intercept clicks. Apply the initial region before showing the island.
- Windows: resize the floating workbench from all four edges and corners, including the shadow margin.
- macOS: stretch the glass background with the workbench while keeping the corner radius fixed.
- Workbench: move the close control to the upper left on macOS and the upper right on Windows and Linux. Keep the inline island’s collapse button in place.

## [1.4.0] — 2026-12-29

- Task center: group live sessions by project, pin a task to the island, switch with the scroll wheel, and return to a running terminal. Resume older indexed sessions without confusing matching IDs from different agents.
- To review: keep separate local reports for observed completions and failures, including simultaneous finishes. Reading a report does not archive it. Mark it reviewed or move it back. No model calls or extra tokens are needed.
- Usage: bring quota, estimated cost, token speed, and a 26-week activity heatmap into one view. Explore trends and cache details, compare agents, models, or projects, and carry the widget’s filters into the workbench.
- Estimates: count today from local midnight, flag missing prices, and keep untimed requests out of speed averages. Forecast quota exhaustion only when enough fresh observations exist in the same cycle.
- Island and workbench: keep agent and status icons when docked, customize center text without hiding important alerts, and drag the floating panel from its title or empty header area. Native tray labels match the workbench in all ten languages.
- Local translation: on Unix, allow a brief retry if the OS reports a busy CLI executable before launch. Never retry a running or completed translation.

## [1.3.0] — 2026-12-29

- Workbench: a shared sidebar for the floating panel and inline island, with direct access to sessions, quota details, translation and tools.
- Token speed: compare Codex and Claude Code models over today, 7 days or 30 days. See weighted average, median, P90 and recent requests. Generation and wait-inclusive estimates use local logs only and require at least 200 output tokens.
- Capsule: keep the agent and status icons at rest. Stretch to reveal the actual 5h/7d windows, remaining percentages and a single status line sized for the active language.
- Appearance: restore classic Frosted alongside Ice Mist, redesign Obsidian and smooth transitions while respecting reduced motion.
- Approvals: keep pending requests paired with the correct session, including when the session snapshot arrives late.

## [1.2.3] — 2026-12-28

- Linux: configure the actual GTK display before showing the HUD, position the X11 dock using monitor/work-area bounds, and prefer XWayland on GNOME when available. Hook Doctor reports the active backend.
- Shortcuts: platform-correct labels, physical-key recording (including macOS Option), duplicate detection, Esc to cancel and individual resets.
- Hook Doctor: distinguish installed applications, existing configuration and orphaned hooks. Native diagnostic failures no longer display demo agents. Batch wiring skips missing apps.
- Appearance: link the capsule to the main theme by default, or choose any of the five materials independently. Old glass and solid settings migrate to linked and pitch black, respectively.
- Translation: fix exit 127 for npm-based local Codex launched from a desktop session, drain CLI diagnostics concurrently and show localized recovery actions.
- Split UI bundles, keep locale selection consistent, and add Ubuntu ARM64 and X11 HUD checks.

---

## [1.2.2] — 2026-12-25

### Fixed
- **Light Frost Icon Visibility & Contrast**:
  - Inverted the pure-white monochrome **Codex** icon to crisp obsidian ink on Light Frost surfaces (while preserving white on dark notch pills and dark badges).
  - Updated **OpenCode**, **Cursor**, and **Kiro** vector marks to theme-adaptive CSS variables so their outlines and geometry stay razor-sharp on milky-white Light Frost cards.
  - Upgraded Light Frost agent accent colors (`Codex`, `Cursor`, etc.), bottom dock switcher pills, selected corner dots, context % text, Prompt Cache bars, hover status labels, Cost Dashboard warning bars, and all 11 Widget Manager / Settings icons to high-contrast light-mode tones.
- **Light Frost Collapsed Pill Frosted Glass Blur**: Enabled native behind-window vibrancy (`NSVisualEffectView` on macOS, DirectComposition blur on Windows, plus CSS `backdrop-filter` fallback) and a creamy `rgba(246, 249, 255, 0.52)` frosted veil for Light Frost collapsed pills instead of sheer unblurred transparency.

---

## [1.2.1] — 2026-12-25

### Fixed
- **System Proxy & SOCKS Support for Auto-Updater and HTTP Requests**: Enabled `system-proxy`, `socks`, `http2`, `gzip`, and `rustls-tls-native-roots` on `reqwest`, so GUI launches on macOS and Windows automatically honor OS HTTP/SOCKS5 proxies instead of dropping or timing out on direct GitHub connections.
- **Auto-Updater Reliability, Retries & Rate-Limit Fallback**:
  - Added 3-attempt retry with backoff and 45s read timeout for both release metadata checks and installer downloads (writing to `.part` files and verifying exact byte count + SHA-256).
  - Added automatic fallback to GitHub's rate-limit-free `/releases/latest` redirect URL whenever `api.github.com` hits HTTP 403/429 rate limits or transient errors.
- **No More Silently Swallowed Update Errors**: Removed error-swallowing `safeInvoke` fallback from `checkForUpdates` and `installAvailableUpdate` (which previously turned download/install failures into fake `up_to_date` states and snapped the Install button back to Check for Updates). Both **About** and the **Update Reminder Modal** now surface the exact error reason and keep the **Install / Retry** action available.
- **Windows & macOS In-Place Installer Reliability**:
  - **Windows**: Switched from raw `Command::new(setup.exe /S)` to a detached PowerShell updater script that waits for `Toprail.exe` to release file locks, runs `Start-Process` (handling UAC elevation cleanly instead of failing with OS error 740), and automatically relaunches Toprail after upgrade.
  - **macOS**: Runs `hdiutil attach -nobrowse -noverify -quiet` inside `tokio::task::spawn_blocking` after clearing any stale mount and DMG quarantine flag.

---

## [1.2.0] — 2026-12-24

### Added
- **Light Frost & Pitch Black Glass Themes (Light Frost Now Default)**:
  - Added **Light Frost** (`light`) with native macOS `NSAppearanceNameVibrantLight` vibrancy and Windows DirectComposition light acrylic frosted glass, crisp milky-white cards, and full dark-ink contrast across the HUD, Palette Overlay, popovers, and inputs.
  - Added **Pitch Black** (`pure_black`) OLED obsidian bezel (`#06070B`) with graphite cards (`#20222A`) and a curved specular glass rim with OS washout disabled.
  - Unified fresh-install defaults across macOS, Windows, and Linux: **Light Frost** glass theme, **Floating Top** capsule aligned flush with maximized app windows, **Compact 2-Icon Capsule** enabled, and **Translucent Glass** collapsed pill background.
- **3 New AI Coding Agents (8 Total)**: Added read-only quota, session, and hook/activity adapters for **WorkBuddy** (with official brand icon), **Cursor**, and **Kiro** (with Magpie-inspired read-only quota readers and smart 8-agent prioritization across Fleet, Quota, Sessions, Cost Dashboard, and Hook Doctor).
- **Symmetrical Dual-Ring Capsule & Redesigned Right-Ear Status Icons**:
  - Left ear displays the `5h` / primary quota ring and the right ear mirrors it with the `7d` / secondary quota ring around a redesigned dynamic status icon (plump 3-dot violet wave for *Thinking*, centered crescent moon for *Idle*, solid emerald check for *Completed*).
  - Added selectable right-ear icon style (**Minimal** vs **Solid**) in Settings and inside the built-in Guide.
- **Built-in Visual Guide & Dedicated About Panel**:
  - New **Guide** tab explaining the dual-ring capsule, multi-agent bottom dots (`━━` dominant vs `•` concurrent), all 9 live status icons, color/context legends, gestures, dynamic shortcuts, and all 8 supported agents.
  - New **About** panel featuring the Toprail app icon, version info, GitHub links, and consolidated **Software Update** controls.
- **Update Available Reminder Modal**: Automatically notifies you when a newer GitHub Release is available, with **Update Now**, **Remind Me Later**, and **Skip This Version** (`ignored_update_version` persisted in `settings.json`).
- **Interactive Cost Dashboard Time Ranges & Token Rankings**: Clicking **Today**, **Last 7d**, or **Last 30d** dynamically updates the per-agent and per-model breakdowns below, with a toggle between **USD Cost** and **Token Count** rankings.
- **OS Locale Auto-Detection & Fully Localized System Tray**: First launch automatically selects your OS language across all 10 supported locales, and switching languages immediately updates both the UI and the native OS System Tray menu.

### Changed
- **Renamed "Codex CLI" → "Codex"** across all UI surfaces, adapters, docs, and 10 locales.
- **Streamlined Navigation & Interaction**:
  - Two-stage hover/click capsule feel in Compact 2-Icon mode: hover stretches smoothly to the standard bar, click expands the full HUD, and collapsing holds briefly (3.2s) in stretched state before retracting back into the 2-icon pill.
  - Flattened the HUD right-click menu (direct access to Appearance, Capsule & Position, Guide, and About; removed redundant Lock Open item).
  - Organized Translator providers into three clear groups (**Free**, **Local**, **Cloud**) with the input box above the translate button.
  - Simplified Quick Launch app-addition flow and removed the non-functional Preview Diff button from Hook Doctor.
  - Enabled automatic hook wiring on first launch (`auto_install_hooks`) for detected agents.

### Fixed
- **Overlay Window Square Corner Bleed**: Disabled native window shadow on the frameless Palette Overlay and stripped/clamped outer CSS drop-shadow on `.toprail-overlay-shell` so Light Frost and dark overlays have zero rectangular corner artifacts on macOS, Windows, and Linux.
- **Default Floating Capsule Vertical Alignment**: Aligned `FloatingTop` default Y with `monitor.top_safe_inset` so the capsule sits flush with the top edge of regular maximized app windows.
- **Clipboard History Reordering**: Suppressing self-writes when copying an existing clipboard entry prevents copied items from jumping unexpectedly to the top of the list.
- **WorkBuddy Quota Labels**: Distinguished `Extra` / `Bonus` / `Trial` / `On-Demand` credit pools from monthly quotas instead of showing duplicate "Monthly" labels.

---

## [1.1.0] — 2026-12-21

### Added
- **Collapsed Pill Background Style (`Auto / Glass / Solid`)**: Independently configure whether the collapsed Dynamic Island pill uses translucent frosted/Acrylic glass or classic obsidian black (`Auto` defaults to translucent Glass on Windows and Solid obsidian on macOS). Available in Settings and the reorganized right-click menu.
- **Compact 2-Icon Capsule Mode (Default)**: Ultra-minimal `78px` resting capsule enabled by default showing only the left Agent + Quota Ring ear and right Dynamic Semantic Icon, with elastic horizontal stretch (`78px -> 260px`) on status/tool changes that retracts automatically after a few seconds (auto-bypassed on notched flush-top MacBooks; toggleable anytime in right-click menu or Settings).
- **Draggable Floating Capsule**: Reposition the floating capsule anywhere on screen by dragging the collapsed pill (or grabbing the top center handle when expanded), with persisted per-monitor offset and a one-click **Reset Capsule Position** action in the right-click menu.
- **GitHub Releases Auto-Updater**: Zero-key automatic update checks against `CuO-kokomi/toprail` Releases (startup + every 6 hours + manual trigger), SHA-256 verification against `SHA256SUMS.txt`, live download progress, and native in-place install & relaunch on macOS (`.dmg` → `.app`) and Windows (NSIS `.exe`), with configurable **Auto-Check** and **Auto-Download & Install** toggles in Settings.
- **Reorganized Native Context Menu**: Consolidated 17 flat items into clean native submenus (**Appearance ▶** with Glass Theme & Collapsed Pill Background, **Capsule & Position ▶** with Placement / Compact Capsule / Status Peek / Reset Position, plus **Check for Updates**).

### Fixed
- **Antigravity Session State Detection**: Replaced the hardcoded passive `WaitingUser` state with real `transcript.jsonl` tail classification (`RunningTool`, `Thinking`, `Error`, `WaitingUser` with 3-minute decay to `Idle`, and `Idle` for canceled/waiting turns).
- **Odd-Count Center Card Header Overlap**: Switched centered widget headers with right-side action buttons from absolute overlay positioning to non-overlapping flex layout so titles and buttons never collide.
- **Right-Click "Lock Open" Race Condition**: Guarded all hover-exit and post-menu collapse timers with live store lock state so clicking **Lock Open** reliably pins the expanded HUD open.

---

## [1.0.0] — 2026-12-20

**Initial public launch of Toprail** — a fast, native, cross-platform top-edge Dynamic Island HUD for commanding all your AI coding agents, interactive approvals, quota countdowns, token costs, and developer companion tools.

### Highlights & Multi-Agent Core
- **5 Equal First-Class AI Coding Agents** built on a unified, extensible `AgentAdapter` trait (zero hardcoded primary agent):
  - **Claude Code** (`claude_code`): Native command & HTTP hooks (`~/.claude/settings.json`), `statusLine` JSON telemetry, blocking `PermissionRequest` / `PreToolUse` (`Allow / Always / Deny`), 5h/7d rate-limit quota windows, 5-minute prompt-cache TTL countdown, and JSONL FTS5 session search + 1-click resume.
  - **Codex CLI** (`codex`): Native `~/.codex/hooks.json` + rollout JSONL watcher, blocking tool approvals, native 5h/7d `rate_limits`, LiteLLM USD cost tracking, and session resume.
  - **OpenCode** (`opencode`): Real-time HTTP + SSE daemon stream (`/global/event`, `/permission`, `/question`), bidirectional permissions & structured Q&A replies, and SQLite `opencode.db` token/session indexing.
  - **Gemini CLI** (`gemini_cli`): Synchronous `BeforeTool` / `AfterTool` / `BeforeModel` hooks (`~/.gemini/settings.json`), per-turn token & LiteLLM cost telemetry, and chat session search + resume.
  - **Antigravity** (`antigravity`): Local brain & `transcript.jsonl` watcher with subagent discovery, dual Gemini/Claude quota pool support, token estimation, and 1-click workspace jump.
- **Dynamic Island HUD & Liquid Glass Aesthetics**:
  - Three glass themes (**Obsidian**, **Frosted**, **Clear**) with flush-top or floating-top placement.
  - Collapsed pill featuring a **left-ear configurable 5h Quota Ring** (`five_hour` / `seven_day` / `auto`) and a **right-ear Dynamic Semantic Icon** with subtle breathing/completion animations.
  - Non-intrusive **2-row downward status peek** for live tool transitions (e.g., `Edit · App.swift`) and emerald completion glow.
  - Smooth spring expansion into a customizable horizontal widget strip with drag-to-reorder and zero focus stealing.
- **`<5ms` Zero-Dependency Rust Hook CLI (`toprail` / `toprail-hook`)**:
  - Eliminates fragile `bash`/`jq`/`curl`/PowerShell scripts across OSes.
  - Always **fails open (`exit 0`)** when the HUD is closed so your agents never block.
  - Includes `toprail install --dry-run`, `toprail install`, `toprail doctor`, and `toprail uninstall`.

### 11 Modular Widgets
- **Tier 1 · Core AI Fleet**:
  - `agent_status` — Live multi-agent fleet cards, active tool preview, subagent count, context % bar, 5-min prompt-cache TTL bar, and keyboard-first `Y / N / Always` approvals & Q&A.
  - `usage_cost` — Dual-mode 5h/7d Quota Rings (with hours+minutes / days+hours reset countdowns) & unified Today / 7d / 30d USD cost dashboard powered by LiteLLM tiered pricing, with transparent **Subscription Quota %** vs **API-equiv USD** badges.
  - `session_history` — `<10ms` SQLite FTS5 full-text search across all connected agents with 1-click terminal focus and native CLI resume.
- **Tier 2 · Dev Companions**:
  - `git_status` — Active-agent CWD auto-sync via `notify` watcher on `.git/HEAD` & `.git/index` (branch, ahead/behind, dirty counts).
  - `system_stats` — Native `sysinfo` CPU %, memory pressure, and physical-NIC network throughput.
  - `port_monitor` — Zero-subprocess native socket inspection (`listeners` crate), 1-click `localhost` open, and safe kill-with-confirmation.
  - `docker` — Direct `bollard` socket/pipe integration (Docker, Podman, OrbStack, Colima) with Start / Stop / Restart controls.
  - `focus_timer` — Unified Stopwatch, Countdown, and Pomodoro timer with live collapsed-pill readout.
- **Tier 3 · Productivity**:
  - `clipboard` *(Opt-In)* — Memory-only 30-item ring buffer with OS password-manager concealment detection and regex `SecretScrubber`.
  - `translator` — Zero-config **FreeInstant** engine, **local Ollama auto-discovery** (including Hunyuan-MT GGUF models), **BYOK** streaming SSE (OpenAI, Anthropic, Gemini, DeepSeek, OpenRouter, DeepL), Local CLI presets, and native screenshot OCR (`⌥S` / `Alt+S`).
  - `quick_launch` — User-editable 8-slot launcher for OS roles, apps, allowlisted URLs, and **Open Active Agent CWD**.

### Native OS Craft
- **macOS (Apple Silicon & Intel)**:
  - True flush-top `NSPanel` at `NSStatusWindowLevel` with behind-window `NSVisualEffectView` Liquid Glass that dynamically rebuilds on display/scale changes.
  - **Dynamic physical MacBook Notch width & height adaptation** across all scaled resolutions and multi-monitor setups.
  - Local **Apple Vision** screenshot OCR (`⌥S`) with zero cloud upload.
  - Auto launch-at-login support and native menu-bar tray integration.
- **Windows 11 (x64)**:
  - **Native DirectComposition GPU rounded Acrylic frosted glass** (`Windows.UI.Composition` `HostBackdropBrush` + `D2D1GaussianBlur` + `D2D1Saturation` + `CompositionRoundedRectangleGeometry`) shared seamlessly across both the HUD island and the 24px-rounded Palette Overlay.
  - **Fixed-envelope 120Hz HUD** (`WS_EX_LAYERED | WS_EX_TRANSPARENT` dynamic hit-testing, zero per-frame `SetWindowPos` resize flicker, zero 28px DWM caption bar artifact).
  - Native Windows 11 **Dark Mode context & tray menus** (`uxtheme.dll` `ForceDark`).
  - Native Win32 `CF_UNICODETEXT` clipboard inspection and local **`Windows.Media.Ocr`** screenshot OCR (`Alt+S`).
- **Linux (Wayland & X11)**:
  - Native `gtk-layer-shell` (`wlr-layer-shell-v1`) click-through top-edge island on Hyprland, Sway, River, Niri, and KDE Plasma 6, plus EWMH support on X11.
  - Automatic, honest fallback to **Tray-Anchored Popover + Global Shortcut Palette** on GNOME Shell (Mutter) Wayland.

### Security, Privacy & Localization
- **Zero third-party credential scraping**: Never reads third-party macOS Keychain items, browser cookies, or IDE `state.vscdb` OAuth tokens.
- **Hardened loopback server (`127.0.0.1`)**: Ephemeral port, 256-bit `OsRng` Bearer token stored in `0600` `runtime.json`, constant-time verification (`subtle`), strict `Host` allowlist (DNS-rebinding defense), and unconditional `Origin` rejection (CSRF defense).
- **10 Built-in Languages**: English (`en`), 简体中文 (`zh-CN`), 繁體中文 (`zh-TW`), 日本語 (`ja`), 한국어 (`ko`), Deutsch (`de`), Français (`fr`), Español (`es`), Português (Brasil) (`pt-BR`), and Русский (`ru`) — verified at 100% key and placeholder parity via `node scripts/check-i18n.ts`.
