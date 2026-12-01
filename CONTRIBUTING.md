# Contributing to Toprail

Thank you for your interest in contributing to **Toprail**! Whether you are adding a new AI coding agent adapter, building a cross-platform developer widget, translating the UI into a new language, or fixing a windowing edge case, this guide will get you running quickly.

---

## 1. Local Development Setup

### Prerequisites

| Tool | Minimum Version | Notes |
| :--- | :--- | :--- |
| **Rust** (`rustup`, `cargo`, `rustfmt`, `clippy`) | `1.80+` | Install via [rustup.rs](https://rustup.rs) |
| **Node.js** & **npm** | `22.6+` (`23` recommended) | Node 23 runs `scripts/check-i18n.ts` natively with zero extra dependencies |
| **Platform Tauri v2 Build Tools** | — | See OS-specific notes below |

#### Platform Dependencies

- **macOS**: Xcode Command Line Tools (`xcode-select --install`).
- **Windows**: Visual Studio C++ Build Tools (Desktop development with C++) and Microsoft Edge WebView2 (pre-installed on Windows 10/11).
- **Linux (Ubuntu / Debian)**:
  ```bash
  sudo apt-get update
  sudo apt-get install -y \
    libwebkit2gtk-4.1-dev \
    libayatana-appindicator3-dev \
    librsvg2-dev \
    patchelf \
    libgtk-3-dev \
    libgtk-layer-shell-dev \
    libxdo-dev \
    libssl-dev \
    pkg-config
  ```

### Clone, Install & Run

```bash
git clone https://github.com/toprail-dev/toprail.git
cd toprail

# Install frontend dependencies
cd apps/desktop
npm ci
cd ../..

# Run the desktop HUD in development mode
cd crates/toprail-tauri
../../apps/desktop/node_modules/.bin/tauri dev
```

### Verification Suite (Run Before Opening a PR)

CI runs all of the following checks across **macOS, Windows, and Linux**:

```bash
# 1. i18n key & placeholder parity check
node scripts/check-i18n.ts

# 2. Frontend typecheck & production build
cd apps/desktop
npm run typecheck
npm run build
cd ../..

# 3. Rust formatting, Clippy (zero warnings), and workspace tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

---

## 2. Architecture Rules to Respect

Before submitting a PR, keep these four core invariants in mind:

1. **Equal-parity multi-agent design**: Never hardcode agent-specific branches in `toprail-core` or React UI components. Feature visibility must be driven by `AgentCapabilities` flags.
2. **Zero localized strings in Rust**: Backend crates emit structured `snake_case` enums and typed parameters only. All user-visible text belongs in `apps/desktop/src/locales/*.json`.
3. **Zero credential scraping**: Never read third-party Keychains, browser cookies, or IDE `state.vscdb` OAuth tokens. Never hardcode API keys or OAuth client secrets.
4. **Opt-in privacy defaults**: Any feature capturing user clipboard content, registering global hotkeys, or sending data to external APIs must default strictly to `false` in `AppSettings`.

---

## 3. How to Add a New `AgentAdapter`

Every AI coding agent implements the same async `AgentAdapter` trait (`crates/toprail-core/src/agent.rs`).

### Step-by-Step

1. **Add the agent identifier**:
   - Add a variant to `AgentId` in `crates/toprail-core/src/agent.rs` (`as_str`, `FromStr`) if it is a built-in agent (or use `AgentId::Custom` for experimental adapters).
   - Mirror the `snake_case` identifier in `apps/desktop/src/types/protocol.ts`.

2. **Implement `AgentAdapter`**:
   - Create `crates/toprail-adapters/src/<your_agent>.rs` and implement `toprail_core::AgentAdapter`:
     - `descriptor(&self) -> AgentDescriptor`: accurately populate `AgentCapabilities` (`live_status`, `bidirectional_approval`, `interactive_questions`, `rate_limit_quota`, `token_cost_telemetry`, `session_history`, `session_resume`, etc.) and binary/config detection.
     - `normalize_hook_event(&self, raw: RawHookEvent)`: map raw stdin/HTTP hook JSON into `NormalizedAgentEvent`.
     - `poll_passive_sessions(&self)`: optional fallback watcher for local JSONL/SQLite session logs when hooks are inactive.
     - `fetch_usage_telemetry(&self)`: read **only** official local logs, statuslines, or documented local CLI telemetry (never scrape Keychain/cookies).
     - `scan_session_history(&self, since)` & `build_resume_command(&self, entry, opts)`: return `SessionHistoryEntry` rows for the SQLite FTS5 index and a safe `SpawnSpec` (argument vector, no shell interpolation).
     - `install_integration(&self, ctx)` & `uninstall_integration(&self, ctx)`: must honor `ctx.dry_run` (returning accurate `diff_preview`), create backups before modifying user config files, and restore cleanly on uninstall.

3. **Register the adapter**:
   - Export the module in `crates/toprail-adapters/src/lib.rs` and register it in `AdapterRegistry::with_defaults()` inside `crates/toprail-adapters/src/registry.rs`.

4. **Add frontend icon, accent token, and translations**:
   - Map the adapter's `icon_key` and `accent_token` in the frontend agent registry.
   - Add `agents.<your_agent>` to `apps/desktop/src/locales/en.json` and all sibling locale files, then run `node scripts/check-i18n.ts`.

5. **Add unit tests**:
   - Include anonymized sample hook/transcript fixtures under `crates/toprail-adapters` and verify `normalize_hook_event`, cost/token parsing, `dry_run` install preview, and clean uninstall in `cargo test -p toprail-adapters`.

---

## 4. How to Add a Modular Widget

Widgets are cleanly split between cross-platform Rust services (`toprail-widgets`), OS-specific primitives (`toprail-platform`), Tauri commands (`toprail-tauri`), and React UI cards (`apps/desktop`).

### Step-by-Step

1. **Register the widget contract**:
   - Add a variant to `WidgetId` (and assign its `WidgetTier`) in `crates/toprail-core/src/config.rs`.
   - Define structured DTOs (`#[serde(rename_all = "snake_case")]`) in `crates/toprail-core/src/widgets.rs` and mirror them in `apps/desktop/src/types/protocol.ts`.

2. **Implement the backend service**:
   - Add `crates/toprail-widgets/src/<your_widget>.rs` and expose it from `crates/toprail-widgets/src/lib.rs`.
   - Keep OS-specific APIs (`objc2`, `windows-sys`, `x11rb`, `gtk-layer-shell`) isolated inside `crates/toprail-platform/src/`.
   - Prefer native Rust crates or event watchers (`notify`, `sysinfo`, `listeners`, `bollard`) over spawning external shell commands. When spawning a subprocess is unavoidable, pass explicit `Command::new(bin).args([...])` arrays with zero shell interpolation.
   - Only poll actively while the widget is enabled and visible.

3. **Wire Tauri IPC**:
   - Add typed commands / event emitters in `crates/toprail-tauri/src/commands.rs` and register them in `crates/toprail-tauri/src/lib.rs`.

4. **Build the React widget card**:
   - Add your card component in `apps/desktop/src/widgets/` and register it in the widget grid.
   - Use `useTranslation()` for all labels and `Intl.NumberFormat` / `Intl.RelativeTimeFormat` for numbers, currencies, and timestamps.
   - Add `widgets.<your_widget>` (and any widget strings) to `en.json` and all locale files, then validate with `node scripts/check-i18n.ts`.

---

## 5. How to Add or Update a Locale

Toprail ships with **10 built-in languages** (`en`, `zh-CN`, `zh-TW`, `ja`, `ko`, `de`, `fr`, `es`, `pt-BR`, `ru`), and adding another language takes a single PR:

1. **Copy the canonical English catalog**:
   ```bash
   cp apps/desktop/src/locales/en.json apps/desktop/src/locales/<bcp47>.json
   ```
   Use standard BCP-47 tags (for example `it.json`, `pl.json`, `tr.json`, `uk.json`).

2. **Translate every leaf string**:
   - Keep all JSON keys identical to `en.json`.
   - Preserve every `{{placeholder}}` variable name verbatim (for example `{{count}}`, `{{agent}}`). You may reorder placeholders to match natural grammar.
   - Keep HUD pill and button labels concise so they fit cleanly inside the top-edge island.

3. **Register the locale in `apps/desktop/src/i18n/index.ts`**:
   - Import the JSON file, add the code to `SUPPORTED_LOCALES`, and add it to `i18n.init({ resources })`.

4. **Verify 100% parity**:
   ```bash
   node scripts/check-i18n.ts
   ```
   This script validates JSON syntax, exact key parity (zero missing or orphan keys), non-empty strings, and identical `{{var}}` placeholder sets. CI runs it on every PR.

---

## 6. Pull Request Guidelines

- Follow [Conventional Commits](https://www.conventionalcommits.org/) for commit and PR titles (`feat:`, `fix:`, `docs:`, `chore:`, `i18n:`, `security:`).
- Keep PRs focused on a single concern (one adapter, one widget, one locale, or one bug fix).
- Include screenshots or short screen recordings for HUD / visual layout changes.
- Ensure all CI checks (`gitleaks`, `check-i18n.ts`, `typecheck`, `vite build`, `cargo fmt`, `cargo clippy`, `cargo test`) pass across all platforms.
