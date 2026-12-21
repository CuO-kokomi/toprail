<div align="center">

<img src="docs/media/hero-banner.png" alt="Toprail — Native Cross-Platform Dynamic Island HUD for AI Coding Agents" width="100%" />

<br />

# Toprail

**The native, cross-platform top-edge Dynamic Island HUD for commanding all your AI coding agents, approvals, quota rings, token costs, and dev tools.**

[![Release v1.1.0](https://img.shields.io/badge/Release-v1.1.0-2dd4bf?style=flat-square&logo=github)](https://github.com/CuO-kokomi/toprail/releases/tag/v1.1.0)
[![Platforms](https://img.shields.io/badge/Platforms-macOS%20%7C%20Windows%20%7C%20Linux-111827?style=flat-square)](#download--quick-start)
[![Built with Rust + Tauri v2](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Tauri%20v2-f97316?style=flat-square&logo=rust&logoColor=white)](#architecture)
[![10 Locales](https://img.shields.io/badge/Locales-10%20Built--in-6366f1?style=flat-square)](#localization)
[![License: MIT](https://img.shields.io/badge/License-MIT-3b82f6?style=flat-square)](LICENSE)

**English** · [简体中文](README.zh-CN.md)

<br />

<img src="docs/media/toprail-demo.gif" alt="Toprail live demo: Dynamic Island pill, live status peek, Liquid Glass widget strip, Quota Rings, USD Cost view, and Translator Overlay" width="800" />

<sub>Watch the full-resolution 60fps demo: <a href="docs/media/toprail-demo.mp4"><strong>toprail-demo.mp4 (1280×720 HD)</strong></a></sub>

</div>

---

## Why Toprail?

AI coding workflows today are fragmented across terminal statuslines, macOS-only notch utilities, menu-bar quota checkers, CLI cost scripts, and scattered terminal tabs. **Toprail unifies your entire multi-agent command center into one flush-to-top Liquid Glass HUD across macOS, Windows 11, and Linux.**

- **5 fragmented tools &rarr; 1 native top-edge rail**: Real-time multi-agent status, non-focus-stealing `Y / N / Always` approvals & Q&A, 5h/7d quota rings + LiteLLM USD cost tracking, `<10ms` SQLite FTS5 cross-agent session search, and 11 modular widgets.
- **Zero focus stealing**: Click **Allow**, inspect Git diffs, check Docker containers, or translate text without ever pulling keyboard focus away from your IDE or terminal.
- **Built for craft & speed**: Pure Rust core + Tauri v2 + native OS compositing (`NSPanel` + `NSVisualEffectView` on macOS, GPU DirectComposition rounded Acrylic on Windows 11, `gtk-layer-shell` on Linux).
- **Zero scary permissions**: Never scrapes third-party Keychain items, browser cookies, or IDE `state.vscdb` OAuth tokens.
- **Built-in GitHub Releases Auto-Updater**: Automatic background update checks, SHA-256 checksum verification (`SHA256SUMS.txt`), and one-click or hands-free in-place updates directly from GitHub Releases.

---

## Visual Showcase

### Expanded Liquid Glass Widget Strip
> Drag-to-reorder modular strip with live AI Fleet status, 5h/7d Quota Rings, cross-agent Session History, Git Status, System Stats, Developer Translator, and Quick Launch.

<div align="center">
  <img src="docs/media/hud-expanded.png" alt="Toprail Expanded Liquid Glass HUD showing AI Fleet, Quota Rings, Sessions, Git Status, System Stats, Translator, and Quick Launch" width="100%" />
</div>

### Dynamic Island Pill & Ambient Status Peek
> Flush-top or draggable floating collapsed pill with configurable **Glass / Solid** backdrop, a **left-ear 5h Quota Ring**, **right-ear Dynamic Semantic Icon**, optional **Compact 2-Icon Capsule** (elastic horizontal stretch on status changes), and a crisp **2-row downward status peek** for live tool transitions (`Edit · App.swift`) and emerald completion glow.

<div align="center">
  <img src="docs/media/hud-collapsed-peek.png" alt="Toprail Dynamic Island collapsed pill with live Edit tool status peek and Completed emerald glow" width="100%" />
</div>

### Centered Liquid Glass Command Palette
> Press `⌘⇧K` / `Ctrl+Shift+K` or `⌥A` / `Alt+A` for instant access to the Developer Translator (FreeInstant + local Ollama auto-discovery + BYOK), Cost Dashboard, Session Search, Hook Doctor, and Settings.

<div align="center">
  <img src="docs/media/overlay-showcase.png" alt="Toprail Centered Liquid Glass Overlay showcasing the Developer Translator" width="90%" />
</div>

---

## 5 First-Class Equal AI Coding Agents

Every agent implements the exact same capabilities-driven `AgentAdapter` trait—**no agent is hardcoded as primary** in core or UI, and adding new adapters is cleanly isolated in `crates/toprail-adapters`.

| Agent | Integration | Live Telemetry | Bidirectional Approvals / Q&A | Quota & Token Cost | Session Search & Resume |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Claude Code** | Native command & HTTP hooks (`~/.claude/settings.json`) + `statusLine` JSON | Active tool, subagent tree, context %, 5-min prompt-cache TTL | **Full**: Blocking `PermissionRequest` & `PreToolUse` (`Allow / Always / Deny`) | Native 5h/7d rate limits + `total_cost_usd` + JSONL turns | `~/.claude/projects/**/*.jsonl` FTS5 &rarr; `claude --resume <id>` |
| **Codex CLI** | Native `~/.codex/hooks.json` + rollout JSONL watcher | Active tool, turn state, context & model telemetry | **Full**: Blocking `PermissionRequest` & `PreToolUse` (`allow` / `deny`) | Rollout JSONL `token_count` + native 5h/7d `rate_limits` + LiteLLM USD | `~/.codex/sessions/**/rollout-*.jsonl` FTS5 &rarr; `codex resume <id>` |
| **OpenCode** | Native HTTP + SSE daemon (`/global/event`, `/permission`, `/question`) | Real-time SSE tool stream, subagents, idle/busy state | **Full (Perms + Q&A)**: Interactive approval + structured question answers | Direct SQLite `opencode.db` tokens + API-equiv USD | `opencode.db` FTS5 &rarr; `opencode -s <id>` |
| **Gemini CLI** | Synchronous hooks (`~/.gemini/settings.json`: `BeforeTool`/`AfterTool`, `BeforeModel`) | Active tool, model turns, pre-compression events | **Full tool gating**: Synchronous `BeforeTool` allow/deny with reason | Per-turn `input`/`output`/`cached` tokens + LiteLLM USD | `~/.gemini/tmp/*/chats/session-*.json` FTS5 &rarr; `gemini --resume <id>` |
| **Antigravity** | Local brain & `transcript.jsonl` watcher + subagent discovery | Live session activity, active tool & subagent state | Local session observation & 1-click workspace focus | Dual Gemini/Claude quota pools + local transcript LiteLLM USD | `~/.gemini/antigravity/brain/**/transcript.jsonl` FTS5 &rarr; workspace jump |

> **Transparent cost badges**: Toprail explicitly labels **Subscription Quota %** vs **API-equiv USD** so Pro/Max/Plus subscribers and pay-as-you-go API users always know what every number represents.

---

## 11 Modular Widgets

Toggle, reorder, and customize any widget directly from the rail. Background pollers sleep automatically when a widget is hidden.

| Tier | Widget | ID | Capabilities |
| :--- | :--- | :--- | :--- |
| **Tier 1 · Core AI Fleet** | **AI Fleet & Approvals** | `agent_status` | Live multi-agent cards, active tool preview, subagent count, context % bar, 5-min prompt-cache TTL, and keyboard-first `Y / N / Always` approvals & Q&A. |
| **Tier 1 · Core AI Fleet** | **Quota & Cost** | `usage_cost` | Dual-mode 5h/7d Quota Rings (with hours+minutes / days+hours reset countdowns) & Today / 7d / 30d USD burn powered by LiteLLM tiered pricing. |
| **Tier 1 · Core AI Fleet** | **Sessions** | `session_history` | `<10ms` SQLite FTS5 full-text search across all connected agents with agent/project filters, 1-click terminal jump, and native CLI resume. |
| **Tier 2 · Dev Companions** | **Git Status** | `git_status` | Auto-syncs to the active agent's CWD via `notify` watcher on `.git/HEAD` & `.git/index` (branch, ahead/behind, dirty file counts). |
| **Tier 2 · Dev Companions** | **System Stats** | `system_stats` | Cross-platform native `sysinfo` CPU %, memory pressure, and physical-NIC network throughput. |
| **Tier 2 · Dev Companions** | **Port Monitor** | `port_monitor` | Zero-subprocess native socket inspection (`listeners` crate) for dev port watchlists, 1-click `localhost` open, and kill-with-confirmation. |
| **Tier 2 · Dev Companions** | **Docker** | `docker` | Direct `bollard` socket/pipe integration (Docker, Podman, OrbStack, Colima) with Start / Stop / Restart controls. |
| **Tier 2 · Dev Companions** | **Focus Timer** | `focus_timer` | Unified Stopwatch, Countdown, and Pomodoro timer with live collapsed-pill readout and desktop notifications. |
| **Tier 3 · Productivity** | **Clipboard** *(Opt-In)* | `clipboard` | Memory-only 30-item ring buffer (Pause / Pin / Search / Clear) protected by OS password-manager concealment flags and regex `SecretScrubber`. |
| **Tier 3 · Productivity** | **Translator** | `translator` | Zero-config **FreeInstant**, auto-discovered **local Ollama** (including **Hunyuan-MT GGUF**), **BYOK** streaming SSE, Local CLI, and native screenshot OCR. |
| **Tier 3 · Productivity** | **Quick Launch** | `quick_launch` | User-editable 8-slot cross-platform launcher for OS roles (`terminal`, `editor`, `browser`), apps, allowlisted URLs, and **Open Active Agent CWD**. |

---

## Native OS Craft

### macOS (Apple Silicon & Intel)
- **True flush-top `NSPanel`** (`NSStatusWindowLevel`) with behind-window **`NSVisualEffectView` Liquid Glass** that dynamically rebuilds on display and scale changes.
- **Dynamic physical MacBook Notch adaptation**: Automatically adapts to exact hardware notch width & height across all scaled resolutions and multi-monitor setups.
- **Local Apple Vision OCR (`⌥S`)**: Capture any screen region and translate code, terminal errors, or UI text with 100% local on-device text recognition.

### Windows 11 (x64)
- **Native DirectComposition GPU rounded Acrylic frosted glass**: Uses `Windows.UI.Composition` `HostBackdropBrush` + `D2D1GaussianBlur` + `D2D1Saturation` + `CompositionRoundedRectangleGeometry` across both the HUD island and the 24px-rounded Command Palette.
- **Fixed-envelope 120Hz HUD**: Zero per-frame `SetWindowPos` resize flicker, dynamic `WS_EX_LAYERED | WS_EX_TRANSPARENT` hit-testing, and zero 28px DWM caption bar artifact.
- **Native Dark Mode menus & Win32 primitives**: Force-dark native `#32768` context & tray menus (`uxtheme.dll`), Win32 `CF_UNICODETEXT` clipboard inspection, and local **`Windows.Media.Ocr`** (`Alt+S`) screenshot OCR.

### Developer Translator (Zero-Config to Fully Offline)
- **FreeInstant**: Works immediately out of the box with zero API keys or setup.
- **Local Ollama Auto-Discovery**: Automatically detects running local Ollama models (including **Hunyuan-MT GGUF** and Qwen/Llama translation models) for 100% private offline translation.
- **BYOK & Local CLI**: First-class streaming SSE support for **OpenAI, Anthropic, Gemini, DeepSeek, OpenRouter, DeepL**, plus configurable Local CLI translation presets.

### Linux (Wayland & X11)
- Native `gtk-layer-shell` (`wlr-layer-shell-v1`) click-through top-edge island on **Hyprland, Sway, River, Niri, and KDE Plasma 6**, plus EWMH on **X11**.
- Clean automatic fallback to **Tray-Anchored Popover + Global Shortcut Palette** on GNOME Shell (Mutter) Wayland.

---

## Global Shortcuts

| Shortcut (macOS) | Shortcut (Windows / Linux) | Action |
| :--- | :--- | :--- |
| `⌥A` | `Alt+A` | Open Developer Translator immediately with focused input |
| `⌥D` | `Alt+D` | Translate currently selected text (instant popup) |
| `⌥S` | `Alt+S` | Capture screen region & run local OCR translation (Apple Vision / `Windows.Media.Ocr`) |
| `⌘⇧K` | `Ctrl+Shift+K` | Toggle centered Liquid Glass Command Palette |

> All shortcuts are customizable in **Settings** and can be toggled on/off at any time.

---

## Privacy & Security by Design

| Safeguard | Implementation |
| :--- | :--- |
| **Zero Third-Party Scraping** | Never reads third-party macOS Keychain items, browser cookies, or IDE `state.vscdb` OAuth tokens. |
| **Hardened Loopback Auth** | `127.0.0.1` ephemeral port + 256-bit `OsRng` Bearer token stored in `0600` `runtime.json`, verified in constant time (`subtle`), with strict `Host` allowlist (DNS-rebinding defense) and unconditional `Origin` rejection (CSRF defense). |
| **Opt-In Memory-Only Clipboard** | Disabled by default; never written to disk. Honors macOS `ConcealedType`/`TransientType`/1Password markers, Windows `ExcludeClipboardContentFromMonitorProcessing`, and Linux `x-kde-passwordManagerHint=secret` *before* reading; `SecretScrubber` strips `sk-*`, `ghp_*`, `AKIA*`, PEM keys, JWTs, and Bearer tokens. |
| **`<5ms` Fail-Open Rust Hook CLI** | Standalone zero-dependency `toprail-hook` binary eliminates fragile shell scripts and **always exits `0`** if the HUD is closed so your agents never hang. |
| **Zero Telemetry** | 100% local-first. No accounts, no analytics, no phone-home requests. |

See [SECURITY.md](SECURITY.md) for the complete threat model and disclosure policy.

---

## Download & Quick Start

### Prebuilt Installers — [Release v1.1.0](https://github.com/CuO-kokomi/toprail/releases/tag/v1.1.0)

| Platform | Artifact | Notes |
| :--- | :--- | :--- |
| **macOS (Apple Silicon & Intel)** | `Toprail_1.1.0_aarch64.dmg` & `Toprail_1.1.0_x64.dmg` | Native Liquid Glass `NSPanel` with dynamic Notch adaptation |
| **Windows 11 / 10 (x64)** | `Toprail_1.1.0_x64-setup.exe` *(NSIS)* & `Toprail_1.1.0_x64_en-US.msi` | Native DirectComposition rounded Acrylic + WebView2 |
| **Linux (x64)** | `Toprail_1.1.0_amd64.AppImage` & `Toprail_1.1.0_amd64.deb` | Wayland `wlr-layer-shell` & X11 EWMH + GNOME Tray fallback |

> **macOS First-Launch Note**: Because community builds are not yet Apple-notarized, macOS Gatekeeper may show *"Toprail.app is damaged and can't be opened"* when downloaded via a browser. After dragging `Toprail.app` into `/Applications`, clear the browser quarantine attribute once:
> ```bash
> xattr -cr /Applications/Toprail.app
> ```

### Wire Your AI Agents in 10 Seconds

```bash
# 1. Preview exact hook config diffs without modifying any files
toprail install --dry-run

# 2. Auto-detect installed agents, back up configs, and connect hooks
toprail install

# 3. Verify agent discovery, hooks, and loopback latency
toprail doctor

# Cleanly uninstall and restore original backups at any time
toprail uninstall
```

### Build from Source

Requires **Rust `>= 1.80`**, **Node.js `>= 22.6`**, and platform Tauri v2 dependencies (see [CONTRIBUTING.md](CONTRIBUTING.md#1-local-development-setup)).

```bash
git clone https://github.com/CuO-kokomi/toprail.git
cd toprail

# Install frontend dependencies
cd apps/desktop && npm ci

# Run the desktop HUD in development mode
npm run tauri dev

# Build release bundles + standalone hook CLI
npm run tauri build
cd ../.. && cargo build --release --package toprail-hook-cli
```

---

## Architecture

```text
crates/
├── toprail-core       # Canonical snake_case types, AgentAdapter trait, FleetAggregator, LiteLLM pricing, SQLite FTS5, SecretScrubber
├── toprail-adapters   # Equal first-class adapters: Claude Code, Codex CLI, OpenCode, Gemini CLI, Antigravity
├── toprail-server     # Loopback Axum HTTP server (256-bit Bearer, Host/Origin guards, blocking approval broker)
├── toprail-hook-cli   # <5ms fail-open standalone `toprail` / `toprail-hook` CLI (install / uninstall / doctor)
├── toprail-widgets    # Git (notify), System Stats (sysinfo), Ports (listeners), Docker (bollard), Timer, Clipboard, Translator, Quick Launch
├── toprail-platform   # macOS NSPanel/NSVisualEffectView/Vision OCR, Windows DirectComposition/Win32/Media.Ocr, Linux layer-shell
└── toprail-tauri      # Tauri v2 desktop shell, tray, global shortcuts, autostart, typed IPC
apps/desktop/          # React 19 + TypeScript + Vite + Tailwind CSS v4 Liquid Glass HUD & Command Palette
```

---

## Localization

Toprail ships with **10 built-in languages** verified at 100% key and `{{var}}` placeholder parity via `node scripts/check-i18n.ts`:

`English (en)` · `简体中文 (zh-CN)` · `繁體中文 (zh-TW)` · `日本語 (ja)` · `한국어 (ko)` · `Deutsch (de)` · `Français (fr)` · `Español (es)` · `Português (pt-BR)` · `Русский (ru)`

---

## Contributing & License

Contributions are welcome! Read [CONTRIBUTING.md](CONTRIBUTING.md) to add an `AgentAdapter`, build a widget, or contribute a locale, and see [CHANGELOG.md](CHANGELOG.md) for release notes.

Licensed under the [MIT License](LICENSE).
