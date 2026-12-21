<div align="center">

<img src="docs/media/hero-banner.png" alt="Toprail — 面向 AI 编程智能体的原生跨平台顶部灵动岛 HUD" width="100%" />

<br />

# Toprail

**面向 AI 编程智能体的原生跨平台顶部灵动岛 HUD —— 一站式掌控多智能体状态、工具审批、配额圆环、Token 费用与开发者小组件。**

[![Release v1.1.0](https://img.shields.io/badge/Release-v1.1.0-2dd4bf?style=flat-square&logo=github)](https://github.com/CuO-kokomi/toprail/releases/tag/v1.1.0)
[![Platforms](https://img.shields.io/badge/Platforms-macOS%20%7C%20Windows%20%7C%20Linux-111827?style=flat-square)](#下载与快速开始)
[![Built with Rust + Tauri v2](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Tauri%20v2-f97316?style=flat-square&logo=rust&logoColor=white)](#架构一览)
[![10 Locales](https://img.shields.io/badge/多语言-内置%2010%20种语言-6366f1?style=flat-square)](#多语言支持)
[![License: MIT](https://img.shields.io/badge/License-MIT-3b82f6?style=flat-square)](LICENSE)

[English](README.md) · **简体中文**

<br />

<img src="docs/media/toprail-demo.gif" alt="Toprail 实机演示：灵动岛胶囊、实时状态轻窥、液态玻璃组件栏、5h/7d 配额圆环、费用视图与翻译面板" width="800" />

<sub>观看高清完整演示：<a href="docs/media/toprail-demo.mp4"><strong>toprail-demo.mp4 (1280×720 HD)</strong></a></sub>

</div>

---

## 为什么选择 Toprail？

今天的 AI 编程工作流被割裂在五个工具之间：终端状态栏看上下文占比、仅限 macOS 的刘海小工具点审批、菜单栏看 5h/7d 配额、CLI 脚本查美元账单、再在一堆终端标签页里翻旧会话。**Toprail 将这五件事合而为一，打造出覆盖 macOS、Windows 11 与 Linux 的贴顶液态玻璃指挥中心。**

- **5 个割裂工具 &rarr; 1 条原生顶部指挥栏**：多智能体实时状态、不抢焦点的 `Y / N / 始终允许` 审批与问答、5h/7d 配额圆环 + LiteLLM 美元成本统计、`<10ms` SQLite FTS5 跨智能体会话全文检索，以及 11 个模块化开发者小组件。
- **绝不抢占 IDE 焦点**：点击「允许」、查看 Git 变更、控制 Docker 容器或划词翻译，全程不打断编辑器与终端的键盘输入。
- **极致原生系统工艺**：纯 Rust 核心 + Tauri v2 + 各平台原生窗口合成（macOS `NSPanel` + `NSVisualEffectView`、Windows 11 GPU DirectComposition 任意圆角亚克力、Linux `gtk-layer-shell`）。
- **零高危权限与隐私优先**：绝不读取第三方钥匙串、浏览器 Cookie 或 IDE `state.vscdb` OAuth 凭证。
- **内置 GitHub Releases 自动更新**：后台定期检查新版本、自动校验 `SHA256SUMS.txt` 完整性，并支持在设置中一键更新或开启全自动下载安装。

---

## 界面一览

### 展开态 · 液态玻璃组件栏
> 支持拖拽排序的模块化组件栏：AI 舰队实时状态、5h/7d 配额圆环、跨智能体会话历史、Git 状态、系统监控、开发者翻译器与快捷启动一应俱全。

<div align="center">
  <img src="docs/media/hud-expanded-zh.png" alt="Toprail 展开态液态玻璃 HUD（简体中文）：AI 舰队、配额圆环、会话历史、Git 状态、系统监控、翻译器与快捷启动" width="100%" />
</div>

### 灵动岛胶囊 & 实时状态轻窥
> 支持贴顶或**可拖拽悬浮定位**的收起态胶囊，可独立切换**纯黑 / 玻璃透底**背景，配备可配置的**左耳 5h 配额圆环**、**右耳动态语义图标**、可选的**极简双图标胶囊**（状态变化时横向弹性伸展提示），以及克制优雅的**双行向下轻窥条**与任务完成翡翠绿微光反馈。

<div align="center">
  <img src="docs/media/hud-collapsed-peek.png" alt="Toprail 灵动岛收起态胶囊：工具执行轻窥与任务完成翡翠绿光效" width="100%" />
</div>

### 居中液态玻璃命令面板
> 按下 `⌘⇧K` / `Ctrl+Shift+K` 或 `⌥A` / `Alt+A`，即刻唤出开发者翻译器（FreeInstant 零配置 + 本地 Ollama 模型自动发现 + BYOK）、费用看板、会话检索、Hook 诊断与设置中心。

<div align="center">
  <img src="docs/media/overlay-showcase.png" alt="Toprail 居中液态玻璃命令面板展示开发者翻译器" width="90%" />
</div>

---

## 5 大平等一等公民 AI 编程智能体

所有智能体基于完全统一的 `AgentAdapter` 能力接口接入——**核心与界面绝不硬编码任何单一默认智能体**，社区可在 `crates/toprail-adapters` 轻松扩展新适配器。

| 智能体 | 接入方式 | 实时遥测 | 双向审批 / 问答 | 配额与 Token 费用 | 会话搜索与一键恢复 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Claude Code** | 原生命令 & HTTP Hook（`~/.claude/settings.json`）+ `statusLine` JSON | 活跃工具、子智能体树、上下文占比、5 分钟 Prompt Cache TTL | **完整支持**：阻塞式 `PermissionRequest` / `PreToolUse`（允许 / 始终 / 拒绝） | 原生 5h/7d 速率限制 + `total_cost_usd` + JSONL 轮次统计 | `~/.claude/projects/**/*.jsonl` FTS5 &rarr; `claude --resume <id>` |
| **Codex CLI** | 原生 `~/.codex/hooks.json` + rollout JSONL 监听 | 活跃工具、轮次状态、上下文与模型遥测 | **完整支持**：阻塞式 `PermissionRequest` / `PreToolUse`（allow / deny） | Rollout JSONL `token_count` + 原生 5h/7d `rate_limits` + LiteLLM 美元 | `~/.codex/sessions/**/rollout-*.jsonl` FTS5 &rarr; `codex resume <id>` |
| **OpenCode** | 原生 HTTP + SSE 守护进程（`/global/event`, `/permission`, `/question`） | 实时 SSE 工具流、子智能体、空闲/忙碌状态 | **完整支持（审批 + 问答）**：交互式审批与结构化问题回复 | 直读 SQLite `opencode.db` Token + API 等效美元 | `opencode.db` FTS5 &rarr; `opencode -s <id>` |
| **Gemini CLI** | 同步 Hook（`~/.gemini/settings.json`：`BeforeTool` / `AfterTool` / `BeforeModel`） | 活跃工具、模型轮次、预压缩事件 | **完整工具门控**：同步 `BeforeTool` 允许/拒绝并附带原因 | 会话 JSON 逐轮 `input`/`output`/`cached` Token + LiteLLM 美元 | `~/.gemini/tmp/*/chats/session-*.json` FTS5 &rarr; `gemini --resume <id>` |
| **Antigravity** | 本地 brain & `transcript.jsonl` 监听 + 子智能体发现 | 实时会话活动、活跃工具与子智能体状态 | 本地会话观测与一键跳转工作区 | Gemini / Claude 双配额池 + 本地转录 LiteLLM 美元估算 | `~/.gemini/antigravity/brain/**/transcript.jsonl` FTS5 &rarr; 工作区跳转 |

> **透明费用标签**：Toprail 明确区分 **订阅配额 %** 与 **API 等效美元**，无论你是 Pro/Max/Plus 订阅用户还是按量付费 API 开发者，每个数字的含义都一目了然。

---

## 11 个模块化开发者小组件

直接在顶部栏中按需开启、关闭或拖拽排序。隐藏的组件会自动休眠其后台轮询，零多余资源占用。

| 分层 | 组件 | ID | 核心能力 |
| :--- | :--- | :--- | :--- |
| **第一层 · 核心 AI 舰队** | **AI 舰队与审批** | `agent_status` | 多智能体实时卡片、活跃工具预览、子智能体计数、上下文进度条、5 分钟缓存 TTL 倒计时，以及键盘优先的 `Y / N / 始终允许` 审批与问答。 |
| **第一层 · 核心 AI 舰队** | **配额与费用** | `usage_cost` | 5h/7d 配额圆环（精确到「小时+分钟 / 天+小时」重置倒计时）与今日 / 7 天 / 30 天美元消耗双视图，内置 LiteLLM 分层定价。 |
| **第一层 · 核心 AI 舰队** | **会话历史** | `session_history` | `<10ms` SQLite FTS5 跨智能体全文搜索，支持按智能体/项目筛选、一键聚焦终端与原生 CLI 恢复会话。 |
| **第二层 · 开发伴侣** | **Git 状态** | `git_status` | 通过 `notify` 监听 `.git/HEAD` 与 `.git/index` 自动跟随当前活跃智能体工作目录，实时显示分支、领先/落后提交与变更统计。 |
| **第二层 · 开发伴侣** | **系统监控** | `system_stats` | 跨平台原生 `sysinfo` CPU 占用、内存压力与物理网卡实时吞吐（避免 VPN 重复计量）。 |
| **第二层 · 开发伴侣** | **端口监控** | `port_monitor` | 零子进程原生 Socket 监听检测（`listeners` crate），一键打开 `localhost` 并支持带确认的安全终止进程。 |
| **第二层 · 开发伴侣** | **Docker** | `docker` | 直连 `bollard` Socket/管道（支持 Docker、Podman、OrbStack、Colima），实时查看容器状态并一键启动 / 停止 / 重启。 |
| **第二层 · 开发伴侣** | **专注计时器** | `focus_timer` | 集秒表、倒计时与番茄钟于一体，支持收起态胶囊实时读数与原生桌面提醒。 |
| **第三层 · 效率工具** | **剪贴板** *(默认关闭)* | `clipboard` | 纯内存 30 条环形缓冲（暂停 / 置顶 / 搜索 / 清空），遵循系统密码管理器隐匿标记并内置正则 `SecretScrubber` 脱敏。 |
| **第三层 · 效率工具** | **开发者翻译** | `translator` | 零配置 **FreeInstant**、自动发现**本地 Ollama 模型**（含 **Hunyuan-MT GGUF**）、**BYOK** 流式 SSE、本地 CLI 与原生截图 OCR。 |
| **第三层 · 效率工具** | **快捷启动** | `quick_launch` | 可自定义 8 槽位跨平台启动器，支持系统角色（终端、编辑器、浏览器）、本地应用、白名单链接与**打开当前智能体目录**。 |

---

## 原生系统级工艺

### macOS（Apple Silicon & Intel）
- **真贴顶 `NSPanel`**（`NSStatusWindowLevel`）搭配窗口背后 **`NSVisualEffectView` 液态玻璃**，在显示器热插拔与缩放比例变化时自动无缝重建模糊遮罩。
- **MacBook 物理刘海动态适配**：自动适配各缩放分辨率与多显示器下的精确物理刘海宽/高，边缘严丝合缝。
- **本地 Apple Vision 截图 OCR（`⌥S`）**：框选屏幕任意区域即可离线识别代码、终端报错与界面文本并直接翻译，零云端图片上传。

### Windows 11（x64）
- **原生 DirectComposition GPU 任意圆角亚克力毛玻璃**：基于 `Windows.UI.Composition` `HostBackdropBrush` + `D2D1GaussianBlur` + `D2D1Saturation` + `CompositionRoundedRectangleGeometry`，灵动岛与 24px 圆角命令面板共享同一条真毛玻璃管线。
- **固定全包络 120Hz HUD**：展开与收起期间零次 `SetWindowPos` 窗口缩放闪烁，采用 `WS_EX_LAYERED | WS_EX_TRANSPARENT` 动态点击穿透，彻底消除 Win11 顶部 28px DWM 伪标题栏残留。
- **原生深色菜单与 Win32 能力**：进程启动即启用 Win11 原生深色右键/托盘菜单（`uxtheme.dll`），支持 Win32 `CF_UNICODETEXT` 剪贴板及本地 **`Windows.Media.Ocr`**（`Alt+S`）离线截图翻译。

### 开发者翻译器（从零配置到完全离线）
- **FreeInstant**：开箱即用，无需 API Key 即可秒速翻译。
- **本地 Ollama 自动发现**：自动扫描并列举本机运行的 Ollama 模型（原生支持 **Hunyuan-MT GGUF** 及 Qwen/Llama 翻译模型），100% 私密离线。
- **BYOK 与本地 CLI**：支持 **OpenAI、Anthropic、Gemini、DeepSeek、OpenRouter、DeepL** 流式 SSE 翻译，以及可自定义本地命令行预设。

### Linux（Wayland & X11）
- 在 **Hyprland、Sway、River、Niri、KDE Plasma 6** 上通过 `gtk-layer-shell`（`wlr-layer-shell-v1`）实现原生贴顶穿透灵动岛，在 **X11** 上支持 EWMH 置顶。
- 在不支持 `wlr-layer-shell-v1` 的 **GNOME Shell (Mutter) Wayland** 下自动平滑回退为**托盘弹窗 + 全局快捷键面板**模式，功能 100% 完整。

---

## 全局快捷键

| macOS 快捷键 | Windows / Linux 快捷键 | 功能 |
| :--- | :--- | :--- |
| `⌥A` | `Alt+A` | 即刻打开开发者翻译器并自动聚焦输入框 |
| `⌥D` | `Alt+D` | 划词翻译当前选中文本 |
| `⌥S` | `Alt+S` | 框选截图并执行本地 OCR 翻译（Apple Vision / `Windows.Media.Ocr`） |
| `⌘⇧K` | `Ctrl+Shift+K` | 唤出 / 收起居中液态玻璃命令面板 |

> 所有快捷键均可在**设置**中自由修改或随时关闭。

---

## 隐私与安全设计

| 安全机制 | 实现细节 |
| :--- | :--- |
| **零第三方凭证抓取** | 架构级禁止读取第三方 macOS 钥匙串条目、浏览器 Cookie 或 IDE `state.vscdb` OAuth 令牌。 |
| **加固回环鉴权** | 仅监听 `127.0.0.1` 随机端口，启动生成 `OsRng` 256-bit Bearer 令牌写入 `0600` 权限 `runtime.json`，采用常量时间比对（`subtle`）、严格 `Host` 白名单（防御 DNS 重绑定）及无条件拒绝 `Origin` 头（防御 CSRF）。 |
| **可选纯内存剪贴板** | 默认关闭且永不落盘。读取前先检查 macOS `ConcealedType`/`TransientType`/1Password、Windows `ExcludeClipboardContentFromMonitorProcessing`、Linux `x-kde-passwordManagerHint=secret` 隐匿标记；`SecretScrubber` 自动过滤 `sk-*`、`ghp_*`、`AKIA*`、PEM 私钥、JWT 与 Bearer Token。 |
| **`<5ms` 故障开放 Rust Hook CLI** | 独立零依赖 `toprail-hook` 二进制彻底取代脆弱 Shell 脚本；HUD 未运行时**始终以 `exit 0` 放行**，绝不阻塞任何智能体。 |
| **零遥测** | 100% 本地优先，无账号体系、无行为分析、无静默联网上报。 |

完整威胁模型与漏洞披露流程请参阅 [SECURITY.md](SECURITY.md)。

---

## 下载与快速开始

### 预构建安装包 — [Release v1.1.0](https://github.com/CuO-kokomi/toprail/releases/tag/v1.1.0)

| 平台 | 安装包 | 说明 |
| :--- | :--- | :--- |
| **macOS（Apple Silicon & Intel）** | `Toprail_1.1.0_aarch64.dmg` 与 `Toprail_1.1.0_x64.dmg` | 原生液态玻璃 `NSPanel` 与动态物理刘海适配 |
| **Windows 11 / 10（x64）** | `Toprail_1.1.0_x64-setup.exe` *(NSIS)* 与 `Toprail_1.1.0_x64_en-US.msi` | 原生 DirectComposition 圆角亚克力 + WebView2 |
| **Linux（x64）** | `Toprail_1.1.0_amd64.AppImage` 与 `Toprail_1.1.0_amd64.deb` | Wayland `wlr-layer-shell` & X11 EWMH + GNOME 托盘回退 |

> **macOS 首次打开提示**：由于开源构建暂未购买 Apple 公证，通过浏览器下载的 `.dmg` 可能会触发系统提示「“Toprail.app”已损坏，无法打开」。将 `Toprail.app` 拖入「应用程序」后，在终端执行一次以下命令清除浏览器隔离标记即可正常打开：
> ```bash
> xattr -cr /Applications/Toprail.app
> ```

### 10 秒接入你的 AI 编程智能体

```bash
# 1. 预览即将写入的 Hook 配置变更（不修改任何文件）
toprail install --dry-run

# 2. 自动检测已安装智能体、备份原配置并完成 Hook 接入
toprail install

# 3. 校验智能体发现状态、Hook 配置与回环服务延迟
toprail doctor

# 随时一键卸载并无损恢复原始备份配置
toprail uninstall
```

### 从源码构建

需要 **Rust `>= 1.80`**、**Node.js `>= 22.6`** 及对应平台的 Tauri v2 构建依赖（详见 [CONTRIBUTING.md](CONTRIBUTING.md#1-local-development-setup)）。

```bash
git clone https://github.com/CuO-kokomi/toprail.git
cd toprail

# 安装前端依赖
cd apps/desktop && npm ci

# 开发模式启动桌面 HUD
npm run tauri dev

# 构建发布安装包 + 独立 Hook CLI
npm run tauri build
cd ../.. && cargo build --release --package toprail-hook-cli
```

---

## 架构一览

```text
crates/
├── toprail-core       # 规范 snake_case 类型、AgentAdapter 接口、FleetAggregator 状态机、LiteLLM 定价、SQLite FTS5、SecretScrubber
├── toprail-adapters   # 5 大平等适配器：Claude Code、Codex CLI、OpenCode、Gemini CLI、Antigravity
├── toprail-server     # 仅限回环的 Axum HTTP 服务（256-bit Bearer、Host/Origin 防护、阻塞式审批代理）
├── toprail-hook-cli   # <5ms 故障开放独立 `toprail` / `toprail-hook` CLI（install / uninstall / doctor）
├── toprail-widgets    # Git (notify)、系统监控 (sysinfo)、端口 (listeners)、Docker (bollard)、计时器、剪贴板、翻译、快捷启动
├── toprail-platform   # macOS NSPanel/NSVisualEffectView/Vision OCR、Windows DirectComposition/Win32/Media.Ocr、Linux layer-shell
└── toprail-tauri      # Tauri v2 桌面外壳、系统托盘、全局快捷键、开机自启、强类型 IPC
apps/desktop/          # React 19 + TypeScript + Vite + Tailwind CSS v4 液态玻璃 HUD 与命令面板
```

---

## 多语言支持

Toprail 内置 **10 种语言**，通过 `node scripts/check-i18n.ts` 保证 100% Key 与 `{{var}}` 占位符一致：

`English (en)` · `简体中文 (zh-CN)` · `繁體中文 (zh-TW)` · `日本語 (ja)` · `한국어 (ko)` · `Deutsch (de)` · `Français (fr)` · `Español (es)` · `Português (pt-BR)` · `Русский (ru)`

---

## 参与贡献与开源协议

欢迎提交 PR！查阅 [CONTRIBUTING.md](CONTRIBUTING.md) 了解如何新增 `AgentAdapter`、开发小组件或补充语言包；完整版本变更请参阅 [CHANGELOG.md](CHANGELOG.md)。

本项目基于 [MIT License](LICENSE) 开源。
