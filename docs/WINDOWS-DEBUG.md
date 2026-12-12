# Toprail Windows 原生调试交接（WINDOWS-DEBUG）

> 给 Windows 机器上的 Claude Code / 开发者。本文件随仓库分发（`docs/WINDOWS-DEBUG.md`）。
> 私有远端：https://github.com/CuO-kokomi/toprail （main 分支，macOS 侧主会话推送）
> macOS 侧由主会话维护，两边通过 git 同步。根目录 `CLAUDE.md` 里有构建命令与必须遵守的平台不变量。

## 在 Windows 上开始
```powershell
git clone https://github.com/CuO-kokomi/toprail.git
cd toprail
npm --prefix apps/desktop install
cd apps\desktop; npm run tauri dev
```
拉取 macOS 侧的新提交：`git pull --rebase`。推送前先跑门禁（见下）。

## 为什么要在 Windows 原生调
当前 Windows 版是 macOS 上 `cargo xwin` 交叉编译的，无法看到真实 Win11 渲染、无法实测 DWM/DPI 行为，
每次只能「改代码 → 交叉打包 → 用户装 → 截图 → 再改」。Windows 原生跑 `tauri dev` 可以直接看到 HUD、
拿到 Win32 返回码、用 WinSpy/Spy++ 检查窗口样式，迭代快一个数量级。

## Windows 环境准备（一次）
1. **Rust (MSVC)**：rustup 安装 stable，`rustup target add x86_64-pc-windows-msvc`（默认宿主即是）。
2. **Visual Studio Build Tools**：安装「使用 C++ 的桌面开发」工作负载（MSVC + Windows SDK）。
3. **Node.js** ≥ 20（仓库用 Node 23 验证过）+ npm。
4. **WebView2 Runtime**（Win11 一般自带；没有则装 Evergreen）。
5. **Claude Code**：在仓库根目录启动。
6. 首次安装前端依赖：`npm --prefix apps/desktop install`。

## 常用命令（Windows 原生，不是 cargo-xwin）
```powershell
# 开发运行（推荐，直接看到 HUD + 控制台日志）
cd apps\desktop
npm run tauri dev

# 只做 release 打包（NSIS 安装包 + 便携产物在 target\release\bundle\nsis）
npm run tauri build -- --bundles nsis
```
日志里会打印 HUD 窗口的 monitor / placement / capability，以及 Windows 侧失败警告，先看这些。

## 提交前必跑的门禁
```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node scripts/check-i18n.ts --require-all
cd apps\desktop; npm run typecheck; npm run build
```
拼写/占位符 i18n 检查必须过（10 个 locale 全量 key 对齐）。

## 代码地图（Windows 相关）
| 文件 | 作用 |
| --- | --- |
| `crates/toprail-platform/src/windows.rs` | Win32 窗口：HUD 紧贴定位、DWM/Acrylic、悬停、剪贴板、OCR、PID |
| `crates/toprail-platform/src/windowing.rs` | 平台无关的窗口 trait / 几何 / hud envelope |
| `crates/toprail-tauri/src/runtime.rs` | 启动时装配窗口、原生右键菜单事件处理 |
| `crates/toprail-tauri/src/commands.rs` | Tauri 命令 + 原生右键菜单构建（`ContextMenuLabels`） |
| `apps/desktop/src/components/HudShell.tsx` | 岛体布局/尺寸/动画、`syncActiveRect` 上报、右键菜单文案 |
| `apps/desktop/src/views/SettingsView.tsx` | 设置 UI（玻璃主题、圆角开关等） |
| `apps/desktop/src/index.css` | 玻璃 token（obsidian/frosted/clear）、rim、阴影 |
| `crates/toprail-core/src/config.rs` | `AppSettings` / `GlassTheme`（serde snake_case） |

## 已经做过的关键修复（不要回退）
1. **HUD 窗口必须紧贴岛体**：`compute_tight_hud_bounds` 按 `ActiveRect` 顶部居中、DPI 缩放；
   绝不能再恢复成 1720×396 的固定大透明窗口——DWM Acrylic 是窗口级效果、无视 `SetWindowRgn`，
   否则展开态整块大窗会被糊成暗色矩形。
2. **前端每帧上报实际 `getBoundingClientRect()`**：窗口跟随 spring 动画；岛体必须有 `shrink-0`
   （flex 子项会被压回容器高度，导致窗口永远长不高、展开被裁）。
3. **DWM frame 处理**：Win11 22H2+ 用 `DWMWA_SYSTEMBACKDROP_TYPE=TRANSIENTWINDOW`（需扩展 frame）；
   Win10/老版本回落 `SetWindowCompositionAttribute` Acrylic（必须把 frame margins 清零）。
4. **去掉系统关闭 X / 白边**：`strip_native_caption` 移除 `WS_CAPTION|WS_SYSMENU` 并 `SWP_FRAMECHANGED`；
   `DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE`。
5. **macOS 贴顶缝**：NSVisualEffectView 不得内缩 0.5pt。
6. 新增 `GlassTheme::Clear`（透明、无原生模糊）与 `flush_collapsed_top_rounded`（收缩态顶部圆角）。
7. **内容切换必须跟 `expanded` 同步**：不要把展开/收起内容放在带 exit 延迟的 `AnimatePresence` 里，
   否则收缩时展开态内容会被挤在窄岛体里（macOS 上已复现并修复，commit `d773316`）。

## 当前待办（由用户/主会话补充具体现象）
- [ ] 毛玻璃是否覆盖完整展开区域、位置是否与岛体像素级一致
- [ ] 展开高度是否完整（曾因 flex shrink 被裁）
- [ ] 右上角 X / 白边 / 顶部缝隙是否彻底消失
- [ ] 接显示器、切分辨率、混合 DPI 下位置与毛玻璃是否正确
- [ ] 展开/收起动画是否流畅（当前逐帧 SetWindowPos，若卡顿需换策略）
- [ ] 透明/Clear 主题观感是否符合预期
- [ ] （待补）其他 Windows 专属问题

## 调试建议
- 确认用户系统版本：`[Environment]::OSVersion.Version`（Win11 22H2 = build 22621+）。
- 记录 `GetWindowLongPtrW(hwnd, GWL_STYLE/GWL_EXSTYLE)` 与 `DwmSetWindowAttribute` 的返回码；
  对 backdrop 设置失败要打日志。
- 用 WinSpy++ / Spy++ 看窗口实际类名、样式、扩展样式、客户区尺寸。
- 截图对比时注意 Windows 缩放（125%/150%）与截图缩放比例，别把 182 逻辑像素误判成 45。
- 任何针对 Windows 的改动请保持 `#[cfg(windows)]` 隔离，不要影响 macOS/Linux 路径。
