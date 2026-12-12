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
2. **前端每帧上报实际 `getBoundingClientRect()`**：窗口跟随 spring 动画；岛体必须有 `shrink-0`
   （flex 子项会被压回容器高度，导致窗口永远长不高、展开被裁）。
3. **Windows 上岛体轮廓完全由 CSS 决定，后台不加任何原生材质**（Win11 build 26300 / 125% 实测）。
   DWM 的 accent Acrylic（`SetWindowCompositionAttribute`）和 system backdrop
   （`DWMWA_SYSTEMBACKDROP_TYPE`）都在 **window region 之外**合成：`SetWindowRgn` 只裁 app 自己
   画的像素。实测普通窗口、`WS_EX_LAYERED` 窗口、colorkey 分层窗口、以及带
   `DWM_BB_BLURREGION` 的窗口，0.72-alpha 的 Acrylic 四角全都保持方形；DWM 自己的
   `DWMWA_WINDOW_CORNER_PREFERENCE` 只有固定 ~8px 或方角。也就是说原生毛玻璃要么方角、要么 8px，
   **无法跟随岛体的 17/24px CSS 圆角**（之前方形磨砂角 + 1px 边缘线就是这么来的）。
   因此 Windows HUD 不再挂任何原生玻璃层/accents：玻璃观感由 CSS token 提供
   （`App.tsx` 只对 macOS 打开 `usesNativeVibrancy`，Windows 走和 Linux 相同的
   `[data-native-vibrancy="false"]` 不透明兜底），HUD 保持透明、无 region、无 blur。
   Windows 侧固定 `DWMSBT_NONE`、`DWMWCP_DONOTROUND`、`DWMWA_BORDER_COLOR=NONE`，
   并移除 `WS_CAPTION|WS_SYSMENU`。
   窗口紧贴岛体矩形，所以外层 `box-shadow` 只能画进透明的圆角切口里、再在窗口方角处被硬切，
   表现为四角的灰色楔形/边线（macOS 有系统 panel 阴影，Windows 没有）：
   `index.css` 对 `[data-platform="windows"]` 去掉所有外阴影，只保留 inset rim。
4. **原生右键菜单不能触发收起**：菜单盖住光标会让 WebView 收到 mouseleave，而主线程阻塞在
   `popup_menu` 里无法同步窗口/玻璃几何，收缩后的岛体会把旧尺寸的毛玻璃留在屏幕上。
   HUD 在 `nativeMenuOpenRef` 为真时忽略 hover 退出，后端在 `popup_menu` 返回后 emit
   `toprail://hud-menu-closed`，前端再按真实光标位置恢复 hover/收起。
5. **去掉系统关闭 X / 白边**：`strip_native_caption` 移除 `WS_CAPTION|WS_SYSMENU` 并 `SWP_FRAMECHANGED`；
   `DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE`。
6. **macOS 贴顶缝**：NSVisualEffectView 不得内缩 0.5pt。
7. 新增 `GlassTheme::Clear`（透明、无原生模糊）与 `flush_collapsed_top_rounded`（收缩态顶部圆角）。
8. **内容切换必须跟 `expanded` 同步**：不要把展开/收起内容放在带 exit 延迟的 `AnimatePresence` 里，
   否则收缩时展开态内容会被挤在窄岛体里（macOS 上已复现并修复，commit `d773316`）。
9. **悬停不能抢键盘焦点**：`wantsKeyboard` 只包含真正需要输入的界面（输入框、内联模式），
   `clipboard_opt_in` 只是后台监听开关，不能让它把普通悬停展开变成 `SetForegroundWindow`。
10. **隐藏窗口不能抢前台**：`overlay` 与 `hud` 一样需要 `"focus": false`，否则启动时
   `center + alwaysOnTop` 的隐藏 overlay 会把前台从用户当前应用抢走。

## 本机复现环境（2026-12，Windows 原生）
- Windows 11 Home China，build **26300**（UBR 9974），WebView2 常青版
- 单显示器 2560×1440 物理，**125%** 缩放（逻辑 2048×1152）
- 代码基线：`9e82709` + 本批 Windows 修复

### 复现/验证记录
| 现象 | 结论 |
| --- | --- |
| 展开态毛玻璃覆盖不全 / 位置错 | 原生 DWM backdrop 在透明 WebView2 上不绘制；accent Acrylic 能合成，但无法跟随岛体圆角（见下一行），最终由 CSS 兜底 token 覆盖整个岛体 |
| 岛体四角外溢磨砂 / 展开态没有圆角、有 1px 边框线 | 原生 Acrylic 在 region 外合成（普通/分层/colorkey/BlurRegion 窗口实测均方角），DWM corner preference 只有 ~8px；Windows 不再使用任何原生材质，圆角完全由 CSS 决定 |
| 左下/右下圆角外侧的灰边、硬切楔形 | 外层 `box-shadow` 被紧贴窗口的矩形裁掉：阴影填满透明圆角切口后在窗口方角处戛然而止；Windows 去掉外阴影，只留 inset rim |
| 右键菜单打开时岛体塌陷、留下大方块毛玻璃 | 菜单夺走指针触发 mouseleave，主线程又阻塞在 `popup_menu`；现在菜单打开期间忽略 hover 退出，菜单关闭后按真实光标位置恢复 |
| 贴顶约 6–7px 浅色条带 | `DwmExtendFrameIntoClientArea(-1)` 的 caption 带；HUD 不再开启扩展 frame |
| 右上角 X / 1px 白边 | `strip_native_caption` + `DWMWA_BORDER_COLOR=NONE` 已覆盖，未见回归 |
| 悬停展开抢走前台键盘焦点 | `clipboard_opt_in` 被算进 `wantsKeyboard`；移除后悬停不再改变前台，点击输入框仍能正常聚焦 |
| 启动时前台被抢 | 隐藏 overlay 缺 `focus:false`；修复后启动前台保持不变 |
| 展开动画是否卡顿 | 逐帧采样 26 帧（~60ms/帧）：窗口跟随 spring 从 325×73 → 1603×228，约 440ms 到位，轻微 overshoot 后稳定，无卡帧；圆角由 CSS 插值，与 macOS 同源 |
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
