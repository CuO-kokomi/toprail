# Toprail 项目交接文档（Handoff Guide）

> **最后更新**：2026-12-22  
> **当前版本**：`v1.1.0`（已正式发布）  
> **GitHub 仓库**：`https://github.com/CuO-kokomi/toprail`（Public，`main` 分支）  
> **正式 Release**：`https://github.com/CuO-kokomi/toprail/releases/tag/v1.1.0`  
> **本地工作区**：`/Users/chen/F/灵动岛/灵动岛out`  
> **只读参考项目**：`/Users/chen/F/灵动岛/灵动岛gpt`（原 macOS SwiftUI 参考实现，**严格只读，绝不修改**）

---

## 1. 当前状态总览

- **版本与发布**：`v1.1.0` 已通过 GitHub Actions 四端流水线完整构建并发布（macOS Apple Silicon `.dmg`、macOS Intel `.dmg`、Windows x64 NSIS `.exe` & `.msi`、Linux `.AppImage` & `.deb`、`SHA256SUMS.txt`、Homebrew Cask `toprail.rb`）。
- **CI 状态**：`main` 分支全部 4 项 CI（`macos-latest`、`windows-latest`、`ubuntu-latest`、`gitleaks` 密钥扫描）全绿。
- **多语言**：内置 10 国语言（`en`, `zh-CN`, `zh-TW`, `ja`, `ko`, `de`, `fr`, `es`, `pt-BR`, `ru`），495 条文案 100% 对齐，受 `scripts/check-i18n.ts --require-all` 门禁保护。
- **磁盘清理**：已清理 `target/`、`dist-release/`、`apps/desktop/dist/`，释放约 20 GB 本地磁盘空间。

---

## 2. 仓库结构与技术栈

```text
.
├── Cargo.toml                         # Rust Workspace（version = "1.1.0"）
├── crates/
│   ├── toprail-core/                  # 领域模型、AppSettings、状态机、LiteLLM 定价、windowing 几何计算
│   ├── toprail-adapters/              # 5 个平等一等公民 Agent 适配器（Claude/Codex/OpenCode/Gemini/Antigravity）
│   ├── toprail-server/                # 127.0.0.1 256-bit Bearer Token HTTP/SSE 环回服务与审批代理
│   ├── toprail-hook-cli/              # <5ms 零依赖 Rust Hook CLI（toprail / toprail-hook，始终 fail-open）
│   ├── toprail-widgets/               # Git、系统监控、端口、Docker、计时器、剪贴板、翻译器、快捷启动
│   ├── toprail-platform/              # macOS / Windows / Linux 原生窗口、毛玻璃、托盘、OCR、密钥环
│   └── toprail-tauri/                 # Tauri v2 主壳：IPC 命令、原生右键菜单、后台服务、GitHub 自动更新器
├── apps/desktop/                      # React 19 + TypeScript + Vite + Tailwind CSS v4 + Zustand + Motion + i18next
│   ├── src/components/HudShell.tsx    # 顶部灵动岛核心交互（收起/极简胶囊/拖拽/展开/原生菜单联动）
│   ├── src/views/SettingsView.tsx     # 设置页（含外观、胶囊、快捷键、软件更新卡片）
│   ├── src/locales/*.json             # 10 国语言包（495 keys）
│   └── src/stores/hudStore.ts         # 前端统一状态库
├── docs/media/                        # 中英文发布片、WebVTT、审批动图与 README 配图
├── packaging/homebrew/                # Homebrew Cask 模板（toprail.rb.tmpl）
└── .github/workflows/
    ├── ci.yml                         # 三端 Rust Clippy/Test + 前端检查 + gitleaks
    └── release.yml                    # v* 标签触发四端 Tauri 打包 + SHA256SUMS + GitHub Release
```

---

## 3. 核心特性与关键设计（含 v1.1 新增）

### 3.1 灵动岛 HUD 交互与视觉
- **极简双图标胶囊（v1.1 默认开启）**：`compact_collapsed_pill = true`。静息时收缩为 `78px` 小胶囊（仅保留左耳 Agent + 额度环、右耳语义状态图标）；状态/工具变化或待审批时弹性横向拉开至 `260px` 展示状态文字，停留 `2.4s` 后自动缩回。**物理刘海屏贴顶时自动避让**，不会隐藏在刘海后方。
- **收起态背景材质可配**：`collapsed_glass_style: Auto | Glass | Solid`（默认 `Auto`：Windows 默认毛玻璃、macOS 默认纯黑；可在设置与右键菜单随时切换）。
- **悬浮胶囊自由拖拽**：`placement == floating_top` 时支持拖拽任意定位（持久化 `floating_offset_x` / `floating_offset_y`）；悬停展开缓冲 `100ms`（单击立刻展开，按下即锁住不展开），展开面板顶部居中亦提供拖拽横条；右键菜单提供「重置胶囊位置」。
- **整理后的原生右键菜单**：
  - 核心面板（会话历史 / 用量与费用 / 翻译 / Hook 诊断 / 设置）
  - **外观 ▶**（玻璃质感主题 ▶ / 收起态胶囊背景 ▶ / 收起态顶部圆角）
  - **胶囊与位置 ▶**（贴顶 / 悬浮 / 极简双图标胶囊 / 状态变更探出提醒 / 重置胶囊位置）
  - 锁定展开（已修复 `EVENT_HUD_MENU_CLOSED` 与 `toggle_lock` 的竞态收起问题）
  - 语言 ▶
  - 检查更新 / **关于 Toprail ▶**（版本号 + GitHub 主页 + Releases）/ 退出 Toprail

### 3.2 5 大平等 AI 编程智能体
- `Claude Code`、`Codex CLI`、`OpenCode`、`Gemini CLI`、`Antigravity` 全部基于统一 `AgentAdapter` trait，核心与 UI 不硬编码默认主 Agent。
- **Antigravity 状态识别（v1.1 修复）**：`crates/toprail-adapters/src/antigravity.rs` 解析 `transcript.jsonl` 末尾真实步骤，区分 `RunningTool` / `Thinking` / `Error` / `WaitingUser`（3 分钟无操作自动衰减为 `Idle`）/ `Idle`。

### 3.3 零密钥 GitHub Releases 自动更新器（v1.1 新增）
- 实现位于 `crates/toprail-tauri/src/updater.rs` + `runtime.rs` 后台循环。
- 启动 8 秒后 + 每 6 小时请求 `https://api.github.com/repos/CuO-kokomi/toprail/releases/latest`，自动匹配当前平台安装包（macOS `aarch64/x64 .dmg`、Windows `x64-setup.exe`、Linux `.AppImage/.deb`）。
- 流式下载并实时推送进度事件 `toprail://update-status`，下载完成后自动拉取 `SHA256SUMS.txt` 校验完整性。
- **原地安装与重启**：
  - macOS `.app` 正式包：静默挂载 `.dmg` → 分离 shell 脚本等待进程退出 → `ditto` 原子替换 `.app` → 卸载并重新 `open` 启动；`tauri dev` 开发态下仅打开 `.dmg`。
  - Windows：以 `/S` 静默启动 NSIS 安装程序并优雅退出旧进程。
- 设置项：`auto_check_updates`（默认 `true`）、`auto_install_updates`（默认 `false`）。

---

## 4. 跨平台原生实现要点

| 平台 | 窗口与毛玻璃 | 关键注意事项 |
| :--- | :--- | :--- |
| **macOS** | 贴顶 `NSPanel`（`NSStatusWindowLevel`）+ `NSVisualEffectView` | 显示器切换或 `2x <-> 1x` 缩放变化时必须重建 `NSVisualEffectView`（规避 AppKit `CABackdropLayer` 缩放缓存 bug）；动态读取 `NSScreen::auxiliaryTopLeftArea/RightArea` 适配物理刘海；本地 Apple Vision OCR（`⌥S`）。 |
| **Windows 11** | 固定全包络 `WS_EX_LAYERED \| WS_EX_TRANSPARENT` + DirectComposition GPU 圆角亚克力 | 零逐帧 `SetWindowPos` 闪烁；启动时启用 `uxtheme.dll` `ForceDark` 原生深色右键/托盘菜单；本地 `Windows.Media.Ocr`（`Alt+S`）。 |
| **Linux** | Wayland `gtk-layer-shell`（Hyprland/Sway/River/Niri/KDE 6）+ X11 EWMH | GNOME Shell (Mutter) Wayland 自动回退为托盘弹窗 + 全局快捷键面板。 |

---

## 5. 安全与隐私红线（不可破坏）

1. **绝不读取第三方敏感凭证**：禁止访问第三方应用 Keychain、浏览器 Cookie 或 IDE `state.vscdb` OAuth Token（CI 强制 `gitleaks` 扫描）。
2. **环回鉴权**：本地 HTTP/SSE 服务仅监听 `127.0.0.1`，使用 `OsRng` 256-bit Bearer Token（`0600` 权限）。
3. **隐私优先剪贴板**：`clipboard_opt_in` 默认 `false`，纯内存 30 条环形缓冲，遵循密码管理器隐匿标记并经过 `SecretScrubber` 正则脱敏。
4. **Hook CLI 永远 Fail-Open**：`toprail-hook` 在桌面端未运行时 `<5ms` 内返回 `exit 0`，绝不阻塞任何 Agent。

---

## 6. 日常开发、验证与发版手册

### 6.1 本地开发
```bash
cd /Users/chen/F/灵动岛/灵动岛out/apps/desktop
npm install          # 首次或依赖变更时
npm run tauri dev    # 启动桌面端（前端热更新 + Rust 自动重编）
```

### 6.2 提交前本地检查
```bash
cd /Users/chen/F/灵动岛/灵动岛out
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node scripts/check-i18n.ts --require-all
cd apps/desktop && npm run typecheck && npm run build
```

> **Windows 交叉检查（可选，本机已装 `cargo-xwin` + LLVM）**：
> ```bash
> export PATH="/opt/homebrew/opt/llvm/bin:/opt/homebrew/bin:$HOME/.cargo/bin:$PATH"
> cargo xwin clippy --workspace --target x86_64-pc-windows-msvc -- -D warnings
> ```
> 注意：本机磁盘空间较紧张时，切勿额外设置独立 `CARGO_TARGET_DIR` 复制十几 GB 的构建目录。

### 6.3 发布新版本（如 `v1.2.0`）
1. 同步更新版本号：`Cargo.toml`、`crates/toprail-tauri/tauri.conf.json`、`apps/desktop/package.json`、`CHANGELOG.md`、`README.md`、`README.zh-CN.md`（及前端回退版本常量）。
2. 推送 `main` 并确认 CI 全绿。
3. 打标签并推送，GitHub Actions（`.github/workflows/release.yml`）会自动完成四端打包、生成 `SHA256SUMS.txt` 与 `toprail.rb` 并发布 GitHub Release：
   ```bash
   git tag -a v1.2.0 -m "Toprail v1.2.0"
   git push origin v1.2.0
   ```

---

## 7. 后续迭代建议（v1.2 方向）

1. **实测自动更新闭环**：安装 `v1.1.0` 正式包后，在后续发 `v1.2.0` 时验证右键「检查更新 → 下载校验 → 原子替换重启」全链路体验。
2. **代码签名与公证（可选）**：若后续购置 Apple Developer 证书或 Windows 代码签名证书，可在 GitHub Secrets 配置并在 `release.yml` 中按非空条件透传，消除首次打开的 Gatekeeper / SmartScreen 提示。
3. **更多 Agent 适配器**：在 `crates/toprail-adapters` 中按统一 `AgentAdapter` trait 扩展 Cursor / Windsurf / Aider / Continue 等。
4. **更新双语发布素材**：中英文 README 分别引用 `docs/media/toprail-zh-CN.mp4` 与 `docs/media/toprail-en.mp4`，配套同名 WebVTT 和各自的头图、动图及静态回退图。更新时同步检查两种语言、审批动作和片尾仓库名 `CuO-kokomi/toprail`。
