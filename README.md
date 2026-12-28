<h1 align="center">
  <a href="docs/media/toprail-en.mp4">
    <img src="docs/media/hero-en.jpg" width="100%" alt="Toprail — A Dynamic Island for AI coding. Claude Code is building, Codex is editing, and Antigravity is thinking.">
  </a>
</h1>

<div align="center">

**[Download](https://github.com/CuO-kokomi/toprail/releases/tag/v1.2.3)** · [▶ Film](docs/media/toprail-en.mp4) · [Quick start](#download--quick-start) · [简体中文](README.zh-CN.md)

v1.2.3 · macOS · Windows · Linux · [MIT](LICENSE)

</div>

**Toprail puts agent activity and approvals at the top of your screen.** See what Claude Code is building, which file Codex is editing, and when Antigravity is thinking. OpenCode, Gemini CLI, WorkBuddy, Cursor, and Kiro work here too.

Halfway through typing `Hello, Toprail`, Claude Code asks to run `npm test`. Click **Allow** and keep typing. Your cursor is still on line 18.

<a href="docs/media/toprail-en.mp4">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/approve-en.jpg">
    <img src="docs/media/approve-en.webp" width="100%" alt="Approve Claude Code’s request to run npm test at the top of the screen, then finish typing Hello, Toprail on line 18 without refocusing the editor.">
  </picture>
</a>

<p align="center"><sub><a href="docs/media/toprail-en.mp4">Stay in Flow</a> · 45s · 1080p60 · <a href="docs/media/toprail-en.vtt">Captions</a> · Demo data</sub></p>

## Download & Quick Start

| Platform | [v1.2.3 installers](https://github.com/CuO-kokomi/toprail/releases/tag/v1.2.3) |
| :--- | :--- |
| **macOS**<br>DMG | [Apple Silicon](https://github.com/CuO-kokomi/toprail/releases/download/v1.2.3/Toprail_1.2.3_aarch64.dmg) / [Intel](https://github.com/CuO-kokomi/toprail/releases/download/v1.2.3/Toprail_1.2.3_x64.dmg) |
| **Windows**<br>10 / 11 · x64 | [EXE](https://github.com/CuO-kokomi/toprail/releases/download/v1.2.3/Toprail_1.2.3_x64-setup.exe) / [MSI](https://github.com/CuO-kokomi/toprail/releases/download/v1.2.3/Toprail_1.2.3_x64_en-US.msi) |
| **Linux**<br>amd64 / arm64 | [AppImage (amd64)](https://github.com/CuO-kokomi/toprail/releases/download/v1.2.3/Toprail_1.2.3_amd64.AppImage) / [DEB (amd64)](https://github.com/CuO-kokomi/toprail/releases/download/v1.2.3/Toprail_1.2.3_amd64.deb) / [DEB (arm64)](https://github.com/CuO-kokomi/toprail/releases/download/v1.2.3/Toprail_1.2.3_arm64.deb) |

<details>
<summary>Does macOS say “Toprail.app is damaged” on first launch?</summary>

The v1.2.3 community build is not notarized by Apple. First confirm the installer came from this project's [release page](https://github.com/CuO-kokomi/toprail/releases/tag/v1.2.3) and verify it against `SHA256SUMS.txt`. If the source and checksum match, drag `Toprail.app` to Applications. If the warning persists, you can clear the quarantine attribute for that app once:

```bash
xattr -cr /Applications/Toprail.app
```

</details>

1. **Launch Toprail.** Toprail opens in **Light Frost** glass with the compact dual-ring capsule and auto-detects your system language and installed agents. Press `⇧⌘K` (macOS) or `Ctrl+Shift+K` (Windows / Linux) to open the palette or the built-in **Guide**.
2. **Connect your agents.** Detected hooks can be wired automatically on startup, or managed anytime from **Hook Doctor**.
3. **Start a task.** Hover over the compact 2-icon pill to stretch it into the status bar, and click to expand the full widget strip. When a request appears, click the green check to allow it or the red cross to deny it.
4. **Personalize.** The collapsed capsule follows the main theme unless you choose its own material. Click a shortcut to record a chord, or press Esc to cancel. A configured Hook is not a live session.

<details>
<summary>Prefer the terminal? Preview, install, check, or remove hooks</summary>

If `toprail` is on your `PATH`, run:

```bash
toprail install --dry-run   # Show the proposed configuration changes
toprail install             # Back up configs and connect detected tools
toprail doctor              # Check hooks and local connectivity
```

To target one integration, use `toprail install --agent claude-code`. To remove hooks, preview the changes with `toprail uninstall --dry-run`, then run `toprail uninstall`.

</details>

## Supported agents

![Supported agents: Claude Code, Codex, and Antigravity in the center, with OpenCode and Gemini CLI on either side](docs/media/agents.jpg)

| Agent | Activity and controls |
| :--- | :--- |
| **Claude Code** | Track tools, subagents, context, and cache expiry. Allow once, always allow, or deny. |
| **Codex** | See the current tool, model, and turn. Allow or deny tool requests. |
| **Antigravity** | Follow sessions and subagents. Check separate quotas for Gemini and Claude. Jump to the workspace. |
| **OpenCode** | Follow tool activity, approve requests, and answer structured questions. |
| **Gemini CLI** | Track model turns. Allow or deny tools before they run and give a reason. |
| **WorkBuddy** | Monitor sessions, monthly & bonus credit quotas, and jump back to active workspaces. |
| **Cursor** | Track plan quota windows, usage telemetry, and recent workspace sessions. |
| **Kiro** | Monitor Kiro agent activity, credit quotas, and recent sessions. |

<details>
<summary>Integrations, local history, and resume commands</summary>

All eight adapters implement [`AgentAdapter`](crates/toprail-adapters). No agent is hardcoded as the default. Toprail prioritizes active/configured agents automatically and indexes local sessions with SQLite FTS5.

- **Claude Code** uses hooks and `statusLine` in `~/.claude/settings.json`, with `PermissionRequest` and `PreToolUse` for approvals. Session files live in `~/.claude/projects/**/*.jsonl`. Resume with `claude --resume <id>`.
- **Codex** uses `~/.codex/hooks.json` and reads `token_count` and `rate_limits` from `~/.codex/sessions/**/rollout-*.jsonl`. Resume with `codex resume <id>`.
- **Antigravity** watches `~/.gemini/antigravity/brain/**/transcript.jsonl` and discovers subagents. Its integration returns you to the workspace rather than handling tool approvals.
- **OpenCode** connects to the local daemon at `/global/event`, `/permission`, and `/question`. Session and token data come from `opencode.db`. Resume with `opencode -s <id>`.
- **Gemini CLI** uses `BeforeTool`, `AfterTool`, and `BeforeModel` hooks in `~/.gemini/settings.json` plus the session data in `~/.gemini/tmp/*/chats/session-*.json`. Resume with `gemini --resume <id>`.
- **WorkBuddy, Cursor & Kiro** use read-only local quota & session readers (plus optional `~/.config/magpie/quotas.json` fallback) to display live plan quotas, reset countdowns, and recent sessions without touching system keychains.

</details>

## Check usage and pick up a session

![Codex quota rings show 5-hour and 7-day balances, an API cost card breaks down estimates by period, and a Resume button opens a recent session](docs/media/usage-en.jpg)

- **Quota.** See how much is left and when each window resets. In the film, Codex has 78% left for the five-hour window and 59% for the seven-day window.
- **Cost.** Switch between **Today**, **Last 7d**, and **Last 30d** to filter per-agent and per-model breakdowns below, and toggle between **USD Cost** and **Token** rankings. Figures marked `API $` use API-equivalent pricing. **They are not your subscription bill.**
- **Sessions.** Search by keyword, project, or agent. Select **Resume** to pick up a supported session in your terminal.

## 11 modular widgets

Turn on what you need and drag the widgets into order. Hidden widgets pause their background polling. Switch freely between **Light Frost**, **Obsidian**, **Frosted**, **Pitch Black**, and **Clear** themes, dock at the top edge or float anywhere, and glance at the symmetrical dual-ring compact capsule (left 5h ring + right 7d ring & live status icon).

![Eleven movable widgets: agent activity, usage, sessions, Git, focus timer, system stats, ports, Docker, translator, quick launch, and clipboard](docs/media/widgets-en.jpg)

<details>
<summary>All widgets, controls, and configuration IDs</summary>

| Widget & ID | What you can do |
| :--- | :--- |
| AI Fleet & Approvals<br>`agent_status` | Track tools, subagents, context, and cache expiry. Answer requests. |
| Quota & Cost<br>`usage_cost` | Check rolling windows, reset times, tokens, and estimated cost. |
| Session History<br>`session_history` | Find, filter, open, and resume sessions across agents. |
| Git Status<br>`git_status` | Follow the active project’s branch, commits ahead or behind, and changed files. |
| Focus Timer<br>`focus_timer` | Run a stopwatch, countdown, or Pomodoro timer with desktop notifications. |
| System Stats<br>`system_stats` | Monitor CPU, memory, and throughput on physical network interfaces. |
| Port Monitor<br>`port_monitor` | Inspect listeners, open `localhost`, or stop a process after confirmation. |
| Docker<br>`docker` | Start, stop, or restart containers. Also supports Podman, OrbStack, and Colima. |
| Translator<br>`translator` | Translate selected text, typed input, and text captured from the screen. |
| Quick Launch<br>`quick_launch` | Set up eight slots for apps, links, or the active project directory. |
| Clipboard<br>`clipboard` | Opt in to a 30-item, memory-only history with search, pin, pause, and clear. |

</details>

## Global shortcuts

| Action | macOS | Windows / Linux |
| :--- | :--- | :--- |
| Toggle the palette | `⇧⌘K` | `Ctrl+Shift+K` |
| Open the translator with input focused | `⌥A` | `Alt+A` |
| Translate selected text | `⌥D` | `Alt+D` |
| Capture and translate text on screen | `⌥S` | `Alt+S` |

Change or disable shortcuts individually in Settings. Screen capture uses Apple Vision on macOS or `Windows.Media.Ocr` on Windows. Translation options include FreeInstant, local Ollama models, services with your own API key, and local CLI commands.

## Privacy and security

Toprail requires no account and collects no usage analytics. Session indexes stay on your machine. Clipboard history is off by default and stays in memory when enabled. Update checks and online translation contact their respective services. For offline translation, choose a local Ollama model or CLI.

<details>
<summary>Local communication, data handling, and updates</summary>

- Toprail does not read third-party Keychain items, browser cookies, or OAuth tokens from IDE `state.vscdb` files.
- The hook service listens on a random port on `127.0.0.1`. It uses local credentials in `runtime.json`, checks `Host` and `Origin`, and compares bearer tokens in constant time.
- The clipboard honors system markers for concealed content. `SecretScrubber` filters common key and token formats. When the desktop app is not running, `toprail-hook` exits instead of blocking the agent.
- The updater downloads releases and checks them against `SHA256SUMS.txt`. Manage automatic checks, updates, or skipped versions in **About**, or respond directly in the update prompt modal.

Read the [security model and reporting policy](SECURITY.md).

</details>

## Build from source

You need Rust 1.80+, Node.js 22.6+, and the [Tauri v2 platform dependencies](CONTRIBUTING.md#1-local-development-setup). From the repository root:

```bash
cd apps/desktop
npm ci
npm run tauri dev
```

After stopping the development server, run `npm run tauri build` in `apps/desktop` to build installers. For the standalone CLI, run `cargo build --release --package toprail-hook-cli` from the repository root.

<details>
<summary>Architecture, native platforms, and languages</summary>

### Architecture

| Directory | Responsibility |
| :--- | :--- |
| [`apps/desktop`](apps/desktop) | React 19, TypeScript, Vite, and Tailwind CSS v4 for the pill and palette |
| [`toprail-core`](crates/toprail-core) | Shared types, aggregation, FTS5 indexing, LiteLLM pricing, and sensitive data filtering |
| [`toprail-adapters`](crates/toprail-adapters) | Agent events, quotas, and sessions |
| [`toprail-server`](crates/toprail-server) | Local Axum HTTP service and approval routing |
| [`toprail-hook-cli`](crates/toprail-hook-cli) | The `toprail` and `toprail-hook` binaries |
| [`toprail-widgets`](crates/toprail-widgets) | Git, monitoring, timers, clipboard, and translation |
| [`toprail-platform`](crates/toprail-platform) | Native windows, compositing, system tray, and OCR |
| [`toprail-tauri`](crates/toprail-tauri) | Tauri v2 desktop shell, shortcuts, autostart, and IPC |

**macOS** uses `NSPanel` and `NSVisualEffectView` and adapts to the notch, multiple displays, and scaling changes. **Windows 11** uses DirectComposition for rounded acrylic surfaces. **Linux** supports `gtk-layer-shell` on Wayland and EWMH on X11. On GNOME/Ubuntu Wayland, Toprail prefers XWayland when available and respects an explicit GDK_BACKEND. If top anchoring is unavailable, use the tray palette. Check the active window backend in Hook Doctor.

### Localization

Toprail includes English, 简体中文, 繁體中文, 日本語, 한국어, Deutsch, Français, Español, Português, and Русский. Run `node scripts/check-i18n.ts --require-all` at the repository root to check keys and placeholders.

</details>

[Contribute](CONTRIBUTING.md) · [Changelog](CHANGELOG.md) · [Security](SECURITY.md) · [MIT license](LICENSE) · [CuO-kokomi/toprail](https://github.com/CuO-kokomi/toprail)
