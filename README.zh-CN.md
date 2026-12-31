<h1 align="center">
  <a href="https://github.com/CuO-kokomi/toprail/raw/refs/heads/main/docs/media/toprail-zh-CN.mp4">
    <img src="docs/media/hero-zh-CN.jpg" width="100%" alt="Toprail 1.3，AI 编程的灵动岛。青色和紫色的额度环围绕 Codex 和状态图标。点击获取 42 秒短片。">
  </a>
</h1>

<div align="center">

**[下载 v1.4.2](https://github.com/CuO-kokomi/toprail/releases/tag/v1.4.2)** · **[官网](https://cuo-kokomi.github.io/toprail/)** · [▶ 1.3 短片 · MP4](https://github.com/CuO-kokomi/toprail/raw/refs/heads/main/docs/media/toprail-zh-CN.mp4) · [快速开始](#下载与快速开始) · [English](README.md)

v1.4.2 · macOS · Windows · Linux · [MIT 开源](LICENSE)

</div>

**Toprail 把 AI 编程助手的进度、额度和审批放在屏幕顶部。** 鼠标悬停，两个图标展开成一行：Codex 在做什么，5 小时和 7 天额度各剩多少。打开工作台，逐条回看完成的任务，在同一页对比不同模型的用量、费用和 Token 速度。

短片里，Claude Code 请求运行 `npm test`。核对命令，点「允许一次」，接着输入 `Toprail 1.3`。光标还在第 18 行。

<a href="https://github.com/CuO-kokomi/toprail/raw/refs/heads/main/docs/media/toprail-zh-CN.mp4">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/approve-zh-CN.jpg">
    <img src="docs/media/approve-zh-CN.webp" width="100%" alt="在屏幕顶部展开 Claude Code 的审批面板，确认这次运行 npm test，在第 18 行继续输入 Toprail 1.3。">
  </picture>
</a>

<p align="center"><sub><a href="https://github.com/CuO-kokomi/toprail/raw/refs/heads/main/docs/media/toprail-zh-CN.mp4">下载《一眼有数》</a> · 42 秒 · 1080p60 · <a href="docs/media/toprail-zh-CN.vtt">中文字幕</a> · 片中及截图均为演示数据</sub></p>

## 下载与快速开始

| 系统 | [v1.4.2 安装包](https://github.com/CuO-kokomi/toprail/releases/tag/v1.4.2) |
| :--- | :--- |
| **macOS**<br>DMG | [Apple 芯片](https://github.com/CuO-kokomi/toprail/releases/download/v1.4.2/Toprail_1.4.2_aarch64.dmg) / [Intel](https://github.com/CuO-kokomi/toprail/releases/download/v1.4.2/Toprail_1.4.2_x64.dmg) |
| **Windows**<br>10 / 11 · x64 | [EXE](https://github.com/CuO-kokomi/toprail/releases/download/v1.4.2/Toprail_1.4.2_x64-setup.exe) / [MSI](https://github.com/CuO-kokomi/toprail/releases/download/v1.4.2/Toprail_1.4.2_x64_en-US.msi) |
| **Linux**<br>amd64 / arm64 | [AppImage (amd64)](https://github.com/CuO-kokomi/toprail/releases/download/v1.4.2/Toprail_1.4.2_amd64.AppImage) / [DEB (amd64)](https://github.com/CuO-kokomi/toprail/releases/download/v1.4.2/Toprail_1.4.2_amd64.deb) / [DEB (arm64)](https://github.com/CuO-kokomi/toprail/releases/download/v1.4.2/Toprail_1.4.2_arm64.deb) |

<details>
<summary>macOS 首次打开提示「Toprail.app 已损坏」？</summary>

v1.4.2 社区构建尚未经过 Apple 公证。请先确认文件来自本项目的 [Releases](https://github.com/CuO-kokomi/toprail/releases/tag/v1.4.2)，并核对安装包和 `SHA256SUMS.txt` 中的校验值。确认来源和文件无误后，将 `Toprail.app` 拖入「应用程序」。如果仍有上述提示，可对这个应用执行一次：

```bash
xattr -cr /Applications/Toprail.app
```

</details>

1. **启动 Toprail。** 默认采用「浅色毛玻璃 + 透底双图标极简胶囊」，首次启动自动跟随系统语言并接入已检测到的智能体。按 `⇧⌘K`（macOS）或 `Ctrl+Shift+K`（Windows / Linux）可打开命令面板或内置「使用说明」。
2. **管理接入。** 随时在「Hook 诊断」中查看连接状态或一键接入/卸载 Hook。
3. **开始一次任务。** 悬停在双图标胶囊上，查看单行状态与两侧剩余额度。点额度环可查看重置时间；点中间展开组件，有审批时先核对请求，再选「允许一次」或「拒绝」。从「工作台」进入任务中心、用量分析、翻译和设置。
4. **调整外观与快捷键。** 收起时默认跟随主主题，也可以在同一张主题卡片下指定独立材质。点快捷键后直接按组合键，按 Esc 取消。Hook 诊断的“已配置”指配置存在，不代表会话正在运行。

<details>
<summary>更习惯终端？用 CLI 预览、接入、检查或撤销</summary>

如果 `toprail` 已在 `PATH` 中，可在终端执行：

```bash
toprail install --dry-run   # 仅查看配置差异
toprail install             # 备份配置并接入已检测到的工具
toprail doctor              # 检查 Hook 和本地连接
```

只接入某一项可用 `toprail install --agent claude-code`。要移除集成，先用 `toprail uninstall --dry-run` 预览，再执行 `toprail uninstall`。

</details>

## 八个智能体，各自能做什么？

![从左到右：Claude Code、Codex、OpenCode、Gemini CLI、Antigravity、WorkBuddy、Cursor 和 Kiro](docs/media/agents.jpg)

| 智能体 | 进度与交互 |
| :--- | :--- |
| **Claude Code** | 查看工具、子智能体、上下文和缓存倒计时。可允许一次、始终允许或拒绝。 |
| **Codex** | 跟踪工具、模型和当前轮次。允许或拒绝工具请求。 |
| **Antigravity** | 跟踪会话和子智能体，分别查看 Gemini 与 Claude 配额，一键跳到工作区。 |
| **OpenCode** | 实时查看工具活动，处理权限审批和结构化问答。 |
| **Gemini CLI** | 查看模型轮次和工具调用。在执行前允许或拒绝，并附上理由。 |
| **WorkBuddy** | 查看每月与赠送/额外额度、重置倒计时与最近会话，一键回到工作区。 |
| **Cursor** | 跟踪套餐额度窗口、用量统计与近期工作区会话。 |
| **Kiro** | 监控 Kiro 智能体状态、积分额度与近期会话。 |

<details>
<summary>接入方式、会话来源与恢复命令</summary>

八个适配器均实现 [`AgentAdapter`](crates/toprail-adapters)，没有硬编码的主智能体。Toprail 自动按活跃度与已接入状态优先展示有用智能体，并用 SQLite FTS5 为本地会话建立全文索引。

- **Claude Code**：读取 `~/.claude/settings.json` 中的 Hook 和 `statusLine` 配置，使用 `PermissionRequest` / `PreToolUse` 处理审批。会话来自 `~/.claude/projects/**/*.jsonl`。恢复命令：`claude --resume <id>`。
- **Codex**：通过 `~/.codex/hooks.json` 接入；从 `~/.codex/sessions/**/rollout-*.jsonl` 中读取 `token_count` 和 `rate_limits`。恢复命令：`codex resume <id>`。
- **Antigravity**：监听 `~/.gemini/antigravity/brain/**/transcript.jsonl`，识别子智能体。会话恢复是工作区跳转，不代替工具审批。
- **OpenCode**：对接本地 HTTP 服务的 `/global/event`、`/permission`、`/question`，会话与 Token 统计来自 `opencode.db`。恢复命令：`opencode -s <id>`。
- **Gemini CLI**：通过 `~/.gemini/settings.json` 中的 `BeforeTool`、`AfterTool`、`BeforeModel` 接入，记录来自 `~/.gemini/tmp/*/chats/session-*.json`。恢复命令：`gemini --resume <id>`。
- **WorkBuddy、Cursor 与 Kiro**：通过只读本地配额与会话读取器（并兼容 `~/.config/magpie/quotas.json` 回退）呈现套餐额度、重置倒计时与最近会话，不读取系统钥匙串。

</details>

## 任务中心：哪些任务还在跑，哪些需要回看？

打开 **工作台 → 任务中心**，按项目查看进行中的会话。把当前任务固定到岛上，或在收起的岛体上滚动切换。终端仍在运行时可以直接切回；要继续之前的工作，在「历史会话」里按关键词、项目或智能体查找并恢复支持的会话。

多个任务同时结束时，打开 **待回看**。每次观察到的完成或错误各占一条，展开查看不会将它移走。点「标记处理」才归档，点「已处理」可找回最近 30 天内最多 100 条记录，也能移回待回看。

- 报告只整理本地事件，不调用模型，不额外消耗 Token。工具次数统计观察到的调用，最近输出不代表整个任务的总消耗。独立的 `activity.db` 不保存对话正文或命令参数。
- 按住工作台顶部标题或空白区域可移动窗口。按钮和输入框仍可正常操作。
- 在「设置 → 岛体中间文字」中选择项目、模型、会话时长、最近速度、智能切换或状态。可自定义四种普通状态，清空恢复默认。审批、提问、错误和完成提示始终优先。

## 用量分析：额度还能用多久？哪个模型更快？

打开 **工作台 → 用量分析**，按模型、智能体或项目查看开销。点顶部费用或 Token 展开趋势和缓存明细，点模型行查看逐次请求、分时速度和首字等待估计。从费用小组件进入时，保留所选智能体和时间范围。

悬浮时，拉伸胶囊可看到两个额度周期；贴顶或位于刘海处时保留智能体和状态图标。点任一额度环查看对应套餐周期的剩余额度、重置时间和预测。

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/hover-zh-CN.jpg">
  <img src="docs/media/hover-zh-CN.webp" width="100%" alt="Codex 图标和思考中的三个圆点展开成单行状态，左侧 5h 剩 72%，右侧 7d 剩 46%。">
</picture>

<details>
<summary>额度预测、费用和热力图怎么算？</summary>

- **额度预测**按当前套餐周期计算，不随历史筛选变化。同一周期至少需要 3 个不同用量值，累计变化达到 1 个百分点，并覆盖至少 10 分钟（周额度为 1 小时），才会按近期消耗速度估算。重置、用量回退或数据过期后会重新采样。
- **用量和费用**按本地会话最后更新时间统计。今天从本地零点开始，7 天和 30 天为滚动窗口，首尾可能不是完整日期。美元金额为估算值，**不是订阅账单**。缺少价格时标记为部分统计，「—」表示缺少对应数据。
- **速度**按请求结束时间统计。热力图覆盖最近 26 周，也包含有输出但缺少计时的请求；这些请求不参与均速计算。

</details>

![配额卡显示 Codex 的 5 小时和 7 天剩余额度，费用卡按时间段估算开销，会话卡可恢复上次的任务](docs/media/usage-zh-CN.jpg)

### 按模型对比 Token 速度

在工作台打开「用量分析 → Token 速度」，选择今天、近 7 天或近 30 天，比较各模型的加权均速、中位数和 P90。点开一个模型，可以查看最近 24 次请求的输出量和耗时。

![工作台的 Token 速度页：近 7 天共 109 次请求，加权均速约 73.4 tok/s。下方按模型列出请求数、均速、中位数和 P90。](docs/media/speed-zh-CN.jpg)

同一个模型，为什么有两个速度？以片中 `gpt-5.4` 的 41 次请求为例：

- **仅生成**：从估算的首个输出开始计时，约 **70.3 tok/s**。
- **含等待**：从发出请求开始计时，约 **64.5 tok/s**。

<details>
<summary>速度怎么算？哪些请求会计入？</summary>

加权均速是总输出 token 数除以总耗时（秒）。两种计时方式分别统计，样本数可能不同。

速度根据 **Codex 和 Claude Code 本地日志**中的时间及输出量估算，不需要代理。只统计输出至少 200 个 token、有效耗时不超过 10 分钟的请求，排除缺少计时依据和异常的记录。速度统计按需读取，缓存在内存中，返回的速度报告不含对话正文或文件路径。用量概览、速度、热力图及展开的费用小组件按需读取对应统计；单独打开配额页不会触发速度扫描。

</details>

## 11 个小组件，按你的习惯排

贴在屏幕顶部，或悬浮在手边。只打开常用的组件，拖动即可排序。隐藏组件时，对应的后台轮询会暂停。

![11 个可调顺序的小组件，包括智能体、配额与费用、会话、Git、专注、系统、端口、Docker、翻译、快捷启动与剪贴板](docs/media/widgets-zh-CN.jpg)

<details>
<summary>对比六种主题：同一个工作台，六种外观</summary>

![同一个 Token 速度页。上排从左到右为雾面玻璃、浅色毛玻璃、纯黑流光；下排为冰雾玻璃、曜石黑、透明。](docs/media/themes-zh-CN.jpg)

「雾面玻璃」保留经典通透效果，「冰雾玻璃」采用冰蓝柔雾质感，「曜石黑」采用深色切面和暖金色控件。胶囊默认跟随面板，也可单独设置。开启系统的「减弱动态效果」后，胶囊直接切换尺寸。

</details>

<details>
<summary>展开查看全部组件、功能与配置 ID</summary>

| 组件与 ID | 用途 |
| :--- | :--- |
| 智能体与审批<br>`agent_status` | 活跃工具、子智能体、上下文、缓存倒计时与审批 |
| 配额与费用<br>`usage_cost` | 查看重置时间、额度预测、Token、均速和费用估算 |
| 会话历史<br>`session_history` | 跨智能体搜索、筛选、定位与恢复 |
| Git 状态<br>`git_status` | 跟随活跃项目，查看分支、提交差异和改动文件 |
| 专注计时器<br>`focus_timer` | 秒表、倒计时、番茄钟与桌面提醒 |
| 系统监控<br>`system_stats` | CPU、内存和物理网卡吞吐 |
| 端口监控<br>`port_monitor` | 查看监听进程，打开 `localhost`，确认后终止进程 |
| Docker<br>`docker` | 查看、启动、停止或重启容器，兼容 Podman、OrbStack 和 Colima |
| 开发者翻译<br>`translator` | 翻译选区、输入内容与截图识别的文字 |
| 快捷启动<br>`quick_launch` | 8 个自定义入口，直达终端、编辑器、链接或当前项目目录 |
| 剪贴板<br>`clipboard` | 默认关闭；在内存中保存最近 30 项，可搜索、置顶、暂停和清空 |

</details>

## 全局快捷键

| 功能 | macOS | Windows / Linux |
| :--- | :--- | :--- |
| 打开或收起命令面板 | `⇧⌘K` | `Ctrl+Shift+K` |
| 打开翻译并聚焦输入框 | `⌥A` | `Alt+A` |
| 翻译选中文字 | `⌥D` | `Alt+D` |
| 截图识别并翻译 | `⌥S` | `Alt+S` |

快捷键可在设置里单独修改或关闭。截图识别使用 macOS 的 Apple Vision 或 Windows 的 `Windows.Media.Ocr`。翻译可选 FreeInstant、本地 Ollama、自带密钥的服务或本地 CLI。

## 隐私与安全设计

Toprail 无需账号，不收集使用分析。会话索引保存在本机。剪贴板默认关闭，开启后也只存于内存。检查更新和使用在线翻译会访问相应服务；需要离线翻译时可选本地 Ollama 或 CLI。

<details>
<summary>查看本地通信、数据保护与更新机制</summary>

- 不读取第三方钥匙串、浏览器 Cookie 或 IDE `state.vscdb` 中的 OAuth 令牌。
- Hook 服务只监听 `127.0.0.1` 的随机端口。`runtime.json` 记录本地凭据；服务检查 `Host` 和 `Origin`，并使用常量时间比较验证 Bearer 令牌。
- 剪贴板遵循系统的敏感内容标记，`SecretScrubber` 过滤常见密钥与令牌格式。桌面端未运行时，`toprail-hook` 直接退出，避免阻塞智能体。
- 内置更新器从 Releases 获取安装包，按 `SHA256SUMS.txt` 校验。检测到新版本时支持弹窗提醒（立即更新 / 稍后再看 / 忽略此版本），也可在「关于」页面随时手动检查与设置。

详见 [安全模型与漏洞报告](SECURITY.md)。

</details>

## 从源码构建

需要 Rust 1.80+、Node.js 22.6+ 和 [Tauri v2 平台依赖](CONTRIBUTING.md#1-local-development-setup)。在仓库根目录执行：

```bash
cd apps/desktop
npm ci
npm run tauri dev
```

退出开发模式后，在 `apps/desktop` 中运行 `npm run tauri build` 构建安装包。要单独构建 CLI，在仓库根目录运行 `cargo build --release --package toprail-hook-cli`。

<details>
<summary>架构、平台适配与多语言</summary>

### 架构一览

| 目录 | 职责 |
| :--- | :--- |
| [`apps/desktop`](apps/desktop) | React 19、TypeScript、Vite、Tailwind CSS v4，负责胶囊和命令面板 |
| [`toprail-core`](crates/toprail-core) | 共享类型、智能体聚合、FTS5 索引、LiteLLM 定价、敏感内容过滤 |
| [`toprail-adapters`](crates/toprail-adapters) | 各智能体的事件、配额与会话接口 |
| [`toprail-server`](crates/toprail-server) | 本地 Axum HTTP 服务与审批转发 |
| [`toprail-hook-cli`](crates/toprail-hook-cli) | `toprail` 和 `toprail-hook` 两个命令行程序 |
| [`toprail-widgets`](crates/toprail-widgets) | Git、监控、计时、剪贴板与翻译等数据源 |
| [`toprail-platform`](crates/toprail-platform) | 原生窗口、合成、托盘与 OCR |
| [`toprail-tauri`](crates/toprail-tauri) | Tauri v2 桌面外壳、快捷键、开机自启与 IPC |

**macOS** 用 `NSPanel` 与 `NSVisualEffectView` 适配刘海、多显示器及缩放。**Windows 11** 用 DirectComposition 渲染圆角亚克力效果。**Linux** 支持 Wayland 的 `gtk-layer-shell` 和 X11 的 EWMH；Ubuntu / GNOME Wayland 有 XWayland 时，Toprail 默认优先使用 X11；如果没有可用的顶部定位协议，请从托盘打开命令面板。可在「Hook 诊断 → 系统悬浮窗后端」核对实际后端。

### 多语言支持

内置 English、简体中文、繁體中文、日本語、한국어、Deutsch、Français、Español、Português 和 Русский。在根目录运行 `node scripts/check-i18n.ts --require-all`，检查翻译键与变量占位符。

</details>

[贡献指南](CONTRIBUTING.md) · [更新日志](CHANGELOG.md) · [安全政策](SECURITY.md) · [MIT 协议](LICENSE) · [CuO-kokomi/toprail](https://github.com/CuO-kokomi/toprail)
