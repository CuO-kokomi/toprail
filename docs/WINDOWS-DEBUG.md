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
| `crates/toprail-platform/src/windows.rs` | Win32 窗口：固定全包络 HUD、动态 `WS_EX_TRANSPARENT` 穿透、`WS_POPUP`/`WM_NCACTIVATE` 子类化、~83Hz 悬停、原生深色菜单、剪贴板、OCR、PID |
| `crates/toprail-platform/src/windows_backdrop.rs` | Windows 10/11 DirectComposition（`Windows.UI.Composition` `HostBackdropBrush` + `D2D1GaussianBlur` + `D2D1Saturation` + `CompositionRoundedRectangleGeometry`）任意圆角背后真毛玻璃 |
| `crates/toprail-platform/src/windowing.rs` | 平台无关的窗口 trait / 几何 / hud envelope |
| `crates/toprail-tauri/src/runtime.rs` | 启动时装配窗口、原生右键菜单事件处理 |
| `crates/toprail-tauri/src/commands.rs` | Tauri 命令 + 原生右键菜单构建（`ContextMenuLabels`） |
| `apps/desktop/src/components/HudShell.tsx` | 岛体布局/尺寸/动画、`syncActiveRect` 上报、右键菜单文案 |
| `apps/desktop/src/views/SettingsView.tsx` | 设置 UI（玻璃主题、圆角开关等） |
| `apps/desktop/src/index.css` | 玻璃 token（obsidian/frosted/clear）、rim、阴影 |
| `crates/toprail-core/src/config.rs` | `AppSettings` / `GlassTheme`（serde snake_case） |

## 已经做过的关键修复（不要回退）
1. **固定全包络 HUD + DirectComposition 任意圆角真毛玻璃（P0 + P1，对齐 macOS `NSWindow` + `NSVisualEffectView`）**：
   - 旧版每帧 `SetWindowPos` 缩放大窗口会导致 WebView2 DXGI swapchain 反复重建、黑块闪烁、展开时卡片偏左裁切、以及外阴影在窗口四角被硬切。
   - 现在 HUD HWND 固定为全包络尺寸（`compute_envelope_hud_bounds`，2560×1440 / 125% 下固定 `2210×495`），展开/收起期间 **0 次 `SetWindowPos`**，由 ~83Hz 命中检测动态切换 `WS_EX_TRANSPARENT`（不触发 `SWP_FRAMECHANGED`），外层 CSS `box-shadow` 自然扩散无硬切。
   - 真·任意圆角背后毛玻璃由独立的点击穿透 `WS_EX_NOREDIRECTIONBITMAP` 兄弟窗口（`windows_backdrop.rs`）钉在 HUD 正下方（`SetWindowPos(backdrop, hud, ...)`），通过 `ACCENT_ENABLE_HOSTBACKDROP (5)` + `Compositor::CreateHostBackdropBrush()` + D2D1 `GaussianBlur` + `Saturation` + `CompositionRoundedRectangleGeometry` 裁剪至精确 17px/24px/平顶轮廓，每帧仅写 6 个浮点属性（~0.02ms，120Hz 零卡顿）。
   - `App.tsx` 对 Windows 也开启 `usesNativeVibrancy`（非 `clear` 主题），HUD 与 Overlay 共享真模糊通路。
2. **彻底根治右键菜单/聚焦后的 28px 顶部白条与系统关闭 X**：
   - `strip_native_caption` 将 HUD 转为纯 `WS_POPUP`（移除 `WS_CAPTION|WS_SYSMENU|WS_THICKFRAME|WS_MINIMIZEBOX|WS_MAXIMIZEBOX`），并安装轻量 WndProc 子类拦截 `WM_NCCALCSIZE`/`WM_NCPAINT`/`WM_NCACTIVATE`（返回 0/0/1）。
   - 否则在 `popup_menu` 调用 `SetForegroundWindow` 或点击输入框激活 HUD 时，Win11 DWM / `tao` 会在 `y = 0..28` 画一条半透明白色伪标题栏。
3. **Overlay 窗口（设置 / 翻译 / 费用 / 会话）升级为与灵动岛同源的 DirectComposition 24px 圆角液态玻璃 + 防卡死修复**：
   - `Toprail Palette` 同样改用独立的 `WindowsBackdropHost`（DirectComposition `HostBackdropBrush` + `D2D1GaussianBlur` + `D2D1Saturation` + `24px` 圆角），通过 WndProc 子类实时同步 `WM_WINDOWPOSCHANGED` / `WM_SHOWWINDOW`，玻璃质感、饱和度与圆角与灵动岛 100% 一致，且不受 Windows 浅色模式发白影响。
   - 根治弹出面板卡死：移除 `activate_and_focus_window` 中可能引发跨进程输入队列死锁的 `AttachThreadInput`；消除 `OverlayShell.tsx` 标题栏同时挂 `data-tauri-drag-region` 与 `startDragging()` 的重复拖拽触发；将 `search_sessions`、`get_doctor_report` 及 `update_app_settings` 的磁盘/剪贴板 I/O 移入阻塞池线程；HUD 悬停检测在 Overlay 位于其上方时主动让出穿透，避免重叠区抢点击。
4. **原生 Win11 深色右键菜单（P2）**：
   - 进程启动早期调用 `uxtheme.dll` 序号 `135` (`SetPreferredAppMode(ForceDark = 2)`) + `136` (`FlushMenuThemes`)，HUD 右键菜单与系统托盘右键菜单均以 Win11 原生深色圆角样式渲染。
5. **原生右键菜单不能触发收起**：菜单盖住光标会让 WebView 收到 mouseleave，而主线程阻塞在
   `popup_menu` 里无法同步状态；HUD 在 `nativeMenuOpenRef` 为真时忽略 hover 退出，后端在 `popup_menu` 返回后 emit
   `toprail://hud-menu-closed`，前端再按真实光标位置恢复 hover/收起。
6. **P3 交互打磨与实测修复**：
   - 修复光标已在 HUD 内启动时的 sticky `cursor_inside` 卡死（引入 `frontend_synced`，前端首次 `update_active_rect` 时若光标在岛内立即补发 hover-enter）；轮询由 30Hz 提升至 ~83Hz（12ms）。
   - `Alt+D` 划词翻译改为先按 `Ctrl` 再松 `Alt`（避免目标应用把单独的 Alt keyup 当成菜单栏激活），同时在 `SELECTION_CAPTURE_IN_FLIGHT` 期间把剪贴板标记为 `is_transient: true` 防止污染剪贴板历史，并放到阻塞池线程执行不阻塞 Win32 消息循环。
   - `[data-platform="windows"]` 字体栈显式加入 `"Segoe UI Variable", "Segoe UI", "Microsoft YaHei UI"`，125%/150% DPI 下中英文清晰无裁切。
7. **内容切换必须跟 `expanded` 同步**：不要把展开/收起内容放在带 exit 延迟的 `AnimatePresence` 里，
   否则收缩时展开态内容会被挤在窄岛体里（commit `d773316`）。
8. **悬停不能抢键盘焦点** & **隐藏窗口不能抢前台**：`wantsKeyboard` 只含真实输入态，`overlay` 与 `hud` 均配置 `"focus": false`。
9. **macOS 贴顶缝**：NSVisualEffectView 不得内缩 0.5pt。

## 本机复现环境（2026-12，Windows 原生）
- Windows 11 Home China，build **26300**（UBR 9974），WebView2 常青版
- 单显示器 2560×1440 物理，**125%** 缩放（逻辑 2048×1152）
- 代码基线：`7224c85` + P0–P3 Windows 原生体验打磨

### 复现/验证记录（2026-12-13 Win11 build 26300 / 125% 真机实测）
| 项目 | 实测结论 |
| --- | --- |
| P0 任意圆角背后真毛玻璃 | DirectComposition `HostBackdropBrush` + `ACCENT_ENABLE_HOSTBACKDROP(5)` + `D2D1GaussianBlur` + `D2D1Saturation` + `CompositionRoundedRectangleGeometry` 实测生效：24px 圆角、软外阴影、Obsidian / Frosted / Clear 三主题均像素级对齐，无 8px 限制与方角外溢 |
| P0 Overlay 原生 Acrylic 与 Clear 可读性 | `Toprail Palette` 启用 `DWMSBT_TRANSIENTWINDOW` + `DWMWCP_ROUND`，Windows 侧匹配 `8px` CSS 圆角消除双角错位；浅色 Windows 主题下三档深色底衬文字清晰可读 |
| P1 展开/收起卡顿、黑块闪烁、偏左裁切 | 固定全包络 HUD (`2210×495`) + 15 帧连续展开/收起采样确认 **0 次 HWND resize**，彻底消除 WebView2 swapchain 黑闪与错位 |
| 右键/激活后顶部 28px 白条 | `WS_POPUP` + `WM_NCCALCSIZE`/`WM_NCPAINT`/`WM_NCACTIVATE` 子类化实测根治，菜单打开中与关闭后均为 0 瑕疵 |
| P2 原生深色右键菜单 | `uxtheme.dll` 135 (`ForceDark`) + 136 (`FlushMenuThemes`) 实测生效：Win11 原生深色圆角菜单 |
| P3 `Alt+A` / `Alt+D` / `Alt+S` | `Alt+A` 即时聚焦输入框无需点击，`Esc` 干净关闭；`Alt+D` 实测抓取 `"Hello Toprail 灵动岛"` 自动译为 `"Hello Toprail Dynamic Island"` 且原剪贴板 (`PRESERVED_CLIP_999 🚀 中文保留`) 完好保留且未污染历史；`Alt+S` 125% DPI 全屏准星对齐无黑框闪烁，`Windows.Media.Ocr` (`zh-Hans-CN`) ~370ms 识别中英混排，`Esc` 正常取消 |
| P3 剪贴板中英/Emoji & 字体 | Win32 `CF_UNICODETEXT` 实测中文 + 日文 + Emoji 零乱码零闪窗；`Segoe UI Variable` + `Microsoft YaHei UI` 在 125% DPI 下清晰无裁切 |
| 多显示器 / 混合 DPI | 本机单屏无法实测；`compute_envelope_hud_bounds`、`set_placement`、`reposition_hud_window` 与 `WindowsBackdropHost` 均按 HWND 所在显示器 metrics 同步 |

### 仍未验证 / 已知瑕疵
- **多显示器 + 混合 DPI**：本机为单屏（2560×1440 / 125%），外接异构 DPI 副屏仍待双屏真机复测。

## 当前待办（由用户/主会话补充具体现象）
- [x] P0：DirectComposition 任意圆角背后真毛玻璃 + Overlay 原生 Acrylic 与 Clear 可读性
- [x] P1：固定全包络 HUD 消除展开/收起卡顿、黑块闪烁与外阴影硬切
- [x] P2：Win11 原生深色右键菜单 + 根治激活后 28px 顶部白条
- [x] P3：启动悬停 sticky 修复、~83Hz 悬停、`Alt+A`/`Alt+D`/`Alt+S`、中英/Emoji 剪贴板、字体与托盘实测
- [ ] 接显示器、切分辨率、混合 DPI 下位置与毛玻璃是否正确（代码已改，待双屏实测）

## Windows 测试注意
- 服务器测试里提前关闭的连接在 Windows 上表现为 `WSAECONNABORTED`
  （`ErrorKind::ConnectionAborted`），不是 `ConnectionReset`。
- 413 用例只发送声明的 `Content-Length`：真实发送超大 body 会和服务器提前关闭竞争，
  Windows 在有未读数据时用 RST 关闭连接，可能把 413 响应一起丢掉。
- `findstr` / `sort` / `more` 等行式工具会把 LF-only 输入当空输入或改写成 CRLF；
  需要字节级透传时用 PowerShell 的 `[Console]::OpenStandardInput()` 原始流拷贝。
- `cmd /C` 的命令串必须用 `raw_arg` 传入；`args(["/C", cmd])` 会给引号加反斜杠转义，
  而 cmd.exe 不认反斜杠转义，带引号的透传命令会解析失败。


## 调试建议
- 确认用户系统版本：`[Environment]::OSVersion.Version`（Win11 22H2 = build 22621+）。
- 记录 `GetWindowLongPtrW(hwnd, GWL_STYLE/GWL_EXSTYLE)` 与 `DwmSetWindowAttribute` 的返回码；
  对 backdrop 设置失败要打日志。
- 用 WinSpy++ / Spy++ 看窗口实际类名、样式、扩展样式、客户区尺寸。
- 截图对比时注意 Windows 缩放（125%/150%）与截图缩放比例，别把 182 逻辑像素误判成 45。
- 任何针对 Windows 的改动请保持 `#[cfg(windows)]` 隔离，不要影响 macOS/Linux 路径。
