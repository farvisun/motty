//! Bringing a window to the front. Wayland only allows it with a token from
//! whatever the user clicked (a notification, a file in the file manager);
//! without one the desktop just says that Motty is ready.

use gpui::Window;

#[cfg(target_os = "linux")]
static TOKEN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Lets the next [`activate`] through with the desktop's `token`.
#[cfg(target_os = "linux")]
pub fn allow(token: String) {
    if let Ok(mut next) = TOKEN.lock() {
        *next = Some(token);
    }
}

pub fn activate(window: &mut Window) {
    #[cfg(target_os = "linux")]
    if let Some(token) = TOKEN.lock().ok().and_then(|mut token| token.take())
        && wayland::activate(window, token).is_some()
    {
        return;
    }
    window.activate_window();
}

/// GPUI has no call that takes a token, so this makes the request on its
/// connection.
#[cfg(target_os = "linux")]
mod wayland {
    use gpui::Window;
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
    use wayland_client::backend::{Backend, ObjectId};
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::{wl_registry::WlRegistry, wl_surface::WlSurface};
    use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
    use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;

    struct State;

    impl Dispatch<WlRegistry, GlobalListContents> for State {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: <WlRegistry as Proxy>::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    delegate_noop!(State: XdgActivationV1);

    /// `None` on X11, or when the desktop can't do it.
    pub fn activate(window: &Window, token: String) -> Option<()> {
        let RawWindowHandle::Wayland(surface) =
            HasWindowHandle::window_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        let RawDisplayHandle::Wayland(display) =
            HasDisplayHandle::display_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        // SAFETY: both are GPUI's, and live as long as the window does.
        let (backend, surface) = unsafe {
            (
                Backend::from_foreign_display(display.display.as_ptr().cast()),
                ObjectId::from_ptr(WlSurface::interface(), surface.surface.as_ptr().cast()).ok()?,
            )
        };
        let connection = Connection::from_backend(backend);
        let (globals, queue) = registry_queue_init::<State>(&connection).ok()?;
        let activation: XdgActivationV1 = globals.bind(&queue.handle(), 1..=1, ()).ok()?;
        activation.activate(token, &WlSurface::from_id(&connection, surface).ok()?);
        activation.destroy();
        connection.flush().ok()
    }
}
