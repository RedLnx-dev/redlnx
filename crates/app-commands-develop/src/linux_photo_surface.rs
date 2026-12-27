// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

//! The Wayland surface the photo is presented on. It is a subsurface of the
//! main window, above it and below the WebView popup, that GTK never paints:
//! the Vulkan driver puts explicit synchronization on the surface it presents
//! to, and a buffer GTK commits there without it is a protocol error, for which
//! the compositor disconnects the app.

use std::ffi::c_void;
use std::ptr::NonNull;

use gtk::gdk;
use gtk::glib::translate::ToGlibPtr;
use wayland_sys::client::{wayland_client_handle, wl_proxy};
use wayland_sys::common::wl_argument;
use wayland_sys::ffi_dispatch;
use wgpu::rwh::{HandleError, HasWindowHandle, WaylandWindowHandle, WindowHandle};

// Requests of `wl_surface`, by their position in the core protocol.
const ATTACH: u32 = 1;
const COMMIT: u32 = 6;
const SET_BUFFER_SCALE: u32 = 8;

/// The GDK window that owns the surface. GDK maps it in its place and never
/// commits to it: its updates stay frozen.
pub(crate) struct PhotoWindow(gdk::Window);

impl PhotoWindow {
    /// To be made, and shown again, before the popup: the subsurface mapped last
    /// is on top.
    pub(crate) fn new(parent: &gdk::Window) -> Self {
        let window = gdk::Window::new(
            None,
            &gdk::WindowAttr {
                window_type: gdk::WindowType::Subsurface,
                wclass: gdk::WindowWindowClass::InputOutput,
                width: parent.width(),
                height: parent.height(),
                ..Default::default()
            },
        );
        window.set_transient_for(parent);
        window.freeze_updates();
        window.input_shape_combine_region(&gtk::cairo::Region::create(), 0, 0);
        window.show();
        Self(window)
    }

    pub(crate) fn show(&self) {
        self.0.show();
    }

    /// Destroys the surface: the presenter has let it go before.
    pub(crate) fn hide(&self) {
        self.0.hide();
    }

    /// The surface while the window is shown.
    pub(crate) fn surface(&self) -> Option<PhotoSurface> {
        let window: *mut gtk::gdk::ffi::GdkWindow = self.0.to_glib_none().0;
        // SAFETY: a live window of the Wayland backend, on the GTK thread.
        let proxy = unsafe { gdk_wayland_sys::gdk_wayland_window_get_wl_surface(window.cast()) };
        NonNull::new(proxy).map(|proxy| PhotoSurface {
            proxy,
            shown: false,
        })
    }
}

impl Drop for PhotoWindow {
    fn drop(&mut self) {
        self.0.destroy();
    }
}

pub(crate) struct PhotoSurface {
    proxy: NonNull<c_void>,
    /// A frame was presented and is still on the screen.
    shown: bool,
}

// SAFETY: libwayland takes a proxy's requests from any thread, and the host
// takes the surface back from the presenter before GDK destroys it.
unsafe impl Send for PhotoSurface {}

impl PhotoSurface {
    /// Before each present, which commits it with the frame: buffer pixels per
    /// logical pixel. The compositor disconnects the app for a buffer whose
    /// sides are not multiples of it.
    pub(crate) fn prepare_frame(&mut self, scale: u32) {
        self.request(SET_BUFFER_SCALE, &mut [wl_argument { i: scale as i32 }]);
        self.shown = true;
    }

    /// Takes the last frame off the screen, until the next present.
    pub(crate) fn unmap(&mut self) {
        if !std::mem::take(&mut self.shown) {
            return;
        }
        let no_buffer = wl_argument {
            o: std::ptr::null(),
        };
        self.request(
            ATTACH,
            &mut [no_buffer, wl_argument { i: 0 }, wl_argument { i: 0 }],
        );
        self.request(COMMIT, &mut []);
    }

    fn request(&self, opcode: u32, arguments: &mut [wl_argument]) {
        // SAFETY: a live `wl_surface` (see `Send`), with the arguments the core
        // protocol gives the request.
        unsafe {
            ffi_dispatch!(
                wayland_client_handle(),
                wl_proxy_marshal_array,
                self.proxy.as_ptr().cast::<wl_proxy>(),
                opcode,
                arguments.as_mut_ptr()
            );
        }
    }
}

impl HasWindowHandle for PhotoSurface {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: a live `wl_surface` (see `Send`).
        Ok(unsafe { WindowHandle::borrow_raw(WaylandWindowHandle::new(self.proxy).into()) })
    }
}
