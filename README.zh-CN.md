<div align="center">

# Toprail

**一款轻量、跨平台的顶部灵动岛 HUD，在一个界面内统一掌控你的所有 AI 编程 Agent、权限审批、Token 成本与常用开发工具。**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platforms](https://img.shields.io/badge/Platforms-macOS%20%7C%20Windows%20%7C%20Linux-111827.svg)](#快速安装)
[![Built with Rust + Tauri v2](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Tauri%20v2-f97316.svg)](#架构概览)
[![Security: Zero Scary Permissions](https://img.shields.io/badge/Security-零敏感系统权限-10b981.svg)](SECURITY.md)
[![Languages: 10](https://img.shields.io/badge/Languages-内置%2010%20种语言-6366f1.svg)](#国际化与多语言)

[English](README.md) · **简体中文**

</div>

---

<!-- 15 秒演示动图预留位：将录制好的演示放在 docs/assets/toprail-demo.gif -->
<div align="center">

<!-- ![Toprail 15 秒功能演示：顶部折叠状态胶囊展开为多 Agent 审批队列、配额进度条与开发组件](docs/assets/toprail-demo.gif) -->

<table>
  <tr>
    <td align="center" width="100%">
      <strong>15 秒核心交互演示</strong><br />
      <em>贴顶折叠状态胶囊 &rarr; 不抢焦点的 <code>Y / N / Always</code> 工具权限审批 &rarr; 上下文占用与 5 分钟 Prompt 缓存倒计时 &rarr; 安全 5h/7d 配额与 USD 消耗 &rarr; 跨 Agent 全文会话检索与模块化开发组件。</em>
    </td>
  </tr>
</table>

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│  ● 3 运行中  │  ▲ 1 待审批  │  Claude · Codex · OpenCode  │  今日 $2.41      │  ← 贴顶居中折叠胶囊
└──────────────────────────────────────────────────────────────────────────────┘
                                       │ 悬停 / 快捷键展开（绝不抢占编辑器焦点）
                                       ▼
┌──────────────────────────────────────────────────────────────────────────────┐
│  [!] Claude Code · ~/api-server   Bash: cargo test --workspace               │
│      [Y] 允许    [A] 始终允许    [N] 拒绝    [↩] 跳转终端                     │
├─────────────────────────────┬──────────────────────────┬─────────────────────┤
│  Agent 实时状态              │  安全配额与费用           │  GIT · 端口 · 容器   │
│  ● Claude   64% ctx · 3m42s │  5h 配额 ████░░  68%     │  main (+2/-1) 4 变更 │
│  ● Codex    41% ctx · 4m50s │  7d 配额 ██░░░░  31%     │  :3000 :5173 :5432  │
│  ● OpenCode 等待问答回复     │  今日 $2.41 · 7日 $18.90 │  postgres ● redis ● │
└─────────────────────────────┴──────────────────────────┴─────────────────────┘
```

</div>

---

## 为什么选择 Toprail？

当下的 AI 编程工作流往往被拆散在 5 个独立工具里：终端状态栏看上下文占比、仅限 macOS 的刘海工具做权限审批、菜单栏工具盯 5h/7d 配额、命令行脚本算 USD 费用，以及手动翻找不同 Agent 的历史会话。**Toprail 使用 Rust + Tauri v2 将这 5 类能力合而为一，打造覆盖 macOS、Windows 与 Linux 的统一顶部灵动岛控制台。**

- **5 合 1 贴顶指挥栏**：集多 Agent 实时状态、不抢焦点双向审批与问答、无抓取安全配额与 LiteLLM 分层 USD 成本核算、`<10ms` SQLite FTS5 跨 Agent 会话搜索，以及 8 个原生开发伴侣组件于一体。
- **真正跨平台的原生窗口体验**：在 **macOS**（`NSPanel` 原生刘海适配）、**Windows**（`WS_EX_NOACTIVATE` + DPI 自适应定位）与 **Linux**（Wayland `gtk-layer-shell` / X11 EWMH，并对 GNOME 提供诚实优雅的降级模式）上实现原生鼠标穿透与无焦点审批——点“允许”绝不会打断你的编码输入。
- **`<5ms` 零依赖 Rust Hook 二进制**：内置 `toprail-hook` / `toprail` 独立二进制，彻底告别脆弱的 `bash` / `jq` / `curl` / PowerShell 钩子脚本，经由 `127.0.0.1` 鉴权回环通信，且在 HUD 未运行时**始终 Fail-Open（`exit 0`）**，绝不阻塞 Agent 正常执行。
- **零凭据抓取、零吓人权限**：绝不读取第三方钥匙串（Keychain）、浏览器 Cookie 或 IDE `state.vscdb` 中的 OAuth Token；安装时**无需屏幕录制（Screen Recording）或辅助功能（Accessibility）权限**。
- **实时 Prompt Cache 5 分钟保温倒计时**：直观显示当前会话 Prompt 缓存剩余有效时间，避免离开片刻后误触发缓存失效导致的 Token 费用飙升。

---

## 多 Agent 平权支持矩阵

所有 Agent 均通过统一的能力驱动型 `AgentAdapter` Trait 接入，核心层与前端 UI 不对任何单一 Agent 硬编码偏斜。

### v0.1 五大一等公民 Agent

| Agent | 接入机制 | 实时状态与当前工具 | 双向权限审批 / 问答 | 安全配额与 Token 费用来源 | 会话历史与一键恢复 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Claude Code** (`claude_code`) | 原生命令 & HTTP Hooks（`~/.claude/settings.json`）+ `statusLine` JSON | 活跃工具、子 Agent 树、上下文占比、5 分钟缓存 TTL | **完整支持**：阻塞式 `PermissionRequest` 与 `PreToolUse`（允许 / 始终允许 / 拒绝） | **零抓取**：原生 `statusLine` 5h/7d 限额 + `total_cost_usd` + JSONL 轮次 Token | `~/.claude/projects/**/*.jsonl` FTS5 检索 &rarr; `claude --resume <id>` |
| **Codex CLI** (`codex`) | 原生 `~/.codex/hooks.json` + Rollout JSONL 监听 | 活跃工具、对话轮次、模型与上下文状态 | **完整支持**：阻塞式 `PermissionRequest` 与 `PreToolUse`（`allow` / `deny`） | **零抓取**：Rollout JSONL `token_count` + 原生 5h/7d `rate_limits` + LiteLLM USD 计价 | `~/.codex/sessions/**/rollout-*.jsonl` FTS5 检索 &rarr; `codex resume <id>` |
| **OpenCode** (`opencode`) | 原生 HTTP + SSE 守护进程（`/global/event`、`/permission`、`/question`） | SSE 实时工具流、子 Agent 与空闲/繁忙状态 | **完整支持（审批 + 问答）**：支持权限审批与结构化提问回复（`once / always / reject`） | 直接读取 `opencode.db` SQLite 中的输入/输出/缓存/子 Agent Token 与等效 API 费用 | `opencode.db` FTS5 检索 &rarr; `opencode -s <id>` |
| **Gemini CLI** (`gemini_cli`) | 原生同步 Hooks（`~/.gemini/settings.json`：`BeforeTool`/`AfterTool`、`BeforeModel`、`SessionStart/End`） | 活跃工具、模型轮次与上下文压缩事件 | **完整工具门控**：同步 `BeforeTool` 允许/拒绝并附带原因 | 从会话 JSON 解析每轮 `input`/`output`/`cached` Token + LiteLLM USD 计价与本地消耗预算 | `~/.gemini/tmp/*/chats/session-*.json` FTS5 检索 &rarr; `gemini --resume <id>` |
| **Antigravity** (`antigravity`) | 原生本地 Brain/Transcript 监听（`transcript.jsonl` 与子 Agent 发现） | 实时会话活跃态、工具执行与子 Agent 可见性 | 本地会话观测与工作区快速跳转 | 本地 Transcript Token 估算 + LiteLLM USD 计价（**零凭据抓取**） | `~/.gemini/antigravity/brain/**/transcript.jsonl` FTS5 检索与工作区跳转 |

> **清晰的费用语义标签**：Toprail 明确区分 **API 等效费用（API-equiv USD）** 与 **订阅配额百分比（Subscription Quota %）**，让订阅用户与按量付费 API 用户一目了然。

### 即将支持的生态适配器

依托 `AgentId` 与 `AgentAdapter` 架构，后续将平滑扩展：

- **Cursor（IDE + CLI）**：原生 `~/.cursor/hooks.json`（Shell/MCP/工具门控）+ 本地记录检索（绝不抓取 `WorkosCursorSessionToken`）。
- **GitHub Copilot CLI**：原生 `~/.copilot/hooks/*.json` + `COPILOT_OTEL_FILE_EXPORTER_PATH` 安全遥测导出。
- **Cline & Roo Code**：`.clinerules/hooks/` 钩子门控 + 解析 `ui_messages.json` 中的精确 `totalCost`。
- **Windsurf (Cascade)** 与 **Aider**：Cascade 钩子事件与 `.aider.chat.history.md` / `--analytics-log` 监听。
- **ACP（Agent Client Protocol）**：通用 JSON-RPC 观察/代理适配器，一次覆盖 Zed、JetBrains、Kiro CLI、Factory Droid、Goose 等遵循 ACP 的 Agent。

---

## 模块化组件网格（11 个原生组件）

所有组件均支持在顶部栏或居中悬浮面板中自由开关与排序；隐藏后后台采集器自动休眠，零无谓资源开销。

| 分层 | 组件名称 | 组件 ID | 核心能力 |
| :--- | :--- | :--- | :--- |
| **Tier 1 · 核心 AI 编队** | **Agent 与审批** | `agent_status` | 顶部多 Agent 实时胶囊与卡片、当前工具预览、子 Agent、上下文占比条、5 分钟缓存 TTL，以及键盘优先的 `Y / N / Always` 审批与问答队列。 |
| **Tier 1 · 核心 AI 编队** | **配额与成本** | `usage_cost` | 原生 5h/7d 配额重置倒计时 + 跨 Agent 今日/7 日/30 日 USD 费用汇总、小时燃尽率、按项目与按模型拆分（LiteLLM 分层定价）。 |
| **Tier 1 · 核心 AI 编队** | **会话历史** | `session_history` | 跨所有已接入 Agent 的 `<10ms` SQLite FTS5 全文检索，支持按 Agent/项目筛选、一键聚焦终端与原生 CLI 恢复。 |
| **Tier 2 · 开发伴侣** | **Git 状态** | `git_status` | 自动跟随当前活跃 Agent 所在仓库目录（基于 `notify` 监听 `.git/HEAD` 与 `.git/index`），展示分支、超前/落后与变更文件数。 |
| **Tier 2 · 开发伴侣** | **系统监控** | `system_stats` | 跨平台 `sysinfo` 原生读取 CPU、内存占用与物理网卡吞吐（避免 VPN 虚拟网卡重复计数）。 |
| **Tier 2 · 开发伴侣** | **端口监控** | `port_monitor` | 基于 `listeners` crate 的零子进程本地端口探测，支持自定义关注列表、一键打开 `localhost` 与二次确认结束进程。 |
| **Tier 2 · 开发伴侣** | **Docker 容器** | `docker` | 通过 `bollard` 直连 Unix Socket / Windows 命名管道（兼容 Docker、Podman、OrbStack、Colima），支持启停与重启容器。 |
| **Tier 2 · 开发伴侣** | **专注计时** | `focus_timer` | 集正计时、倒计时与番茄钟于一体，折叠胶囊实时显示剩余时间并支持系统原生通知提醒。 |
| **Tier 3 · 效率工具** | **隐私剪贴板** *（默认关闭）* | `clipboard` | 仅存内存的环形历史缓冲（默认 30 条，支持暂停/置顶/搜索/一键清空），内置操作系统密码管理器隐藏标记识别与正则敏感信息过滤器。 |
| **Tier 3 · 效率工具** | **开发者翻译** | `translator` | 纯粹面向开发者的流式翻译组件，支持 **BYOK**（OpenAI、Anthropic、Gemini、DeepSeek、OpenRouter、DeepL）与 **本地离线**（Ollama、LM Studio、LibreTranslate）——零录屏权限、零辅助功能权限、零背单词冗余模块。 |
| **Tier 3 · 效率工具** | **快捷启动** | `quick_launch` | 可自定义 8 槽位跨平台启动器，支持内置角色（终端/编辑器/浏览器/文件管理/系统监视器）、本地应用、白名单 URL 以及**打开当前活跃 Agent 目录**。 |

---

## 零敏感权限与隐私保护承诺

| 能力 / 系统权限 | 默认状态 | Toprail 的安全保障 |
| :--- | :--- | :--- |
| **屏幕录制（Screen Recording）** | **永不请求** | 应用内无任何截屏或录屏逻辑。 |
| **辅助功能（Accessibility）** | **永不请求** | 原生鼠标悬停与点击穿透检测无需辅助功能授权。 |
| **第三方钥匙串 / Cookie / IDE 数据库** | **永不读取** | 架构级硬性禁止，并在 CI 中通过 `gitleaks` 持续审计。 |
| **剪贴板历史** | **默认关闭（显式开启）** | 仅存内存（不落盘、不同步）。读取文本*之前*即检查 macOS `ConcealedType` / `TransientType` / `AutoGeneratedType` / 1Password 标记、Windows `ExcludeClipboardContentFromMonitorProcessing` 与 `CanIncludeInClipboardHistory`、Linux `x-kde-passwordManagerHint=secret`；`SecretScrubber` 自动丢弃 `sk-*`、`ghp_*`、`AKIA*`、PEM 私钥、JWT 与 Bearer Token。 |
| **翻译服务** | **BYOK / 本地离线** | “复制即翻译”**默认严格关闭**，绝不在未经授权时将剪贴板内容发送至云端模型；用户自带 API Key 仅存储在 Toprail 专属 OS Keyring 命名空间内。 |
| **全局快捷键** | **默认关闭（显式开启）** | 仅在用户主动于设置中开启 `global_shortcuts_opt_in` 后注册。 |
| **本地回环 Hook 服务** | **`127.0.0.1` + 256-bit Bearer** | 随机端口、`0600` 权限 `runtime.json`、`subtle` 恒定时间令牌校验、严格回环 `Host` 白名单（防 DNS 重绑定）及无条件拒绝携带 `Origin` 请求头（防浏览器 CSRF）。 |
| **遥测与数据上报** | **零上报** | 100% 本地优先，无云端账号、无使用埋点。 |

完整安全模型与漏洞披露流程请参阅 [SECURITY.md](SECURITY.md)。

---

## 快速安装

### macOS（Apple Silicon 与 Intel）

```bash
# 通过 Homebrew Cask 安装（同时附带 Toprail.app 与 `toprail` / `toprail-hook` CLI）
brew install --cask toprail-dev/tap/toprail
```

也可前往 [GitHub Releases](https://github.com/toprail-dev/toprail/releases) 手动下载 `Toprail_<version>_aarch64.dmg`（Apple Silicon）或 `Toprail_<version>_x64.dmg`（Intel）。

### Windows（x64）

前往 [GitHub Releases](https://github.com/toprail-dev/toprail/releases) 下载 `Toprail_<version>_x64_en-US.msi` 或 `Toprail_<version>_x64-setup.exe`（NSIS 安装包）。

### Linux（AppImage 与 `.deb`）

前往 [GitHub Releases](https://github.com/toprail-dev/toprail/releases) 下载 `Toprail_<version>_amd64.AppImage` 或 `Toprail_<version>_amd64.deb`。

> **关于 Linux Wayland 与 GNOME 的诚实说明**：
> - **X11** 以及支持 `wlr-layer-shell-v1` 的 **Wayland 合成器**（**Hyprland、Sway、River、Niri、KDE Plasma 6**）开箱即可通过 `gtk-layer-shell` 与 `wl_surface.set_input_region` 获得原生贴顶点击穿透灵动岛体验。
> - **GNOME Shell（Mutter）Wayland** 协议层未实现 `wlr-layer-shell-v1` 且禁止客户端自主定位顶栏窗口。Toprail 会自动检测并无缝降级为**系统托盘弹出面板 + 全局快捷键命令面板**（所有功能 100% 可用），也可通过 `GDK_BACKEND=x11 toprail-app` 显式使用 XWayland 模式。
> - 若在 **Nvidia + WebKitGTK** 环境下遇到透明窗口渲染异常，请附加 `WEBKIT_DISABLE_DMABUF_RENDERER=1` 启动。

### 从源码构建

需要 **Rust `>= 1.80`**、**Node.js `>= 22.6`（推荐 23）** 及对应平台的 Tauri v2 构建依赖（详见 [CONTRIBUTING.md](CONTRIBUTING.md#1-local-development-setup)）。

```bash
git clone https://github.com/toprail-dev/toprail.git
cd toprail

# 1. 安装前端依赖并构建 UI
cd apps/desktop && npm ci && npm run build && cd ../..

# 2. 编译独立 Hook CLI 与 Tauri 桌面安装包
cargo build --release --package toprail-hook-cli
cd crates/toprail-tauri && ../../apps/desktop/node_modules/.bin/tauri build
```

### 一键接入 AI Agent 与健康检查

```bash
# 预览将要修改的配置文件 Diff（不改动任何文件）
toprail install --dry-run

# 自动识别已安装 Agent、备份原配置并安全写入 Hooks
toprail install

# 诊断已发现的 Agent、Hook 集成状态与本地回环通信延迟
toprail doctor

# 随时干净卸载 Hooks 并还原备份配置
toprail uninstall
```

---

## 架构概览

```mermaid
flowchart LR
    subgraph Agents["AI 编程 Agent（平等一等公民）"]
        A1["Claude Code"]
        A2["Codex CLI"]
        A3["OpenCode (SSE/REST)"]
        A4["Gemini CLI"]
        A5["Antigravity"]
    end

    subgraph Hook["独立 Rust Sidecar (<5ms · Fail-Open)"]
        CLI["toprail-hook / toprail CLI"]
        RT["runtime.json (0600 · 端口 + 256-bit 令牌)"]
    end

    subgraph Daemon["Toprail 桌面宿主（Tauri v2 + Rust Workspace）"]
        SRV["toprail-server (127.0.0.1 · Host/Origin 防护 · Bearer)"]
        ADP["toprail-adapters (AgentAdapter 注册表)"]
        CORE["toprail-core (编队状态机 · LiteLLM 计价 · SQLite FTS5 · SecretScrubber)"]
        WDG["toprail-widgets (Git · 系统 · 端口 · Docker · 计时 · 剪贴板 · 翻译 · 快捷启动)"]
        PLT["toprail-platform (macOS NSPanel · Win32 HWND · Linux Layer-Shell · 剪贴板保护 · Keyring)"]
        UI["apps/desktop (React 19 · Tailwind v4 · Zustand · i18next)"]
    end

    A1 & A2 & A4 -->|"stdin JSON Hooks"| CLI
    CLI -.->|"读取令牌"| RT
    CLI -->|"POST /v1/events · /v1/permission · /v1/statusline"| SRV
    A3 -->|"SSE / REST"| ADP
    A5 -->|"本地 Transcript 监听"| ADP
    SRV --> ADP
    SRV -.->|"启动时写入"| RT
    ADP --> CORE
    WDG --> PLT
    CORE & WDG & PLT <-->|"强类型 Tauri v2 IPC"| UI
```

### Cargo Workspace 模块划分

| 路径 | 职责说明 |
| :--- | :--- |
| `crates/toprail-core` | 规范化 `snake_case` 领域模型、`AgentAdapter` Trait、`FleetAggregator` 状态机、LiteLLM 分层定价引擎、SQLite FTS5 索引与 `SecretScrubber`；后端零本地化字符串。 |
| `crates/toprail-adapters` | Claude Code、Codex CLI、OpenCode、Gemini CLI 与 Antigravity 五大平等适配器及 `AdapterRegistry`。 |
| `crates/toprail-server` | 仅监听 `127.0.0.1` 的 Axum HTTP 服务，内置 256-bit 恒定时间 Bearer 鉴权、`Host`/`Origin` 防护与阻塞式审批调度器。 |
| `crates/toprail-hook-cli` | 超轻量独立 `toprail` 与 `toprail-hook` 二进制（`<5ms` 冷启动、Fail-Open `exit 0`、支持 `install` / `uninstall` / `doctor`）。 |
| `crates/toprail-widgets` | 跨平台组件后端服务：Git（`notify`）、系统状态（`sysinfo`）、端口（`listeners`）、Docker（`bollard`）、专注计时、隐私剪贴板、BYOK/本地翻译与快捷启动。 |
| `crates/toprail-platform` | 平台原生窗口控制、鼠标穿透命中检测、密码管理器剪贴板隐藏标记守卫、系统 Keyring、终端聚焦与安全应用启动。 |
| `crates/toprail-tauri` | Tauri v2 桌面宿主，整合所有后端 Crate、系统托盘、自启动、原生通知与类型化 IPC 命令。 |
| `apps/desktop` | React 19 + TypeScript + Vite + Tailwind CSS v4 灵动岛 HUD 与居中命令面板前端。 |

---

## 国际化与多语言

Toprail 内置 **10 种语言**。`en.json` 作为唯一权威源，CI 在每次提交中通过 `node scripts/check-i18n.ts` 强制校验 100% 键名与 `{{var}}` 占位符一致性。

| 语言代码 | 语言 | 本地名称 | 状态 |
| :--- | :--- | :--- | :--- |
| `en` | 英语 | English | 权威源 |
| `zh-CN` | 简体中文 | 简体中文 | 内置 |
| `zh-TW` | 繁体中文 | 繁體中文 | 内置 |
| `ja` | 日语 | 日本語 | 内置 |
| `ko` | 韩语 | 한국어 | 内置 |
| `de` | 德语 | Deutsch | 内置 |
| `fr` | 法语 | Français | 内置 |
| `es` | 西班牙语 | Español | 内置 |
| `pt-BR` | 巴西葡萄牙语 | Português (Brasil) | 内置 |
| `ru` | 俄语 | Русский | 内置 |

### 1 个 PR 新增一门语言

1. 复制 `apps/desktop/src/locales/en.json` 为 `apps/desktop/src/locales/<bcp47>.json`，翻译所有文本值（务必原样保留 `{{var}}` 占位符变量名）。
2. 在 `apps/desktop/src/i18n/index.ts` 中注册该语言。
3. 运行 `node scripts/check-i18n.ts` 验证 100% 键名与占位符对齐，然后提交 PR！详见 [CONTRIBUTING.md](CONTRIBUTING.md#5-how-to-add-or-update-a-locale)。

---

## 路线图

- **v0.1（当前）**：macOS / Windows / Linux 跨平台顶部灵动岛 HUD、5 大平等一等公民 Agent、`<5ms` Fail-Open Rust Hook CLI、11 个模块化组件、安全配额 + LiteLLM 成本引擎、SQLite FTS5 会话检索与 10 种内置语言。
- **v0.2**：统一权限审计日志与跨 Agent 安全策略预设（如只读审计模式、拦截高危命令）、子 Agent 执行树与 MCP 服务延迟监控、带归属标记的实时 Diff 抽屉（支持单文件回滚）及本地多 Agent 活跃热力图。
- **v0.3+**：Cursor / Copilot CLI / Cline / Roo 适配器、内置本地 OTLP/HTTP 接收器、通用 ACP 观察/代理适配器，以及可选的本地 WebSocket/SSE 事件流 API（对接 Waybar / SketchyBar / Stream Deck）。

---

## 参与贡献与开源协议

欢迎所有形式的贡献！请查阅 [CONTRIBUTING.md](CONTRIBUTING.md) 了解如何新增 `AgentAdapter`、开发新组件或贡献翻译，并参阅 [SECURITY.md](SECURITY.md) 了解安全规范。

本项目基于 [MIT License](LICENSE) 开源。
