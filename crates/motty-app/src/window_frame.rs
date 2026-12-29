//! The parts of a window the system draws on macOS and Motty elsewhere:
//! minimize, maximize and close, on the side the desktop is set to, the
//! main menu's button, and edges to resize by.

use gpui::{
    AnyElement, App, CursorStyle, Decorations, Hsla, MouseButton, MouseDownEvent, ResizeEdge,
    Tiling, Window, WindowButton, WindowDecorations, div, point, prelude::*, px, svg,
};

use crate::platform::drawn_ui;
use crate::titlebar::{BUTTON, GAP, RADIUS, TOP};

/// From the window's side to the first button.
const SIDE: f32 = 8.;
/// After the buttons at the left, before what follows them.
const AFTER: f32 = 6.;
/// How far into the window its edges resize it.
const EDGE: f32 = 5.;
const CORNER: f32 = 12.;

/// Room the frame's buttons take in the titlebar at each side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub left: f32,
    pub right: f32,
}

/// What to ask the window system for: nothing around the window where
/// Motty draws the frame.
pub fn decorations() -> Option<WindowDecorations> {
    drawn_ui().then_some(WindowDecorations::Client)
}

/// How the window's sides touch the screen's or other windows', when Motty
/// draws its frame. `None` when the window system draws it after all (some
/// only do that), or in full screen.
fn frame(window: &Window) -> Option<Tiling> {
    if !drawn_ui() || window.is_fullscreen() {
        return None;
    }
    match window.window_decorations() {
        Decorations::Client { tiling } => Some(tiling),
        // The preview on a Mac.
        Decorations::Server => cfg!(target_os = "macos").then(Tiling::default),
    }
}

/// The buttons at the left and at the right, as the desktop is set, without
/// those the window system can't do.
fn buttons(window: &Window, cx: &App) -> [Vec<WindowButton>; 2] {
    use WindowButton::{Close, Maximize, Minimize};
    let can = window.window_controls();
    let shown = |button: &WindowButton| match button {
        Minimize => can.minimize && window.is_minimizable(),
        Maximize => can.maximize && window.is_resizable(),
        Close => true,
    };
    match cx.button_layout() {
        Some(l) => [l.left, l.right].map(|side| side.into_iter().flatten().filter(shown).collect()),
        None => [
            Vec::new(),
            [Minimize, Maximize, Close]
                .into_iter()
                .filter(shown)
                .collect(),
        ],
    }
}

fn insets_for(left: usize, right: usize, menu: bool) -> Insets {
    let room = |n: usize| n as f32 * (BUTTON + GAP);
    let left = left + usize::from(menu);
    Insets {
        left: if left == 0 {
            0.
        } else {
            SIDE + room(left) + AFTER
        },
        right: if right == 0 { 0. } else { room(right) },
    }
}

/// The room the frame takes; none on macOS, whose traffic lights the
/// layout knows about. `menu` when the main menu's button is there too.
pub fn insets(menu: bool, window: &Window, cx: &App) -> Insets {
    if !drawn_ui() {
        return Insets::default();
    }
    let [left, right] = match frame(window) {
        Some(_) => buttons(window, cx).map(|side| side.len()),
        None => [0, 0],
    };
    insets_for(left, right, menu)
}

/// The buttons and resize edges, for a root view to put over its content.
/// `menu` adds the main menu's button; `close` does what the close button
/// says.
pub fn layer(
    ink: Hsla,
    menu: bool,
    close: fn(&mut Window, &mut App),
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    if !drawn_ui() {
        return Vec::new();
    }
    let tiling = frame(window);
    let [left, right] = match tiling {
        Some(_) => buttons(window, cx),
        None => Default::default(),
    };
    let maximized = window.is_maximized();
    let mut out = Vec::new();
    if let Some(tiling) = tiling.filter(|_| !maximized) {
        out.push(
            div()
                .absolute()
                .inset_0()
                .border_1()
                .border_color(ink.opacity(0.14))
                .into_any_element(),
        );
        if window.is_resizable() {
            out.extend(edges(tiling));
        }
    }
    let row = || div().absolute().top(px(TOP)).flex().gap(px(GAP));
    let control = |b: WindowButton| control(b, maximized, ink, close);
    if menu || !left.is_empty() {
        out.push(
            row()
                .left(px(SIDE))
                .children(left.into_iter().map(control))
                .when(menu, |d| d.child(menu_button(ink)))
                .into_any_element(),
        );
    }
    if !right.is_empty() {
        out.push(
            row()
                .right(px(SIDE))
                .children(right.into_iter().map(control))
                .into_any_element(),
        );
    }
    out
}

fn button(id: &'static str, icon: &'static str, ink: Hsla) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS))
        .occlude()
        .hover(move |s| s.bg(ink.opacity(0.1)))
        .active(move |s| s.bg(ink.opacity(0.18)))
        // Keep a click from starting a window drag.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(svg().path(icon).size(px(14.)).text_color(ink.opacity(0.65)))
}

fn control(
    which: WindowButton,
    maximized: bool,
    ink: Hsla,
    close: fn(&mut Window, &mut App),
) -> impl IntoElement {
    let (id, icon) = match which {
        WindowButton::Minimize => ("window-minimize", "icons/minus.svg"),
        WindowButton::Maximize if maximized => ("window-maximize", "icons/copy.svg"),
        WindowButton::Maximize => ("window-maximize", "icons/square.svg"),
        WindowButton::Close => ("window-close", "icons/x.svg"),
    };
    button(id, icon, ink).on_click(move |_, window, cx| match which {
        WindowButton::Minimize => window.minimize_window(),
        WindowButton::Maximize => window.zoom_window(),
        WindowButton::Close => close(window, cx),
    })
}

fn menu_button(ink: Hsla) -> impl IntoElement {
    button("main-menu", "icons/menu.svg", ink).on_click(|event, window, cx| {
        // Under the button, whichever part of it was clicked.
        let at = point(event.position().x - px(BUTTON / 2.), px(TOP + BUTTON + 2.));
        crate::drawn_menu::main_menu(at, window, cx);
    })
}

/// Where the main menu opens without a click on its button.
pub fn below_menu_button() -> gpui::Point<gpui::Pixels> {
    point(px(SIDE), px(TOP + BUTTON + 2.))
}

/// Strips along the sides that resize the window, but for sides against
/// the screen's or another window's.
fn edges(tiling: Tiling) -> Vec<AnyElement> {
    use ResizeEdge::*;
    let strip = |edge: ResizeEdge, cursor: CursorStyle| {
        div().absolute().occlude().cursor(cursor).on_mouse_down(
            MouseButton::Left,
            move |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(edge);
            },
        )
    };
    let (e, c) = (px(EDGE), px(CORNER));
    let mut out = Vec::new();
    // Corners come last, over the sides.
    if !tiling.top {
        let d = strip(Top, CursorStyle::ResizeUpDown);
        out.push(d.top_0().left_0().right_0().h(e));
    }
    if !tiling.bottom {
        let d = strip(Bottom, CursorStyle::ResizeUpDown);
        out.push(d.bottom_0().left_0().right_0().h(e));
    }
    if !tiling.left {
        let d = strip(Left, CursorStyle::ResizeLeftRight);
        out.push(d.left_0().top_0().bottom_0().w(e));
    }
    if !tiling.right {
        let d = strip(Right, CursorStyle::ResizeLeftRight);
        out.push(d.right_0().top_0().bottom_0().w(e));
    }
    if !(tiling.top || tiling.left) {
        let d = strip(TopLeft, CursorStyle::ResizeUpLeftDownRight);
        out.push(d.top_0().left_0().w(c).h(e));
    }
    if !(tiling.top || tiling.right) {
        let d = strip(TopRight, CursorStyle::ResizeUpRightDownLeft);
        out.push(d.top_0().right_0().w(c).h(e));
    }
    if !(tiling.bottom || tiling.left) {
        let d = strip(BottomLeft, CursorStyle::ResizeUpRightDownLeft);
        out.push(d.bottom_0().left_0().size(c));
    }
    if !(tiling.bottom || tiling.right) {
        let d = strip(BottomRight, CursorStyle::ResizeUpLeftDownRight);
        out.push(d.bottom_0().right_0().size(c));
    }
    out.into_iter().map(IntoElement::into_any_element).collect()
}

/// A press on the titlebar: drags the window, and a double click zooms it.
pub fn titlebar_press(event: &MouseDownEvent, window: &mut Window) {
    if event.click_count == 2 {
        double_click(window);
    } else {
        window.start_window_move();
    }
}

/// What a double click on the titlebar does: on macOS what System Settings
/// says, elsewhere zoom.
pub fn double_click(window: &Window) {
    if drawn_ui() {
        window.zoom_window();
    } else {
        window.titlebar_double_click();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_for_buttons() {
        assert_eq!(insets_for(0, 0, false), Insets::default());
        // Ubuntu: all three at the right, the menu at the left.
        let ubuntu = insets_for(0, 3, true);
        assert_eq!((ubuntu.left, ubuntu.right), (42., 84.));
        let mac_like = insets_for(3, 0, true);
        assert_eq!((mac_like.left, mac_like.right), (126., 0.));
    }

    #[test]
    fn tiled_sides_dont_resize() {
        assert_eq!(edges(Tiling::default()).len(), 8);
        let left_half = Tiling {
            top: true,
            left: true,
            bottom: true,
            right: false,
        };
        assert_eq!(edges(left_half).len(), 1);
    }
}
