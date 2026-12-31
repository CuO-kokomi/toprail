<h1 align="center">
  <a href="https://github.com/CuO-kokomi/toprail/raw/refs/heads/main/docs/media/toprail-en.mp4">
    <img src="docs/media/hero-en.jpg" width="100%" alt="Toprail 1.3 — A Dynamic Island for AI coding. Teal and violet quota rings surround the Codex and status icons. Get the 42-second film.">
  </a>
</h1>

<div align="center">

**[Download v1.4.2](https://github.com/CuO-kokomi/toprail/releases/tag/v1.4.2)** · **[Website](https://cuo-kokomi.github.io/toprail/en.html)** · [▶ 1.3 film · MP4](https://github.com/CuO-kokomi/toprail/raw/refs/heads/main/docs/media/toprail-en.mp4) · [Quick start](#download--quick-start) · [简体中文](README.zh-CN.md)

v1.4.2 · macOS · Windows · Linux · [MIT](LICENSE)

</div>

**Toprail puts agent activity, quotas, and approvals at the top of your screen.** Hover over the two icons to see what Codex is doing and how much of your 5-hour and 7-day quotas you have left. Open the workbench to review finished tasks and compare usage, cost, and token speed by model.

In the film, Claude Code asks to run `npm test`. Review the command, click **Allow once**, and type `Toprail 1.3`. The cursor is still on line 18.

<a href="https://github.com/CuO-kokomi/toprail/raw/refs/heads/main/docs/media/toprail-en.mp4">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/approve-en.jpg">
    <img src="docs/media/approve-en.webp" width="100%" alt="Review Claude Code’s request to run npm test at the top of the screen, allow it once, then type Toprail 1.3 on line 18 without refocusing the editor.">
  </picture>
</a>

<p align="center"><sub><a href="https://github.com/CuO-kokomi/toprail/raw/refs/heads/main/docs/media/toprail-en.mp4">Download At a Glance</a> · 42s · 1080p60 · <a href="docs/media/toprail-en.vtt">English captions</a> · Film and screenshots use sample data</sub></p>

## Download & Quick Start

| Platform | [v1.4.2 installers](https://github.com/CuO-kokomi/toprail/releases/tag/v1.4.2) |
| :--- | :--- |
| **macOS**<br>DMG | [Apple Silicon](https://github.com/CuO-kokomi/toprail/releases/download/v1.4.2/Toprail_1.4.2_aarch64.dmg) / [Intel](https://github.com/CuO-kokomi/toprail/releases/download/v1.4.2/Toprail_1.4.2_x64.dmg) |
| **Windows**<br>10 / 11 · x64 | [EXE](https://github.com/CuO-kokomi/toprail/releases/download/v1.4.2/Toprail_1.4.2_x64-setup.exe) / [MSI](https://github.com/CuO-kokomi/toprail/releases/download/v1.4.2/Toprail_1.4.2_x64_en-US.msi) |
| **Linux**<br>amd64 / arm64 | [AppImage (amd64)](https://github.com/CuO-kokomi/toprail/releases/download/v1.4.2/Toprail_1.4.2_amd64.AppImage) / [DEB (amd64)](https://github.com/CuO-kokomi/toprail/releases/download/v1.4.2/Toprail_1.4.2_amd64.deb) / [DEB (arm64)](https://github.com/CuO-kokomi/toprail/releases/download/v1.4.2/Toprail_1.4.2_arm64.deb) |

<details>
<summary>Does macOS say “Toprail.app is damaged” on first launch?</summary>

The v1.4.2 community build is not notarized by Apple. First confirm the installer came from this project's [release page](https://github.com/CuO-kokomi/toprail/releases/tag/v1.4.2) and verify it against `SHA256SUMS.txt`. If the source and checksum match, drag `Toprail.app` to Applications. If the warning persists, you can clear the quarantine attribute for that app once:

```bash
xattr -cr /Applications/Toprail.app
```

</details>

1. **Launch Toprail.** Toprail opens in **Light Frost** glass with the compact dual-ring capsule and auto-detects your system language and installed agents. Press `⇧⌘K` (macOS) or `Ctrl+Shift+K` (Windows / Linux) to open the palette or the built-in **Guide**.
2. **Connect your agents.** Detected hooks can be wired automatically on startup, or managed anytime from **Hook Doctor**.
3. **Start a task.** Hover over the two icons to see status and remaining quota on one line. Click a ring for reset times or the center to open widgets. If a request is pending, the center opens a review panel with **Allow once** and **Deny**. Open **Workbench** for Task center, Usage, translation, and settings.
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

![From left to right: Claude Code, Codex, OpenCode, Gemini CLI, Antigravity, WorkBuddy, Cursor, and Kiro](docs/media/agents.jpg)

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

## Task center: what’s running and what needs a review?

Open **Workbench → Task center** to see live sessions by project. Pin a task to the island, scroll over the collapsed island to switch tasks, or jump back to a running terminal. Search history by keyword, project, or agent to resume a supported session.

When several tasks finish at once, check **To review**. Each observed completion or failure gets its own entry. Reading a report leaves it in the queue. Select **Mark reviewed** to archive it. **Reviewed** shows up to 100 entries from the last 30 days and lets you move one back.

- Reports use local events, not a model call or extra tokens. Tool counts reflect observed starts. Last output is not a task total. The separate `activity.db` stores no transcript text or command arguments.
- Drag the workbench by its title or empty header space. Buttons and inputs remain interactive.
- In **Settings → Island center text**, choose project, model, session time, last speed, adaptive, or status. Customize four everyday labels or leave them blank for defaults. Approvals, questions, errors, and completions take priority.

## Usage: how much quota is left and which model is faster?

Open **Workbench → Usage** to group costs by model, agent, or project. Select the cost or token total to expand trends and cache details. Select a model to view individual requests, speed by time of day, and estimated first-token waits. The cost widget carries the chosen agent and period into the workbench.

Stretch the floating capsule to see the quota windows. When docked at the top or around a notch, it keeps the agent and state icons. Select either ring for remaining quota, reset time, and a forecast for that cycle.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/hover-en.jpg">
  <img src="docs/media/hover-en.webp" width="100%" alt="The Codex icon and thinking dots expand into a single line, showing 72% left for 5 hours and 46% for 7 days.">
</picture>

<details>
<summary>How do forecasts, costs, and the heatmap work?</summary>

- **Forecasts** use the current plan cycle, independently of the history range. A projection needs three distinct levels, at least one percentage point of change, and 10 minutes of observations (one hour for weekly quotas). A reset, decrease, or stale data interrupts the series.
- **Usage and cost** use each session’s last update. Today starts at local midnight. Rolling 7- and 30-day ranges can include partial dates at either end. USD estimates are **not your subscription bill**. Missing prices are flagged. A dash indicates missing data.
- **Speed** uses completion time. The 26-week heatmap includes requests with output but no timing. Those requests do not contribute to average speed.

</details>

![Three widgets show the remaining Codex quotas, estimated API costs by period, and recent sessions in the orbit project.](docs/media/usage-en.jpg)

### Compare token speeds by model

Open **Workbench → Usage → Token speed** to compare the weighted average, median, and P90 for today, the past 7 days, or the past 30 days. Select a model to see output counts and durations for up to 24 recent requests.

![The Token speed view shows 109 requests over 7 days, averaging about 73.4 tok/s. Each model has a request count, average speed, median, and P90.](docs/media/speed-en.jpg)

How much difference does waiting make? In the film, the same 41 requests to `gpt-5.4` give two results:

- **Generation** starts at the estimated time of the first output: **70.3 tok/s**.
- **With wait** starts when the request is sent: **64.5 tok/s**.

<details>
<summary>How are speeds calculated, and which requests count?</summary>

The weighted average is the total number of output tokens divided by the total time in seconds. Each timing mode counts qualifying requests separately, so sample sizes may differ.

Speeds are estimates from local **Codex and Claude Code** timestamps and output counts. No proxy is required. Requests must have at least 200 output tokens and valid timing of at most 10 minutes. Missing and implausible timings are excluded. Speed reports are computed on demand, cached in memory and contain no messages or paths. The overview, speed, heatmap and visible cost widget request these reports. Opening the quota page directly does not start a speed scan.

</details>

## 11 modular widgets

Turn on what you need and drag the widgets into order. Hidden widgets pause their background polling. Dock at the top edge or float anywhere.

![Eleven movable widgets: agent activity, usage, sessions, Git, focus timer, system stats, ports, Docker, translator, quick launch, and clipboard](docs/media/widgets-en.jpg)

<details>
<summary>Compare all six themes on the same workbench</summary>

![The Token speed view in six themes. Top row: Frosted, Light Frost, Pitch Black. Bottom row: Ice Mist, Obsidian, Clear.](docs/media/themes-en.jpg)

Choose **Frosted** for the original translucent finish, **Ice Mist** for soft ice-blue glass, or **Obsidian** for faceted charcoal and warm gold controls. The capsule follows the panel theme unless you choose a separate finish. With reduced motion enabled in your system settings, the capsule changes size immediately.

</details>

<details>
<summary>All widgets, controls, and configuration IDs</summary>

| Widget & ID | What you can do |
| :--- | :--- |
| AI Fleet & Approvals<br>`agent_status` | Track tools, subagents, context, and cache expiry. Answer requests. |
| Usage & Cost<br>`usage_cost` | Check reset times, quota forecasts, tokens, average speed, and estimated cost. |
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
