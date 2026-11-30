# Toprail

> A fast, cross-platform top-edge command rail for AI coding agents, approvals, cost telemetry, and developer widgets.

Built with **Rust**, **Tauri v2**, and **React 19 + TypeScript + Tailwind CSS v4** for **macOS**, **Windows**, and **Linux**.

## Workspace Layout

- `crates/toprail-core` — Canonical domain models, `AgentAdapter` trait, pricing/cost engine, SQLite FTS5 index, fleet state machine, and secret scrubber.
- `crates/toprail-adapters` — First-class multi-agent adapters (Claude Code, Codex CLI, OpenCode, Gemini CLI, Antigravity).
- `crates/toprail-server` — Authenticated loopback (`127.0.0.1`) HTTP hook, statusline, and blocking approval server.
- `crates/toprail-hook-cli` — Lightweight `<5ms` standalone CLI (`toprail-hook`) invoked by agent hooks, `doctor`, and `install`/`uninstall`.
- `crates/toprail-widgets` — Cross-platform developer widget services (Git, System Stats, Ports, Docker, Focus Timer, opt-in Privacy Clipboard, BYOK/Local Translator, Quick Launch).
- `crates/toprail-platform` — OS windowing, click-through hit testing, clipboard concealment guards, keyring, terminal focus, and app launchers.
- `crates/toprail-tauri` — Tauri v2 desktop application shell.
- `apps/desktop` — React 19 + TypeScript + Vite + Tailwind CSS v4 HUD & overlay frontend.

## Development

```bash
# Check Rust workspace
cargo check --workspace

# Frontend typecheck & build
cd apps/desktop
npm install
npm run typecheck
npm run build
```

## License

[MIT](LICENSE)
