//! Background blur behind the popover on Wayland, asked of the compositor through KDE's stable blur protocol
//! (`org_kde_kwin_blur`; KWin, niri and others). Compositors without it (GNOME, X11) get an opaque popover.
//! (The newer `ext-background-effect-v1` is still a staging protocol, so it isn't used yet.)
//!
//! The requests go over GTK's own Wayland connection, on a separate event queue. GTK destroys a window's surface when
//! it hides, so the blur is set again after every show and dropped before every hide. Main thread only.

use std::cell::RefCell;
use std::ffi::c_void;

use glib::translate::ToGlibPtr;
use gtk::prelude::*;
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{
    wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry, wl_surface::WlSurface,
};
use wayland_client::{delegate_noop, Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols_plasma::blur::client::{
    org_kde_kwin_blur::OrgKdeKwinBlur, org_kde_kwin_blur_manager::OrgKdeKwinBlurManager,
};

/// A rectangle in surface coordinates (logical pixels): x, y, width, height.
pub type Rect = (i32, i32, i32, i32);

/// No events to keep: the event queue only needs a type to dispatch to.
struct State;

struct Blur {
    conn: Connection,
    queue: EventQueue<State>,
    compositor: WlCompositor,
    manager: OrgKdeKwinBlurManager,
    /// The blur and the surface it is for.
    effect: Option<(OrgKdeKwinBlur, usize)>,
}

thread_local! {
    /// `None` until first used; then `Some(None)` when the compositor can't blur.
    static BLUR: RefCell<Option<Option<Blur>>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Blur) -> R) -> Option<R> {
    BLUR.with(|cell| {
        let mut cell = cell.borrow_mut();
        cell.get_or_insert_with(connect).as_mut().map(f)
    })
}

/// Whether the compositor blurs behind windows on request.
pub fn supported() -> bool {
    with(|_| ()).is_some()
}

/// Blurs what is behind `rects` of the window. Call after it is shown, and again when its size changes.
pub fn apply(window: &gtk::Window, rects: &[Rect]) {
    let Some(surface) = surface_ptr(window) else {
        return;
    };
    with(|blur| {
        let qh = blur.queue.handle();
        let Some(surface) = foreign_surface(&blur.conn, surface) else {
            return;
        };
        let region = blur.compositor.create_region(&qh, ());
        for &(x, y, w, h) in rects {
            region.add(x, y, w, h);
        }
        let key = surface_key(&surface);
        if blur.effect.as_ref().is_some_and(|(_, k)| *k != key) {
            // A new surface (the window was hidden and shown again without `clear`).
            drop_effect(blur);
        }
        let (effect, _) = blur
            .effect
            .get_or_insert_with(|| (blur.manager.create(&surface, &qh, ()), key));
        effect.set_region(Some(&region));
        effect.commit();
        region.destroy();
        let _ = blur.conn.flush();
        // Drain anything the compositor sent on this queue (registry changes), so it doesn't pile up.
        let _ = blur.queue.dispatch_pending(&mut State);
    });
    // The region applies with the surface's next commit: make GTK draw a frame.
    window.queue_draw();
}

/// Drops the blur. Call before the window hides (GTK then destroys its surface).
pub fn clear() {
    BLUR.with(|cell| {
        if let Some(Some(blur)) = cell.borrow_mut().as_mut() {
            drop_effect(blur);
            let _ = blur.conn.flush();
        }
    });
}

fn drop_effect(blur: &mut Blur) {
    if let Some((effect, _)) = blur.effect.take() {
        effect.release();
    }
}

fn surface_key(surface: &WlSurface) -> usize {
    surface.id().as_ptr() as usize
}

fn connect() -> Option<Blur> {
    let display = gdk_wayland::display()?;
    // Safety: the pointer is GTK's live wl_display, which outlives the app's windows.
    let backend = unsafe { Backend::from_foreign_display(display.cast()) };
    let conn = Connection::from_backend(backend);
    let (globals, queue) = registry_queue_init::<State>(&conn).ok()?;
    let qh = queue.handle();
    let compositor: WlCompositor = globals.bind(&qh, 1..=4, ()).ok()?;
    let manager: OrgKdeKwinBlurManager = globals.bind(&qh, 1..=1, ()).ok()?;
    Some(Blur {
        conn,
        queue,
        compositor,
        manager,
        effect: None,
    })
}

fn surface_ptr(window: &gtk::Window) -> Option<*mut c_void> {
    let gdk_window = window.window()?;
    gdk_wayland::surface(&gdk_window)
}

fn foreign_surface(conn: &Connection, ptr: *mut c_void) -> Option<WlSurface> {
    // Safety: `ptr` is the wl_surface GTK created for the shown window, on the same connection.
    let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), ptr.cast()) }.ok()?;
    WlSurface::from_id(conn, id).ok()
}

/// GDK's Wayland getters, looked up at runtime (the gdk crate doesn't bind them).
mod gdk_wayland {
    use super::*;

    type GetDisplay = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
    type GetSurface = unsafe extern "C" fn(*mut c_void) -> *mut c_void;

    fn symbol<T: Copy>(name: &str) -> Option<T> {
        // GTK is already loaded into the process; this only looks its symbols up.
        let this = libloading::os::unix::Library::this();
        unsafe { this.get::<T>(name.as_bytes()).ok().map(|s| *s) }
    }

    /// GTK's `wl_display`, or `None` when GTK isn't on Wayland.
    pub fn display() -> Option<*mut c_void> {
        let display = gtk::gdk::Display::default()?;
        if display.type_().name() != "GdkWaylandDisplay" {
            return None;
        }
        let get: GetDisplay = symbol("gdk_wayland_display_get_wl_display")?;
        let ptr: *mut gtk::gdk::ffi::GdkDisplay = display.to_glib_none().0;
        let wl = unsafe { get(ptr.cast()) };
        (!wl.is_null()).then_some(wl)
    }

    pub fn surface(window: &gtk::gdk::Window) -> Option<*mut c_void> {
        if window.type_().name() != "GdkWaylandWindow" {
            return None;
        }
        let get: GetSurface = symbol("gdk_wayland_window_get_wl_surface")?;
        let ptr: *mut gtk::gdk::ffi::GdkWindow = window.to_glib_none().0;
        let wl = unsafe { get(ptr.cast()) };
        (!wl.is_null()).then_some(wl)
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: WlCompositor);
delegate_noop!(State: WlRegion);
delegate_noop!(State: OrgKdeKwinBlurManager);
delegate_noop!(State: OrgKdeKwinBlur);
