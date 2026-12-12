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
1. **HUD 窗口必须紧贴岛体**：`compute_tight_hud_bounds` 按 `ActiveRect` 顶部居中、DPI 缩放。
   未改回 1720×396 的大透明窗口：紧贴几何仍是 hit-test、DPI 与窗口跟随动画的基础。
   补充（2026-12 实测）：`SetWindowCompositionAttribute` 的 accent Acrylic 会被
   `SetWindowRgn` 裁切（圆角/顶部方角都有效），但 DWM system backdrop 对透明 WebView2
   根本不落笔（见第 3 条），所以别把「大窗口 + region」当成 backdrop 的替代方案。
2. **前端每帧上报实际 `getBoundingClientRect()`**：窗口跟随 spring 动画；岛体必须有 `shrink-0`
   （flex 子项会被压回容器高度，导致窗口永远长不高、展开被裁）。
3. **HUD 的毛玻璃走 composition-attribute Acrylic，且必须放在独立的玻璃层上**
   （Win11 build 26300 / 125% 实测）：HUD 是 `WS_EX_LAYERED` 透明 WebView2 窗口，
   `DWMWA_SYSTEMBACKDROP_TYPE=TRANSIENTWINDOW` 返回成功但完全不绘制；为它开启的
   `DwmExtendFrameIntoClientArea(-1)` 会在贴顶边留下 6–7px 的浅色 caption 带。
   `SetWindowCompositionAttribute`（`ACCENT_ENABLE_ACRYLICBLURBEHIND`）能真正合成，
   但**不能直接挂在 HUD 窗口上再配合 `SetWindowRgn` 裁切**：窗口 region 会把 WebView2
   的内容一起裁掉，而前端的圆角（0/17/24px）和 spring 动画是逐帧插值的，原生 region 只会
   跳到目标半径，展开/收起时圆角会突跳、内容被咬掉一块，观感与 macOS 完全不同。
   现在的做法与 macOS 的 `NSVisualEffectView` 对齐：另建一个 click-through 的 `STATIC`
   顶层窗口作为「玻璃层」，钉在 HUD 正下方（同一 topmost 带、按 HUD 的 rect 每帧同步），
   Acrylic 与 `SetWindowRgn`（圆角 + 收缩贴顶方角）都只作用于玻璃层；HUD 本身保持无
   region、无 Acrylic，只渲染 CSS，因此圆角尺寸与动画天然与 macOS 一致。
   `set_dwm_frame_extended` 不再需要 `SWP_FRAMECHANGED`（HUD 从不开扩展 frame）。
4. **去掉系统关闭 X / 白边**：`strip_native_caption` 移除 `WS_CAPTION|WS_SYSMENU` 并 `SWP_FRAMECHANGED`；
   `DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE`。
5. **macOS 贴顶缝**：NSVisualEffectView 不得内缩 0.5pt。
6. 新增 `GlassTheme::Clear`（透明、无原生模糊）与 `flush_collapsed_top_rounded`（收缩态顶部圆角）。
7. **内容切换必须跟 `expanded` 同步**：不要把展开/收起内容放在带 exit 延迟的 `AnimatePresence` 里，
   否则收缩时展开态内容会被挤在窄岛体里（macOS 上已复现并修复，commit `d773316`）。
8. **悬停不能抢键盘焦点**：`wantsKeyboard` 只包含真正需要输入的界面（输入框、内联模式），
   `clipboard_opt_in` 只是后台监听开关，不能让它把普通悬停展开变成 `SetForegroundWindow`。
9. **隐藏窗口不能抢前台**：`overlay` 与 `hud` 一样需要 `"focus": false`，否则启动时
   `center + alwaysOnTop` 的隐藏 overlay 会把前台从用户当前应用抢走。

## 本机复现环境（2026-12，Windows 原生）
- Windows 11 Home China，build **26300**（UBR 9974），WebView2 常青版
- 单显示器 2560×1440 物理，**125%** 缩放（逻辑 2048×1152）
- 代码基线：`9e82709` + 本批 Windows 修复

### 复现/验证记录
| 现象 | 结论 |
| --- | --- |
| 展开态毛玻璃覆盖不全 / 位置错 | 原生 DWM backdrop 在透明 WebView2 上不绘制；改用 accent Acrylic 后覆盖完整 |
| 岛体四角外溢磨砂（CSS 24px vs DWM ~8px） | `SetWindowRgn` 只裁切独立玻璃层；HUD 内容不裁，收缩贴顶态方角正确 |
| 贴顶约 6–7px 浅色条带 | `DwmExtendFrameIntoClientArea(-1)` 的 caption 带；HUD 不再开启扩展 frame |
| 右上角 X / 1px 白边 | `strip_native_caption` + `DWMWA_BORDER_COLOR=NONE` 已覆盖，未见回归 |
| 悬停展开抢走前台键盘焦点 | `clipboard_opt_in` 被算进 `wantsKeyboard`；移除后悬停不再改变前台，点击输入框仍能正常聚焦 |
| 启动时前台被抢 | 隐藏 overlay 缺 `focus:false`；修复后启动前台保持不变 |
| 展开动画是否卡顿 | 逐帧采样 26 帧（~60ms/帧）：窗口跟随 spring 从 325×73 → 1603×228，约 440ms 到位，轻微 overshoot 后稳定，无卡帧；圆角随 CSS spring 插值，与 macOS 同源 |
| Clear 主题 | 原生右键菜单切换验证：透明、无模糊，符合预期 |
| 多显示器 / 混合 DPI | 本机单屏无法实测；代码改为按 HWND 所在显示器取 metrics（见下） |

### 仍未验证 / 已知瑕疵
- **多显示器 + 混合 DPI**：`set_placement` / `reposition_hud_window` 已改为使用
  `window_monitor_metrics(hwnd)`（不再用光标所在屏），但需要在真·多屏机器上复测。
- **原生右键菜单是浅色**：Win32 `#32768` 菜单跟随系统主题，与暗色 HUD 不一致；
  属系统菜单限制，除非自绘菜单，暂不改。
- 应用以「光标已在 HUD 内」的状态启动时，首次 hover 事件可能丢失（sticky `cursor_inside`）；
  离开再进入即恢复，暂未处理。

## 当前待办（由用户/主会话补充具体现象）
- [x] 毛玻璃是否覆盖完整展开区域、位置是否与岛体像素级一致
- [x] 展开高度是否完整（曾因 flex shrink 被裁）
- [x] 右上角 X / 白边 / 顶部缝隙是否彻底消失
- [ ] 接显示器、切分辨率、混合 DPI 下位置与毛玻璃是否正确（代码已改，待多屏实测）
- [x] 展开/收起动画是否流畅（逐帧采样无卡顿）
- [x] 透明/Clear 主题观感是否符合预期
- [ ] （待补）其他 Windows 专属问题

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
