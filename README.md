<div align="center">

# Toprail

**A fast, cross-platform top-edge Dynamic Island HUD for commanding all your AI coding agents, approvals, token costs, and dev tools.**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platforms](https://img.shields.io/badge/Platforms-macOS%20%7C%20Windows%20%7C%20Linux-111827.svg)](#quick-install)
[![Built with Rust + Tauri v2](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Tauri%20v2-f97316.svg)](#architecture-overview)
[![Security: Zero Scary Permissions](https://img.shields.io/badge/Security-Zero%20Scary%20Permissions-10b981.svg)](SECURITY.md)
[![Languages: 10](https://img.shields.io/badge/Languages-10%20Built--in-6366f1.svg)](#localization)

**English** · [简体中文](README.zh-CN.md)

</div>

---

<!-- 15-Second Demo Showcase Slot: drop your recorded demo at docs/assets/toprail-demo.gif -->
<div align="center">

<!-- ![Toprail 15-second demo: collapsed fleet pill expanding into live multi-agent approvals, quota gauges, and developer widgets](docs/assets/toprail-demo.gif) -->

<table>
  <tr>
    <td align="center" width="100%">
      <strong>15-Second Demo Showcase</strong><br />
      <em>Collapsed top-edge fleet pill &rarr; Non-focus-stealing <code>Y / N / Always</code> tool approvals &rarr; Context % &amp; 5-min prompt-cache TTL &rarr; Safe 5h/7d quota &amp; USD burn &rarr; Cross-agent FTS5 session search &amp; modular dev widgets.</em>
    </td>
  </tr>
</table>

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│  ● 3 active  │  ▲ 1 approval  │  Claude · Codex · OpenCode  │  $2.41 today  │  ← Collapsed Pill (flush top-center)
└──────────────────────────────────────────────────────────────────────────────┘
                                       │ hover / hotkey (never steals IDE focus)
                                       ▼
┌──────────────────────────────────────────────────────────────────────────────┐
│  [!] Claude Code · ~/api-server   Bash: cargo test --workspace               │
│      [Y] Allow   [A] Always Allow   [N] Deny   [↩] Open Terminal             │
├─────────────────────────────┬──────────────────────────┬─────────────────────┤
│  FLEET STATUS               │  SAFE QUOTA & COST       │  GIT · PORTS · DKR  │
│  ● Claude   64% ctx · 3m42s │  5h Quota ████░░  68%    │  main (+2/-1) 4 chg │
│  ● Codex    41% ctx · 4m50s │  7d Quota ██░░░░  31%    │  :3000 :5173 :5432  │
│  ● OpenCode Q&A waiting     │  Today $2.41 · 7d $18.90 │  postgres ● redis ● │
└─────────────────────────────┴──────────────────────────┴─────────────────────┘
```

</div>

---

## Why Toprail?

AI coding workflows today are split across five separate tools: an in-terminal statusline for context %, a macOS-only notch app for permission prompts, a menu-bar monitor for 5h/7d quotas, a CLI report for USD token spend, and manual terminal tabs for finding old sessions. **Toprail unifies all five into one native, flush-to-top Rust HUD across macOS, Windows, and Linux.**

- **5 fragmented tools &rarr; 1 top-edge command rail**: Live agent fleet status, non-focus-stealing approvals & Q&A, safe quota countdowns + LiteLLM USD cost tracking, `<10ms` SQLite FTS5 cross-agent session search, and 8 built-in developer companion widgets.
- **True cross-platform native windowing**: Built in **Rust + Tauri v2** with native click-through top-edge overlays on **macOS** (`NSPanel` with hardware notch awareness), **Windows** (`WS_EX_NOACTIVATE` + DPI-aware anchoring), and **Linux** (`gtk-layer-shell` on Wayland / EWMH on X11 + honest GNOME fallback). Clicking **Allow** never steals keyboard focus from your editor or terminal.
- **`<5ms` zero-dependency Rust hook binary**: Bundled `toprail-hook` / `toprail` sidecar eliminates fragile `bash`, `jq`, `curl`, and PowerShell hook scripts across operating systems, authenticates over loopback `127.0.0.1`, and **always fails open (`exit 0`)** when the HUD is closed.
- **Zero credential scraping & zero scary permissions**: Never reads third-party macOS Keychain items, browser cookies, or IDE `state.vscdb` OAuth tokens. Requests **zero Screen Recording or Accessibility permissions** on install.
- **Avoid invisible cache-miss spikes**: Built-in **5-minute prompt-cache TTL countdowns** show when an active session's cache is about to go cold so you never get blindsided by unnecessary token spend.

---

## Multi-Agent Parity Matrix

Every agent implements the exact same capabilities-driven `AgentAdapter` trait—no agent is hardcoded as primary in core or UI.

### Primary v0.1 Agents (Equal First-Class Parity)

| Agent | Integration Mechanism | Live Status & Active Tool | Bidirectional Approvals / Q&A | Safe Quota & Token Cost Source | Session History & 1-Click Resume |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Claude Code** (`claude_code`) | Command & native HTTP hooks (`~/.claude/settings.json`) + `statusLine` JSON | Active tool, subagent tree, context %, 5-min prompt-cache TTL | **Full**: Blocking `PermissionRequest` & `PreToolUse` (`Allow / Always / Deny`) | **Zero-scraping**: Native `statusLine` 5h/7d rate limits + `total_cost_usd` + JSONL turn tokens | `~/.claude/projects/**/*.jsonl` FTS5 search &rarr; `claude --resume <id>` |
| **Codex CLI** (`codex`) | Native `~/.codex/hooks.json` + rollout JSONL watcher | Active tool, turn state, context & model telemetry | **Full**: Blocking `PermissionRequest` & `PreToolUse` (`allow` / `deny`) | **Zero-scraping**: Rollout JSONL `token_count` + native 5h/7d `rate_limits` + LiteLLM USD pricing | `~/.codex/sessions/**/rollout-*.jsonl` FTS5 search &rarr; `codex resume <id>` |
| **OpenCode** (`opencode`) | Native HTTP + SSE daemon (`/global/event`, `/permission`, `/question`) | Real-time SSE tool stream, subagents, session idle/busy state | **Full (Perms + Q&A)**: Interactive approval **and** structured question answers (`once / always / reject`) | Direct SQLite `opencode.db` input/output/cache/subagent tokens + API-equiv USD | `opencode.db` FTS5 search &rarr; `opencode -s <id>` |
| **Gemini CLI** (`gemini_cli`) | Native synchronous hooks (`~/.gemini/settings.json`: `BeforeTool`/`AfterTool`, `BeforeModel`, `SessionStart/End`) | Active tool, model turns, pre-compression events | **Full tool gating**: Synchronous `BeforeTool` allow/deny with reason | Per-turn `input`/`output`/`cached` tokens from session JSON + LiteLLM USD pricing & local burn budgets | `~/.gemini/tmp/*/chats/session-*.json` FTS5 search &rarr; `gemini --resume <id>` |
| **Antigravity** (`antigravity`) | Native local brain/transcript watcher (`transcript.jsonl` + subagent discovery) | Live session activity, active tool & subagent state | Local session observation & quick workspace focus | Local transcript token estimation + LiteLLM USD pricing (**zero credential scraping**) | `~/.gemini/antigravity/brain/**/transcript.jsonl` FTS5 search & workspace jump |

> **Transparent cost badges**: Toprail explicitly labels **API-equiv USD** vs **Subscription Quota %** so Pro/Max/Plus subscribers and pay-as-you-go API users always know what a number represents.

### Upcoming & Adapter-Ready Agents

Toprail's `AgentId` and `AgentAdapter` trait are already designed for rapid community expansion:

- **Cursor (IDE + CLI)** — Native `~/.cursor/hooks.json` (`beforeShellExecution`, `beforeMCPExecution`, `preToolUse`) + agent transcript search (zero `WorkosCursorSessionToken` scraping).
- **GitHub Copilot CLI** — Native `~/.copilot/hooks/*.json` + `COPILOT_OTEL_FILE_EXPORTER_PATH` safe `gen_ai.usage.*` telemetry.
- **Cline & Roo Code** — `.clinerules/hooks/` gating + exact `totalCost` parsing from VS Code `ui_messages.json`.
- **Windsurf (Cascade)** & **Aider** — Cascade hook events and `.aider.chat.history.md` / `--analytics-log` watchers.
- **ACP (Agent Client Protocol)** — Universal JSON-RPC observer/proxy adapter for ACP-compliant agents (Zed, JetBrains, Kiro CLI, Factory Droid, Goose).

---

## Modular Widget Grid (11 Widgets)

Toggle, reorder, and customize any widget directly from the rail or the centered Palette Overlay. Background pollers sleep automatically when a widget is hidden.

| Tier | Widget | ID | What It Does |
| :--- | :--- | :--- | :--- |
| **Tier 1 · Core AI Fleet** | **Agents & Approvals** | `agent_status` | Live multi-agent pill & cards, active tool preview, subagents, context % bar, 5-min prompt-cache TTL, and keyboard-first `Y / N / Always` approval + Q&A queue. |
| **Tier 1 · Core AI Fleet** | **Usage & Cost** | `usage_cost` | Native 5h/7d quota countdowns alongside unified Today / 7d / 30d USD spend, hourly burn rate, and per-project / per-model breakdowns (LiteLLM tiered pricing). |
| **Tier 1 · Core AI Fleet** | **Session History** | `session_history` | `<10ms` SQLite FTS5 full-text search across all connected agents with agent/project filters, 1-click terminal jump, and native CLI resume. |
| **Tier 2 · Dev Companions** | **Git Status** | `git_status` | Auto-syncs to the active agent's working directory (`notify` watcher on `.git/HEAD` & `.git/index`), showing branch, ahead/behind, and dirty file counts. |
| **Tier 2 · Dev Companions** | **System Stats** | `system_stats` | Cross-platform native `sysinfo` CPU %, memory pressure, and physical-NIC network throughput (avoids VPN double-counting). |
| **Tier 2 · Dev Companions** | **Port Monitor** | `port_monitor` | Zero-subprocess native socket inspection (`listeners` crate) for dev port watchlists, 1-click open `localhost`, and kill-with-confirmation. |
| **Tier 2 · Dev Companions** | **Docker** | `docker` | Direct `bollard` socket/pipe integration (Docker, Podman, OrbStack, Colima) with live container status and Start / Stop / Restart controls. |
| **Tier 2 · Dev Companions** | **Focus Timer** | `focus_timer` | Unified Stopwatch, Countdown, and Pomodoro timer with live collapsed-pill readout and native desktop notifications. |
| **Tier 3 · Productivity** | **Clipboard** *(Opt-In)* | `clipboard` | Memory-only ring buffer (30 items, Pause / Pin / Search / Clear All) protected by OS password-manager concealment flags and regex `SecretScrubber`. |
| **Tier 3 · Productivity** | **Translator** | `translator` | Clean developer translator powered by **BYOK** streaming SSE (OpenAI, Anthropic, Gemini, DeepSeek, OpenRouter, DeepL) or **Local Offline** (Ollama, LM Studio, LibreTranslate)—zero Screen Recording, zero Accessibility, zero vocab bloat. |
| **Tier 3 · Productivity** | **Quick Launch** | `quick_launch` | User-editable 8-slot cross-platform launcher supporting OS roles (`terminal`, `editor`, `browser`, `file_manager`, `system_monitor`), apps, allowlisted URLs, and **Open Active Agent CWD**. |

---

## Zero Scary Permissions & Privacy Posture

| Capability / Permission | Default State | How Toprail Protects You |
| :--- | :--- | :--- |
| **Screen Recording** | **Never Requested** | Not used anywhere in the application. |
| **Accessibility** | **Never Requested** | Native hover & click-through hit-testing requires zero Accessibility grants. |
| **Third-Party Keychain / Cookies / IDE DBs** | **Never Accessed** | Strictly prohibited by architecture and enforced with CI `gitleaks` scanning. |
| **Clipboard History** | **OFF by default (Opt-In)** | Memory-only (never written to disk or synced). Checks macOS `ConcealedType` / `TransientType` / `AutoGeneratedType` / 1Password markers, Windows `ExcludeClipboardContentFromMonitorProcessing` & `CanIncludeInClipboardHistory`, and Linux `x-kde-passwordManagerHint=secret` *before* reading text; `SecretScrubber` drops `sk-*`, `ghp_*`, `AKIA*`, PEM keys, JWTs, and Bearer tokens. |
| **Translation** | **BYOK / Local Offline** | "Copy-to-Translate" is strictly **OFF by default** so clipboard text is never silently sent to a cloud LLM. API keys live strictly in Toprail's own OS keyring namespace. |
| **Global Shortcuts** | **OFF by default (Opt-In)** | Registered only if you opt in via Settings (`global_shortcuts_opt_in`). |
| **Loopback Hook Server** | **`127.0.0.1` + 256-bit Bearer** | Ephemeral port, `0600` `runtime.json`, constant-time token verification (`subtle`), strict loopback `Host` allowlist (DNS-rebinding defense), and unconditional `Origin` header rejection (CSRF defense). |
| **Analytics & Telemetry** | **Zero** | 100% local-first. Zero phone-home telemetry or cloud accounts. |

Read the complete threat model and disclosure policy in [SECURITY.md](SECURITY.md).

---

## Quick Install

### macOS (Apple Silicon & Intel)

```bash
# Install via Homebrew Cask (bundles Toprail.app + `toprail` / `toprail-hook` CLI)
brew install --cask toprail-dev/tap/toprail
```

Or download `Toprail_<version>_aarch64.dmg` (Apple Silicon) / `Toprail_<version>_x64.dmg` (Intel) from [GitHub Releases](https://github.com/toprail-dev/toprail/releases).

### Windows (x64)

Download `Toprail_<version>_x64_en-US.msi` or `Toprail_<version>_x64-setup.exe` (NSIS) from [GitHub Releases](https://github.com/toprail-dev/toprail/releases).

### Linux (AppImage & `.deb`)

Download `Toprail_<version>_amd64.AppImage` or `Toprail_<version>_amd64.deb` from [GitHub Releases](https://github.com/toprail-dev/toprail/releases).

> **Honest Linux Wayland & GNOME Note**:
> - **X11** and **Wayland compositors implementing `wlr-layer-shell-v1`** (**Hyprland, Sway, River, Niri, KDE Plasma 6**) get the native flush-to-top click-through island via `gtk-layer-shell` + `wl_surface.set_input_region`.
> - **GNOME Shell (Mutter) on Wayland** does not implement `wlr-layer-shell-v1` and prohibits client-controlled window positioning. Toprail detects this automatically and switches cleanly to **Tray-Anchored Popover + Global Shortcut Palette** mode (100% functional), or you can opt into XWayland via `GDK_BACKEND=x11 toprail-app`.
> - On **Nvidia + WebKitGTK**, if you see transparent window artifacts, launch with `WEBKIT_DISABLE_DMABUF_RENDERER=1`.

### Build from Source

Requires **Rust `>= 1.80`**, **Node.js `>= 22.6` (23 recommended)**, and platform Tauri v2 dependencies (see [CONTRIBUTING.md](CONTRIBUTING.md#1-local-development-setup)).

```bash
git clone https://github.com/toprail-dev/toprail.git
cd toprail

# 1. Install frontend dependencies & build UI
cd apps/desktop && npm ci && npm run build && cd ../..

# 2. Build the Tauri desktop app & standalone hook CLI
cargo build --release --package toprail-hook-cli
cd crates/toprail-tauri && ../../apps/desktop/node_modules/.bin/tauri build
```

### Connect Your AI Agents & Verify Health

```bash
# Preview exact config diffs without changing any files
toprail install --dry-run

# Auto-detect installed agents, back up configs, and wire hooks
toprail install

# Verify agent discovery, hook setup, and loopback server latency
toprail doctor

# Cleanly remove hooks and restore original backups at any time
toprail uninstall
```

---

## Architecture Overview

```mermaid
flowchart LR
    subgraph Agents["AI Coding Agents (Equal First-Class Parity)"]
        A1["Claude Code"]
        A2["Codex CLI"]
        A3["OpenCode (SSE/REST)"]
        A4["Gemini CLI"]
        A5["Antigravity"]
    end

    subgraph Hook["Rust Sidecar (<5ms, fail-open)"]
        CLI["toprail-hook / toprail CLI"]
        RT["runtime.json (0600 · port + 256-bit token)"]
    end

    subgraph Daemon["Toprail Desktop Shell (Tauri v2 + Rust Workspace)"]
        SRV["toprail-server (127.0.0.1 · Host/Origin Guard · Bearer)"]
        ADP["toprail-adapters (AgentAdapter Registry)"]
        CORE["toprail-core (Fleet State · LiteLLM Pricing · SQLite FTS5 · SecretScrubber)"]
        WDG["toprail-widgets (Git · Sysinfo · Ports · Docker · Timer · Clipboard · Translator · Launch)"]
        PLT["toprail-platform (macOS NSPanel · Win32 HWND · Linux Layer-Shell · Clipboard Guard · Keyring)"]
        UI["apps/desktop (React 19 · Tailwind v4 · Zustand · i18next)"]
    end

    A1 & A2 & A4 -->|"stdin JSON hooks"| CLI
    CLI -.->|"reads token"| RT
    CLI -->|"POST /v1/events · /v1/permission · /v1/statusline"| SRV
    A3 -->|"SSE / REST"| ADP
    A5 -->|"Local transcript watcher"| ADP
    SRV --> ADP
    SRV -.->|"writes on startup"| RT
    ADP --> CORE
    WDG --> PLT
    CORE & WDG & PLT <-->|"Typed Tauri v2 IPC"| UI
```

### Cargo Workspace Layout

| Path | Responsibility |
| :--- | :--- |
| `crates/toprail-core` | Canonical `snake_case` domain types, `AgentAdapter` trait, `FleetAggregator` state machine, LiteLLM tiered pricing engine, SQLite FTS5 index, and `SecretScrubber`. Zero localized strings. |
| `crates/toprail-adapters` | First-class adapters for Claude Code, Codex CLI, OpenCode, Gemini CLI, and Antigravity behind `AdapterRegistry`. |
| `crates/toprail-server` | Loopback-only (`127.0.0.1`) Axum HTTP server with 256-bit constant-time Bearer auth, `Host`/`Origin` guards, and blocking approval broker. |
| `crates/toprail-hook-cli` | Ultra-lightweight standalone `toprail` & `toprail-hook` binaries (`<5ms` cold start, fail-open exit `0`, `install`, `uninstall`, `doctor`). |
| `crates/toprail-widgets` | Cross-platform services for Git (`notify`), System Stats (`sysinfo`), Ports (`listeners`), Docker (`bollard`), Focus Timer, Privacy Clipboard, BYOK/Local Translator, and Quick Launch. |
| `crates/toprail-platform` | OS-specific windowing, native click-through hit-testing, password-manager clipboard concealment guards, OS keyring, terminal focus, and safe app launchers. |
| `crates/toprail-tauri` | Tauri v2 desktop application shell wiring backend crates, tray menu, autostart, notifications, and typed IPC commands. |
| `apps/desktop` | React 19 + TypeScript + Vite + Tailwind CSS v4 HUD island & centered Palette Overlay frontend. |

---

## Localization

Toprail ships with **10 built-in languages**. `en.json` is the canonical source of truth, and CI verifies 100% key and `{{var}}` placeholder parity across every locale via `node scripts/check-i18n.ts`.

| Code | Language | Native Name | Status |
| :--- | :--- | :--- | :--- |
| `en` | English | English | Canonical Source |
| `zh-CN` | Simplified Chinese | 简体中文 | Built-in |
| `zh-TW` | Traditional Chinese | 繁體中文 | Built-in |
| `ja` | Japanese | 日本語 | Built-in |
| `ko` | Korean | 한국어 | Built-in |
| `de` | German | Deutsch | Built-in |
| `fr` | French | Français | Built-in |
| `es` | Spanish | Español | Built-in |
| `pt-BR` | Portuguese (Brazil) | Português (Brasil) | Built-in |
| `ru` | Russian | Русский | Built-in |

### Add a Language in 1 PR

1. Copy `apps/desktop/src/locales/en.json` to `apps/desktop/src/locales/<bcp47>.json` and translate every leaf string (preserving `{{var}}` placeholders verbatim).
2. Register the locale in `apps/desktop/src/i18n/index.ts`.
3. Run `node scripts/check-i18n.ts` to verify 100% key and placeholder parity, then open a PR! See [CONTRIBUTING.md](CONTRIBUTING.md#5-how-to-add-or-update-a-locale).

---

## Roadmap

- **v0.1 (Current)**: Cross-platform top-edge HUD (macOS / Windows / Linux), 5 equal-parity primary agents (Claude Code, Codex CLI, OpenCode, Gemini CLI, Antigravity), `<5ms` fail-open Rust hook CLI, 11 modular widgets, safe quota + LiteLLM cost engine, SQLite FTS5 session search, 10 built-in languages.
- **v0.2**: Unified permission audit log & cross-agent safety policy presets (*Read-Only Audit*, *Block destructive shell commands*), subagent execution tree & MCP server latency monitor, attributed live diff drawer with per-file revert, and local multi-agent activity heatmap.
- **v0.3+**: Cursor / Copilot CLI / Cline / Roo adapters, built-in loopback OTLP/HTTP receiver, universal ACP observer/proxy, and opt-in local WebSocket/SSE stream API for Waybar / SketchyBar / Stream Deck integrations.

---

## Contributing & License

Contributions are warmly welcome! Read [CONTRIBUTING.md](CONTRIBUTING.md) to add an `AgentAdapter`, build a widget, or contribute a translation, and review [SECURITY.md](SECURITY.md) for our security posture.

Licensed under the [MIT License](LICENSE).
