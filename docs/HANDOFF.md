# Toprail 项目交接文档（Handoff Guide）

更新：2026-12-30 · 版本：v1.4.2 · [代码](https://github.com/CuO-kokomi/toprail) · [发布](https://github.com/CuO-kokomi/toprail/releases) · [CI](https://github.com/CuO-kokomi/toprail/actions)

## 1. 版本和验证

- Rust 工作区七个 crate，Tauri v2 + React 19。安装包由标签构建；本地只存放 Mac DMG。Windows x64、Linux amd64/arm64 从 GitHub Releases 下载。版本是否已发布及 CI 结果以对应标签和提交为准。
- 切勿使用旧的 dist-windows 产物。恢复缓存后如遇构建脚本执行权限错误，先确认 target 是 Cargo 产物目录，再清理缓存并重建，不要批量给文件添加执行权限。
- 10 种语言、740 条文案。UI 测试覆盖任务切换、额度预测、用量与速度统计、时区与热力图、快捷键、胶囊宽度与额度周期、所有主题组合、Hook 诊断分组和本地翻译报错。

## 2. 仓库结构与技术栈

```text
.
├── Cargo.toml                         # Rust Workspace（version = "1.4.2"）
├── crates/
│   ├── toprail-core/                  # 领域模型、AppSettings、状态机、LiteLLM 定价、windowing 几何计算
│   ├── toprail-adapters/              # 8 个 Agent 适配器（含 WorkBuddy、Cursor、Kiro）
│   ├── toprail-server/                # 127.0.0.1 256-bit Bearer Token HTTP/SSE 环回服务与审批代理
│   ├── toprail-hook-cli/              # <5ms 零依赖 Rust Hook CLI（toprail / toprail-hook，始终 fail-open）
│   ├── toprail-widgets/               # Git、系统监控、端口、Docker、计时器、剪贴板、翻译器、快捷启动
│   ├── toprail-platform/              # macOS / Windows / Linux 原生窗口、毛玻璃、托盘、OCR、密钥环
│   └── toprail-tauri/                 # Tauri v2 主壳：IPC 命令、原生右键菜单、后台服务、GitHub 自动更新器
├── apps/desktop/                      # React 19 + TypeScript + Vite + Tailwind CSS v4 + Zustand + Motion + i18next
│   ├── src/components/HudShell.tsx    # 顶部灵动岛核心交互（收起/极简胶囊/拖拽/展开/原生菜单联动）
│   ├── src/views/SettingsView.tsx     # 设置页（含外观、胶囊、快捷键、软件更新卡片）
│   ├── src/views/SessionManagerView.tsx # 任务中心（进行中、待回看、历史会话）
│   ├── src/views/UsageView.tsx        # 用量分析（概览、配额、Token 速度、热力图）
│   ├── src/locales/*.json             # 10 种语言，托盘与工作台入口名称须同步
│   └── src/stores/hudStore.ts         # 前端统一状态库
├── docs/media/                        # 中英文发布片、WebVTT、审批动图与 README 配图
├── packaging/homebrew/                # Homebrew Cask 模板（toprail.rb.tmpl）
└── .github/workflows/
    ├── ci.yml                         # Rust Clippy/Test + 前端检查 + gitleaks + Linux 真实窗口测试
    └── release.yml                    # v* 标签触发五目标 Tauri 打包 + SHA256SUMS + GitHub Release
```

---

## 3. 核心特性

- 任务中心：以 Agent 与会话 ID 联合匹配会话。任务记录和额度采样由 toprail-core/src/activity.rs 写入本地 activity.db，不在该库中保存对话正文和命令参数。写入失败时检查日志；打开数据库失败时回退到内存。
- 用量分析：保留 cost 和 speed 两个旧路由，共用 UsageView。费用按会话最后更新时间统计，速度按请求完成时间统计；今天以本地零点为起点。配额依据实际重置周期，热力图为近 26 周。
- 主题：全局与胶囊默认联动，胶囊可独立选六种材质。主窗口、状态图标和系统模糊通过 appearance.ts 和 ActiveRect 同步。旧 glass 映射到 auto，旧 solid 映射到 pure_black。展开面板始终使用主主题。
- 快捷键：设置中录入的是物理键组合，macOS 显示 Option / Command 等标签。配置文件保留跨平台的注册字符串；不把显示符号写回后端。
- 检测：toprail-core/src/installation.rs 提供可执行文件或应用包检测，配置残留可卸载，历史记录不等于应用仍存在。浏览器预览使用模拟数据，桌面诊断失败应显示错误。
- Linux：GTK 在映射前设置窗口属性，X11 使用真实显示器尺寸和工作区，GNOME + XWayland 优先走 X11；用户显式指定 GDK_BACKEND 时尊重用户选择。查看 Hook 诊断中的系统悬浮窗后端。CI 的 Xvfb 路径不是原生 GNOME Wayland 真机测试。
- 本地翻译：CLI 定位与启动共用子进程 PATH，以便 npm 安装的 Codex 能在 Finder 启动时找到 Node.js。标准错误异步排空，仅分类固定错误码，不回显用户原文。

### GitHub Releases 自动更新器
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
| **Linux** | Wayland `gtk-layer-shell`（Hyprland/Sway/River/Niri/KDE 6）+ X11 EWMH | GNOME 下优先 XWayland；无顶部定位能力时使用托盘面板。 |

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
cd apps/desktop
npm install          # 首次或依赖变更时
npm run tauri dev    # 启动桌面端（前端热更新 + Rust 自动重编）
```

### 6.2 提交前本地检查
```bash
# 在仓库根目录执行
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node scripts/check-i18n.ts --require-all
node --test scripts/check-ui.mjs
npm --prefix apps/desktop run typecheck
npm --prefix apps/desktop run build

# macOS 工作台：安装 Pillow 和 Playwright（含 WebKit）后，检查宽窄侧栏下关闭键的焦点与悬停像素。
python3 scripts/check-mac-workbench.py
```

工作台的原生玻璃遮罩需同时提供 1× 和 2× 位图，与前端 24px 圆角匹配。macOS 的 Rust 测试会实际绘制缩放后的四个角。发版前还需在 1× 实屏复核缩放和重开窗口后的合成边缘。

> **Windows 交叉检查（可选，本机已装 `cargo-xwin` + LLVM）**：
> ```bash
> export PATH="/opt/homebrew/opt/llvm/bin:/opt/homebrew/bin:$HOME/.cargo/bin:$PATH"
> cargo xwin clippy --workspace --target x86_64-pc-windows-msvc -- -D warnings
> ```
> 注意：本机磁盘空间较紧张时，切勿额外设置独立 `CARGO_TARGET_DIR` 复制十几 GB 的构建目录。

### 6.3 发布

1. 同步 Rust、Tauri、npm 版本与锁文件，更新双语 README 和 CHANGELOG。
2. 检查工作区，推送主分支并核对对应提交的 CI。通过后从同一提交创建并推送版本标签。
3. 核对七个安装包、SHA256SUMS.txt、Homebrew Cask 和 Release。Linux 在打包后解出 DEB，用 Xvfb 检查屏幕顶部是否出现实际内容。
4. 仅从 Releases 下载本机需要的 DMG，校验后保存在被忽略的 dist-release/ 中。安装包不进 Git 历史。

后续建议：在实体屏幕上验证多显示器热插拔、GNOME 原生 Wayland、Windows 高 DPI 与 macOS 原生模糊；社区包的 Apple 公证需单独安排。
