# Changelog

All notable changes to **Toprail** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
