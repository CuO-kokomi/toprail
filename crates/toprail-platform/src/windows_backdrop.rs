//! Windows 10/11 DirectComposition (`Windows.UI.Composition`) behind-window Acrylic blur host.
//!
//! Renders real GPU-accelerated behind-window Gaussian blur + saturation (`HostBackdropBrush`)
//! clipped to arbitrary rounded-rectangle / flush-top silhouettes (`17px` / `24px` / square-top)
//! inside a click-through `WS_EX_NOREDIRECTIONBITMAP` sibling HWND pinned directly beneath the
//! fixed full-envelope HUD HWND.
//!
//! Both HWNDs stay fixed while their Win32 regions follow the visual. This bounds
//! hit testing even if the compositor ignores the transparent extended style.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};

use toprail_core::GlassTheme;
use windows::core::{implement, s, w, Interface, Result, GUID, HSTRING, PCWSTR};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{
    IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl,
};
use windows::Win32::Foundation::{E_INVALIDARG, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1GaussianBlur, CLSID_D2D1Saturation, D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED,
    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, D2D1_SATURATION_PROP_SATURATION,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::Graphics::Direct2D::{
    IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl, GRAPHICS_EFFECT_PROPERTY_MAPPING,
    GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, RoInitialize, RoUninitialize,
    DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, RO_INIT_SINGLETHREADED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetWindow,
    PostMessageW, PostQuitMessage, RegisterClassW, SetWindowPos, ShowWindow, TranslateMessage,
    GW_HWNDNEXT, HTTRANSPARENT, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SW_HIDE, WM_APP, WM_CLOSE, WM_DESTROY, WM_NCHITTEST, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::UI::Color;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBackdropBrush, CompositionColorBrush, CompositionEffectBrush,
    CompositionEffectSourceParameter, CompositionRoundedRectangleGeometry, Compositor,
    ContainerVisual, SpriteVisual,
};

use crate::windows_region::WindowRegion;

const WM_APP_SYNC: u32 = WM_APP + 1;
const WM_APP_CHECK_ZORDER: u32 = WM_APP + 2;

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_ENABLE_HOSTBACKDROP: u32 = 5;
const D2D1_BORDER_MODE_HARD: u32 = 1;

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut c_void,
    cb_data: usize,
}

type SwcaFn = unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> i32;

fn enable_host_backdrop_accent(hwnd: HWND) -> bool {
    unsafe {
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else {
            return false;
        };
        let Some(proc) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else {
            return false;
        };
        let swca: SwcaFn = std::mem::transmute(proc);
        let mut policy = AccentPolicy {
            accent_state: ACCENT_ENABLE_HOSTBACKDROP,
            accent_flags: 0,
            gradient_color: 0,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: WCA_ACCENT_POLICY,
            pv_data: (&mut policy as *mut AccentPolicy).cast(),
            cb_data: std::mem::size_of::<AccentPolicy>(),
        };
        swca(hwnd, &mut data) != 0
    }
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct GaussianBlurEffect {
    name: Mutex<HSTRING>,
    blur_amount: f32,
    source: IGraphicsEffectSource,
}

impl IGraphicsEffectSource_Impl for GaussianBlurEffect_Impl {}

impl IGraphicsEffect_Impl for GaussianBlurEffect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.lock().map(|g| g.clone()).unwrap_or_default())
    }
    fn SetName(&self, name: &HSTRING) -> Result<()> {
        if let Ok(mut g) = self.name.lock() {
            *g = name.clone();
        }
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for GaussianBlurEffect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1GaussianBlur)
    }
    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        let s = unsafe { name.to_string()? };
        if s.eq_ignore_ascii_case("BlurAmount") {
            unsafe {
                *index = D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32;
                *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
            }
            return Ok(());
        }
        Err(E_INVALIDARG.into())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(3)
    }
    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        match index {
            0 => PropertyValue::CreateSingle(self.blur_amount)?.cast(),
            1 => PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32)?
                .cast(),
            2 => PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD)?.cast(),
            _ => Err(E_INVALIDARG.into()),
        }
    }
    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(E_INVALIDARG.into())
        }
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct SaturationEffect {
    name: Mutex<HSTRING>,
    saturation: f32,
    source: IGraphicsEffectSource,
}

impl IGraphicsEffectSource_Impl for SaturationEffect_Impl {}

impl IGraphicsEffect_Impl for SaturationEffect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.lock().map(|g| g.clone()).unwrap_or_default())
    }
    fn SetName(&self, name: &HSTRING) -> Result<()> {
        if let Ok(mut g) = self.name.lock() {
            *g = name.clone();
        }
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for SaturationEffect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1Saturation)
    }
    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        let s = unsafe { name.to_string()? };
        if s.eq_ignore_ascii_case("Saturation") {
            unsafe {
                *index = D2D1_SATURATION_PROP_SATURATION.0 as u32;
                *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
            }
            return Ok(());
        }
        Err(E_INVALIDARG.into())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(1)
    }
    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        match index {
            0 => PropertyValue::CreateSingle(self.saturation)?.cast(),
            _ => Err(E_INVALIDARG.into()),
        }
    }
    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(E_INVALIDARG.into())
        }
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

/// Snapshot of desired backdrop geometry & theme pushed from the Win32 HUD controller.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BackdropState {
    pub hud_hwnd: isize,
    pub window_bounds: (i32, i32, i32, i32),
    pub x_px: f32,
    pub y_px: f32,
    pub w_px: f32,
    pub h_px: f32,
    pub radius_px: f32,
    pub square_top_corners: bool,
    pub visible: bool,
    pub hud_visible: bool,
    pub theme: GlassTheme,
    pub bounds_gen: u64,
}

impl Default for BackdropState {
    fn default() -> Self {
        Self {
            hud_hwnd: 0,
            window_bounds: (0, 0, 1, 1),
            x_px: 0.0,
            y_px: 0.0,
            w_px: 0.0,
            h_px: 0.0,
            radius_px: 24.0,
            square_top_corners: false,
            visible: false,
            hud_visible: true,
            theme: GlassTheme::Obsidian,
            bounds_gen: 0,
        }
    }
}

struct CompositionScene {
    _target: DesktopWindowTarget,
    _root: ContainerVisual,
    glass_container: ContainerVisual,
    blur_visual: SpriteVisual,
    tint_visual: SpriteVisual,
    rounded_geom: CompositionRoundedRectangleGeometry,
    obsidian_blur: CompositionEffectBrush,
    frosted_blur: CompositionEffectBrush,
    light_blur: CompositionEffectBrush,
    obsidian_tint: CompositionColorBrush,
    frosted_tint: CompositionColorBrush,
    light_tint: CompositionColorBrush,
    applied_bounds_gen: u64,
    applied_clip: Option<WindowRegion>,
    applied_hud_visible: bool,
    applied_visible: bool,
    applied_theme: Option<GlassTheme>,
}

fn build_blur_brush(
    compositor: &Compositor,
    host_backdrop: &CompositionBackdropBrush,
    blur_amount: f32,
    saturation: f32,
) -> Result<CompositionEffectBrush> {
    let source_param: IGraphicsEffectSource =
        CompositionEffectSourceParameter::Create(&HSTRING::from("backdrop"))?.cast()?;
    let blur_effect: IGraphicsEffectSource = GaussianBlurEffect {
        name: Mutex::new(HSTRING::from("Blur")),
        blur_amount,
        source: source_param,
    }
    .into();
    let sat_effect: IGraphicsEffect = SaturationEffect {
        name: Mutex::new(HSTRING::from("Saturation")),
        saturation,
        source: blur_effect,
    }
    .into();
    let factory = compositor.CreateEffectFactory(&sat_effect)?;
    let brush = factory.CreateBrush()?;
    brush.SetSourceParameter(&HSTRING::from("backdrop"), host_backdrop)?;
    Ok(brush)
}

/// Returns `true` when `theme` renders behind-window DirectComposition blur + tint.
///
/// `GlassTheme::Clear` and `GlassTheme::PureBlack` intentionally disable native backdrop blur
/// so the frontend renders crystal-clear or true OLED pitch-black specular gloss without grey
/// washout over bright white windows.
pub(crate) fn theme_uses_native_backdrop(theme: GlassTheme) -> bool {
    match theme {
        GlassTheme::Obsidian | GlassTheme::Frosted | GlassTheme::Ice | GlassTheme::Light => true,
        GlassTheme::Clear | GlassTheme::PureBlack => false,
    }
}

fn tint_color_for_theme(theme: GlassTheme) -> Color {
    match theme {
        // Mirrors macOS NSVisualEffectMaterial::HUDWindow dark obsidian luminance.
        GlassTheme::Obsidian => Color {
            A: 158,
            R: 11,
            G: 14,
            B: 20,
        },
        // Mirrors macOS NSVisualEffectMaterial::FullScreenUI airy frosted glass with crisp
        // legibility even over pure-white light-mode apps.
        GlassTheme::Frosted | GlassTheme::Ice => Color {
            A: 104,
            R: 18,
            G: 22,
            B: 32,
        },
        // Airy translucent macOS Light Frost outer shell so behind-window wallpaper softly glows
        // through around crisp milky-white inner cards.
        GlassTheme::Light => Color {
            A: 110,
            R: 244,
            G: 247,
            B: 252,
        },
        GlassTheme::Clear => Color {
            A: 0,
            R: 0,
            G: 0,
            B: 0,
        },
        // Defensive fallback; native backdrop is disabled for PureBlack.
        GlassTheme::PureBlack => Color {
            A: 0,
            R: 4,
            G: 5,
            B: 8,
        },
    }
}

impl CompositionScene {
    fn new(hwnd: HWND) -> Result<Self> {
        let compositor = Compositor::new()?;
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, true)? };

        let root = compositor.CreateContainerVisual()?;
        target.SetRoot(&root)?;

        let host_backdrop = compositor.CreateHostBackdropBrush()?;
        let obsidian_blur = build_blur_brush(&compositor, &host_backdrop, 26.0, 1.45)?;
        let frosted_blur = build_blur_brush(&compositor, &host_backdrop, 34.0, 1.65)?;
        let light_blur = build_blur_brush(&compositor, &host_backdrop, 32.0, 1.75)?;
        let obsidian_tint =
            compositor.CreateColorBrushWithColor(tint_color_for_theme(GlassTheme::Obsidian))?;
        let frosted_tint =
            compositor.CreateColorBrushWithColor(tint_color_for_theme(GlassTheme::Frosted))?;
        let light_tint =
            compositor.CreateColorBrushWithColor(tint_color_for_theme(GlassTheme::Light))?;

        let glass_container = compositor.CreateContainerVisual()?;
        glass_container.SetIsVisible(false)?;

        let rounded_geom = compositor.CreateRoundedRectangleGeometry()?;
        let clip = compositor.CreateGeometricClipWithGeometry(&rounded_geom)?;
        glass_container.SetClip(&clip)?;

        let blur_visual = compositor.CreateSpriteVisual()?;
        blur_visual.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
        blur_visual.SetBrush(&obsidian_blur)?;

        let tint_visual = compositor.CreateSpriteVisual()?;
        tint_visual.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
        tint_visual.SetBrush(&obsidian_tint)?;

        let children = glass_container.Children()?;
        children.InsertAtTop(&blur_visual)?;
        children.InsertAtTop(&tint_visual)?;

        root.Children()?.InsertAtTop(&glass_container)?;

        Ok(Self {
            _target: target,
            _root: root,
            glass_container,
            blur_visual,
            tint_visual,
            rounded_geom,
            obsidian_blur,
            frosted_blur,
            light_blur,
            obsidian_tint,
            frosted_tint,
            light_tint,
            applied_bounds_gen: 0,
            applied_clip: None,
            applied_hud_visible: false,
            applied_visible: false,
            applied_theme: None,
        })
    }

    fn sync(&mut self, hwnd: HWND, state: &BackdropState) {
        let hud_hwnd = HWND(state.hud_hwnd as *mut c_void);

        let should_show = state.hud_visible
            && state.visible
            && theme_uses_native_backdrop(state.theme)
            && state.w_px >= 1.0
            && state.h_px >= 1.0;

        // The blur has its own topmost HWND. Clip it before showing it,
        // including an empty region when the active theme disables blur.
        let clip = if should_show {
            WindowRegion::pixels(
                state.x_px.into(),
                state.y_px.into(),
                state.w_px.into(),
                state.h_px.into(),
            )
        } else {
            WindowRegion::default()
        };
        if self.applied_clip != Some(clip) {
            if !clip.apply(hwnd.0) {
                // A missing blur is preferable to an unbounded topmost window.
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                self.applied_hud_visible = false;
                return;
            }
            self.applied_clip = Some(clip);
        }

        // 1. Sync fixed envelope bounds & window visibility only when bounds_gen or hud_visible changes.
        if state.bounds_gen != self.applied_bounds_gen
            || state.hud_visible != self.applied_hud_visible
        {
            self.applied_bounds_gen = state.bounds_gen;
            self.applied_hud_visible = state.hud_visible;
            unsafe {
                if !state.hud_visible {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                } else {
                    let (x, y, w, h) = state.window_bounds;
                    let insert_after = if state.hud_hwnd != 0 {
                        hud_hwnd
                    } else {
                        HWND(std::ptr::null_mut())
                    };
                    let _ = SetWindowPos(
                        hwnd,
                        insert_after,
                        x,
                        y,
                        w.max(1),
                        h.max(1),
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
        }

        if !should_show {
            if self.applied_visible {
                let _ = self.glass_container.SetIsVisible(false);
                self.applied_visible = false;
            }
            return;
        }

        if !self.applied_visible {
            self.ensure_behind_hud(hwnd, state.hud_hwnd);
        }

        if self.applied_theme != Some(state.theme) {
            match state.theme {
                GlassTheme::Frosted | GlassTheme::Ice => {
                    let _ = self.blur_visual.SetBrush(&self.frosted_blur);
                    let _ = self.tint_visual.SetBrush(&self.frosted_tint);
                }
                GlassTheme::Light => {
                    let _ = self.blur_visual.SetBrush(&self.light_blur);
                    let _ = self.tint_visual.SetBrush(&self.light_tint);
                }
                GlassTheme::Obsidian | GlassTheme::Clear | GlassTheme::PureBlack => {
                    let _ = self.blur_visual.SetBrush(&self.obsidian_blur);
                    let _ = self.tint_visual.SetBrush(&self.obsidian_tint);
                }
            }
            self.applied_theme = Some(state.theme);
        }

        // Inset by 0.5 physical px so blurred edges stay cleanly inside the crisp CSS 1px rim.
        let inset = 0.5_f32;
        let x = state.x_px + inset;
        let y = if state.square_top_corners {
            state.y_px
        } else {
            state.y_px + inset
        };
        let w = (state.w_px - inset * 2.0).max(1.0);
        let h = if state.square_top_corners {
            (state.h_px - inset).max(1.0)
        } else {
            (state.h_px - inset * 2.0).max(1.0)
        };
        let r = (state.radius_px - inset).clamp(0.0, (w.min(h) * 0.5).max(0.0));

        let _ = self.glass_container.SetOffset(Vector3::new(x, y, 0.0));
        let _ = self.glass_container.SetSize(Vector2::new(w, h));
        if state.square_top_corners {
            let _ = self.rounded_geom.SetOffset(Vector2::new(0.0, -r));
            let _ = self.rounded_geom.SetSize(Vector2::new(w, h + r));
        } else {
            let _ = self.rounded_geom.SetOffset(Vector2::new(0.0, 0.0));
            let _ = self.rounded_geom.SetSize(Vector2::new(w, h));
        }
        let _ = self.rounded_geom.SetCornerRadius(Vector2::new(r, r));

        if !self.applied_visible {
            let _ = self.glass_container.SetIsVisible(true);
            self.applied_visible = true;
        }
    }

    fn ensure_behind_hud(&self, hwnd: HWND, hud_hwnd_raw: isize) {
        if hud_hwnd_raw == 0 || !self.applied_hud_visible {
            return;
        }
        let hud_hwnd = HWND(hud_hwnd_raw as *mut c_void);
        unsafe {
            let next_below_hud = GetWindow(hud_hwnd, GW_HWNDNEXT).unwrap_or_default();
            if next_below_hud != hwnd {
                let _ = SetWindowPos(
                    hwnd,
                    hud_hwnd,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }
}

unsafe extern "system" fn backdrop_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn configure_backdrop_dwm(hwnd: HWND) {
    let none: u32 = DWMWA_COLOR_NONE;
    let pref: i32 = DWMWCP_DONOTROUND.0;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&none as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&pref as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
    }
}

/// Thread-safe handle owning the DirectComposition behind-window blur HWND & message pump.
pub struct WindowsBackdropHost {
    state: Arc<Mutex<BackdropState>>,
    backdrop_hwnd: Arc<AtomicIsize>,
    active: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl WindowsBackdropHost {
    pub fn start(initial: BackdropState) -> Option<Self> {
        let state = Arc::new(Mutex::new(initial));
        let backdrop_hwnd = Arc::new(AtomicIsize::new(0));
        let active = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::sync_channel::<bool>(1);

        let state_bg = Arc::clone(&state);
        let hwnd_bg = Arc::clone(&backdrop_hwnd);
        let active_bg = Arc::clone(&active);

        let handle = thread::Builder::new()
            .name("toprail-win32-backdrop".into())
            .spawn(move || {
                let initialized_ro = unsafe { RoInitialize(RO_INIT_SINGLETHREADED).is_ok() };
                let _dq = unsafe {
                    CreateDispatcherQueueController(DispatcherQueueOptions {
                        dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
                        threadType: DQTYPE_THREAD_CURRENT,
                        apartmentType: DQTAT_COM_NONE,
                    })
                };
                if _dq.is_err() {
                    let _ = ready_tx.send(false);
                    if initialized_ro {
                        unsafe { RoUninitialize() };
                    }
                    return;
                }

                let Ok(hinstance) = (unsafe { GetModuleHandleW(None) }) else {
                    let _ = ready_tx.send(false);
                    if initialized_ro {
                        unsafe { RoUninitialize() };
                    }
                    return;
                };

                let class_name = w!("ToprailDcompBackdropClass");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(backdrop_wnd_proc),
                    hInstance: hinstance.into(),
                    lpszClassName: class_name,
                    ..Default::default()
                };
                unsafe {
                    let _ = RegisterClassW(&wc);
                }

                let (bx, by, bw, bh) = initial.window_bounds;
                let Ok(hwnd) = (unsafe {
                    CreateWindowExW(
                        // WS_EX_LAYERED is REQUIRED alongside WS_EX_TRANSPARENT for cross-process
                        // Win32 click-through on WS_EX_NOREDIRECTIONBITMAP DirectComposition windows.
                        WS_EX_NOREDIRECTIONBITMAP
                            | WS_EX_LAYERED
                            | WS_EX_TOOLWINDOW
                            | WS_EX_TOPMOST
                            | WS_EX_NOACTIVATE
                            | WS_EX_TRANSPARENT,
                        class_name,
                        w!("ToprailBackdrop"),
                        WS_POPUP,
                        bx,
                        by,
                        bw.max(1),
                        bh.max(1),
                        None,
                        None,
                        hinstance,
                        None,
                    )
                }) else {
                    let _ = ready_tx.send(false);
                    if initialized_ro {
                        unsafe { RoUninitialize() };
                    }
                    return;
                };

                configure_backdrop_dwm(hwnd);
                if !enable_host_backdrop_accent(hwnd) {
                    tracing::warn!("SetWindowCompositionAttribute(ACCENT_ENABLE_HOSTBACKDROP) failed; backdrop disabled");
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    }
                    let _ = ready_tx.send(false);
                    if initialized_ro {
                        unsafe { RoUninitialize() };
                    }
                    return;
                }

                let mut scene = match CompositionScene::new(hwnd) {
                    Ok(s) => s,
                    Err(err) => {
                        tracing::warn!(error = %err, "DirectComposition rounded Acrylic initialization failed");
                        unsafe {
                            let _ = DestroyWindow(hwnd);
                        }
                        let _ = ready_tx.send(false);
                        if initialized_ro {
                            unsafe { RoUninitialize() };
                        }
                        return;
                    }
                };

                hwnd_bg.store(hwnd.0 as isize, Ordering::SeqCst);
                active_bg.store(true, Ordering::SeqCst);

                if let Ok(snap) = state_bg.lock() {
                    scene.sync(hwnd, &snap);
                }
                let _ = ready_tx.send(true);

                let mut msg = MSG::default();
                unsafe {
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        if msg.message == WM_APP_SYNC {
                            if let Ok(snap) = state_bg.lock() {
                                scene.sync(hwnd, &snap);
                            }
                        } else if msg.message == WM_APP_CHECK_ZORDER {
                            if let Ok(snap) = state_bg.lock() {
                                scene.ensure_behind_hud(hwnd, snap.hud_hwnd);
                            }
                        } else {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                }

                active_bg.store(false, Ordering::SeqCst);
                hwnd_bg.store(0, Ordering::SeqCst);
                drop(scene);
                if initialized_ro {
                    unsafe { RoUninitialize() };
                }
            })
            .ok()?;

        match ready_rx.recv() {
            Ok(true) => Some(Self {
                state,
                backdrop_hwnd,
                active,
                thread: Mutex::new(Some(handle)),
            }),
            _ => {
                let _ = handle.join();
                None
            }
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    pub fn update(&self, mutate: impl FnOnce(&mut BackdropState)) {
        if !self.is_active() {
            return;
        }
        if let Ok(mut guard) = self.state.lock() {
            mutate(&mut guard);
        }
        let raw = self.backdrop_hwnd.load(Ordering::Relaxed);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(HWND(raw as *mut c_void), WM_APP_SYNC, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn check_z_order(&self) {
        if !self.is_active() {
            return;
        }
        let raw = self.backdrop_hwnd.load(Ordering::Relaxed);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(raw as *mut c_void),
                    WM_APP_CHECK_ZORDER,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    pub fn shutdown(&self) {
        let raw = self.backdrop_hwnd.swap(0, Ordering::SeqCst);
        self.active.store(false, Ordering::SeqCst);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(HWND(raw as *mut c_void), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        if let Ok(mut slot) = self.thread.lock() {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for WindowsBackdropHost {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_uses_native_backdrop_matches_all_five_themes() {
        assert!(theme_uses_native_backdrop(GlassTheme::Obsidian));
        assert!(theme_uses_native_backdrop(GlassTheme::Frosted));
        assert!(theme_uses_native_backdrop(GlassTheme::Light));
        assert!(!theme_uses_native_backdrop(GlassTheme::Clear));
        assert!(!theme_uses_native_backdrop(GlassTheme::PureBlack));
    }

    #[test]
    fn tint_color_for_theme_covers_all_five_themes() {
        let obsidian = tint_color_for_theme(GlassTheme::Obsidian);
        let frosted = tint_color_for_theme(GlassTheme::Frosted);
        let light = tint_color_for_theme(GlassTheme::Light);
        let clear = tint_color_for_theme(GlassTheme::Clear);
        let pure_black = tint_color_for_theme(GlassTheme::PureBlack);

        assert_eq!(
            (obsidian.A, obsidian.R, obsidian.G, obsidian.B),
            (158, 11, 14, 20)
        );
        assert_eq!(
            (frosted.A, frosted.R, frosted.G, frosted.B),
            (104, 18, 22, 32)
        );
        assert_eq!((light.A, light.R, light.G, light.B), (110, 244, 247, 252));
        assert_eq!((clear.A, clear.R, clear.G, clear.B), (0, 0, 0, 0));
        assert_eq!(
            (pure_black.A, pure_black.R, pure_black.G, pure_black.B),
            (0, 4, 5, 8)
        );
    }
}
