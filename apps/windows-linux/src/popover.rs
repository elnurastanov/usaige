//! The usage popover: a small borderless window by the tray icon, like the macOS menu bar popover (SPEC §3.2).
//! A tray click toggles it; it hides when it loses focus (Windows: when another window comes to the front) or on
//! Escape.
//!
//! Placement:
//! - Windows: centred on the tray icon, above it (taskbar at the bottom) or below it (taskbar at the top).
//! - Linux on Wayland: apps can't place their own windows, so the popover is a layer-shell surface (gtk-layer-shell,
//!   loaded at runtime when installed) anchored to the nearest screen corner and moved along that edge to sit under
//!   (or over) the click, below or above the panel. Some tray hosts (Quickshell-based shells such as
//!   DankMaterialShell) don't say where the click was; then an invisible full-screen surface finds the pointer.
//!   Without layer-shell (GNOME, or the library missing) the compositor places it.
//! - Linux on X11: at the click, or at the pointer when the host doesn't say.
//!
//! Look: the window is transparent and the page draws a rounded panel with a border and a soft shadow (corners of 8
//! pixels on Windows, like its flyouts; 12 on Linux). Its background, text and font follow the desktop (Linux: the GTK
//! theme; Windows: light/dark); Usaige's own colours (accent, provider and meter colours) stay. Linux compositors with
//! a blur protocol blur what is behind the panel (see `blur.rs`); elsewhere it is opaque. (Windows' own frame and
//! Acrylic material aren't used: Windows doesn't round a transparent borderless window, so they made a square box.)

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, LogicalSize, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const POPOVER: &str = "popover";
const WIDTH: f64 = 340.0;
/// Room between the popover and the panel / screen edge.
const GAP: i32 = 8;
/// Transparent room around the panel for its shadow, in logical pixels.
const INSET: f64 = 16.0;
/// The panel's corner radius in logical pixels (the page draws it; Linux also blurs that shape).
const RADIUS: i32 = if cfg!(windows) { 8 } else { 12 };

/// The tallest the panel gets, in logical pixels.
const MAX_HEIGHT: f64 = 520.0;
/// The panel's height as the page last reported it, in logical pixels.
static HEIGHT: Mutex<f64> = Mutex::new(240.0);

/// Where the tray icon was clicked, in physical pixels.
#[derive(Debug, Clone, Copy)]
pub enum Anchor {
    /// Linux: the point the tray host reported (0, 0 when it doesn't say).
    #[cfg_attr(windows, allow(dead_code))]
    Point { x: i32, y: i32 },
    /// Windows: the tray icon's rectangle.
    #[cfg_attr(not(windows), allow(dead_code))]
    Icon {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
}

/// When the popover last hid because it lost focus. A click on the tray icon takes the focus first, so without
/// this the same click would hide the popover and show it again.
static LAST_BLUR: Mutex<Option<Instant>> = Mutex::new(None);

/// Shows the popover by the tray icon, or hides it when it is showing.
pub fn toggle(app: &AppHandle, anchor: Anchor) {
    let app = app.clone();
    // Built off the main thread: building a window inside an event handler can deadlock on Windows.
    tauri::async_runtime::spawn(async move {
        let window = match app.get_webview_window(POPOVER) {
            Some(w) => w,
            None => match create(&app) {
                Ok(w) => w,
                Err(e) => {
                    log::error!("Can't open the popover: {e}");
                    return;
                }
            },
        };
        let _ = app.run_on_main_thread(move || {
            if window.is_visible().unwrap_or(false) {
                conceal(&window);
                return;
            }
            let just_blurred = LAST_BLUR
                .lock()
                .unwrap()
                .is_some_and(|t| t.elapsed() < Duration::from_millis(300));
            if just_blurred {
                return;
            }
            #[cfg(target_os = "linux")]
            if let Anchor::Point { x: 0, y: 0 } = anchor {
                if layer::active(&window) {
                    // The tray host didn't say where the click was: find the pointer first.
                    layer::probe(move |pointer| {
                        match pointer {
                            Some(p) => anchor_near(&window, p.x, p.y, p.width, p.height),
                            None => layer::anchor(&window, true, true, GAP, GAP),
                        }
                        show(&window);
                    });
                    return;
                }
            }
            place(&window, anchor);
            show(&window);
        });
    });
}

fn show(window: &WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
    #[cfg(windows)]
    watch(window.clone());
}

/// Hides the popover. Main thread.
fn conceal(window: &WebviewWindow) {
    #[cfg(target_os = "linux")]
    crate::blur::clear(); // before GTK destroys the surface
    let _ = window.hide();
}

pub fn hide(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(POPOVER) {
        conceal(&w);
    }
}

/// The popover lost focus (the user clicked elsewhere): hide it. Linux only; Windows watches the window in front
/// instead (`watch`).
pub fn blurred(window: &WebviewWindow) {
    if cfg!(windows) {
        return;
    }
    if window.is_visible().unwrap_or(false) {
        *LAST_BLUR.lock().unwrap() = Some(Instant::now());
        conceal(window);
    }
}

/// Windows: hides the popover once another window comes to the front (a click elsewhere, the taskbar, Alt+Tab).
///
/// Not the focus events: Tauri reports WebView2's focus as the window's, and WebView2 can lose focus while the popover
/// is still in front (as it is being shown), which closed the popover as soon as it opened. This asks Windows which
/// window is in front, ten times a second while the popover shows; it starts once the popover has been in front, so a
/// popover Windows didn't let come to the front stays until the next tray click.
#[cfg(windows)]
fn watch(window: WebviewWindow) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SHOWN: AtomicU64 = AtomicU64::new(0);
    let id = SHOWN.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn(async move {
        let mut was_in_front = false;
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if SHOWN.load(Ordering::SeqCst) != id || !window.is_visible().unwrap_or(false) {
                return; // hidden, or shown again (that watcher takes over)
            }
            let in_front = window
                .hwnd()
                .is_ok_and(|hwnd| crate::support::win32::is_foreground(hwnd.0));
            if in_front {
                was_in_front = true;
            } else if was_in_front {
                *LAST_BLUR.lock().unwrap() = Some(Instant::now());
                let w = window.clone();
                let _ = window.run_on_main_thread(move || conceal(&w));
                return;
            }
        }
    });
}

/// The page asks for the panel's height, so the popover has no empty space or scrollbar. Main thread.
pub fn resize(app: &AppHandle, height: f64) {
    if let Some(w) = app.get_webview_window(POPOVER) {
        let height = height.clamp(80.0, max_height(Some(&w)));
        *HEIGHT.lock().unwrap() = height;
        let _ = w.set_size(LogicalSize::new(WIDTH + 2.0 * INSET, height + 2.0 * INSET));
        #[cfg(windows)]
        {
            // Copied out first: `place` takes the lock too (holding it here hung the app).
            let anchor = *LAST_ANCHOR.lock().unwrap();
            if let Some(anchor) = anchor {
                // Keep the bottom edge on the taskbar when the content grows.
                place(&w, anchor);
            }
        }
        #[cfg(target_os = "linux")]
        if w.is_visible().unwrap_or(false) {
            frame(&w);
        }
    }
}

/// How the page should draw the popover.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    /// Transparent room around the panel, in logical pixels.
    inset: f64,
    /// The panel's corner radius, in logical pixels.
    radius: i32,
    /// The tallest the panel may be, in logical pixels.
    max_height: f64,
    /// What is behind the panel is blurred (Linux compositor blur): the page may let it show.
    blur: bool,
    /// The desktop's colours and font (Linux), or `None` to follow light/dark only.
    theme: Option<Theme>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    background: String,
    text: String,
    font: Option<String>,
    dark: bool,
}

/// Asked by the page when it loads and whenever the popover gains focus, so theme changes show up. Main thread.
/// At most 520 pixels, or 70 % of the screen on a small one; the page scrolls the rest (SPEC §3.2).
fn max_height(window: Option<&WebviewWindow>) -> f64 {
    let screen = window
        .and_then(|w| w.current_monitor().ok().flatten())
        .map(|m| m.size().height as f64 / m.scale_factor() * 0.7)
        .unwrap_or(MAX_HEIGHT);
    MAX_HEIGHT.min(screen).max(240.0)
}

pub fn style(app: &AppHandle) -> Style {
    let max_height = max_height(app.get_webview_window(POPOVER).as_ref());
    #[cfg(target_os = "linux")]
    {
        let window = app.get_webview_window(POPOVER);
        Style {
            inset: INSET,
            radius: RADIUS,
            max_height,
            blur: crate::blur::supported(),
            theme: window.as_ref().and_then(gtk_theme),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        Style {
            inset: INSET,
            radius: RADIUS,
            max_height,
            blur: false,
            theme: None,
        }
    }
}

/// The GTK theme's popover (or window) background and text colours, and the interface font.
#[cfg(target_os = "linux")]
fn gtk_theme(window: &WebviewWindow) -> Option<Theme> {
    use gtk::prelude::*;
    let gtk_window = window.gtk_window().ok()?;
    let context = gtk_window.style_context();
    let pick = |names: &[&str]| names.iter().find_map(|n| context.lookup_color(n));
    let background = pick(&["popover_bg_color", "theme_bg_color"])?;
    let text = pick(&["popover_fg_color", "theme_fg_color"])?;
    let css = |c: &gtk::gdk::RGBA| {
        let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!(
            "rgba({}, {}, {}, {:.3})",
            byte(c.red()),
            byte(c.green()),
            byte(c.blue()),
            c.alpha()
        )
    };
    let font = gtk::Settings::default()
        .and_then(|s| s.gtk_font_name())
        .and_then(|name| gtk::pango::FontDescription::from_string(&name).family())
        .map(|family| family.to_string());
    let luminance =
        0.2126 * background.red() + 0.7152 * background.green() + 0.0722 * background.blue();
    Some(Theme {
        background: css(&background),
        text: css(&text),
        font,
        dark: luminance < 0.5,
    })
}

/// Clicks on the transparent shadow room go through to what is below, and the compositor blurs behind the panel.
#[cfg(target_os = "linux")]
fn frame(window: &WebviewWindow) {
    use gtk::prelude::*;
    let Ok(gtk_window) = window.gtk_window() else {
        return;
    };
    let (x, y) = (INSET as i32, INSET as i32);
    let (w, h) = (WIDTH as i32, HEIGHT.lock().unwrap().round() as i32);
    let panel = gtk::cairo::Region::create_rectangle(&gtk::cairo::RectangleInt::new(x, y, w, h));
    gtk_window.input_shape_combine_region(Some(&panel));
    crate::blur::apply(gtk_window.upcast_ref(), &rounded_rect(x, y, w, h, RADIUS));
}

/// A rounded rectangle as rows of plain rectangles (Wayland regions are unions of rectangles).
#[cfg(target_os = "linux")]
fn rounded_rect(x: i32, y: i32, w: i32, h: i32, radius: i32) -> Vec<crate::blur::Rect> {
    let r = radius.min(w / 2).min(h / 2);
    let mut rects = vec![(x, y + r, w, h - 2 * r)];
    for row in 0..r {
        let dy = r as f64 - row as f64 - 0.5;
        let inset = r - ((r * r) as f64 - dy * dy).max(0.0).sqrt().round() as i32;
        rects.push((x + inset, y + row, w - 2 * inset, 1));
        rects.push((x + inset, y + h - 1 - row, w - 2 * inset, 1));
    }
    rects
}

fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, POPOVER, WebviewUrl::App("popover.html".into()))
        .title("Usaige")
        .inner_size(WIDTH + 2.0 * INSET, 240.0 + 2.0 * INSET)
        .resizable(false)
        .decorations(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        // The page draws the panel, its corners and its shadow.
        .transparent(true)
        .shadow(false);
    let window = window.build()?;
    #[cfg(target_os = "linux")]
    {
        let w = window.clone();
        let _ = app.run_on_main_thread(move || {
            layer::init(&w);
            // Tauri shows windows later, from its event loop; GTK makes a new surface each time it maps the window.
            if let Ok(gtk_window) = w.gtk_window() {
                use gtk::prelude::*;
                let popover = w.clone();
                gtk_window.connect_map_event(move |_, _| {
                    frame(&popover);
                    glib::Propagation::Proceed
                });
            }
        });
    }
    Ok(window)
}

#[cfg(windows)]
static LAST_ANCHOR: Mutex<Option<Anchor>> = Mutex::new(None);

#[cfg(windows)]
fn place(window: &WebviewWindow, anchor: Anchor) {
    use tauri::PhysicalPosition;
    *LAST_ANCHOR.lock().unwrap() = Some(anchor);
    let Anchor::Icon {
        x,
        y,
        width,
        height,
    } = anchor
    else {
        return;
    };
    let (cx, cy) = (x + width / 2, y + height / 2);
    let Some(monitor) = window
        .monitor_from_point(cx as f64, cy as f64)
        .ok()
        .flatten()
    else {
        return;
    };
    let area = monitor.work_area();
    // The window is the panel plus the transparent inset around it: the panel keeps GAP from the edges.
    let inset = (INSET * monitor.scale_factor()).round() as i32;
    let size = window.outer_size().unwrap_or_default();
    let (w, h) = (size.width as i32, size.height as i32);
    let (left, top) = (area.position.x, area.position.y);
    let (right, bottom) = (left + area.size.width as i32, top + area.size.height as i32);
    let (lo, hi) = (left + GAP - inset, right - w - GAP + inset);
    let px = (cx - w / 2).clamp(lo, hi.max(lo));
    let py = if cy > top + (bottom - top) / 2 {
        bottom - h - GAP + inset // taskbar at the bottom: above it
    } else {
        top + GAP - inset // taskbar at the top: below it
    };
    let _ = window.set_position(PhysicalPosition::new(px, py));
}

#[cfg(target_os = "linux")]
fn place(window: &WebviewWindow, anchor: Anchor) {
    let Anchor::Point { x, y } = anchor else {
        return;
    };
    let monitor = window
        .monitor_from_point(x as f64, y as f64)
        .ok()
        .flatten()
        .or_else(|| window.current_monitor().ok().flatten())
        .or_else(|| window.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };
    let scale = monitor.scale_factor();
    let (mx, my) = (monitor.position().x, monitor.position().y);
    let (mw, mh) = (monitor.size().width as i32, monitor.size().height as i32);
    let (x, y) = if x == 0 && y == 0 {
        // No point from the tray host: the pointer (X11 only), else the usual top-right tray.
        match window.cursor_position() {
            Ok(p) if !wayland() && (p.x, p.y) != (0.0, 0.0) => (p.x as i32, p.y as i32),
            _ => (mx + mw - 1, my),
        }
    } else {
        (x, y)
    };

    if layer::active(window) {
        let logical = |v: i32| v as f64 / scale;
        anchor_near(
            window,
            logical(x - mx),
            logical(y - my),
            logical(mw),
            logical(mh),
        );
    } else if !wayland() {
        // The window is the panel plus the transparent inset around it.
        let inset = (INSET * scale) as i32;
        let width = ((WIDTH + 2.0 * INSET) * scale) as i32;
        let h = window.outer_size().unwrap_or_default().height as i32;
        let (lo, hi) = (mx + GAP - inset, mx + mw - width - GAP + inset);
        let px = (x - width / 2).clamp(lo, hi.max(lo));
        let py = if y < my + mh / 2 {
            y + GAP - inset
        } else {
            y - h - GAP + inset
        };
        let _ = window.set_position(tauri::PhysicalPosition::new(px, py));
    }
}

/// Anchors the layer-shell popover to the screen corner nearest (`x`, `y`), centred on it along that edge.
/// Logical pixels, relative to an output `width` × `height`.
#[cfg(target_os = "linux")]
fn anchor_near(window: &WebviewWindow, x: f64, y: f64, width: f64, height: f64) {
    let top = y < height / 2.0;
    let right = x > width / 2.0;
    let side = if right {
        width - (x + WIDTH / 2.0)
    } else {
        x - WIDTH / 2.0
    };
    layer::anchor(window, top, right, GAP, (side as i32).max(GAP));
}

#[cfg(target_os = "linux")]
fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var("GDK_BACKEND").map_or(true, |b| b.contains("wayland"))
}

/// gtk-layer-shell, loaded at runtime: a hard dependency would stop Usaige from starting where it isn't installed.
#[cfg(target_os = "linux")]
mod layer {
    use std::cell::RefCell;
    use std::ffi::{c_char, c_int, c_void};
    use std::rc::Rc;
    use std::sync::OnceLock;
    use std::time::Duration;

    use glib::translate::ToGlibPtr;
    use gtk::prelude::*;
    use tauri::WebviewWindow;

    type Win = *mut c_void;
    // GtkLayerShellEdge / Layer / KeyboardMode values from gtk-layer-shell.h.
    const LEFT: c_int = 0;
    const RIGHT: c_int = 1;
    const TOP: c_int = 2;
    const BOTTOM: c_int = 3;
    const LAYER_TOP: c_int = 2;
    const LAYER_OVERLAY: c_int = 3;
    const KEYBOARD_ON_DEMAND: c_int = 2;

    struct Api {
        _lib: libloading::Library,
        is_supported: unsafe extern "C" fn() -> c_int,
        init_for_window: unsafe extern "C" fn(Win),
        is_layer_window: unsafe extern "C" fn(Win) -> c_int,
        set_namespace: unsafe extern "C" fn(Win, *const c_char),
        set_layer: unsafe extern "C" fn(Win, c_int),
        set_keyboard_mode: unsafe extern "C" fn(Win, c_int),
        set_anchor: unsafe extern "C" fn(Win, c_int, c_int),
        set_margin: unsafe extern "C" fn(Win, c_int, c_int),
        set_exclusive_zone: unsafe extern "C" fn(Win, c_int),
    }

    fn api() -> Option<&'static Api> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(|| unsafe {
            let lib = libloading::Library::new("libgtk-layer-shell.so.0").ok()?;
            unsafe fn get<T: Copy>(lib: &libloading::Library, name: &str) -> Option<T> {
                lib.get::<T>(name.as_bytes()).ok().map(|s| *s)
            }
            macro_rules! sym {
                ($name:literal) => {
                    get(&lib, $name)?
                };
            }
            Some(Api {
                is_supported: sym!("gtk_layer_is_supported"),
                init_for_window: sym!("gtk_layer_init_for_window"),
                is_layer_window: sym!("gtk_layer_is_layer_window"),
                set_namespace: sym!("gtk_layer_set_namespace"),
                set_layer: sym!("gtk_layer_set_layer"),
                set_keyboard_mode: sym!("gtk_layer_set_keyboard_mode"),
                set_anchor: sym!("gtk_layer_set_anchor"),
                set_margin: sym!("gtk_layer_set_margin"),
                set_exclusive_zone: sym!("gtk_layer_set_exclusive_zone"),
                _lib: lib,
            })
        })
        .as_ref()
    }

    fn gtk_window(window: &WebviewWindow) -> Option<gtk::ApplicationWindow> {
        window.gtk_window().ok()
    }

    fn ptr(w: &impl IsA<gtk::Window>) -> Win {
        let w: &gtk::Window = w.upcast_ref();
        ToGlibPtr::<*mut gtk::ffi::GtkWindow>::to_glib_none(w).0 as Win
    }

    /// Turns the (not yet shown) popover into a layer surface. Main thread only.
    pub fn init(window: &WebviewWindow) {
        let (Some(api), Some(w)) = (api(), gtk_window(window)) else {
            log::info!("gtk-layer-shell not found: the compositor places the popover");
            return;
        };
        unsafe {
            if (api.is_supported)() == 0 {
                return;
            }
            if w.is_realized() {
                w.unrealize();
            }
            let p = ptr(&w);
            (api.init_for_window)(p);
            (api.set_namespace)(p, c"usaige".as_ptr());
            (api.set_layer)(p, LAYER_TOP);
            (api.set_keyboard_mode)(p, KEYBOARD_ON_DEMAND);
        }
        anchor(window, true, true, super::GAP, super::GAP);
    }

    pub fn active(window: &WebviewWindow) -> bool {
        match (api(), gtk_window(window)) {
            (Some(api), Some(w)) => unsafe { (api.is_layer_window)(ptr(&w)) != 0 },
            _ => false,
        }
    }

    /// Anchors to the top or bottom edge and the left or right edge, the panel (not the window with its shadow
    /// room) `edge` and `side` logical pixels away.
    pub fn anchor(window: &WebviewWindow, top: bool, right: bool, edge: i32, side: i32) {
        let (Some(api), Some(w)) = (api(), gtk_window(window)) else {
            return;
        };
        let inset = super::INSET as i32;
        let (edge, side) = (edge - inset, side - inset);
        let p = ptr(&w);
        unsafe {
            (api.set_anchor)(p, TOP, top as c_int);
            (api.set_anchor)(p, BOTTOM, !top as c_int);
            (api.set_anchor)(p, RIGHT, right as c_int);
            (api.set_anchor)(p, LEFT, !right as c_int);
            (api.set_margin)(p, if top { TOP } else { BOTTOM }, edge);
            (api.set_margin)(p, if right { RIGHT } else { LEFT }, side);
        }
    }

    /// Where the pointer is, in logical pixels on an output of `width` × `height`.
    pub struct Pointer {
        pub x: f64,
        pub y: f64,
        pub width: f64,
        pub height: f64,
    }

    /// Finds the pointer. Wayland doesn't tell apps where it is, only where it is over their own surface, so this
    /// shows an invisible surface over the whole output (bar included) for a moment and reads the position from the
    /// pointer entering it. `done` gets `None` when nothing arrives in time. Main thread only.
    pub fn probe(done: impl FnOnce(Option<Pointer>) + 'static) {
        let Some(api) = api() else {
            return done(None);
        };
        let win = gtk::Window::new(gtk::WindowType::Toplevel);
        win.set_app_paintable(true);
        if let Some(visual) = WidgetExt::screen(&win).and_then(|s| s.rgba_visual()) {
            win.set_visual(Some(&visual));
        }
        win.connect_draw(|_, cr| {
            cr.set_operator(gtk::cairo::Operator::Source);
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
            let _ = cr.paint();
            glib::Propagation::Stop
        });
        let p = ptr(&win);
        unsafe {
            (api.init_for_window)(p);
            (api.set_namespace)(p, c"usaige-probe".as_ptr());
            (api.set_layer)(p, LAYER_OVERLAY);
            (api.set_exclusive_zone)(p, -1); // cover panels too: the pointer is on one
            for edge in [LEFT, RIGHT, TOP, BOTTOM] {
                (api.set_anchor)(p, edge, 1);
            }
        }
        win.add_events(
            gtk::gdk::EventMask::ENTER_NOTIFY_MASK | gtk::gdk::EventMask::POINTER_MOTION_MASK,
        );

        type Done = Box<dyn FnOnce(Option<Pointer>)>;
        let done: Rc<RefCell<Option<Done>>> = Rc::new(RefCell::new(Some(Box::new(done))));
        let finish = Rc::new(move |win: &gtk::Window, found: Option<(f64, f64)>| {
            let Some(done) = done.borrow_mut().take() else {
                return;
            };
            let pointer = found.map(|(x, y)| Pointer {
                x,
                y,
                width: win.allocated_width() as f64,
                height: win.allocated_height() as f64,
            });
            win.close();
            done(pointer);
        });
        win.connect_enter_notify_event({
            let finish = finish.clone();
            move |w, e| {
                finish(w, Some(e.position()));
                glib::Propagation::Stop
            }
        });
        win.connect_motion_notify_event({
            let finish = finish.clone();
            move |w, e| {
                finish(w, Some(e.position()));
                glib::Propagation::Stop
            }
        });
        let w = win.clone();
        glib::timeout_add_local_once(Duration::from_millis(250), move || finish(&w, None));
        win.show();
    }
}
