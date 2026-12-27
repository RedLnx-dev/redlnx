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

// SPDX-License-Identifier: AGPL-3.0-only
// Owns the Linux main-thread GTK host that places Tauri's existing WebView in
// a transparent popup transient above the wgpu-owned photo surface, itself
// above the window.
// Rendering and transport stay in the presenter; this module only manages the
// widget tree, input/focus forwarding, geometry, rollback, and teardown.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use tauri::{AppHandle, Manager, WebviewWindow};
use webkit2gtk::{HardwareAccelerationPolicy, SettingsExt, WebViewExt};

use crate::linux_photo_surface::PhotoWindow;
use crate::native_preview_presenter::NativeHostState;
use crate::state::AppState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DisplayBackend {
    Wayland,
    X11,
    Unknown,
}

impl DisplayBackend {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Wayland => "wayland",
            Self::X11 => "x11",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HostPhase {
    WaitingForMap,
    Ready,
    Hidden,
    Failed,
    Destroyed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MapAction {
    Create,
    ShowExisting,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FailureAction {
    RollbackThenFail,
    Fail,
}

fn map_action(phase: HostPhase) -> MapAction {
    match phase {
        HostPhase::WaitingForMap => MapAction::Create,
        HostPhase::Hidden => MapAction::ShowExisting,
        HostPhase::Ready | HostPhase::Failed | HostPhase::Destroyed => MapAction::None,
    }
}

fn failure_action(detached: bool) -> FailureAction {
    if detached {
        FailureAction::RollbackThenFail
    } else {
        FailureAction::Fail
    }
}

fn teardown_required(phase: HostPhase) -> bool {
    phase != HostPhase::Destroyed
}

struct HostLifecycle {
    original_parent: gtk::Container,
    webview: webkit2gtk::WebView,
    popup: Option<gtk::Window>,
    photo: Option<PhotoWindow>,
    /// Last focus change of the parent, replayed when the popup (re)maps.
    parent_focus: Option<gtk::gdk::Event>,
    phase: HostPhase,
    detached: bool,
    teardown_logged: bool,
}

impl HostLifecycle {
    fn new(original_parent: gtk::Container, webview: webkit2gtk::WebView) -> Self {
        Self {
            original_parent,
            webview,
            popup: None,
            photo: None,
            parent_focus: None,
            phase: HostPhase::WaitingForMap,
            detached: false,
            teardown_logged: false,
        }
    }

    fn parent_mapped(&mut self, parent: &gtk::ApplicationWindow, app: &AppHandle) {
        match map_action(self.phase) {
            MapAction::Create => self.create_popup(parent, app),
            MapAction::ShowExisting => {
                if let Some(photo) = self.photo.as_ref() {
                    photo.show();
                    self.publish_photo_surface(app);
                }
                if let Some(popup) = self.popup.as_ref() {
                    popup.show_all();
                    popup.set_focus(Some(&self.webview));
                    self.webview.grab_focus();
                    self.phase = HostPhase::Ready;
                    self.replay_parent_focus();
                }
            }
            MapAction::None => {}
        }
    }

    fn parent_unmapped(&mut self, app: &AppHandle) {
        if self.phase == HostPhase::Ready {
            if let Some(popup) = self.popup.as_ref() {
                popup.hide();
            }
            withdraw_photo_surface(app);
            if let Some(photo) = self.photo.as_ref() {
                photo.hide();
            }
            self.phase = HostPhase::Hidden;
        }
    }

    fn resize(&self, allocation: &gtk::Allocation) {
        if let Some(popup) = self.popup.as_ref() {
            popup.resize(allocation.width().max(1), allocation.height().max(1));
        }
    }

    /// Hands the presenter the surface to draw on.
    fn publish_photo_surface(&self, app: &AppHandle) {
        app.state::<AppState>()
            .native_preview
            .set_photo_surface(self.photo.as_ref().and_then(PhotoWindow::surface));
    }

    /// Presses and releases alike: a page that never sees `keyup` keeps every
    /// hold shortcut and held modifier latched.
    fn forward_key(&self, event: &gtk::gdk::EventKey) -> bool {
        self.popup
            .as_ref()
            .filter(|_| matches!(self.phase, HostPhase::Ready | HostPhase::Hidden))
            .is_some_and(|popup| popup.propagate_key_event(event))
    }

    /// The compositor focuses the parent, never the popup, so the popup's
    /// GtkWindow stays inactive and WebKit reports the page unfocused
    /// (`document.hasFocus()` false, `:focus` never matches, no window
    /// blur/focus events). Feeding the parent's focus changes to the popup
    /// makes GTK mark it active and focus the WebView inside it.
    fn forward_focus(lifecycle: &RefCell<Self>, event: &gtk::gdk::EventFocus) {
        lifecycle.borrow_mut().parent_focus = Some((**event).clone());
        // Shared borrow only while GTK dispatches the event to the popup.
        lifecycle.borrow().replay_parent_focus();
    }

    fn replay_parent_focus(&self) {
        if self.phase != HostPhase::Ready {
            return;
        }
        if let (Some(popup), Some(event)) = (self.popup.as_ref(), self.parent_focus.as_ref()) {
            popup.event(event);
        }
    }

    fn create_popup(&mut self, parent: &gtk::ApplicationWindow, app: &AppHandle) {
        if !parent.is_mapped() {
            return;
        }

        log_webview_lifecycle("before-detach", parent, None, &self.webview, None);

        let width = parent.allocated_width().max(1);
        let height = parent.allocated_height().max(1);
        let popup = gtk::Window::new(gtk::WindowType::Popup);
        popup.set_transient_for(Some(parent));
        popup.set_decorated(false);
        popup.set_resizable(true);
        popup.set_accept_focus(true);
        popup.set_focus_on_map(true);
        popup.set_default_size(width, height);
        popup.resize(width, height);
        popup.move_(0, 0);
        popup.set_app_paintable(true);
        if let Some(screen) = gtk::prelude::WidgetExt::screen(parent)
            && let Some(visual) = screen.rgba_visual()
        {
            popup.set_visual(Some(&visual));
        }
        popup.connect_draw(|_, context| {
            let _ = context.save();
            context.set_operator(gtk::cairo::Operator::Source);
            context.set_source_rgba(0.0, 0.0, 0.0, 0.0);
            let _ = context.paint();
            let _ = context.restore();
            gtk::glib::Propagation::Proceed
        });

        let Some(current_parent) = self
            .webview
            .parent()
            .and_then(|widget| widget.dynamic_cast::<gtk::Container>().ok())
        else {
            self.fail_without_detach(app, "original-parent", "WebView has no GTK container");
            return;
        };
        if current_parent.as_ptr() != self.original_parent.as_ptr() {
            self.fail_without_detach(
                app,
                "original-parent",
                "WebView parent changed before Wayland host installation",
            );
            return;
        }

        current_parent.remove(&self.webview);
        self.detached = true;
        popup.add(&self.webview);
        let acceleration_before = hardware_acceleration_policy(&self.webview);
        if let Some(settings) = WebViewExt::settings(&self.webview) {
            settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Always);
        }
        let acceleration_after = hardware_acceleration_policy(&self.webview);
        log_webview_lifecycle(
            "after-reparent-before-map",
            parent,
            Some(&popup),
            &self.webview,
            Some((acceleration_before, acceleration_after)),
        );
        self.webview
            .set_background_color(&gtk::gdk::RGBA::new(0.0, 0.0, 0.0, 0.0));
        self.photo = parent.window().map(|window| PhotoWindow::new(&window));
        popup.show_all();
        popup.set_focus(Some(&self.webview));
        self.webview.grab_focus();
        log_webview_lifecycle("after-popup-map", parent, Some(&popup), &self.webview, None);

        if let Err((stage, error)) = structural_gate(parent, &popup, &self.webview) {
            self.rollback_failure(app, popup, stage, &error);
            return;
        }

        let scale = popup.scale_factor();
        self.popup = Some(popup);
        self.phase = HostPhase::Ready;
        self.publish_photo_surface(app);
        self.replay_parent_focus();
        redlnx_common::trace_event!(
            "linux_host",
            "linux-host state=ready backend=wayland parent_mapped=1 popup_mapped=1 webview_reparented=1 scale={scale}"
        );
        publish_host_state(app, NativeHostState::ReadyWayland);
    }

    fn fail_without_detach(&mut self, app: &AppHandle, stage: &'static str, error: &str) {
        self.phase = HostPhase::Failed;
        log_failure(stage, error);
        publish_host_state(app, NativeHostState::Failed);
    }

    fn rollback_failure(
        &mut self,
        app: &AppHandle,
        popup: gtk::Window,
        stage: &'static str,
        error: &str,
    ) {
        match failure_action(self.detached) {
            FailureAction::RollbackThenFail => {
                popup.remove(&self.webview);
                add_to_container(&self.original_parent, &self.webview);
                self.webview.show();
                self.detached = false;
            }
            FailureAction::Fail => {}
        }
        unsafe { popup.destroy() };
        self.photo = None;
        self.phase = HostPhase::Failed;
        log_failure(stage, error);
        publish_host_state(app, NativeHostState::Failed);
    }

    fn teardown(&mut self, app: &AppHandle) {
        if !teardown_required(self.phase) {
            return;
        }
        if let Some(popup) = self.popup.take() {
            if self.detached {
                popup.remove(&self.webview);
                self.detached = false;
            }
            unsafe { popup.destroy() };
        }
        withdraw_photo_surface(app);
        self.photo = None;
        self.phase = HostPhase::Destroyed;
        if !self.teardown_logged {
            redlnx_common::trace_event!("linux_host", "linux-host state=teardown backend=wayland");
            self.teardown_logged = true;
        }
    }
}

fn hardware_acceleration_policy(
    webview: &webkit2gtk::WebView,
) -> Option<HardwareAccelerationPolicy> {
    WebViewExt::settings(webview).map(|settings| settings.hardware_acceleration_policy())
}

fn hardware_acceleration_policy_name(policy: Option<HardwareAccelerationPolicy>) -> &'static str {
    match policy {
        Some(HardwareAccelerationPolicy::Always) => "always",
        Some(HardwareAccelerationPolicy::Never) => "never",
        Some(HardwareAccelerationPolicy::OnDemand) => "on-demand",
        Some(_) => "unknown",
        None => "missing-settings",
    }
}

fn log_webview_lifecycle(
    stage: &'static str,
    parent: &gtk::ApplicationWindow,
    popup: Option<&gtk::Window>,
    webview: &webkit2gtk::WebView,
    acceleration_transition: Option<(
        Option<HardwareAccelerationPolicy>,
        Option<HardwareAccelerationPolicy>,
    )>,
) {
    let parent_allocation = parent.allocation();
    let popup_allocation = popup.map(|popup| popup.allocation());
    let webview_allocation = webview.allocation();
    let acceleration = hardware_acceleration_policy(webview);
    let (acceleration_before, acceleration_after) =
        acceleration_transition.unwrap_or((acceleration, acceleration));
    redlnx_common::trace_event!(
        "linux_webview",
        "linux-webview-lifecycle stage={stage} parent_realized={} parent_mapped={} parent={}x{} popup_realized={} popup_mapped={} popup={}x{} webview_realized={} webview_mapped={} webview_viewable={} webview={}x{} scale={} acceleration={}->{}",
        parent.is_realized() as u8,
        parent.is_mapped() as u8,
        parent_allocation.width(),
        parent_allocation.height(),
        popup.is_some_and(|popup| popup.is_realized()) as u8,
        popup.is_some_and(|popup| popup.is_mapped()) as u8,
        popup_allocation.as_ref().map_or(0, |value| value.width()),
        popup_allocation.as_ref().map_or(0, |value| value.height()),
        webview.is_realized() as u8,
        webview.is_mapped() as u8,
        webview.window().is_some_and(|window| window.is_viewable()) as u8,
        webview_allocation.width(),
        webview_allocation.height(),
        webview.scale_factor(),
        hardware_acceleration_policy_name(acceleration_before),
        hardware_acceleration_policy_name(acceleration_after)
    );
}

pub fn install(app: AppHandle, window: WebviewWindow) {
    let gtk_window_source = window.clone();
    let callback_app = app.clone();
    if let Err(error) = window.with_webview(move |platform_webview| {
        let parent = match gtk_window_source.gtk_window() {
            Ok(parent) => parent,
            Err(error) => {
                fail_install(&callback_app, "gtk-window", &error.to_string());
                return;
            }
        };
        let backend = detect_backend(&parent.display());
        redlnx_common::trace_event!(
            "linux_host",
            "linux-host state=pending backend={}",
            backend.as_str()
        );
        match backend {
            DisplayBackend::Wayland => {
                install_wayland(callback_app, parent, platform_webview.inner())
            }
            DisplayBackend::X11 | DisplayBackend::Unknown => {
                redlnx_common::trace_event!(
                    "linux_host",
                    "linux-host state=unsupported backend={}",
                    backend.as_str()
                );
                publish_host_state(&callback_app, NativeHostState::UnsupportedBackend);
            }
        }
    }) {
        fail_install(&app, "with-webview", &error.to_string());
    }
}

pub(crate) fn redraw_overlay(app: AppHandle, window: &WebviewWindow) -> Result<(), String> {
    window
        .with_webview(move |platform_webview| {
            let ticks = Rc::new(Cell::new(0_u64));
            let presents = Rc::new(Cell::new(0_u64));
            let tick_count = ticks.clone();
            let present_count = presents.clone();
            platform_webview.inner().add_tick_callback(move |_, _| {
                tick_count.set(tick_count.get() + 1);
                let state = app.state::<AppState>();
                if state.native_preview.repaint_current() {
                    present_count.set(present_count.get() + 1);
                }
                if tick_count.get() < 4 {
                    return gtk::glib::ControlFlow::Continue;
                }
                redlnx_common::trace_event!(
                    "linux_overlay_settle",
                    "linux-overlay-settle ticks={} presents={}",
                    tick_count.get(),
                    present_count.get()
                );
                gtk::glib::ControlFlow::Break
            });
        })
        .map_err(|error| format!("failed to schedule Wayland overlay settle presents: {error}"))
}

pub(crate) fn start_overlay_animation(
    app: AppHandle,
    window: &WebviewWindow,
    generation: u64,
) -> Result<(), String> {
    let gtk_window_source = window.clone();
    window
        .with_webview(move |platform_webview| {
            let parent = gtk_window_source.gtk_window().ok();
            log_overlay_geometry(
                "started",
                &app,
                parent.as_ref(),
                &platform_webview.inner(),
            );
            let ticks = Rc::new(Cell::new(0_u64));
            let presents = Rc::new(Cell::new(0_u64));
            let settle_ticks = Rc::new(Cell::new(4_u8));
            let tick_count = ticks.clone();
            let present_count = presents.clone();
            let remaining_settle_ticks = settle_ticks.clone();
            let tick_app = app.clone();
            let tick_parent = parent.clone();
            platform_webview
                .inner()
                .add_tick_callback(move |webview, _| {
                    let state = tick_app.state::<AppState>();
                    let active = state
                        .native_preview
                        .overlay_animation_is_current(generation);
                    if active {
                        remaining_settle_ticks.set(4);
                    } else if remaining_settle_ticks.get() == 0 {
                        redlnx_common::trace_event!("linux_overlay_anim", "linux-overlay-animation state=stopped generation={generation} ticks={} presents={}", tick_count.get(), present_count.get());
                        log_overlay_geometry(
                            "settled",
                            &tick_app,
                            tick_parent.as_ref(),
                            webview,
                        );
                        return gtk::glib::ControlFlow::Break;
                    }
                    tick_count.set(tick_count.get() + 1);
                    if state.native_preview.repaint_current() {
                        present_count.set(present_count.get() + 1);
                    }
                    if !active {
                        remaining_settle_ticks.set(remaining_settle_ticks.get() - 1);
                    }
                    gtk::glib::ControlFlow::Continue
                });
            redlnx_common::trace_event!("linux_overlay_anim", "linux-overlay-animation state=started generation={generation}");
        })
        .map_err(|error| format!("failed to start Wayland overlay animation: {error}"))
}

fn log_overlay_geometry(
    stage: &'static str,
    app: &AppHandle,
    parent: Option<&gtk::ApplicationWindow>,
    webview: &webkit2gtk::WebView,
) {
    let viewport = app.state::<AppState>().native_preview.viewport_telemetry();
    let parent_allocation = parent.map(|parent| parent.allocation());
    let webview_allocation = webview.allocation();
    let scale = parent.map_or_else(|| webview.scale_factor(), |parent| parent.scale_factor());
    redlnx_common::trace_event!(
        "linux_overlay_geom",
        "linux-overlay-geometry stage={stage} gtk_logical={}x{} gtk_scale={} gtk_physical={}x{} webview={}x{} js_css=({:.1},{:.1}) {:.1}x{:.1} js_dpr={:.3} js_surface={}x{} acceleration={}",
        parent_allocation.as_ref().map_or(0, |value| value.width()),
        parent_allocation.as_ref().map_or(0, |value| value.height()),
        scale,
        parent_allocation
            .as_ref()
            .map_or(0, |value| value.width().max(0) * scale),
        parent_allocation
            .as_ref()
            .map_or(0, |value| value.height().max(0) * scale),
        webview_allocation.width(),
        webview_allocation.height(),
        viewport.css_x,
        viewport.css_y,
        viewport.css_width,
        viewport.css_height,
        viewport.dpr,
        viewport.surface_width,
        viewport.surface_height,
        hardware_acceleration_policy_name(hardware_acceleration_policy(webview))
    );
}

fn install_wayland(app: AppHandle, parent: gtk::ApplicationWindow, webview: webkit2gtk::WebView) {
    log_webview_lifecycle("install", &parent, None, &webview, None);
    let Some(original_parent) = webview
        .parent()
        .and_then(|widget| widget.dynamic_cast::<gtk::Container>().ok())
    else {
        fail_install(&app, "original-parent", "WebView has no GTK container");
        return;
    };
    let repaint_scheduled = Rc::new(PendingRepaint::default());
    let lifecycle = Rc::new(RefCell::new(HostLifecycle::new(original_parent, webview)));

    let draw_app = app.clone();
    let draw_repaint = repaint_scheduled.clone();
    parent.connect_draw(move |_, _| {
        schedule_presenter_repaint(&draw_app, &draw_repaint);
        gtk::glib::Propagation::Proceed
    });

    let webview = lifecycle.borrow().webview.clone();
    let webview_app = app.clone();
    let webview_repaint = repaint_scheduled.clone();
    webview.connect_draw(move |_, _| {
        schedule_presenter_repaint(&webview_app, &webview_repaint);
        gtk::glib::Propagation::Proceed
    });

    let mapped_lifecycle = lifecycle.clone();
    let mapped_app = app.clone();
    parent.connect_map(move |parent| {
        mapped_lifecycle
            .borrow_mut()
            .parent_mapped(parent, &mapped_app);
    });

    let unmapped_lifecycle = lifecycle.clone();
    let unmapped_app = app.clone();
    parent.connect_unmap(move |_| {
        unmapped_lifecycle
            .borrow_mut()
            .parent_unmapped(&unmapped_app);
    });

    let resized_lifecycle = lifecycle.clone();
    let resized_app = app.clone();
    let resized_repaint = repaint_scheduled;
    parent.connect_size_allocate(move |_, allocation| {
        resized_lifecycle.borrow().resize(allocation);
        resized_repaint.resized.set(true);
        schedule_presenter_repaint(&resized_app, &resized_repaint);
    });

    let key_lifecycle = lifecycle.clone();
    parent.connect_key_press_event(move |_, event| {
        if key_lifecycle.borrow().forward_key(event) {
            gtk::glib::Propagation::Stop
        } else {
            gtk::glib::Propagation::Proceed
        }
    });
    let release_lifecycle = lifecycle.clone();
    parent.connect_key_release_event(move |_, event| {
        if release_lifecycle.borrow().forward_key(event) {
            gtk::glib::Propagation::Stop
        } else {
            gtk::glib::Propagation::Proceed
        }
    });

    let focus_in_lifecycle = lifecycle.clone();
    parent.connect_focus_in_event(move |_, event| {
        HostLifecycle::forward_focus(&focus_in_lifecycle, event);
        gtk::glib::Propagation::Proceed
    });
    let focus_out_lifecycle = lifecycle.clone();
    parent.connect_focus_out_event(move |_, event| {
        HostLifecycle::forward_focus(&focus_out_lifecycle, event);
        gtk::glib::Propagation::Proceed
    });

    let destroyed_lifecycle = lifecycle.clone();
    let destroyed_app = app.clone();
    parent.connect_destroy(move |_| {
        destroyed_lifecycle.borrow_mut().teardown(&destroyed_app);
    });

    if parent.is_mapped() {
        lifecycle.borrow_mut().parent_mapped(&parent, &app);
    }
}

/// The repaint the next idle of the GTK loop does, however many events asked.
#[derive(Default)]
struct PendingRepaint {
    scheduled: Cell<bool>,
    resized: Cell<bool>,
}

fn schedule_presenter_repaint(app: &AppHandle, pending: &Rc<PendingRepaint>) {
    if pending.scheduled.replace(true) {
        return;
    }
    let app = app.clone();
    let pending = pending.clone();
    gtk::glib::idle_add_local_once(move || {
        pending.scheduled.set(false);
        let presenter = &app.state::<AppState>().native_preview;
        if pending.resized.take() {
            presenter.unmap_stale_photo();
        }
        presenter.repaint_current();
    });
}

fn structural_gate(
    parent: &gtk::ApplicationWindow,
    popup: &gtk::Window,
    webview: &webkit2gtk::WebView,
) -> Result<(), (&'static str, String)> {
    if !popup.is_mapped() || !popup.window().is_some_and(|window| window.is_viewable()) {
        return Err(("popup-map", "popup is not mapped and viewable".to_string()));
    }
    let parent_window = parent
        .window()
        .ok_or_else(|| ("parent-window", "parent GdkWindow is missing".to_string()))?;
    let popup_window = popup
        .window()
        .ok_or_else(|| ("popup-window", "popup GdkWindow is missing".to_string()))?;
    if parent_window.as_ptr() == popup_window.as_ptr() {
        return Err((
            "distinct-window",
            "parent and popup share one GdkWindow".to_string(),
        ));
    }
    let parented_to_popup = webview
        .parent()
        .is_some_and(|widget| widget.as_ptr().cast::<()>() == popup.as_ptr().cast::<()>());
    if !parented_to_popup {
        return Err((
            "webview-parent",
            "WebView is not parented to the popup".to_string(),
        ));
    }
    let allocation = webview.allocation();
    if allocation.width() <= 0 || allocation.height() <= 0 {
        return Err((
            "webview-allocation",
            format!(
                "WebView allocation is {}x{}",
                allocation.width(),
                allocation.height()
            ),
        ));
    }
    if popup.scale_factor() != parent.scale_factor() {
        return Err((
            "scale-factor",
            format!(
                "parent scale {} differs from popup scale {}",
                parent.scale_factor(),
                popup.scale_factor()
            ),
        ));
    }
    Ok(())
}

fn add_to_container(container: &gtk::Container, webview: &webkit2gtk::WebView) {
    match container.type_().name() {
        "GtkBox" => container
            .downcast_ref::<gtk::Box>()
            .expect("GtkBox type checked")
            .pack_start(webview, true, true, 0),
        "GtkFixed" => container
            .downcast_ref::<gtk::Fixed>()
            .expect("GtkFixed type checked")
            .put(webview, 0, 0),
        _ => container.add(webview),
    }
}

fn detect_backend(display: &gtk::gdk::Display) -> DisplayBackend {
    match display.type_().name() {
        "GdkWaylandDisplay" => DisplayBackend::Wayland,
        "GdkX11Display" => DisplayBackend::X11,
        _ => DisplayBackend::Unknown,
    }
}

fn publish_host_state(app: &AppHandle, next: NativeHostState) {
    let state = app.state::<AppState>();
    let transition = state.native_preview.transition_native_host(next);
    if transition.republish_latest {
        crate::tauri_commands::render_session::republish_latest(&state);
    }
}

/// Before GDK destroys the surface: the presenter stops drawing on it.
fn withdraw_photo_surface(app: &AppHandle) {
    app.state::<AppState>()
        .native_preview
        .set_photo_surface(None);
}

fn fail_install(app: &AppHandle, stage: &'static str, error: &str) {
    log_failure(stage, error);
    publish_host_state(app, NativeHostState::Failed);
}

fn log_failure(stage: &'static str, error: &str) {
    tracing::error!(
        target: "redlnx_app::presenter",
        "linux-host state=failed stage={stage} error={error}"
    );
}
