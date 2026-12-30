//! macOS platform integration:
//! - Borderless non-activating `NSPanel` subclass (`ToprailHudPanel`) at `NSStatusWindowLevel`
//! - Joins all Spaces + full-screen auxiliary + stationary + `Accessory` activation policy
//! - Hardware notch detection via `NSScreen::safeAreaInsets().top > 0`
//! - Dynamic `wants_keyboard` key-window gating without activating the app
//! - Native global + local `NSEvent::MouseMoved` click-through hit-testing (ZERO Accessibility!)
//! - `NSPasteboard` concealed/transient type inspection BEFORE reading clipboard strings
//! - `sysctl` PPID/TTY inspection + GUI app activation (with opt-in AppleScript tab-by-TTY)

use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use block2::RcBlock;
use objc2::rc::{autoreleasepool, Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, sel, AnyThread, ClassType, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameVibrantDark,
    NSAppearanceNameVibrantLight, NSApplication, NSApplicationActivationOptions,
    NSApplicationActivationPolicy, NSApplicationDidChangeScreenParametersNotification,
    NSAutoresizingMaskOptions, NSBezierPath, NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace,
    NSEvent, NSEventMask, NSGraphicsContext, NSImage, NSImageResizingMode, NSPanel, NSPasteboard,
    NSPasteboardTypeString, NSRunningApplication, NSScreen, NSStatusWindowLevel,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindow, NSWindowCollectionBehavior, NSWindowDidChangeBackingPropertiesNotification,
    NSWindowDidChangeScreenNotification, NSWindowOrderingMode, NSWindowStyleMask, NSWorkspace,
    NSWorkspaceActiveSpaceDidChangeNotification,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{
    NSArray, NSDictionary, NSEdgeInsets, NSError, NSNotification, NSNotificationCenter,
    NSOperationQueue, NSPoint, NSRect, NSSize, NSString, NSURL,
};
use objc2_quartz_core::CATransaction;
use toprail_core::{ActiveRect, BuiltinAppRole, GlassTheme, PlacementMode, SpawnSpec};

use crate::clipboard_guard::{classify_macos_pasteboard_types, ClipboardInspection};
use crate::terminal::TerminalFocusOptions;
use crate::windowing::{
    active_rect_to_macos_view_frame, compute_macos_notch_geometry, hit_test_macos_bottom_origin,
    FallbackMode, HoverCallback, HudEnvelope, InteractiveRegionState, MonitorChangedCallback,
    MonitorMetrics, NativeWindowHandle, PlatformWindowOps,
};
use crate::{PlatformError, WindowingCapability};

/// Global atomic controlling whether `ToprailHudPanel::canBecomeKeyWindow` returns `YES`.
/// Kept `false` during normal clicks so approving a tool never steals IDE/Terminal focus.
static ALLOWS_KEY_FOCUS: AtomicBool = AtomicBool::new(false);

extern "C-unwind" fn panel_can_become_key(_this: &AnyObject, _cmd: Sel) -> Bool {
    Bool::new(ALLOWS_KEY_FOCUS.load(Ordering::SeqCst))
}

extern "C-unwind" fn panel_can_become_main(_this: &AnyObject, _cmd: Sel) -> Bool {
    Bool::NO
}

/// Prevents AppKit from clamping the borderless HUD panel below `screen.visibleFrame.maxY`
/// (the 38pt macOS menu bar / hardware notch band) so `flush_top` sits truly flush at `screen.frame.maxY`.
extern "C-unwind" fn panel_constrain_frame_rect_to_screen(
    _this: &AnyObject,
    _cmd: Sel,
    frame_rect: CGRect,
    _screen: *const AnyObject,
) -> CGRect {
    frame_rect
}

/// Registers (once) a lightweight `NSPanel` subclass `ToprailHudPanel` whose key-window
/// eligibility is gated dynamically by `ALLOWS_KEY_FOCUS` and whose frame is never clamped
/// below the macOS menu bar.
fn hud_panel_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| {
        let name = CString::new("ToprailHudPanel").expect("static CString");
        if let Some(existing) = AnyClass::get(name.as_c_str()) {
            return existing;
        }
        let superclass = NSPanel::class();
        let mut builder =
            ClassBuilder::new(name.as_c_str(), superclass).expect("register ToprailHudPanel");
        unsafe {
            builder.add_method(
                sel!(canBecomeKeyWindow),
                panel_can_become_key as extern "C-unwind" fn(_, _) -> _,
            );
            builder.add_method(
                sel!(canBecomeMainWindow),
                panel_can_become_main as extern "C-unwind" fn(_, _) -> _,
            );
            builder.add_method(
                sel!(constrainFrameRect:toScreen:),
                panel_constrain_frame_rect_to_screen as extern "C-unwind" fn(_, _, _, _) -> _,
            );
        }
        builder.register()
    })
}

fn uses_native_vibrancy(theme: GlassTheme) -> bool {
    !matches!(theme, GlassTheme::Clear | GlassTheme::PureBlack)
}

fn uses_light_vibrancy_appearance(theme: GlassTheme) -> bool {
    matches!(theme, GlassTheme::Light)
}

fn appearance_for_glass_theme(theme: GlassTheme) -> Option<Retained<NSAppearance>> {
    let name = if uses_light_vibrancy_appearance(theme) {
        unsafe { NSAppearanceNameVibrantLight }
    } else {
        unsafe { NSAppearanceNameVibrantDark }
    };
    NSAppearance::appearanceNamed(name)
}

fn material_for_glass_theme(theme: GlassTheme) -> NSVisualEffectMaterial {
    match theme {
        GlassTheme::Obsidian => NSVisualEffectMaterial::HUDWindow,
        GlassTheme::Frosted | GlassTheme::Ice => NSVisualEffectMaterial::FullScreenUI,
        GlassTheme::Light => NSVisualEffectMaterial::FullScreenUI,
        // PureBlack & Clear disable native vibrancy entirely; the material is never shown.
        GlassTheme::PureBlack | GlassTheme::Clear => NSVisualEffectMaterial::HUDWindow,
    }
}

fn apply_vibrancy_theme(vev: &NSVisualEffectView, theme: GlassTheme) {
    vev.setMaterial(material_for_glass_theme(theme));
    if let Some(appearance) = appearance_for_glass_theme(theme) {
        vev.setAppearance(Some(&appearance));
    }
    vev.setNeedsDisplay(true);
}

struct MonitorHandle(usize);
unsafe impl Send for MonitorHandle {}
unsafe impl Sync for MonitorHandle {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct VibrancyMaskKey {
    width_pt_tenths: i32,
    height_pt_tenths: i32,
    scale_hundredths: i32,
    width_px: i32,
    height_px: i32,
    radius_px: i32,
    top_ear_radius_px: i32,
    square_top: bool,
}

/// The effect material is independent of its changing silhouette. Reset both
/// caches when moving displays or replacing the native view.
#[derive(Default, Clone, Copy)]
struct HudVibrancyCache {
    theme: Option<GlassTheme>,
    mask: Option<VibrancyMaskKey>,
}

impl VibrancyMaskKey {
    fn needs_layer_reset(self, previous: Option<Self>) -> bool {
        previous.map(|key| key.scale_hundredths) != Some(self.scale_hundredths)
    }

    fn new(
        width: f64,
        height: f64,
        corner_radius: f64,
        square_top_corners: bool,
        top_ear_radius: f64,
        scale: f64,
    ) -> Self {
        let scale = scale.clamp(1.0, 4.0);
        let effective_ear = if square_top_corners {
            top_ear_radius.max(0.0)
        } else {
            0.0
        };
        Self {
            width_pt_tenths: (width * 10.0).round() as i32,
            height_pt_tenths: (height * 10.0).round() as i32,
            scale_hundredths: (scale * 100.0).round() as i32,
            width_px: (width * scale).round() as i32,
            height_px: (height * scale).round() as i32,
            radius_px: (corner_radius.max(0.0) * scale).round() as i32,
            top_ear_radius_px: (effective_ear * scale).round() as i32,
            square_top: square_top_corners,
        }
    }
}

/// Re-centers and clamps an [`ActiveRect`] horizontally inside `bounds_width` after a monitor
/// hotplug or resolution switch so the native vibrancy view & click-through region stay strictly
/// centered during transition frames before `WKWebView` finishes reflowing.
fn recenter_active_rect_for_bounds(mut rect: ActiveRect, bounds_width: f64) -> ActiveRect {
    if bounds_width > 0.0 {
        let w = rect.width.max(0.0).min(bounds_width);
        rect.width = w;
        rect.x = ((bounds_width - w) / 2.0).max(0.0);
    }
    rect
}

/// Strictly clamps a vibrancy view frame `(adj_x, adj_y, adj_w, adj_h)` inside `bounds` so
/// `NSVisualEffectView` can never spill past the window's `contentView.bounds`.
fn clamp_vibrancy_frame_to_bounds(
    adj_x: f64,
    adj_y: f64,
    adj_w: f64,
    adj_h: f64,
    bounds: CGRect,
) -> (f64, f64, f64, f64) {
    let min_x = bounds.origin.x;
    let max_x = bounds.origin.x + bounds.size.width.max(0.0);
    let min_y = bounds.origin.y;
    let max_y = bounds.origin.y + bounds.size.height.max(0.0);

    let x0 = adj_x.clamp(min_x, max_x);
    let x1 = (adj_x + adj_w.max(0.0)).clamp(x0, max_x);
    let y0 = adj_y.clamp(min_y, max_y);
    let y1 = (adj_y + adj_h.max(0.0)).clamp(y0, max_y);

    (x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
}

#[derive(Default)]
struct MacOsWindowInner {
    /// Raw `NSWindow*` stored as `usize` (only dereferenced on the main thread).
    window_ptr: Option<usize>,
    /// Behind-window `NSVisualEffectView*` mounted behind `WKWebView` in the HUD window.
    hud_vibrancy_ptr: Option<usize>,
    /// Behind-window `NSVisualEffectView*` mounted behind `WKWebView` in the Overlay window.
    overlay_vibrancy_ptr: Option<usize>,
    hud_vibrancy_cache: HudVibrancyCache,
    envelope: HudEnvelope,
    placement: PlacementMode,
    floating_offset: Option<(f64, f64)>,
    glass_theme: GlassTheme,
    region: InteractiveRegionState,
    last_monitor: Option<MonitorMetrics>,
    hover_cb: Option<HoverCallback>,
    monitor_changed_cb: Option<MonitorChangedCallback>,
    global_monitor: Option<MonitorHandle>,
    local_monitor: Option<MonitorHandle>,
    screen_observer: Option<MonitorHandle>,
    space_observer: Option<MonitorHandle>,
    window_backing_observer: Option<MonitorHandle>,
    window_screen_observer: Option<MonitorHandle>,
}

/// macOS `NSPanel` Dynamic Island controller implementing [`PlatformWindowOps`].
pub struct MacOsWindowController {
    inner: Arc<Mutex<MacOsWindowInner>>,
    screen_resync_gen: Arc<AtomicU64>,
}

impl Default for MacOsWindowController {
    fn default() -> Self {
        Self::new()
    }
}

impl MacOsWindowController {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(MacOsWindowInner::default())),
            screen_resync_gen: Arc::new(AtomicU64::new(0)),
        }
    }

    fn resolve_target_screen(mtm: MainThreadMarker) -> Option<(Retained<NSScreen>, usize)> {
        let screens = NSScreen::screens(mtm);
        let mouse: NSPoint = NSEvent::mouseLocation();
        // Half-open [min, max) check first (matches AppKit NSMouseInRect) so shared monitor edges
        // between side-by-side / stacked displays resolve unambiguously.
        for (idx, screen) in screens.iter().enumerate() {
            let f = screen.frame();
            if mouse.x >= f.origin.x
                && mouse.x < f.origin.x + f.size.width
                && mouse.y >= f.origin.y
                && mouse.y < f.origin.y + f.size.height
            {
                return Some((screen, idx));
            }
        }
        // Inclusive fallback when the cursor rests exactly on the outer edge of a display.
        for (idx, screen) in screens.iter().enumerate() {
            let f = screen.frame();
            if mouse.x >= f.origin.x
                && mouse.x <= f.origin.x + f.size.width
                && mouse.y >= f.origin.y
                && mouse.y <= f.origin.y + f.size.height
            {
                return Some((screen, idx));
            }
        }
        NSScreen::mainScreen(mtm)
            .or_else(|| screens.firstObject())
            .map(|s| (s, 0))
    }

    fn screen_to_metrics(screen: &NSScreen, index: usize) -> MonitorMetrics {
        let frame = screen.frame();
        let visible_frame = screen.visibleFrame();
        let insets = screen.safeAreaInsets();
        let menu_bar_inset = ((frame.origin.y + frame.size.height)
            - (visible_frame.origin.y + visible_frame.size.height))
            .max(0.0);
        let has_hardware_notch = insets.top > 0.0;
        let (notch_width_logical, notch_height_logical) = if has_hardware_notch {
            let aux_left = screen.auxiliaryTopLeftArea();
            let aux_right = screen.auxiliaryTopRightArea();
            compute_macos_notch_geometry(
                insets.top,
                aux_left.origin.x,
                aux_left.size.width,
                aux_right.origin.x,
                aux_right.size.width,
            )
        } else {
            (0.0, 0.0)
        };
        let name = screen.localizedName().to_string();
        let id = if name.is_empty() {
            format!("macos-display-{index}")
        } else {
            name
        };
        MonitorMetrics {
            id,
            origin_x: frame.origin.x,
            origin_y: frame.origin.y,
            width_logical: frame.size.width,
            height_logical: frame.size.height,
            scale_factor: screen.backingScaleFactor(),
            has_hardware_notch,
            top_safe_inset: insets.top.max(menu_bar_inset),
            notch_width_logical,
            notch_height_logical,
        }
    }

    fn apply_mouse_hit_test(inner_arc: &Arc<Mutex<MacOsWindowInner>>) {
        let (window_ptr, rect, prev_inside, hover_cb) = {
            let Ok(guard) = inner_arc.lock() else {
                return;
            };
            let Some(ptr) = guard.window_ptr else {
                return;
            };
            (
                ptr,
                guard.region.rect,
                guard.region.cursor_inside,
                guard.hover_cb.clone(),
            )
        };

        let Some(_mtm) = MainThreadMarker::new() else {
            return;
        };

        let window: &NSWindow = unsafe { &*(window_ptr as *const NSWindow) };
        let frame = window.frame();
        let mouse = NSEvent::mouseLocation();
        let inside = hit_test_macos_bottom_origin(
            mouse.x,
            mouse.y,
            frame.origin.x,
            frame.origin.y,
            frame.size.height,
            &rect,
        );

        window.setIgnoresMouseEvents(!inside);

        if inside != prev_inside {
            if let Ok(mut guard) = inner_arc.lock() {
                guard.region.cursor_inside = inside;
            }
            if let Some(cb) = hover_cb {
                cb(inside);
            }
        }
    }

    fn create_vibrancy_view(
        mtm: MainThreadMarker,
        frame: CGRect,
        theme: GlassTheme,
    ) -> Retained<NSVisualEffectView> {
        let vev = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame);
        vev.setAutoresizingMask(NSAutoresizingMaskOptions::empty());
        vev.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        vev.setState(NSVisualEffectState::Active);
        apply_vibrancy_theme(&vev, theme);
        vev.setHidden(!uses_native_vibrancy(theme));
        vev.setWantsLayer(true);
        if let Some(layer) = vev.layer() {
            layer.setBorderWidth(0.0);
            layer.setShadowOpacity(0.0);
            layer.setCornerRadius(0.0);
            layer.setMasksToBounds(false);
        }
        vev
    }

    /// Renders the concrete Retina-resolution `NSBitmapImageRep` alpha mask for
    /// `NSVisualEffectView.setMaskImage`.
    /// When `square_top_corners && top_ear_radius > 0.0`, draws the subtle Apple MacBook Notch
    /// outward concave top-ear silhouette matching the WebView SVG clipPath pixel-for-pixel.
    fn build_rounded_mask_bitmap(
        width: f64,
        height: f64,
        corner_radius: f64,
        square_top_corners: bool,
        top_ear_radius: f64,
        scale: f64,
    ) -> Option<Retained<NSBitmapImageRep>> {
        if width < 1.0 || height < 1.0 {
            return None;
        }
        let scale = scale.clamp(1.0, 4.0);
        let pixels_w = (width * scale).round().max(1.0) as isize;
        let pixels_h = (height * scale).round().max(1.0) as isize;

        let rep = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(),
                std::ptr::null_mut(),
                pixels_w,
                pixels_h,
                8,
                4,
                true,
                false,
                NSDeviceRGBColorSpace,
                0,
                0,
            )
        }?;
        rep.setSize(NSSize::new(width, height));

        let ctx = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&ctx));

        NSColor::blackColor().setFill();
        let ear_r = if square_top_corners {
            top_ear_radius
                .max(0.0)
                .min((width / 2.0 - 1.0).max(0.0))
                .min(height / 2.0)
        } else {
            0.0
        };
        let body_w = (width - 2.0 * ear_r).max(0.0);
        let r = corner_radius
            .max(0.0)
            .min(body_w / 2.0)
            .min(if ear_r > 0.0 {
                (height - ear_r).max(0.0)
            } else {
                height / 2.0
            });
        let path = if square_top_corners && ear_r > 0.0 {
            let p = NSBezierPath::bezierPath();
            // Non-flipped AppKit coordinates: y = 0 is bottom, y = height is top.
            // Top edge: (0, height) -> (width, height)
            p.moveToPoint(NSPoint::new(0.0, height));
            p.lineToPoint(NSPoint::new(width, height));
            // Top-right concave quarter-circle arc (center (width, height - ear_r), radius ear_r):
            // (width, height) [90°] -> (width - ear_r, height - ear_r) [180°], counter-clockwise.
            p.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
                NSPoint::new(width, height - ear_r),
                ear_r,
                90.0,
                180.0,
                false,
            );
            // Right vertical side: (width - ear_r, height - ear_r) -> (width - ear_r, r)
            p.lineToPoint(NSPoint::new(width - ear_r, r));
            // Bottom-right convex arc: (width - ear_r, r) -> (width - ear_r - r, 0)
            if r > 0.0 {
                p.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
                    NSPoint::new(width - ear_r - r, r),
                    r,
                    0.0,
                    -90.0,
                    true,
                );
            }
            // Bottom edge: (width - ear_r - r, 0) -> (ear_r + r, 0)
            p.lineToPoint(NSPoint::new(ear_r + r, 0.0));
            // Bottom-left convex arc: (ear_r + r, 0) -> (ear_r, r)
            if r > 0.0 {
                p.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
                    NSPoint::new(ear_r + r, r),
                    r,
                    -90.0,
                    -180.0,
                    true,
                );
            }
            // Left vertical side: (ear_r, r) -> (ear_r, height - ear_r)
            p.lineToPoint(NSPoint::new(ear_r, height - ear_r));
            // Top-left concave quarter-circle arc (center (0, height - ear_r), radius ear_r):
            // (ear_r, height - ear_r) [0°] -> (0, height) [90°], counter-clockwise.
            p.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
                NSPoint::new(0.0, height - ear_r),
                ear_r,
                0.0,
                90.0,
                false,
            );
            p.closePath();
            p
        } else if square_top_corners && r > 0.0 {
            let p = NSBezierPath::bezierPath();
            // Non-flipped AppKit coordinates: y = 0 is bottom, y = height is top.
            p.moveToPoint(NSPoint::new(0.0, height));
            p.lineToPoint(NSPoint::new(width, height));
            p.lineToPoint(NSPoint::new(width, r));
            p.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
                NSPoint::new(width - r, r),
                r,
                0.0,
                -90.0,
                true,
            );
            p.lineToPoint(NSPoint::new(r, 0.0));
            p.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
                NSPoint::new(r, r),
                r,
                -90.0,
                -180.0,
                true,
            );
            p.closePath();
            p
        } else if r > 0.0 {
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
                r,
                r,
            )
        } else {
            NSBezierPath::bezierPathWithRect(NSRect::new(
                NSPoint::new(0.0, 0.0),
                NSSize::new(width, height),
            ))
        };
        path.fill();
        NSGraphicsContext::restoreGraphicsState_class();

        Some(rep)
    }

    /// Renders a concrete Retina-resolution alpha-mask `NSImage` for `NSVisualEffectView.setMaskImage`.
    /// Using Apple's official `maskImage` API clips macOS's behind-window `CABackdropLayer` cleanly
    /// without the 90° rectangular corner artifacts left by `CALayer.cornerRadius`.
    fn build_rounded_mask_image(
        width: f64,
        height: f64,
        corner_radius: f64,
        square_top_corners: bool,
        top_ear_radius: f64,
        scale: f64,
    ) -> Option<Retained<NSImage>> {
        let rep = Self::build_rounded_mask_bitmap(
            width,
            height,
            corner_radius,
            square_top_corners,
            top_ear_radius,
            scale,
        )?;
        let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(width, height));
        image.addRepresentation(&rep);
        Some(image)
    }

    // The overlay view autoresizes with its window, but a full-size bitmap mask
    // keeps its original dimensions. Use AppKit's stretchable mask: only the
    // centre stretches, leaving the four 24pt corners at their CSS radius.
    fn overlay_mask() -> Option<Retained<NSImage>> {
        const R: f64 = 24.0;
        const SIDE: f64 = 2.0 * R + 2.0;
        // AppKit uses the selected bitmap's physical pixels for the non-stretching
        // corners. Supply both backing scales so a 1x screen never gets a 2x cap.
        let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(SIDE, SIDE));
        for scale in [1.0, 2.0] {
            let rep = Self::build_rounded_mask_bitmap(SIDE, SIDE, R, false, 0.0, scale)?;
            image.addRepresentation(&rep);
        }
        image.setCapInsets(NSEdgeInsets {
            top: R,
            left: R,
            bottom: R,
            right: R,
        });
        image.setResizingMode(NSImageResizingMode::Stretch);
        Some(image)
    }

    /// Resolves the live backing scale factor for `window`, preferring its active `NSScreen`'s
    /// `backingScaleFactor` (which updates immediately on `2x <-> 1x` display transitions even
    /// before `NSWindow.backingScaleFactor` finishes settling).
    fn effective_backing_scale(window: &NSWindow) -> f64 {
        window
            .screen()
            .map(|s| s.backingScaleFactor())
            .unwrap_or_else(|| window.backingScaleFactor())
            .clamp(1.0, 4.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_vibrancy_mask_image(
        vev: &NSVisualEffectView,
        width: f64,
        height: f64,
        corner_radius: f64,
        square_top_corners: bool,
        top_ear_radius: f64,
        scale: f64,
        cache_slot: &mut Option<VibrancyMaskKey>,
    ) {
        if width < 1.0 || height < 1.0 {
            return;
        }
        let scale = scale.clamp(1.0, 4.0);
        let effective_ear = if square_top_corners {
            top_ear_radius.max(0.0)
        } else {
            0.0
        };
        let key = VibrancyMaskKey::new(
            width,
            height,
            corner_radius,
            square_top_corners,
            effective_ear,
            scale,
        );
        if *cache_slot == Some(key) {
            return;
        }
        if let Some(mask) = Self::build_rounded_mask_image(
            width,
            height,
            corner_radius,
            square_top_corners,
            effective_ear,
            scale,
        ) {
            // Only tear down the mask layer on a new display/scale. During a
            // spring, replace the image directly without an unmasked frame.
            if key.needs_layer_reset(*cache_slot) {
                vev.setMaskImage(None);
            }
            vev.setMaskImage(Some(&mask));
            if let Some(layer) = vev.layer() {
                layer.setContentsScale(scale);
                layer.setBorderWidth(0.0);
                layer.setShadowOpacity(0.0);
                layer.setCornerRadius(0.0);
                layer.setMasksToBounds(false);
            }
            vev.setNeedsDisplay(true);
            *cache_slot = Some(key);
        }
    }

    fn apply_hud_vibrancy(
        window: &NSWindow,
        vev: &NSVisualEffectView,
        rect: &ActiveRect,
        theme: GlassTheme,
        vibrancy_cache: &mut HudVibrancyCache,
    ) {
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        let theme = rect.hud_theme(theme);
        if vibrancy_cache.theme != Some(theme) {
            apply_vibrancy_theme(vev, theme);
            vibrancy_cache.theme = Some(theme);
        }
        if !rect.vibrancy_enabled
            || !uses_native_vibrancy(theme)
            || rect.width <= 1.0
            || rect.height <= 1.0
        {
            vev.setHidden(true);
        } else if let Some(content_view) = window.contentView() {
            let bounds = content_view.bounds();
            let is_flipped = content_view.isFlipped();
            // No inset: the alpha mask already follows the WebView's exact rounded silhouette.
            // Any inset leaves a hairline strip where the desktop shows through at the screen
            // edge (the visible "seam" above a flush-top island).
            let (vx, vy, vw, vh) =
                active_rect_to_macos_view_frame(rect, bounds.size.height, is_flipped);
            let (clamped_x, clamped_y, clamped_w, clamped_h) =
                clamp_vibrancy_frame_to_bounds(vx, vy, vw, vh, bounds);
            if clamped_w < 1.0 || clamped_h < 1.0 {
                vev.setHidden(true);
            } else {
                vev.setFrame(CGRect::new(
                    CGPoint::new(clamped_x, clamped_y),
                    CGSize::new(clamped_w, clamped_h),
                ));
                let scale = Self::effective_backing_scale(window);
                Self::apply_vibrancy_mask_image(
                    vev,
                    clamped_w,
                    clamped_h,
                    rect.corner_radius.max(0.0),
                    rect.square_top_corners,
                    if rect.square_top_corners {
                        rect.top_ear_radius.max(0.0)
                    } else {
                        0.0
                    },
                    scale,
                    &mut vibrancy_cache.mask,
                );
                vev.setHidden(false);
            }
        }
        CATransaction::commit();
    }

    fn position_window_on_screen(
        window: &NSWindow,
        envelope: HudEnvelope,
        placement: PlacementMode,
        floating_offset: Option<(f64, f64)>,
        mtm: MainThreadMarker,
        log_info: bool,
    ) -> Result<MonitorMetrics, PlatformError> {
        let (screen, idx) =
            Self::resolve_target_screen(mtm).ok_or_else(|| PlatformError::Failed {
                detail: "no_macos_screen_available".into(),
            })?;
        let metrics = Self::screen_to_metrics(&screen, idx);
        let (x, y, width, height) =
            envelope.compute_macos_frame_with_offset(&metrics, placement, floating_offset);
        let target_rect = CGRect::new(CGPoint::new(x, y), CGSize::new(width, height));
        window.setFrame_display(target_rect, true);
        window.setHasShadow(false);
        window.invalidateShadow();

        if log_info {
            let actual = window.frame();
            let screen_frame = screen.frame();
            let visible_frame = screen.visibleFrame();
            tracing::info!(
                monitor = %metrics.id,
                scale = metrics.scale_factor,
                has_notch = metrics.has_hardware_notch,
                ?placement,
                ?floating_offset,
                window_level = window.level(),
                window_x = actual.origin.x,
                window_y = actual.origin.y,
                window_w = actual.size.width,
                window_h = actual.size.height,
                window_max_y = actual.origin.y + actual.size.height,
                screen_origin_x = screen_frame.origin.x,
                screen_origin_y = screen_frame.origin.y,
                screen_w = screen_frame.size.width,
                screen_max_y = screen_frame.origin.y + screen_frame.size.height,
                visible_max_y = visible_frame.origin.y + visible_frame.size.height,
                "positioned macOS Toprail HUD panel"
            );
        }
        Ok(metrics)
    }

    fn handle_screen_parameters_changed(inner_arc: &Arc<Mutex<MacOsWindowInner>>, reason: &str) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let (
            window_ptr,
            vev_ptr,
            envelope,
            placement,
            floating_offset,
            rect,
            glass_theme,
            monitor_cb,
        ) = {
            let Ok(mut guard) = inner_arc.lock() else {
                return;
            };
            // Always invalidate cached alpha masks on any screen/backing-scale change so macOS
            // re-rasterizes masks at the new backingScaleFactor and logical dimensions.
            guard.hud_vibrancy_cache = HudVibrancyCache::default();
            (
                guard.window_ptr,
                guard.hud_vibrancy_ptr,
                guard.envelope,
                guard.placement,
                guard.floating_offset,
                guard.region.rect,
                guard.glass_theme,
                guard.monitor_changed_cb.clone(),
            )
        };

        let Some(win_ptr) = window_ptr else {
            return;
        };
        let window: &NSWindow = unsafe { &*(win_ptr as *const NSWindow) };
        match Self::position_window_on_screen(
            window,
            envelope,
            placement,
            floating_offset,
            mtm,
            true,
        ) {
            Ok(metrics) => {
                let mut adjusted_rect = rect;
                if let Some(content_view) = window.contentView() {
                    let bounds = content_view.bounds();
                    // Verify every non-vibrancy subview (WKWebView) fills contentView.bounds cleanly.
                    let subviews = content_view.subviews();
                    for idx in 0..subviews.count() {
                        let subview = subviews.objectAtIndex(idx);
                        let sub_ptr = Retained::as_ptr(&subview) as usize;
                        if Some(sub_ptr) == vev_ptr {
                            continue;
                        }
                        let sub_frame = subview.frame();
                        if (sub_frame.origin.x - bounds.origin.x).abs() > 0.5
                            || (sub_frame.origin.y - bounds.origin.y).abs() > 0.5
                            || (sub_frame.size.width - bounds.size.width).abs() > 0.5
                            || (sub_frame.size.height - bounds.size.height).abs() > 0.5
                        {
                            subview.setFrame(bounds);
                        }
                    }
                    adjusted_rect = recenter_active_rect_for_bounds(rect, bounds.size.width);
                }

                tracing::info!(
                    reason,
                    monitor = %metrics.id,
                    width = metrics.width_logical,
                    height = metrics.height_logical,
                    scale = metrics.scale_factor,
                    has_notch = metrics.has_hardware_notch,
                    "repositioned macOS HUD panel after display/space change"
                );
                let mut vibrancy_cache = HudVibrancyCache::default();
                let mut next_vev_ptr = vev_ptr;
                if let Some(old_vp) = vev_ptr {
                    // Recreate the HUD `NSVisualEffectView` on screen/backing-scale transitions so
                    // AppKit flushes its cached `CABackdropLayer` / `_maskLayer` `contentsScale`
                    // (which otherwise stays stuck at 2x when moving to a 1x external display).
                    if let Some(content_view) = window.contentView() {
                        let old_vev: &NSVisualEffectView =
                            unsafe { &*(old_vp as *const NSVisualEffectView) };
                        old_vev.removeFromSuperview();

                        let new_vev = Self::create_vibrancy_view(mtm, CGRect::ZERO, glass_theme);
                        new_vev.setAutoresizingMask(NSAutoresizingMaskOptions::empty());
                        new_vev.setHidden(true);
                        content_view.addSubview_positioned_relativeTo(
                            &new_vev,
                            NSWindowOrderingMode::Below,
                            None,
                        );
                        let new_ptr = Retained::as_ptr(&new_vev) as usize;
                        next_vev_ptr = Some(new_ptr);
                        if let Ok(mut guard) = inner_arc.lock() {
                            guard.hud_vibrancy_ptr = Some(new_ptr);
                            guard.hud_vibrancy_cache = HudVibrancyCache::default();
                        }
                        Self::apply_hud_vibrancy(
                            window,
                            &new_vev,
                            &adjusted_rect,
                            glass_theme,
                            &mut vibrancy_cache,
                        );
                    } else {
                        let vev: &NSVisualEffectView =
                            unsafe { &*(old_vp as *const NSVisualEffectView) };
                        vev.setAutoresizingMask(NSAutoresizingMaskOptions::empty());
                        Self::apply_hud_vibrancy(
                            window,
                            vev,
                            &adjusted_rect,
                            glass_theme,
                            &mut vibrancy_cache,
                        );
                    }
                }
                if let Ok(mut guard) = inner_arc.lock() {
                    guard.last_monitor = Some(metrics.clone());
                    guard.region.rect = adjusted_rect;
                    guard.hud_vibrancy_ptr = next_vev_ptr;
                    guard.hud_vibrancy_cache = vibrancy_cache;
                }
                Self::apply_mouse_hit_test(inner_arc);
                if let Some(cb) = monitor_cb {
                    cb(metrics);
                }
            }
            Err(err) => {
                tracing::warn!(reason, error = %err, "failed to reposition macOS HUD panel on screen change");
            }
        }
    }

    fn schedule_delayed_screen_resync(
        inner_arc: &Arc<Mutex<MacOsWindowInner>>,
        gen_counter: &Arc<AtomicU64>,
    ) {
        let expected_gen = gen_counter.fetch_add(1, Ordering::SeqCst) + 1;
        let inner_bg = Arc::clone(inner_arc);
        let gen_bg = Arc::clone(gen_counter);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(250));
            if gen_bg.load(Ordering::SeqCst) != expected_gen {
                return;
            }
            let inner_main = Arc::clone(&inner_bg);
            let gen_main = Arc::clone(&gen_bg);
            let block = RcBlock::new(move || {
                if gen_main.load(Ordering::SeqCst) != expected_gen {
                    return;
                }
                Self::handle_screen_parameters_changed(
                    &inner_main,
                    "screen_parameters_changed_settled",
                );
            });
            unsafe {
                NSOperationQueue::mainQueue().addOperationWithBlock(&block);
            }
        });
    }

    fn install_screen_observers(&self) {
        self.remove_screen_observers();
        let main_queue = NSOperationQueue::mainQueue();
        let window_ptr = self.inner.lock().ok().and_then(|g| g.window_ptr);

        let inner_screen = Arc::clone(&self.inner);
        let gen_screen = Arc::clone(&self.screen_resync_gen);
        let screen_block = RcBlock::new(move |_note: NonNull<NSNotification>| {
            Self::handle_screen_parameters_changed(&inner_screen, "screen_parameters_changed");
            Self::schedule_delayed_screen_resync(&inner_screen, &gen_screen);
        });
        let screen_obs = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSApplicationDidChangeScreenParametersNotification),
                None,
                Some(&main_queue),
                &screen_block,
            )
        };

        let inner_space = Arc::clone(&self.inner);
        let space_block = RcBlock::new(move |_note: NonNull<NSNotification>| {
            Self::handle_screen_parameters_changed(&inner_space, "active_space_changed");
        });
        let space_obs = unsafe {
            NSWorkspace::sharedWorkspace()
                .notificationCenter()
                .addObserverForName_object_queue_usingBlock(
                    Some(NSWorkspaceActiveSpaceDidChangeNotification),
                    None,
                    Some(&main_queue),
                    &space_block,
                )
        };

        let (window_backing_obs, window_screen_obs) = if let Some(win_ptr) = window_ptr {
            let win_obj: &AnyObject = unsafe { &*(win_ptr as *const AnyObject) };

            let inner_backing = Arc::clone(&self.inner);
            let backing_block = RcBlock::new(move |_note: NonNull<NSNotification>| {
                Self::handle_screen_parameters_changed(
                    &inner_backing,
                    "window_backing_properties_changed",
                );
            });
            let backing_obs = unsafe {
                NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                    Some(NSWindowDidChangeBackingPropertiesNotification),
                    Some(win_obj),
                    Some(&main_queue),
                    &backing_block,
                )
            };

            let inner_win_screen = Arc::clone(&self.inner);
            let win_screen_block = RcBlock::new(move |_note: NonNull<NSNotification>| {
                Self::handle_screen_parameters_changed(&inner_win_screen, "window_screen_changed");
            });
            let win_screen_obs = unsafe {
                NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                    Some(NSWindowDidChangeScreenNotification),
                    Some(win_obj),
                    Some(&main_queue),
                    &win_screen_block,
                )
            };

            (
                Some(MonitorHandle(Retained::into_raw(backing_obs) as usize)),
                Some(MonitorHandle(Retained::into_raw(win_screen_obs) as usize)),
            )
        } else {
            (None, None)
        };

        if let Ok(mut guard) = self.inner.lock() {
            guard.screen_observer = Some(MonitorHandle(Retained::into_raw(screen_obs) as usize));
            guard.space_observer = Some(MonitorHandle(Retained::into_raw(space_obs) as usize));
            guard.window_backing_observer = window_backing_obs;
            guard.window_screen_observer = window_screen_obs;
        }

        tracing::info!(
            "registered macOS screen, backing-properties, window-screen & active-space observers"
        );
    }

    fn remove_hover_monitors(&self) {
        let (global, local) = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            guard.hover_cb = None;
            (guard.global_monitor.take(), guard.local_monitor.take())
        };
        for handle in [global, local].into_iter().flatten() {
            let ptr = handle.0 as *mut AnyObject;
            if !ptr.is_null() {
                unsafe {
                    if let Some(obj) = Retained::from_raw(ptr) {
                        NSEvent::removeMonitor(&obj);
                    }
                }
            }
        }
    }

    fn remove_screen_observers(&self) {
        // Cancel any pending delayed screen resync timer.
        self.screen_resync_gen.fetch_add(1, Ordering::SeqCst);
        let (screen_obs, space_obs, backing_obs, win_screen_obs) = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            (
                guard.screen_observer.take(),
                guard.space_observer.take(),
                guard.window_backing_observer.take(),
                guard.window_screen_observer.take(),
            )
        };
        for handle in [screen_obs, backing_obs, win_screen_obs]
            .into_iter()
            .flatten()
        {
            let ptr = handle.0 as *mut AnyObject;
            if !ptr.is_null() {
                unsafe {
                    if let Some(obj) = Retained::from_raw(ptr) {
                        NSNotificationCenter::defaultCenter().removeObserver(&obj);
                    }
                }
            }
        }
        if let Some(handle) = space_obs {
            let ptr = handle.0 as *mut AnyObject;
            if !ptr.is_null() {
                unsafe {
                    if let Some(obj) = Retained::from_raw(ptr) {
                        NSWorkspace::sharedWorkspace()
                            .notificationCenter()
                            .removeObserver(&obj);
                    }
                }
            }
        }
    }
}

impl Drop for MacOsWindowController {
    fn drop(&mut self) {
        self.stop_hover_tracking();
        self.remove_screen_observers();
    }
}

impl PlatformWindowOps for MacOsWindowController {
    fn capability(&self) -> WindowingCapability {
        WindowingCapability::MacOsNsPanel
    }

    fn fallback_mode(&self) -> FallbackMode {
        FallbackMode::None
    }

    fn configure_hud_window(
        &self,
        handle: NativeWindowHandle,
        envelope: HudEnvelope,
        placement: PlacementMode,
    ) -> Result<MonitorMetrics, PlatformError> {
        let mtm = MainThreadMarker::new().ok_or(PlatformError::MainThreadRequired)?;
        let raw_ptr = match handle {
            NativeWindowHandle::MacOsNsWindow(ptr) if !ptr.is_null() => ptr,
            _ => {
                return Err(PlatformError::InvalidArgument {
                    detail: "expected_non_null_macos_ns_window".into(),
                });
            }
        };

        // Run app as an accessory (tray-only, no Dock icon, no app-activation stealing).
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

        // Convert the Tauri NSWindow into our ToprailHudPanel subclass of NSPanel.
        unsafe {
            let panel_cls = hud_panel_class();
            objc2::ffi::object_setClass(raw_ptr.cast(), (panel_cls as *const AnyClass).cast());
        }

        let panel: &NSPanel = unsafe { &*(raw_ptr as *const NSPanel) };
        let window: &NSWindow = panel;

        ALLOWS_KEY_FOCUS.store(false, Ordering::SeqCst);
        window.setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel);
        // NOTE: Do NOT call `panel.setFloatingPanel(true)` — AppKit's `setFloatingPanel:` resets
        // `window.level` back down to `NSFloatingWindowLevel` (3), below the menu bar (24).
        window.setLevel(NSStatusWindowLevel);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        window.setHidesOnDeactivate(false);
        window.setOpaque(false);
        window.setHasShadow(false);
        window.invalidateShadow();
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setIgnoresMouseEvents(false);

        let (glass_theme, floating_offset) = self
            .inner
            .lock()
            .map(|g| (g.glass_theme, g.floating_offset))
            .unwrap_or((GlassTheme::Obsidian, None));

        // Mount a real behind-window NSVisualEffectView BELOW WKWebView inside panel.contentView.
        let hud_vibrancy_ptr = if let Some(content_view) = window.contentView() {
            content_view.setWantsLayer(true);
            if let Some(layer) = content_view.layer() {
                layer.setBorderWidth(0.0);
                layer.setShadowOpacity(0.0);
            }
            let existing = self.inner.lock().ok().and_then(|g| g.hud_vibrancy_ptr);
            if let Some(ptr) = existing {
                Some(ptr)
            } else {
                let vev = Self::create_vibrancy_view(mtm, CGRect::ZERO, glass_theme);
                vev.setAutoresizingMask(NSAutoresizingMaskOptions::empty());
                vev.setHidden(true);
                content_view.addSubview_positioned_relativeTo(
                    &vev,
                    NSWindowOrderingMode::Below,
                    None,
                );
                let ptr = Retained::as_ptr(&vev) as usize;
                tracing::info!(
                    subview_count = content_view.subviews().count(),
                    content_is_flipped = content_view.isFlipped(),
                    ?glass_theme,
                    "mounted behind-window NSVisualEffectView with maskImage support under HUD WKWebView"
                );
                Some(ptr)
            }
        } else {
            None
        };

        let metrics = Self::position_window_on_screen(
            window,
            envelope,
            placement,
            floating_offset,
            mtm,
            true,
        )?;
        window.orderFrontRegardless();

        let (current_rect, mut vibrancy_cache) = {
            if let Ok(mut guard) = self.inner.lock() {
                guard.window_ptr = Some(raw_ptr as usize);
                guard.hud_vibrancy_ptr = hud_vibrancy_ptr;
                guard.hud_vibrancy_cache = HudVibrancyCache::default();
                guard.envelope = envelope;
                guard.placement = placement;
                guard.last_monitor = Some(metrics.clone());
                (guard.region.rect, guard.hud_vibrancy_cache)
            } else {
                (
                    InteractiveRegionState::default().rect,
                    HudVibrancyCache::default(),
                )
            }
        };

        if let Some(vev_ptr) = hud_vibrancy_ptr {
            let vev: &NSVisualEffectView = unsafe { &*(vev_ptr as *const NSVisualEffectView) };
            Self::apply_hud_vibrancy(window, vev, &current_rect, glass_theme, &mut vibrancy_cache);
            if let Ok(mut guard) = self.inner.lock() {
                guard.hud_vibrancy_cache = vibrancy_cache;
            }
        }

        self.install_screen_observers();
        Self::apply_mouse_hit_test(&self.inner);
        Ok(metrics)
    }

    fn update_active_rect(&self, rect: ActiveRect) -> Result<(), PlatformError> {
        let wants_keyboard = rect.wants_keyboard;
        let (window_ptr, vibrancy_ptr, glass_theme, mut vibrancy_cache) = {
            if let Ok(mut guard) = self.inner.lock() {
                guard.region.rect = rect;
                (
                    guard.window_ptr,
                    guard.hud_vibrancy_ptr,
                    guard.glass_theme,
                    guard.hud_vibrancy_cache,
                )
            } else {
                (
                    None,
                    None,
                    GlassTheme::Obsidian,
                    HudVibrancyCache::default(),
                )
            }
        };
        if MainThreadMarker::new().is_some() {
            if let (Some(win_ptr), Some(vev_ptr)) = (window_ptr, vibrancy_ptr) {
                let window: &NSWindow = unsafe { &*(win_ptr as *const NSWindow) };
                let vev: &NSVisualEffectView = unsafe { &*(vev_ptr as *const NSVisualEffectView) };
                Self::apply_hud_vibrancy(window, vev, &rect, glass_theme, &mut vibrancy_cache);
                if let Ok(mut guard) = self.inner.lock() {
                    guard.hud_vibrancy_cache = vibrancy_cache;
                }
            }
        }
        Self::apply_mouse_hit_test(&self.inner);
        self.set_keyboard_focus(wants_keyboard)
    }

    fn set_keyboard_focus(&self, wants_keyboard: bool) -> Result<(), PlatformError> {
        let prev = ALLOWS_KEY_FOCUS.swap(wants_keyboard, Ordering::SeqCst);
        let Some(_mtm) = MainThreadMarker::new() else {
            return Ok(());
        };
        let (window_ptr, vibrancy_ptr) = self
            .inner
            .lock()
            .ok()
            .map(|g| (g.window_ptr, g.hud_vibrancy_ptr))
            .unwrap_or((None, None));
        let Some(ptr) = window_ptr else {
            return Ok(());
        };
        let window: &NSWindow = unsafe { &*(ptr as *const NSWindow) };

        if wants_keyboard {
            if !window.isKeyWindow() {
                window.makeKeyWindow();
            }
            // Restore WKWebView as first responder if a prior non-keyboard state cleared it,
            // so clicking an inline <textarea>/<input> inside the expanded HUD accepts typing
            // & IME immediately without requiring a second click.
            let needs_responder = match window.firstResponder() {
                None => true,
                Some(resp) => std::ptr::eq(
                    Retained::as_ptr(&resp).cast::<c_void>(),
                    (window as *const NSWindow).cast::<c_void>(),
                ),
            };
            if needs_responder {
                if let Some(content_view) = window.contentView() {
                    let subviews = content_view.subviews();
                    for idx in (0..subviews.count()).rev() {
                        let subview = subviews.objectAtIndex(idx);
                        let sub_ptr = Retained::as_ptr(&subview) as usize;
                        if Some(sub_ptr) == vibrancy_ptr {
                            continue;
                        }
                        if window.makeFirstResponder(Some(&subview)) {
                            break;
                        }
                    }
                }
            }
        } else if prev || window.isKeyWindow() {
            let _ = window.makeFirstResponder(None);
            // Return keyboard focus cleanly to the user's prior frontmost application.
            let workspace = NSWorkspace::sharedWorkspace();
            if let Some(front) = workspace.frontmostApplication() {
                let current_pid = std::process::id() as i32;
                if front.processIdentifier() != current_pid {
                    #[allow(deprecated)]
                    let _ = front.activateWithOptions(NSApplicationActivationOptions::empty());
                }
            }
        }
        Ok(())
    }

    fn set_placement(&self, placement: PlacementMode) -> Result<(), PlatformError> {
        let mtm = MainThreadMarker::new().ok_or(PlatformError::MainThreadRequired)?;
        let (window_ptr, envelope, floating_offset) = {
            let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
                detail: "window_lock_poisoned".into(),
            })?;
            guard.placement = placement;
            (guard.window_ptr, guard.envelope, guard.floating_offset)
        };
        if let Some(ptr) = window_ptr {
            let window: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
            let metrics = Self::position_window_on_screen(
                window,
                envelope,
                placement,
                floating_offset,
                mtm,
                true,
            )?;
            if let Ok(mut guard) = self.inner.lock() {
                guard.last_monitor = Some(metrics);
            }
            Self::apply_mouse_hit_test(&self.inner);
        }
        Ok(())
    }

    fn set_floating_offset(&self, offset: Option<(f64, f64)>) -> Result<(), PlatformError> {
        let (window_ptr, envelope, placement, last_monitor) = {
            let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
                detail: "window_lock_poisoned".into(),
            })?;
            guard.floating_offset = offset;
            (
                guard.window_ptr,
                guard.envelope,
                guard.placement,
                guard.last_monitor.clone(),
            )
        };
        let Some(mtm) = MainThreadMarker::new() else {
            return Ok(());
        };
        if placement == PlacementMode::FloatingTop {
            if let Some(ptr) = window_ptr {
                let window: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
                // Keep anchored to the window's current monitor during live drag so edges never teleport.
                let metrics = window
                    .screen()
                    .map(|s| Self::screen_to_metrics(&s, 0))
                    .or(last_monitor)
                    .or_else(|| {
                        Self::resolve_target_screen(mtm)
                            .map(|(s, idx)| Self::screen_to_metrics(&s, idx))
                    });
                if let Some(m) = metrics {
                    let (x, y, width, height) =
                        envelope.compute_macos_frame_with_offset(&m, placement, offset);
                    let target_rect = CGRect::new(CGPoint::new(x, y), CGSize::new(width, height));
                    window.setFrame_display(target_rect, true);
                    Self::apply_mouse_hit_test(&self.inner);
                }
            }
        }
        Ok(())
    }

    fn set_glass_theme(&self, theme: GlassTheme) -> Result<(), PlatformError> {
        let (window_ptr, hud_vev_ptr, overlay_vev_ptr, rect, mut vibrancy_cache) = {
            let mut guard = self.inner.lock().map_err(|_| PlatformError::Failed {
                detail: "window_lock_poisoned".into(),
            })?;
            guard.glass_theme = theme;
            (
                guard.window_ptr,
                guard.hud_vibrancy_ptr,
                guard.overlay_vibrancy_ptr,
                guard.region.rect,
                guard.hud_vibrancy_cache,
            )
        };

        if MainThreadMarker::new().is_some() {
            if let (Some(win_ptr), Some(vev_ptr)) = (window_ptr, hud_vev_ptr) {
                let window: &NSWindow = unsafe { &*(win_ptr as *const NSWindow) };
                let vev: &NSVisualEffectView = unsafe { &*(vev_ptr as *const NSVisualEffectView) };
                Self::apply_hud_vibrancy(window, vev, &rect, theme, &mut vibrancy_cache);
                if let Ok(mut guard) = self.inner.lock() {
                    guard.hud_vibrancy_cache = vibrancy_cache;
                }
            }
            if let Some(overlay_ptr) = overlay_vev_ptr {
                let vev: &NSVisualEffectView =
                    unsafe { &*(overlay_ptr as *const NSVisualEffectView) };
                CATransaction::begin();
                CATransaction::setDisableActions(true);
                apply_vibrancy_theme(vev, theme);
                vev.setHidden(!uses_native_vibrancy(theme));
                CATransaction::commit();
            }
        }
        Ok(())
    }

    fn configure_overlay_window(
        &self,
        handle: NativeWindowHandle,
        theme: GlassTheme,
    ) -> Result<(), PlatformError> {
        let mtm = MainThreadMarker::new().ok_or(PlatformError::MainThreadRequired)?;
        let raw_ptr = match handle {
            NativeWindowHandle::MacOsNsWindow(ptr) if !ptr.is_null() => ptr,
            _ => {
                return Err(PlatformError::InvalidArgument {
                    detail: "expected_non_null_macos_overlay_ns_window".into(),
                });
            }
        };

        let window: &NSWindow = unsafe { &*(raw_ptr as *const NSWindow) };
        window.setOpaque(false);
        window.setHasShadow(false);
        window.invalidateShadow();
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setMovable(true);
        window.setMovableByWindowBackground(false);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );

        let overlay_vibrancy_ptr = if let Some(content_view) = window.contentView() {
            content_view.setWantsLayer(true);
            if let Some(layer) = content_view.layer() {
                layer.setBorderWidth(0.0);
                layer.setShadowOpacity(0.0);
            }
            let bounds = content_view.bounds();
            let existing = self.inner.lock().ok().and_then(|g| g.overlay_vibrancy_ptr);
            if let Some(ptr) = existing {
                let vev: &NSVisualEffectView = unsafe { &*(ptr as *const NSVisualEffectView) };
                CATransaction::begin();
                CATransaction::setDisableActions(true);
                apply_vibrancy_theme(vev, theme);
                vev.setHidden(!uses_native_vibrancy(theme));
                vev.setFrame(bounds);
                CATransaction::commit();
                Some(ptr)
            } else {
                let vev = Self::create_vibrancy_view(mtm, bounds, theme);
                vev.setAutoresizingMask(
                    NSAutoresizingMaskOptions::ViewWidthSizable
                        | NSAutoresizingMaskOptions::ViewHeightSizable,
                );
                if let Some(mask) = Self::overlay_mask() {
                    vev.setMaskImage(Some(&mask));
                }
                vev.setHidden(!uses_native_vibrancy(theme));
                content_view.addSubview_positioned_relativeTo(
                    &vev,
                    NSWindowOrderingMode::Below,
                    None,
                );
                let ptr = Retained::as_ptr(&vev) as usize;
                tracing::info!(
                    subview_count = content_view.subviews().count(),
                    ?theme,
                    "mounted behind-window NSVisualEffectView with maskImage under Overlay WKWebView"
                );
                Some(ptr)
            }
        } else {
            None
        };

        if let Ok(mut guard) = self.inner.lock() {
            guard.glass_theme = theme;
            guard.overlay_vibrancy_ptr = overlay_vibrancy_ptr;
        }
        Ok(())
    }

    fn activate_and_focus_window(&self, handle: NativeWindowHandle) -> Result<(), PlatformError> {
        let mtm = MainThreadMarker::new().ok_or(PlatformError::MainThreadRequired)?;
        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        if let NativeWindowHandle::MacOsNsWindow(ptr) = handle {
            if !ptr.is_null() {
                let window: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
                window.setMovable(true);
                window.makeKeyAndOrderFront(None);
            }
        }
        Ok(())
    }

    fn start_hover_tracking(&self, on_hover: HoverCallback) -> Result<(), PlatformError> {
        let _mtm = MainThreadMarker::new().ok_or(PlatformError::MainThreadRequired)?;
        self.remove_hover_monitors();

        let inner_global = Arc::clone(&self.inner);
        let global_block = RcBlock::new(move |_event: NonNull<NSEvent>| {
            Self::apply_mouse_hit_test(&inner_global);
        });
        let global_monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
            NSEventMask::MouseMoved,
            &global_block,
        );

        let inner_local = Arc::clone(&self.inner);
        let local_block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            Self::apply_mouse_hit_test(&inner_local);
            event.as_ptr()
        });
        let local_monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::MouseMoved,
                &local_block,
            )
        };

        if let Ok(mut guard) = self.inner.lock() {
            guard.hover_cb = Some(on_hover);
            guard.global_monitor =
                global_monitor.map(|m| MonitorHandle(Retained::into_raw(m) as usize));
            guard.local_monitor =
                local_monitor.map(|m| MonitorHandle(Retained::into_raw(m) as usize));
        }

        Self::apply_mouse_hit_test(&self.inner);
        Ok(())
    }

    fn stop_hover_tracking(&self) {
        self.remove_hover_monitors();
        self.remove_screen_observers();
    }

    fn set_monitor_changed_callback(&self, cb: Option<MonitorChangedCallback>) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.monitor_changed_cb = cb;
        }
    }

    fn reposition_hud_window(&self) -> Result<Option<MonitorMetrics>, PlatformError> {
        let _mtm = MainThreadMarker::new().ok_or(PlatformError::MainThreadRequired)?;
        Self::handle_screen_parameters_changed(&self.inner, "manual_reposition");
        Ok(self.inner.lock().ok().and_then(|g| g.last_monitor.clone()))
    }

    fn current_monitor_metrics(&self) -> Option<MonitorMetrics> {
        if let Some(mtm) = MainThreadMarker::new() {
            if let Some((screen, idx)) = Self::resolve_target_screen(mtm) {
                return Some(Self::screen_to_metrics(&screen, idx));
            }
        }
        self.inner.lock().ok().and_then(|g| g.last_monitor.clone())
    }
}

// ============================================================================
// Clipboard Concealment & Frontmost App Inspection (macOS)
// ============================================================================

/// Inspects `NSPasteboard::generalPasteboard().types()` BEFORE reading clipboard text,
/// honoring standard macOS password-manager concealment markers plus frontmost app identity.
pub fn inspect_pasteboard_concealment() -> ClipboardInspection {
    let pasteboard = NSPasteboard::generalPasteboard();
    let type_strings: Vec<String> = pasteboard
        .types()
        .map(|arr| arr.iter().map(|t| t.to_string()).collect())
        .unwrap_or_default();
    let refs: Vec<&str> = type_strings.iter().map(String::as_str).collect();
    let (is_concealed, is_transient, matched_marker) = classify_macos_pasteboard_types(&refs);

    let source_app = frontmost_app_name();

    ClipboardInspection {
        is_concealed,
        is_transient,
        source_app,
        matched_marker,
    }
}

/// Returns the frontmost macOS application's bundle identifier (falling back to localized name).
pub fn frontmost_app_name() -> Option<String> {
    let workspace = NSWorkspace::sharedWorkspace();
    let front = workspace.frontmostApplication()?;
    front
        .bundleIdentifier()
        .or_else(|| front.localizedName())
        .map(|s| s.to_string())
}

/// Returns the monotonic `NSPasteboard::generalPasteboard().changeCount()` (zero-cost poll check).
pub fn clipboard_change_count() -> Option<i64> {
    let pasteboard = NSPasteboard::generalPasteboard();
    Some(pasteboard.changeCount() as i64)
}

fn read_pasteboard_string(pasteboard: &NSPasteboard) -> Option<String> {
    let text = pasteboard.stringForType(unsafe { NSPasteboardTypeString })?;
    let s = text.to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn write_pasteboard_string(pasteboard: &NSPasteboard, text: &str) -> bool {
    pasteboard.clearContents();
    let ns = NSString::from_str(text);
    pasteboard.setString_forType(&ns, unsafe { NSPasteboardTypeString })
}

/// Reads plain UTF-8 text from macOS `NSPasteboard::generalPasteboard()`, with safe `pbpaste` fallback.
pub fn read_clipboard_text() -> Result<Option<String>, PlatformError> {
    let pasteboard = NSPasteboard::generalPasteboard();
    if let Some(s) = read_pasteboard_string(&pasteboard) {
        return Ok(Some(s));
    }
    // Check if pasteboard simply has no string type before falling back to pbpaste.
    let has_string_type = pasteboard
        .types()
        .map(|arr| {
            arr.iter().any(|t| {
                let name = t.to_string();
                name == "public.utf8-plain-text" || name == "NSStringPboardType"
            })
        })
        .unwrap_or(false);
    if !has_string_type {
        return Ok(None);
    }

    let out = std::process::Command::new("/usr/bin/pbpaste")
        .output()
        .map_err(PlatformError::Io)?;
    if !out.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    Ok(if text.is_empty() { None } else { Some(text) })
}

/// Writes plain UTF-8 text to macOS `NSPasteboard::generalPasteboard()`, with safe `pbcopy` fallback.
pub fn write_clipboard_text(text: &str) -> Result<(), PlatformError> {
    let pasteboard = NSPasteboard::generalPasteboard();
    if write_pasteboard_string(&pasteboard, text) {
        return Ok(());
    }
    use std::io::Write;
    use std::process::Stdio;
    let mut child = std::process::Command::new("/usr/bin/pbcopy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(PlatformError::Io)?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(PlatformError::Io)?;
    }
    let status = child.wait().map_err(PlatformError::Io)?;
    if status.success() {
        Ok(())
    } else {
        Err(PlatformError::Failed {
            detail: "macos_pbcopy_failed".into(),
        })
    }
}

/// Reads the currently selected text from the focused macOS UI element via Accessibility
/// (`AXSelectedText`) **ONLY** when `AXIsProcessTrusted()` is already true (never prompts or nags).
pub fn read_selected_text_if_trusted() -> Option<String> {
    type CFTypeRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFAllocatorRef = *const c_void;
    type AXUIElementRef = *const c_void;
    type CFIndex = isize;
    type CFTypeID = usize;
    type CFStringEncoding = u32;

    const K_CF_STRING_ENCODING_UTF8: CFStringEncoding = 0x0800_0100;

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> u8;
        fn AXUIElementCreateSystemWide() -> AXUIElementRef;
        fn AXUIElementCopyAttributeValue(
            element: AXUIElementRef,
            attribute: CFStringRef,
            value: *mut CFTypeRef,
        ) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: CFTypeRef);
        fn CFGetTypeID(cf: CFTypeRef) -> CFTypeID;
        fn CFStringGetTypeID() -> CFTypeID;
        fn CFStringCreateWithCString(
            alloc: CFAllocatorRef,
            c_str: *const c_char,
            encoding: CFStringEncoding,
        ) -> CFStringRef;
        fn CFStringGetLength(the_string: CFStringRef) -> CFIndex;
        fn CFStringGetMaximumSizeForEncoding(
            length: CFIndex,
            encoding: CFStringEncoding,
        ) -> CFIndex;
        fn CFStringGetCString(
            the_string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: CFIndex,
            encoding: CFStringEncoding,
        ) -> u8;
    }

    struct CfGuard(CFTypeRef);
    impl Drop for CfGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) };
            }
        }
    }

    unsafe {
        if AXIsProcessTrusted() == 0 {
            return None;
        }

        let sys_wide = AXUIElementCreateSystemWide();
        if sys_wide.is_null() {
            return None;
        }
        let _sys_guard = CfGuard(sys_wide);

        let focused_attr_c = CString::new("AXFocusedUIElement").ok()?;
        let focused_attr = CFStringCreateWithCString(
            std::ptr::null(),
            focused_attr_c.as_ptr(),
            K_CF_STRING_ENCODING_UTF8,
        );
        if focused_attr.is_null() {
            return None;
        }
        let _focused_attr_guard = CfGuard(focused_attr);

        let mut focused_elem: CFTypeRef = std::ptr::null();
        if AXUIElementCopyAttributeValue(sys_wide, focused_attr, &mut focused_elem) != 0
            || focused_elem.is_null()
        {
            return None;
        }
        let _focused_elem_guard = CfGuard(focused_elem);

        let selected_attr_c = CString::new("AXSelectedText").ok()?;
        let selected_attr = CFStringCreateWithCString(
            std::ptr::null(),
            selected_attr_c.as_ptr(),
            K_CF_STRING_ENCODING_UTF8,
        );
        if selected_attr.is_null() {
            return None;
        }
        let _selected_attr_guard = CfGuard(selected_attr);

        let mut selected_val: CFTypeRef = std::ptr::null();
        if AXUIElementCopyAttributeValue(focused_elem, selected_attr, &mut selected_val) != 0
            || selected_val.is_null()
        {
            return None;
        }
        let _selected_val_guard = CfGuard(selected_val);

        if CFGetTypeID(selected_val) != CFStringGetTypeID() {
            return None;
        }

        let len = CFStringGetLength(selected_val);
        if len <= 0 {
            return None;
        }
        let max_bytes = CFStringGetMaximumSizeForEncoding(len, K_CF_STRING_ENCODING_UTF8) + 1;
        if max_bytes <= 1 || max_bytes > 1024 * 1024 {
            return None;
        }
        let mut buf = vec![0u8; max_bytes as usize];
        if CFStringGetCString(
            selected_val,
            buf.as_mut_ptr().cast::<c_char>(),
            max_bytes,
            K_CF_STRING_ENCODING_UTF8,
        ) == 0
        {
            return None;
        }
        let s = CStr::from_ptr(buf.as_ptr().cast::<c_char>())
            .to_string_lossy()
            .into_owned();
        if s.trim().is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

// ============================================================================
// Process Tree & Terminal Focusing (macOS)
// ============================================================================

/// Queries `(parent_pid, tty_path)` for `pid` using macOS `libproc` (`PROC_PIDTBSDINFO`).
pub fn query_process_parent_and_tty(pid: u32) -> Option<(u32, Option<String>)> {
    if pid == 0 {
        return None;
    }
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let written = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTBSDINFO,
            0,
            (&mut info as *mut libc::proc_bsdinfo).cast::<c_void>(),
            size,
        )
    };
    if written <= 0 || (written as usize) < std::mem::size_of::<libc::proc_bsdinfo>() {
        return None;
    }

    let ppid_u32 = info.pbi_ppid;
    let tdev = info.e_tdev as libc::dev_t;
    let tty = if tdev != -1 && info.e_tdev != 0 {
        unsafe {
            let name_ptr: *const c_char = libc::devname(tdev, libc::S_IFCHR);
            if name_ptr.is_null() {
                None
            } else {
                let raw = CStr::from_ptr(name_ptr).to_string_lossy();
                if raw.is_empty() || raw == "??" {
                    None
                } else {
                    Some(format!("/dev/{raw}"))
                }
            }
        }
    } else {
        None
    };

    Some((ppid_u32, tty))
}

/// Walks the macOS process ancestor chain up to `max_depth` hops, returning ancestor PIDs.
pub fn walk_parent_pids_macos(start_pid: u32, max_depth: usize) -> Vec<u32> {
    let mut chain = Vec::new();
    let mut current = start_pid;
    for _ in 0..max_depth {
        if current <= 1 {
            break;
        }
        chain.push(current);
        let Some((ppid, _)) = query_process_parent_and_tty(current) else {
            break;
        };
        if ppid <= 1 || ppid == current {
            break;
        }
        current = ppid;
    }
    chain
}

/// Focuses the macOS GUI terminal/IDE hosting `pid`, optionally selecting the exact TTY tab
/// via AppleScript when `opts.allow_applescript_tab_focus` is enabled.
pub fn focus_session_terminal_macos(
    pid: Option<u32>,
    opts: &TerminalFocusOptions,
) -> Result<(), PlatformError> {
    let Some(target_pid) = pid.filter(|p| *p > 0) else {
        return Err(PlatformError::InvalidArgument {
            detail: "missing_session_pid".into(),
        });
    };

    let tty = query_process_parent_and_tty(target_pid).and_then(|(_, t)| t);
    let chain = walk_parent_pids_macos(target_pid, 16);

    for ancestor in chain {
        if let Some(app) =
            NSRunningApplication::runningApplicationWithProcessIdentifier(ancestor as libc::pid_t)
        {
            if app.activationPolicy() == NSApplicationActivationPolicy::Regular {
                let bundle_id = app
                    .bundleIdentifier()
                    .map(|b| b.to_string())
                    .unwrap_or_default();

                if opts.allow_applescript_tab_focus {
                    if let (Some(tty_path), Some(script)) = (
                        tty.as_deref(),
                        build_applescript_tab_focus(&bundle_id, tty.as_deref().unwrap_or("")),
                    ) {
                        let _ = tty_path;
                        let ok = std::process::Command::new("/usr/bin/osascript")
                            .arg("-e")
                            .arg(script)
                            .status()
                            .map(|s| s.success())
                            .unwrap_or(false);
                        if ok {
                            return Ok(());
                        }
                    }
                }

                #[allow(deprecated)]
                let activated = app.activateWithOptions(NSApplicationActivationOptions::empty());
                if activated || app.isActive() {
                    return Ok(());
                }
                return Err(PlatformError::Failed {
                    detail: "host_activation_denied".into(),
                });
            }
        }
    }

    Err(PlatformError::Failed {
        detail: "host_terminal_app_not_found".into(),
    })
}

/// Builds a strictly validated AppleScript snippet to focus the tab matching `tty`
/// in Terminal.app, iTerm2, or Otty.
pub fn build_applescript_tab_focus(bundle_id: &str, tty: &str) -> Option<String> {
    // Defense-in-depth: TTY must strictly match `/dev/[a-zA-Z0-9._/-]+`.
    if !tty.starts_with("/dev/")
        || !tty
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-'))
    {
        return None;
    }

    match bundle_id {
        "com.apple.Terminal" => Some(format!(
            "tell application id \"com.apple.Terminal\"\n\
             repeat with w in windows\n\
             repeat with t in tabs of w\n\
             if tty of t is \"{tty}\" then\n\
             set selected tab of w to t\n\
             set index of w to 1\n\
             activate\n\
             return true\n\
             end if\n\
             end repeat\n\
             end repeat\n\
             end tell\n\
             error \"tab not found\""
        )),
        "com.googlecode.iterm2" => Some(format!(
            "tell application id \"com.googlecode.iterm2\"\n\
             repeat with w in windows\n\
             repeat with t in tabs of w\n\
             repeat with s in sessions of t\n\
             if tty of s is \"{tty}\" then\n\
             tell w to select\n\
             tell t to select\n\
             tell s to select\n\
             activate\n\
             return true\n\
             end if\n\
             end repeat\n\
             end repeat\n\
             end tell\n\
             error \"session not found\""
        )),
        other if other.to_ascii_lowercase().contains("otty") => {
            if !other
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            {
                return None;
            }
            Some(format!(
                "tell application id \"{other}\"\n\
                 repeat with w in windows\n\
                 repeat with t in tabs of w\n\
                 if tty of t is \"{tty}\" then\n\
                 set selected of t to true\n\
                 set index of w to 1\n\
                 activate\n\
                 return true\n\
                 end if\n\
                 end repeat\n\
                 end repeat\n\
                 end tell\n\
                 error \"tab not found\""
            ))
        }
        _ => None,
    }
}

// ============================================================================
// Interactive Screenshot Capture & 100% Local Apple Vision OCR (macOS)
// ============================================================================

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn unique_temp_screenshot_path() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "toprail-ocr-{}-{}-{}.png",
        std::process::id(),
        seq,
        nanos
    ))
}

/// Runs 100% local Apple Vision OCR (`VNRecognizeTextRequest`, accurate level, language
/// correction enabled, multilingual CJK + Latin) on an image file at `path`.
pub fn recognize_text_from_image_path(path: &Path) -> Result<Option<String>, PlatformError> {
    if !path.is_file() {
        return Ok(None);
    }
    let path_str = path
        .to_str()
        .ok_or_else(|| PlatformError::InvalidArgument {
            detail: "invalid_utf8_image_path".into(),
        })?;

    autoreleasepool(|_| {
        let ns_path = NSString::from_str(path_str);
        let url = NSURL::fileURLWithPath(&ns_path);

        // Allocate & configure VNRecognizeTextRequest
        let req_cls = class!(VNRecognizeTextRequest);
        let request: Retained<AnyObject> = unsafe { msg_send![req_cls, new] };
        // VNRequestTextRecognitionLevelAccurate = 0
        let _: () = unsafe { msg_send![&*request, setRecognitionLevel: 0_isize] };
        let _: () = unsafe { msg_send![&*request, setUsesLanguageCorrection: true] };

        let langs = NSArray::from_retained_slice(&[
            NSString::from_str("zh-Hans"),
            NSString::from_str("zh-Hant"),
            NSString::from_str("en-US"),
            NSString::from_str("ja-JP"),
            NSString::from_str("ko-KR"),
        ]);
        let _: () = unsafe { msg_send![&*request, setRecognitionLanguages: &*langs] };

        // Create VNImageRequestHandler(url:options:)
        let empty_options: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::new();
        let handler_cls = class!(VNImageRequestHandler);
        let handler_alloc: Allocated<AnyObject> = unsafe { msg_send![handler_cls, alloc] };
        let handler: Option<Retained<AnyObject>> =
            unsafe { msg_send![handler_alloc, initWithURL: &*url, options: &*empty_options] };
        let handler = handler.ok_or_else(|| PlatformError::Failed {
            detail: "vision_image_request_handler_init_failed".into(),
        })?;

        // Execute performRequests:error:
        let requests = NSArray::from_retained_slice(std::slice::from_ref(&request));
        let mut err_ptr: *mut NSError = std::ptr::null_mut();
        let ok: bool =
            unsafe { msg_send![&*handler, performRequests: &*requests, error: &mut err_ptr] };
        if !ok {
            let detail = if !err_ptr.is_null() {
                let err_ref: &NSError = unsafe { &*err_ptr };
                format!("vision_ocr_failed: {}", err_ref.localizedDescription())
            } else {
                "vision_ocr_failed".to_string()
            };
            return Err(PlatformError::Failed { detail });
        }

        // Collect topCandidates(1).firstObject().string() from each VNRecognizedTextObservation
        let results: Option<Retained<NSArray<AnyObject>>> =
            unsafe { msg_send![&*request, results] };
        let mut lines = Vec::new();
        if let Some(observations) = results {
            for idx in 0..observations.count() {
                let obs = observations.objectAtIndex(idx);
                let candidates: Retained<NSArray<AnyObject>> =
                    unsafe { msg_send![&*obs, topCandidates: 1_usize] };
                if candidates.count() > 0 {
                    let best = candidates.objectAtIndex(0);
                    let text: Retained<NSString> = unsafe { msg_send![&*best, string] };
                    let line = text.to_string();
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        lines.push(trimmed.to_string());
                    }
                }
            }
        }

        let joined = lines.join("\n");
        let trimmed = joined.trim();
        if trimmed.is_empty() {
            Ok(None)
        } else {
            Ok(Some(trimmed.to_string()))
        }
    })
}

/// Launches macOS native interactive region capture (`/usr/sbin/screencapture -i -x <temp_png>`)
/// and extracts text 100% locally via Apple Vision. Returns `Ok(None)` if cancelled via Esc.
/// The temporary screenshot PNG is ALWAYS deleted via RAII before returning.
pub fn capture_screen_ocr_text() -> Result<Option<String>, PlatformError> {
    let temp_path = unique_temp_screenshot_path();
    let _guard = TempFileGuard(temp_path.clone());

    let status = std::process::Command::new("/usr/sbin/screencapture")
        .arg("-i")
        .arg("-x")
        .arg(&temp_path)
        .status()
        .map_err(PlatformError::Io)?;

    if !status.success() {
        return Ok(None);
    }

    let has_bytes = std::fs::metadata(&temp_path)
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false);
    if !has_bytes {
        return Ok(None);
    }

    recognize_text_from_image_path(&temp_path)
}

// ============================================================================
// Built-in Role Launcher (macOS)
// ============================================================================

pub fn resolve_builtin_role(role: BuiltinAppRole) -> Option<SpawnSpec> {
    let (program, args) = match role {
        BuiltinAppRole::Terminal => ("/usr/bin/open", vec!["-a".into(), "Terminal".into()]),
        BuiltinAppRole::FileManager => ("/usr/bin/open", vec!["-a".into(), "Finder".into()]),
        BuiltinAppRole::Browser => ("/usr/bin/open", vec!["https://github.com".into()]),
        BuiltinAppRole::SystemMonitor => (
            "/usr/bin/open",
            vec!["-a".into(), "Activity Monitor".into()],
        ),
        BuiltinAppRole::Editor => (
            "/usr/bin/open",
            vec!["-a".into(), "Visual Studio Code".into()],
        ),
    };
    Some(SpawnSpec {
        program: program.into(),
        args,
        cwd: None,
        env: Default::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applescript_tab_focus_validates_tty_and_bundle_id() {
        let script = build_applescript_tab_focus("com.apple.Terminal", "/dev/ttys004")
            .expect("Terminal script should build");
        assert!(script.contains("/dev/ttys004"));

        let iterm = build_applescript_tab_focus("com.googlecode.iterm2", "/dev/ttys001")
            .expect("iTerm2 script should build");
        assert!(iterm.contains("com.googlecode.iterm2"));

        let otty = build_applescript_tab_focus("dev.otty.app", "/dev/ttys002")
            .expect("Otty script should build");
        assert!(otty.contains("dev.otty.app"));

        // Reject injection attempts in TTY or bundle ID
        assert!(build_applescript_tab_focus(
            "com.apple.Terminal",
            "/dev/ttys001\"; do shell script \"id"
        )
        .is_none());
        assert!(build_applescript_tab_focus("com.unknown.app", "/dev/ttys001").is_none());
        assert!(build_applescript_tab_focus("otty\"bad", "/dev/ttys001").is_none());
    }

    #[test]
    fn libproc_queries_current_process_parent() {
        let pid = std::process::id();
        let (ppid, _tty) = query_process_parent_and_tty(pid).expect("current pid should resolve");
        assert!(ppid > 0);
    }

    #[test]
    fn registers_toprail_hud_panel_subclass() {
        let cls = hud_panel_class();
        assert_eq!(cls.name().to_str().unwrap(), "ToprailHudPanel");
        assert!(
            cls.instance_method(sel!(constrainFrameRect:toScreen:))
                .is_some(),
            "ToprailHudPanel must override constrainFrameRect:toScreen:"
        );
        // Verify NSPanel adds no instance bytes beyond NSWindow so `object_setClass` is memory-safe.
        assert!(
            NSPanel::class().instance_size() <= NSWindow::class().instance_size(),
            "NSPanel instance size must not exceed NSWindow instance size"
        );
    }

    #[test]
    fn maps_glass_theme_to_vibrant_materials() {
        assert_eq!(
            material_for_glass_theme(GlassTheme::Obsidian),
            NSVisualEffectMaterial::HUDWindow
        );
        assert_eq!(
            material_for_glass_theme(GlassTheme::Frosted),
            NSVisualEffectMaterial::FullScreenUI
        );
        assert_eq!(
            material_for_glass_theme(GlassTheme::Light),
            NSVisualEffectMaterial::FullScreenUI
        );
        assert_eq!(
            material_for_glass_theme(GlassTheme::PureBlack),
            NSVisualEffectMaterial::HUDWindow
        );
        assert_eq!(
            material_for_glass_theme(GlassTheme::Clear),
            NSVisualEffectMaterial::HUDWindow
        );
    }

    #[test]
    fn maps_glass_theme_to_native_vibrancy_and_appearance() {
        assert!(uses_native_vibrancy(GlassTheme::Obsidian));
        assert!(uses_native_vibrancy(GlassTheme::Frosted));
        assert!(uses_native_vibrancy(GlassTheme::Light));
        assert!(!uses_native_vibrancy(GlassTheme::PureBlack));
        assert!(!uses_native_vibrancy(GlassTheme::Clear));

        assert!(uses_light_vibrancy_appearance(GlassTheme::Light));
        assert!(!uses_light_vibrancy_appearance(GlassTheme::Obsidian));
        assert!(!uses_light_vibrancy_appearance(GlassTheme::Frosted));
        assert!(!uses_light_vibrancy_appearance(GlassTheme::PureBlack));
        assert!(!uses_light_vibrancy_appearance(GlassTheme::Clear));

        let light_app = appearance_for_glass_theme(GlassTheme::Light)
            .expect("NSAppearanceNameVibrantLight should resolve");
        assert_eq!(
            light_app.name().to_string(),
            unsafe { NSAppearanceNameVibrantLight }.to_string()
        );
        for dark_theme in [
            GlassTheme::Obsidian,
            GlassTheme::Frosted,
            GlassTheme::PureBlack,
            GlassTheme::Clear,
        ] {
            let dark_app = appearance_for_glass_theme(dark_theme)
                .expect("NSAppearanceNameVibrantDark should resolve");
            assert_eq!(
                dark_app.name().to_string(),
                unsafe { NSAppearanceNameVibrantDark }.to_string()
            );
        }
    }

    #[test]
    fn stretching_keeps_mask_layer_until_display_change() {
        let pill = VibrancyMaskKey::new(78.0, 36.0, 18.0, false, 0.0, 2.0);
        let stretched = VibrancyMaskKey::new(292.0, 42.0, 21.0, false, 0.0, 2.0);
        let review = VibrancyMaskKey::new(392.0, 254.0, 24.0, false, 0.0, 2.0);
        let external = VibrancyMaskKey::new(392.0, 254.0, 24.0, false, 0.0, 1.0);
        assert_ne!(pill, stretched);
        assert!(pill.needs_layer_reset(None));
        assert!(!stretched.needs_layer_reset(Some(pill)));
        assert!(!review.needs_layer_reset(Some(stretched)));
        assert!(external.needs_layer_reset(Some(review)));
        assert!(review.needs_layer_reset(Some(external)));
    }

    #[test]
    fn vibrancy_mask_key_distinguishes_scale_even_with_identical_pixel_size() {
        // 640pt @ 2.0x and 1280pt @ 1.0x both produce 1280px wide bitmaps, yet have completely
        // different logical NSImage.size and backingScaleFactor — they MUST NOT collide.
        let retina_2x = VibrancyMaskKey::new(640.0, 200.0, 24.0, false, 0.0, 2.0);
        let non_retina_1x = VibrancyMaskKey::new(1280.0, 400.0, 48.0, false, 0.0, 1.0);
        assert_eq!(retina_2x.width_px, non_retina_1x.width_px);
        assert_eq!(retina_2x.height_px, non_retina_1x.height_px);
        assert_ne!(
            retina_2x, non_retina_1x,
            "VibrancyMaskKey must distinguish logical points & backing scale when pixel counts collide"
        );

        // Same logical dimensions at different scales must also be distinct.
        let same_pt_1x = VibrancyMaskKey::new(640.0, 200.0, 24.0, false, 0.0, 1.0);
        assert_ne!(retina_2x, same_pt_1x);

        // Identical logical size, scale, corner radius, and square_top must match.
        let retina_2x_dup = VibrancyMaskKey::new(640.0, 200.0, 24.0, false, 0.0, 2.0);
        assert_eq!(retina_2x, retina_2x_dup);

        // Square-top flag change must invalidate cache.
        let square_top = VibrancyMaskKey::new(640.0, 200.0, 24.0, true, 0.0, 2.0);
        assert_ne!(retina_2x, square_top);
    }

    #[test]
    fn recenter_active_rect_keeps_hud_centered_and_inside_bounds_on_resolution_switch() {
        let off_center = ActiveRect {
            x: 720.0,
            y: 0.0,
            width: 1180.0,
            height: 182.0,
            wants_keyboard: false,
            expanded: true,
            corner_radius: 24.0,
            top_ear_radius: 0.0,
            square_top_corners: false,
            vibrancy_enabled: true,
            collapsed_theme: None,
        };

        // Resolution shrinks below current rect width (e.g. external monitor -> 1024pt).
        let shrunk = recenter_active_rect_for_bounds(off_center, 1024.0);
        assert_eq!(shrunk.width, 1024.0);
        assert_eq!(shrunk.x, 0.0);
        assert!(shrunk.x + shrunk.width <= 1024.0);

        // Resolution grows (e.g. 1470pt -> 1768pt envelope on 4K display).
        let grown = recenter_active_rect_for_bounds(off_center, 1768.0);
        assert_eq!(grown.width, 1180.0);
        assert_eq!(grown.x, (1768.0 - 1180.0) / 2.0);
        assert!((grown.x + grown.width / 2.0 - 1768.0 / 2.0).abs() < 1e-6);

        // Vibrancy clamping prevents any stale frame from spilling past contentView.bounds.
        let bounds = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(1280.0, 396.0));
        let (cx, cy, cw, ch) = clamp_vibrancy_frame_to_bounds(700.0, 214.0, 900.0, 200.0, bounds);
        assert_eq!((cx, cy, cw, ch), (700.0, 214.0, 580.0, 182.0));
        assert!(cx >= 0.0 && cx + cw <= 1280.0);
        assert!(cy >= 0.0 && cy + ch <= 396.0);

        let (nx, ny, nw, nh) = clamp_vibrancy_frame_to_bounds(-24.0, -10.0, 300.0, 100.0, bounds);
        assert_eq!((nx, ny, nw, nh), (0.0, 0.0, 276.0, 90.0));
    }

    #[test]
    fn overlay_mask_preserves_corners_and_has_stretchable_center() {
        let mask = MacOsWindowController::overlay_mask().unwrap();
        let caps = mask.capInsets();
        assert_eq!([caps.left, caps.right, caps.top, caps.bottom], [24.0; 4]);
        assert!(mask.size().width > caps.left + caps.right);
        assert!(mask.size().height > caps.top + caps.bottom);
        assert_eq!(mask.resizingMode(), NSImageResizingMode::Stretch);
    }

    #[test]
    fn overlay_mask_matches_the_web_radius_after_resizing_on_both_scales() {
        use objc2_app_kit::NSCompositingOperation;

        // The old 2x-only NSImage reported the correct point size and cap insets
        // but the backdrop on a 1x display used its 48-pixel corners unscaled.
        let mask = MacOsWindowController::overlay_mask().unwrap();
        for (w, h, scale) in [(820, 528, 1), (959, 555, 2), (600, 380, 1)] {
            let size = NSSize::new(w as f64, h as f64);
            let bitmap = MacOsWindowController::build_rounded_mask_bitmap(
                size.width,
                size.height,
                0.0,
                false,
                0.0,
                scale as f64,
            )
            .unwrap();
            let ctx = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap).unwrap();
            let side = mask.size().width as isize * scale;
            assert!(
                mask.representations().iter().any(|rep| {
                    rep.size() == mask.size()
                        && rep.pixelsWide() == side
                        && rep.pixelsHigh() == side
                }),
                "missing {scale}x overlay mask"
            );
            NSGraphicsContext::saveGraphicsState_class();
            NSGraphicsContext::setCurrentContext(Some(&ctx));
            mask.drawInRect_fromRect_operation_fraction(
                NSRect::new(NSPoint::ZERO, size),
                NSRect::ZERO,
                NSCompositingOperation::Copy,
                1.0,
            );
            NSGraphicsContext::restoreGraphicsState_class();

            // Compare pixel centres to the 24pt CSS arc, allowing a pixel for antialiasing.
            let radius = 24 * scale;
            for x in 0..radius {
                for y in 0..radius {
                    let dx = (radius - x) as f64 - 0.5;
                    let dy = (radius - y) as f64 - 0.5;
                    let distance = dx.hypot(dy) - radius as f64;
                    if distance.abs() <= 1.0 {
                        continue;
                    }
                    for col in [x, w * scale - x - 1] {
                        for row in [y, h * scale - y - 1] {
                            let alpha = bitmap.colorAtX_y(col, row).unwrap().alphaComponent();
                            assert_eq!(
                                alpha > 0.5,
                                distance < 0.0,
                                "{scale}x pixel ({col}, {row})"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn builds_retina_rounded_mask_image_for_both_corner_modes() {
        let flush_mask =
            MacOsWindowController::build_rounded_mask_image(760.0, 200.0, 33.5, true, 12.0, 2.0)
                .expect("flush-top concave-ear mask image should render");
        assert_eq!(flush_mask.size().width, 760.0);
        assert_eq!(flush_mask.size().height, 200.0);

        let floating_mask =
            MacOsWindowController::build_rounded_mask_image(760.0, 200.0, 33.5, false, 0.0, 2.0)
                .expect("floating rounded mask image should render");
        assert_eq!(floating_mask.size().width, 760.0);
        assert_eq!(floating_mask.size().height, 200.0);

        assert!(
            MacOsWindowController::build_rounded_mask_image(0.0, 200.0, 33.5, false, 0.0, 2.0)
                .is_none()
        );
    }

    #[test]
    fn inward_rounded_mask_bitmap_rounds_all_four_corners() {
        let width = 280.0;
        let height = 182.0;
        let radius = 24.0;
        let scale = 2.0;

        let rep = MacOsWindowController::build_rounded_mask_bitmap(
            width, height, radius, false, 0.0, scale,
        )
        .expect("inward rounded Retina bitmap should render");

        let px_w = rep.pixelsWide();
        let px_h = rep.pixelsHigh();
        assert_eq!(px_w, (width * scale) as isize);
        assert_eq!(px_h, (height * scale) as isize);

        let alpha_at = |x_pt: f64, y_from_top_pt: f64| -> u8 {
            let px = (x_pt * scale).round().clamp(0.0, (px_w - 1) as f64) as isize;
            let py = (y_from_top_pt * scale)
                .round()
                .clamp(0.0, (px_h - 1) as f64) as isize;
            let color = rep
                .colorAtX_y(px, py)
                .expect("bitmap pixel color should be readable");
            (color.alphaComponent() * 255.0).round() as u8
        };

        // All 4 outer corners must be strictly transparent (inward rounded rect).
        assert_eq!(
            alpha_at(1.0, 1.0),
            0,
            "top-left outer corner must be transparent"
        );
        assert_eq!(
            alpha_at(width - 1.5, 1.0),
            0,
            "top-right outer corner must be transparent"
        );
        assert_eq!(
            alpha_at(1.0, height - 1.5),
            0,
            "bottom-left outer corner must be transparent"
        );
        assert_eq!(
            alpha_at(width - 1.5, height - 1.5),
            0,
            "bottom-right outer corner must be transparent"
        );

        // Top/bottom edges past corner radius & center body must be opaque.
        assert!(
            alpha_at(radius + 4.0, 2.0) > 200,
            "top edge center must be opaque"
        );
        assert!(
            alpha_at(width / 2.0, height / 2.0) > 200,
            "center body must be opaque"
        );
        assert!(
            alpha_at(radius + 4.0, height - 2.0) > 200,
            "bottom edge center must be opaque"
        );
    }

    #[test]
    fn rounded_mask_bitmap_covers_full_bounds_at_1x_and_2x_scale() {
        let width = 1280.0;
        let height = 182.0;
        let radius = 24.0;

        for scale in [1.0_f64, 2.0_f64] {
            let rep = MacOsWindowController::build_rounded_mask_bitmap(
                width, height, radius, false, 0.0, scale,
            )
            .expect("rounded mask bitmap should render at 1x and 2x scale");

            let px_w = rep.pixelsWide();
            let px_h = rep.pixelsHigh();
            assert_eq!(px_w, (width * scale) as isize);
            assert_eq!(px_h, (height * scale) as isize);

            let alpha_at = |x_pt: f64, y_from_top_pt: f64| -> u8 {
                let px = (x_pt * scale).round().clamp(0.0, (px_w - 1) as f64) as isize;
                let py = (y_from_top_pt * scale)
                    .round()
                    .clamp(0.0, (px_h - 1) as f64) as isize;
                let color = rep
                    .colorAtX_y(px, py)
                    .expect("bitmap pixel color should be readable");
                (color.alphaComponent() * 255.0).round() as u8
            };

            assert_eq!(
                alpha_at(1.0, 1.0),
                0,
                "scale={scale}: pixel (1, 1) outside rounded corner must be transparent"
            );

            for x_frac in [0.10_f64, 0.50, 0.90] {
                for y_frac in [0.20_f64, 0.50, 0.80] {
                    let x_pt = width * x_frac;
                    let y_pt = height * y_frac;
                    let a = alpha_at(x_pt, y_pt);
                    assert!(
                        a > 200,
                        "scale={scale}: ({x_frac:.0}%, {y_frac:.0}%) = ({x_pt:.1}, {y_pt:.1}) must be opaque, got alpha={a}"
                    );
                }
            }
        }
    }

    #[test]
    fn concave_top_ear_mask_bitmap_has_exact_orientation_and_geometry() {
        let width = 280.0;
        let height = 182.0;
        let bottom_r = 30.0;
        let ear_r = 12.0;
        let scale = 2.0;

        let rep = MacOsWindowController::build_rounded_mask_bitmap(
            width, height, bottom_r, true, ear_r, scale,
        )
        .expect("concave top-ear Retina bitmap should render");

        let px_w = rep.pixelsWide();
        let px_h = rep.pixelsHigh();
        assert_eq!(px_w, (width * scale) as isize);
        assert_eq!(px_h, (height * scale) as isize);

        // Helper reading alpha byte [0..255] from top-down Retina bitmap pixel coordinates.
        let alpha_at = |x_pt: f64, y_from_top_pt: f64| -> u8 {
            let px = (x_pt * scale).round().clamp(0.0, (px_w - 1) as f64) as isize;
            let py = (y_from_top_pt * scale)
                .round()
                .clamp(0.0, (px_h - 1) as f64) as isize;
            let color = rep
                .colorAtX_y(px, py)
                .expect("bitmap pixel color should be readable");
            (color.alphaComponent() * 255.0).round() as u8
        };

        // 1. Top-left outer ear (inside [0..ear_r] at top_edge y=0): must be opaque (proves top-up orientation + outward ear!)
        //    Note: At x=1pt the mathematical cusp height is only 1^2/(2*12)=0.04pt (<0.1px), while
        //    from x=ear_r*0.5..ear_r the flared ear fills the top row cleanly, and x=1pt on the
        //    topmost pixel has non-zero coverage; verify both outer ear body & top-right symmetry.
        let top_left_ear = alpha_at(ear_r * 0.6, 0.0);
        assert!(
            top_left_ear > 200,
            "top-left outer ear at (x={}, y=0) should be opaque, got alpha={}",
            ear_r * 0.6,
            top_left_ear
        );
        let top_right_ear = alpha_at(width - ear_r * 0.6, 0.0);
        assert!(
            top_right_ear > 200,
            "top-right outer ear at (x={}, y=0) should be opaque, got alpha={}",
            width - ear_r * 0.6,
            top_right_ear
        );

        // 2. Under left & right ear cutouts (x=1, y=ear_r + 2): must be strictly transparent (alpha == 0).
        let under_left_ear = alpha_at(1.0, ear_r + 2.0);
        assert_eq!(
            under_left_ear,
            0,
            "under left ear cutout (x=1, y={}) must be transparent, got alpha={}",
            ear_r + 2.0,
            under_left_ear
        );
        let under_left_ear_mid = alpha_at(ear_r * 0.6, ear_r + 2.0);
        assert_eq!(
            under_left_ear_mid,
            0,
            "under left ear mid (x={}, y={}) must be transparent, got alpha={}",
            ear_r * 0.6,
            ear_r + 2.0,
            under_left_ear_mid
        );
        let under_right_ear = alpha_at(width - 1.5, ear_r + 2.0);
        assert_eq!(
            under_right_ear, 0,
            "under right ear cutout must be transparent, got alpha={}",
            under_right_ear
        );

        // 3. Main body (x = ear_r + 4, y = ear_r + 4): must be opaque (alpha > 200).
        let main_body = alpha_at(ear_r + 4.0, ear_r + 4.0);
        assert!(
            main_body > 200,
            "main body (x={}, y={}) must be opaque, got alpha={}",
            ear_r + 4.0,
            ear_r + 4.0,
            main_body
        );

        // 4. Bottom-left & bottom-right outside corners (y = bottom_edge): must be transparent (alpha == 0).
        let bottom_left_outside = alpha_at(1.0, height - 0.5);
        assert_eq!(
            bottom_left_outside, 0,
            "bottom-left outside corner must be transparent, got alpha={}",
            bottom_left_outside
        );
        let bottom_left_under_ear = alpha_at(ear_r * 0.6, height - 0.5);
        assert_eq!(
            bottom_left_under_ear, 0,
            "bottom-left under ear must be transparent (proves mask is NOT upside-down), got alpha={}",
            bottom_left_under_ear
        );
        let bottom_left_curve_outside = alpha_at(ear_r + 2.0, height - 2.0);
        assert_eq!(
            bottom_left_curve_outside, 0,
            "outside bottom-left convex arc must be transparent, got alpha={}",
            bottom_left_curve_outside
        );
        let bottom_right_outside = alpha_at(width - 1.5, height - 0.5);
        assert_eq!(
            bottom_right_outside, 0,
            "bottom-right outside corner must be transparent, got alpha={}",
            bottom_right_outside
        );
    }

    #[test]
    fn pasteboard_concealment_smoke_runs_without_reading_text() {
        let _inspection = inspect_pasteboard_concealment();
        assert!(clipboard_change_count().is_some());
    }

    #[test]
    fn unique_pasteboard_roundtrips_utf8_without_clobbering_user_clipboard() {
        let pb = NSPasteboard::pasteboardWithUniqueName();
        let before = pb.changeCount();
        let sample = "Hello Toprail — 你好世界 🚀";
        assert!(write_pasteboard_string(&pb, sample));
        assert!(pb.changeCount() > before);
        assert_eq!(read_pasteboard_string(&pb).as_deref(), Some(sample));
    }

    #[test]
    fn recognize_text_from_rendered_png_with_apple_vision() {
        use objc2_app_kit::{
            NSBitmapImageFileType, NSFont, NSFontAttributeName, NSForegroundColorAttributeName,
            NSStringDrawing,
        };

        let width = 640.0;
        let height = 160.0;
        let rep = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(),
                std::ptr::null_mut(),
                width as isize,
                height as isize,
                8,
                4,
                true,
                false,
                NSDeviceRGBColorSpace,
                0,
                0,
            )
        }
        .expect("bitmap rep should allocate");
        rep.setSize(NSSize::new(width, height));

        let ctx = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)
            .expect("bitmap graphics context should initialize");
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&ctx));

        // High-contrast white canvas with crisp black text for Apple Vision OCR.
        NSColor::whiteColor().setFill();
        NSBezierPath::bezierPathWithRect(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(width, height),
        ))
        .fill();

        let font = NSFont::systemFontOfSize(44.0);
        let black = NSColor::blackColor();
        let attrs: Retained<NSDictionary<NSString, AnyObject>> = unsafe {
            NSDictionary::from_slices(
                &[NSFontAttributeName, NSForegroundColorAttributeName],
                &[&*font as &AnyObject, &*black as &AnyObject],
            )
        };
        let label = NSString::from_str("TOPRAIL OCR 2026");
        unsafe {
            label.drawAtPoint_withAttributes(NSPoint::new(40.0, 52.0), Some(&attrs));
        }
        NSGraphicsContext::restoreGraphicsState_class();

        let png_props: Retained<
            NSDictionary<objc2_app_kit::NSBitmapImageRepPropertyKey, AnyObject>,
        > = NSDictionary::new();
        let png_data = unsafe {
            rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &png_props)
        }
        .expect("PNG encoding should succeed");

        let temp_path = unique_temp_screenshot_path();
        let _guard = TempFileGuard(temp_path.clone());
        std::fs::write(&temp_path, png_data.to_vec()).expect("write rendered OCR test PNG");

        let recognized = recognize_text_from_image_path(&temp_path)
            .expect("Apple Vision OCR should succeed")
            .expect("Apple Vision OCR should extract non-empty text");

        let normalized = recognized.to_ascii_uppercase();
        assert!(
            normalized.contains("TOPRAIL") && normalized.contains("2026"),
            "expected Apple Vision OCR to recognize 'TOPRAIL OCR 2026', got: {recognized:?}"
        );
    }
}
