//! Pop-up menus drawn by Motty, for systems without menus of their own to
//! ask for (macOS has `NSMenu`, in [`crate::native_menu`]).
//!
//! A window has at most one open. Its root view adds [`layer`] on top of
//! everything else; the menu takes the keyboard while it's open and gives
//! it back when it closes.

use std::collections::HashMap;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, Global, Hsla, KeyDownEvent,
    MouseButton, MouseMoveEvent, Pixels, Point, Render, ScrollHandle, SharedString, Subscription,
    TextRun, Window, WindowId, deferred, div, prelude::*, px, svg,
};

use crate::native_menu::{Entry, Item, NameField};

const TEXT: f32 = 13.;
const ROW: f32 = 26.;
const SEPARATOR: f32 = 9.;
const HEADER: f32 = 24.;
const NAME: f32 = 74.;
/// Above the first row and below the last.
const PADDING: f32 = 5.;
/// A row's highlight stops this far from the panel's sides.
const INSET: f32 = 5.;
const CHECK_COLUMN: f32 = 20.;
const ICON_COLUMN: f32 = 24.;
/// Between a label and what's at the row's right.
const LABEL_GAP: f32 = 28.;
const MIN_WIDTH: f32 = 160.;
const MAX_WIDTH: f32 = 460.;
const NAME_WIDTH: f32 = 280.;
/// Panels keep this far from the window's edges.
const MARGIN: f32 = 4.;
/// A submenu covers this much of the panel it opened from.
const OVERLAP: f32 = 4.;
/// Moving the pointer this far makes letting go of the button a choice;
/// less is the click that opened the menu.
const DRAG: f32 = 4.;

type OnClose = Box<dyn FnOnce(Option<usize>, Option<NameField>, &mut Window, &mut App)>;

#[derive(Default)]
struct Open(HashMap<WindowId, Entity<DrawnMenu>>);

impl Global for Open {}

/// Opens a menu; see [`crate::native_menu::popup_named`].
pub fn popup(
    entries: Vec<Entry>,
    at: Point<Pixels>,
    selected: Option<usize>,
    dark: Option<bool>,
    window: &mut Window,
    cx: &mut App,
    on_close: impl FnOnce(Option<usize>, Option<NameField>, &mut Window, &mut App) + 'static,
) {
    // After the click that asked for it: what was clicked takes the focus
    // when that's handled, which would close the menu again.
    window.defer(cx, move |window, cx| {
        let id = window.window_handle().window_id();
        let previous = cx.default_global::<Open>().0.remove(&id);
        if let Some(menu) = previous {
            menu.update(cx, |menu, cx| menu.finish(None, true, window, cx));
        }
        let back = window.focused(cx);
        let row = selected.and_then(|ix| row_of(&entries, ix));
        let menu = cx.new(|cx| {
            let focus = cx.focus_handle();
            let focus_out = cx.on_focus_out(&focus, window, |menu: &mut DrawnMenu, _, w, cx| {
                menu.finish(None, false, w, cx)
            });
            DrawnMenu {
                name: name_of(&entries),
                entries,
                at,
                anchor: row,
                dark: dark.unwrap_or(true),
                focus,
                back,
                open: Vec::new(),
                row,
                scrolls: Vec::new(),
                pointer: window.mouse_position(),
                dragged: false,
                on_close: Some(Box::new(on_close)),
                _focus_out: focus_out,
            }
        });
        window.focus(&menu.read(cx).focus.clone(), cx);
        cx.default_global::<Open>().0.insert(id, menu);
        window.refresh();
    });
}

/// The window's open menu, for its root view to put on top.
pub fn layer(window: &Window, cx: &App) -> Option<AnyElement> {
    let id = window.window_handle().window_id();
    let menu = cx.try_global::<Open>()?.0.get(&id)?.clone();
    let layer = div().absolute().inset_0().child(menu);
    Some(deferred(layer).with_priority(100).into_any_element())
}

struct DrawnMenu {
    entries: Vec<Entry>,
    at: Point<Pixels>,
    /// The row that opens under the pointer, as a pop-up button's current
    /// choice does.
    anchor: Option<usize>,
    dark: bool,
    focus: FocusHandle,
    /// What had the keyboard before.
    back: Option<FocusHandle>,
    /// The rows whose submenus are open, outermost first.
    open: Vec<usize>,
    /// The highlighted row of the innermost open menu.
    row: Option<usize>,
    /// One for each open menu.
    scrolls: Vec<ScrollHandle>,
    pointer: Point<Pixels>,
    dragged: bool,
    name: Option<NameField>,
    /// Taken when the menu closes.
    on_close: Option<OnClose>,
    _focus_out: Subscription,
}

/// The entries of the menu reached by opening `path`.
fn level<'a>(entries: &'a [Entry], path: &[usize]) -> &'a [Entry] {
    path.iter().fold(entries, |entries, &row| {
        entries.get(row).and_then(submenu).unwrap_or(&[])
    })
}

fn submenu(entry: &Entry) -> Option<&[Entry]> {
    match entry {
        Entry::Submenu { entries, .. } | Entry::Status { entries, .. } => Some(entries),
        _ => None,
    }
}

/// Whether a row can be highlighted.
fn selectable(entry: &Entry) -> bool {
    match entry {
        Entry::Item(item) => item.enabled,
        entry => submenu(entry).is_some_and(|entries| !entries.is_empty()),
    }
}

/// How many items `entries` hold, submenus' included.
fn count(entries: &[Entry]) -> usize {
    entries
        .iter()
        .map(|e| match e {
            Entry::Item(_) => 1,
            e => submenu(e).map_or(0, count),
        })
        .sum()
}

/// The number callers know an item by: items in order, a submenu's in its
/// place. `None` for a row that isn't an item that can be picked.
fn index_of(entries: &[Entry], path: &[usize], row: usize) -> Option<usize> {
    let mut before = 0;
    let mut entries = entries;
    for &open in path {
        before += count(entries.get(..open)?);
        entries = submenu(entries.get(open)?)?;
    }
    match entries.get(row)? {
        Entry::Item(item) if item.enabled => Some(before + count(&entries[..row])),
        _ => None,
    }
}

/// The outermost menu's row for the `ix`th item.
fn row_of(entries: &[Entry], ix: usize) -> Option<usize> {
    (0..entries.len())
        .find(|&row| matches!(entries[row], Entry::Item(_)) && count(&entries[..row]) == ix)
}

/// The next row that can be highlighted, going around at the ends.
fn step(entries: &[Entry], from: Option<usize>, forward: bool) -> Option<usize> {
    let n = entries.len();
    (1..=n)
        .map(|i| match (from, forward) {
            (Some(row), true) => (row + i) % n,
            (Some(row), false) => (row + n - i) % n,
            (None, true) => i - 1,
            (None, false) => n - i,
        })
        .find(|&row| selectable(&entries[row]))
}

fn height(entry: &Entry) -> f32 {
    match entry {
        Entry::Item(_) | Entry::Submenu { .. } | Entry::Status { .. } | Entry::Info { .. } => ROW,
        Entry::Separator => SEPARATOR,
        Entry::Header(_) => HEADER,
        Entry::Name(_) => NAME,
    }
}

/// Where a row starts below its panel's top.
fn row_top(entries: &[Entry], row: usize) -> f32 {
    PADDING + entries.iter().take(row).map(height).sum::<f32>()
}

fn name_of(entries: &[Entry]) -> Option<NameField> {
    entries.iter().find_map(|e| match e {
        Entry::Name(name) => Some(name.clone()),
        _ => None,
    })
}

/// A panel's place in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Panel {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// The panel of `size` at (`x`, `y`), moved and shortened to fit a window
/// of `window`. A submenu that doesn't fit at the right of `parent` goes to
/// its left.
fn place(
    (x, y): (f32, f32),
    (w, h): (f32, f32),
    window: (f32, f32),
    parent: Option<Panel>,
) -> Panel {
    let h = h.min(window.1 - 2. * MARGIN);
    let furthest = window.0 - w - MARGIN;
    let x = match parent {
        Some(p) if x > furthest && p.x - w + OVERLAP >= MARGIN => p.x - w + OVERLAP,
        _ => x.min(furthest),
    };
    Panel {
        x: x.max(MARGIN),
        y: y.min(window.1 - h - MARGIN).max(MARGIN),
        w,
        h,
    }
}

/// The bundled icon that stands for an SF Symbol.
fn icon(symbol: &str) -> Option<&'static str> {
    Some(match symbol {
        "trash" => "icons/trash-2.svg",
        "square.and.pencil" => "icons/square-pen.svg",
        "plus" => "icons/plus.svg",
        "magnifyingglass" => "icons/search.svg",
        "lock" => "icons/lock.svg",
        "eraser" => "icons/eraser.svg",
        "doc.on.doc" => "icons/copy.svg",
        "doc.on.clipboard" => "icons/clipboard-paste.svg",
        "character.textbox" => "icons/text-select.svg",
        "bubble.left" => "icons/message-square.svg",
        "book" => "icons/book-open.svg",
        "bell" => "icons/bell.svg",
        "bell.slash" => "icons/bell-off.svg",
        "speaker.wave.2" => "icons/volume-2.svg",
        "speaker.slash" => "icons/volume-x.svg",
        "list.bullet" => "icons/list.svg",
        "clock.arrow.circlepath" => "icons/history.svg",
        "arrow.uturn.backward" => "icons/undo-2.svg",
        "folder.fill" => "icons/folder.svg",
        _ => return None,
    })
}

fn shortcut(item: &Item) -> Option<SharedString> {
    item.keystroke
        .as_ref()
        .map(|ks| crate::workspace::shortcut_label(ks).into())
}

/// The columns before the labels: checks, icons.
fn columns(entries: &[Entry]) -> (bool, bool) {
    let items = || {
        entries.iter().filter_map(|e| match e {
            Entry::Item(item) => Some(item),
            _ => None,
        })
    };
    (
        items().any(|i| i.checked),
        items().any(|i| i.symbol.is_some()),
    )
}

pub(crate) struct Colors {
    pub panel: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub faint: Hsla,
    pub selected: Hsla,
    pub field: Hsla,
}

impl Colors {
    /// Dark or light as the theme is.
    pub fn of_theme() -> Self {
        Self::new(crate::native_menu::theme_is_dark())
    }

    fn new(dark: bool) -> Self {
        let ink = |a: f32| {
            if dark {
                gpui::white().opacity(a)
            } else {
                gpui::black().opacity(a)
            }
        };
        Self {
            panel: gpui::rgb(if dark { 0x2b2b2e } else { 0xfbfbfa }).into(),
            border: ink(if dark { 0.14 } else { 0.16 }),
            text: ink(0.88),
            faint: ink(0.42),
            selected: ink(if dark { 0.12 } else { 0.08 }),
            field: ink(0.06),
        }
    }
}

impl DrawnMenu {
    /// Closes the menu and hands over the pick. `restore` gives the
    /// keyboard back; not when something else has taken it.
    fn finish(
        &mut self,
        picked: Option<usize>,
        restore: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(on_close) = self.on_close.take() else {
            return;
        };
        let name = self
            .name
            .take()
            .filter(|name| name_of(&self.entries).as_ref() != Some(name));
        let (id, me) = (window.window_handle().window_id(), cx.entity_id());
        let open = &mut cx.default_global::<Open>().0;
        if open.get(&id).is_some_and(|menu| menu.entity_id() == me) {
            open.remove(&id);
        }
        if restore && let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        window.refresh();
        window.defer(cx, move |window, cx| on_close(picked, name, window, cx));
    }

    fn innermost(&self) -> &[Entry] {
        level(&self.entries, &self.open)
    }

    /// Picks the highlighted item, or opens the highlighted submenu.
    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.row else {
            // Enter in the name field.
            if self.name.is_some() {
                self.finish(None, true, window, cx);
            }
            return;
        };
        if let Some(ix) = index_of(&self.entries, &self.open, row) {
            self.finish(Some(ix), true, window, cx);
        } else if self.innermost().get(row).is_some_and(selectable) {
            self.open.push(row);
            self.row = step(self.innermost(), None, true);
            cx.notify();
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let ks = &event.keystroke;
        match ks.key.as_str() {
            "up" => self.row = step(self.innermost(), self.row, false),
            "down" => self.row = step(self.innermost(), self.row, true),
            "home" => self.row = step(self.innermost(), None, true),
            "end" => self.row = step(self.innermost(), None, false),
            "right" => {
                let row = self.row.and_then(|r| self.innermost().get(r));
                if row.is_some_and(|e| submenu(e).is_some()) {
                    self.choose(window, cx);
                } else if self.row.is_none() {
                    self.row = step(self.innermost(), None, true);
                }
            }
            "left" => {
                if let Some(row) = self.open.pop() {
                    self.row = Some(row);
                }
            }
            "escape" => match self.open.pop() {
                Some(row) => self.row = Some(row),
                None => return self.finish(None, true, window, cx),
            },
            "enter" => return self.choose(window, cx),
            _ => {
                let Some(name) = &mut self.name else { return };
                if !crate::workspace::edit_query(&mut name.text, ks) {
                    return;
                }
                self.open.clear();
                self.row = None;
            }
        }
        if let (Some(row), Some(scroll)) = (self.row, self.scrolls.get(self.open.len())) {
            scroll.scroll_to_item(row);
        }
        cx.notify();
    }

    /// The pointer is over `row` of the `depth`th open menu.
    fn hover(&mut self, depth: usize, row: usize, cx: &mut Context<Self>) {
        let path = &self.open[..depth.min(self.open.len())];
        let Some(entry) = level(&self.entries, path).get(row) else {
            return;
        };
        let (opens, lights) = (submenu(entry).is_some(), selectable(entry));
        if opens && lights && self.open.get(depth) == Some(&row) {
            // Its submenu is open already.
            if self.open.len() > depth + 1 {
                return;
            }
        }
        let mut open = path.to_vec();
        let mut to = None;
        if opens && lights {
            open.push(row);
        } else if lights {
            to = Some(row);
        }
        if self.open != open || self.row != to {
            self.open = open;
            self.row = to;
            cx.notify();
        }
    }

    fn width(&self, entries: &[Entry], window: &Window) -> f32 {
        let measure = |text: &SharedString| {
            if text.is_empty() {
                return 0.;
            }
            let run = TextRun {
                len: text.len(),
                font: window.text_style().font(),
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window
                .text_system()
                .shape_line(text.clone(), px(TEXT), &[run], None);
            f32::from(line.width)
        };
        let (checks, icons) = columns(entries);
        let lead = if checks { CHECK_COLUMN } else { 0. } + if icons { ICON_COLUMN } else { 0. };
        let widest = entries
            .iter()
            .map(|e| match e {
                Entry::Item(item) => {
                    let keys = shortcut(item).map_or(0., |s| LABEL_GAP + measure(&s));
                    lead + measure(&item.label) + keys
                }
                Entry::Submenu { label, .. } => lead + measure(label) + LABEL_GAP,
                Entry::Status { label, symbols, .. } => {
                    lead + measure(label) + LABEL_GAP * 2. + symbols.len() as f32 * 18.
                }
                Entry::Header(label) => measure(label),
                Entry::Info { label, .. } => measure(label) + ICON_COLUMN,
                Entry::Name(_) => NAME_WIDTH - 2. * (INSET + 8.),
                Entry::Separator => 0.,
            })
            .fold(0., f32::max);
        // Shaping rounds; a point more keeps labels from being cut. The
        // border takes two.
        (widest.ceil() + 3. + 2. * (INSET + 8.)).clamp(MIN_WIDTH, MAX_WIDTH)
    }

    /// Where every open menu goes, outermost first.
    fn panels(&self, window: &Window) -> Vec<Panel> {
        let size = window.viewport_size();
        let size = (f32::from(size.width), f32::from(size.height));
        let mut panels: Vec<Panel> = Vec::new();
        for depth in 0..=self.open.len() {
            let entries = level(&self.entries, &self.open[..depth]);
            let of = (
                self.width(entries, window),
                row_top(entries, entries.len()) + PADDING,
            );
            let parent = panels.last().copied();
            let at = match parent {
                None => {
                    let above = self.anchor.map_or(0., |row| row_top(entries, row));
                    (f32::from(self.at.x), f32::from(self.at.y) - above)
                }
                Some(p) => {
                    let above = level(&self.entries, &self.open[..depth - 1]);
                    let scrolled = self
                        .scrolls
                        .get(depth - 1)
                        .map_or(0., |s| f32::from(s.offset().y));
                    let row = row_top(above, self.open[depth - 1]);
                    (p.x + p.w - OVERLAP, p.y + row + scrolled - PADDING)
                }
            };
            panels.push(place(at, of, size, parent));
        }
        panels
    }

    fn render_row(
        &self,
        depth: usize,
        row: usize,
        entry: &Entry,
        (checks, icons): (bool, bool),
        c: &Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let glyph = |path: &'static str, color: Hsla| {
            svg().path(path).size(px(14.)).flex_none().text_color(color)
        };
        let base = || {
            div()
                .id(("menu-row", depth * 1000 + row))
                .flex_none()
                .h(px(height(entry)))
                .mx(px(INSET))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(px(5.))
        };
        let label = |text: &SharedString| div().flex_1().min_w_0().truncate().child(text.clone());
        let lit = if depth < self.open.len() {
            self.open[depth] == row
        } else {
            self.row == Some(row)
        };
        let active = base()
            .when(lit, |d| d.bg(c.selected))
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                let moved = e.position - this.pointer;
                if f32::from(moved.x).abs().max(f32::from(moved.y).abs()) > DRAG {
                    this.dragged = true;
                }
                // A menu opening under a resting pointer keeps its choice.
                if e.position != this.pointer {
                    this.hover(depth, row, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragged = true),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    let picked = index_of(&this.entries, &this.open[..depth], row);
                    if this.dragged && picked.is_some() {
                        this.finish(picked, true, window, cx);
                    }
                }),
            );
        let lead = |check: bool, symbol: Option<&'static str>, color: Hsla| {
            let mut cells = Vec::new();
            if checks {
                cells.push(
                    div()
                        .flex_none()
                        .w(px(CHECK_COLUMN))
                        .when(check, |d| d.child(glyph("icons/check.svg", color))),
                );
            }
            if icons {
                cells.push(
                    div()
                        .flex_none()
                        .w(px(ICON_COLUMN))
                        .children(symbol.and_then(icon).map(|path| glyph(path, color))),
                );
            }
            cells
        };
        match entry {
            Entry::Separator => div()
                .flex_none()
                .h(px(SEPARATOR))
                .px(px(INSET + 8.))
                .flex()
                .items_center()
                .child(div().h(px(1.)).w_full().bg(c.selected))
                .into_any_element(),
            Entry::Header(title) => base()
                .text_size(px(11.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(c.faint)
                .child(label(title))
                .into_any_element(),
            Entry::Info {
                label: text,
                symbol,
            } => base()
                .text_color(c.faint)
                .children(
                    icon(symbol).map(|path| div().w(px(ICON_COLUMN)).child(glyph(path, c.faint))),
                )
                .child(label(text))
                .into_any_element(),
            Entry::Name(_) => self.render_name(c, cx),
            Entry::Item(item) => {
                let color = if item.enabled { c.text } else { c.faint };
                active
                    .text_color(color)
                    .children(lead(item.checked, item.symbol, color))
                    .child(label(&item.label))
                    .children(shortcut(item).map(|keys| {
                        div()
                            .flex_none()
                            .pl(px(LABEL_GAP - 8.))
                            .text_color(c.faint)
                            .child(keys)
                    }))
                    .into_any_element()
            }
            Entry::Submenu {
                label: text,
                entries,
            } => {
                let color = if entries.is_empty() { c.faint } else { c.text };
                active
                    .text_color(color)
                    .children(lead(false, None, color))
                    .child(label(text))
                    .child(glyph("icons/chevron-right.svg", c.faint))
                    .into_any_element()
            }
            Entry::Status {
                label: text,
                symbols,
                ..
            } => active
                .children(lead(false, None, c.text))
                .child(label(text))
                .children(
                    symbols
                        .iter()
                        .filter_map(|s| icon(s))
                        .map(|path| div().pl(px(4.)).child(glyph(path, c.faint))),
                )
                .child(
                    div()
                        .pl(px(6.))
                        .child(glyph("icons/chevron-right.svg", c.faint)),
                )
                .into_any_element(),
        }
    }

    /// Name | Prefix, a reset button, and the text; typing goes to it.
    fn render_name(&self, c: &Colors, cx: &mut Context<Self>) -> AnyElement {
        let name = self.name.clone().unwrap_or_default();
        let mode = |id: &'static str, text: &'static str, prefix: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .w(px(68.))
                .h(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .when(name.prefix == prefix, |d| d.bg(c.selected))
                .child(text)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(name) = &mut this.name {
                        name.prefix = prefix;
                        cx.notify();
                    }
                }))
        };
        let placeholder = if name.prefix { "Prefix" } else { "Tab name" };
        div()
            .flex_none()
            .h(px(NAME))
            .px(px(INSET + 8.))
            .pt(px(4.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .rounded(px(6.))
                            .bg(c.field)
                            .p(px(1.))
                            .child(mode("menu-name", "Name", false, cx))
                            .child(mode("menu-prefix", "Prefix", true, cx)),
                    )
                    .child(
                        div()
                            .id("menu-name-reset")
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.))
                            .hover(|s| s.bg(c.selected))
                            .child(
                                svg()
                                    .path("icons/undo-2.svg")
                                    .size(px(14.))
                                    .text_color(c.text),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.name = Some(NameField::default());
                                this.finish(None, true, window, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .h(px(28.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(c.border)
                    .bg(c.field)
                    .child(name.text.clone())
                    .child(div().flex_none().w(px(1.)).h(px(15.)).bg(c.text))
                    .when(name.text.is_empty(), |d| {
                        d.child(div().text_color(c.faint).child(placeholder))
                    }),
            )
            .into_any_element()
    }
}

impl Render for DrawnMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = Colors::new(self.dark);
        self.scrolls
            .resize_with(self.open.len() + 1, ScrollHandle::default);
        let mut children = Vec::new();
        for (depth, panel) in self.panels(window).into_iter().enumerate() {
            let entries = level(&self.entries, &self.open[..depth]);
            let columns = columns(entries);
            let rows: Vec<AnyElement> = entries
                .iter()
                .enumerate()
                .map(|(row, entry)| self.render_row(depth, row, entry, columns, &c, cx))
                .collect();
            children.push(
                div()
                    .id(("menu-panel", depth))
                    .occlude()
                    .absolute()
                    .left(px(panel.x))
                    .top(px(panel.y))
                    .w(px(panel.w))
                    .h(px(panel.h))
                    .py(px(PADDING))
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.scrolls[depth])
                    .rounded(px(8.))
                    .border_1()
                    .border_color(c.border)
                    .bg(c.panel)
                    .shadow_lg()
                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                    .children(rows),
            );
        }
        div()
            .id("menu")
            .key_context("Menu")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .occlude()
            .text_size(px(TEXT))
            .text_color(c.text)
            .font_family(crate::fonts::system_ui(cx))
            .on_any_mouse_down(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                window.prevent_default();
                this.finish(None, true, window, cx);
            }))
            .children(children)
    }
}

/// The menu bar's menus, where there's no menu bar.
struct Main(Vec<gpui::OwnedMenu>);

impl Global for Main {}

pub fn set_main(menus: Vec<gpui::Menu>, cx: &mut App) {
    cx.set_global(Main(menus.into_iter().map(gpui::Menu::owned).collect()));
}

/// The menu bar's menus as one menu, each a submenu, below `at`. The pick
/// runs from where the keyboard was.
pub fn main_menu(at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let mut actions = Vec::new();
    let menus = cx.try_global::<Main>().map(|m| m.0.clone());
    let entries = menus
        .unwrap_or_default()
        .into_iter()
        .map(|menu| from_menu(menu, &mut actions, window))
        .collect();
    crate::native_menu::popup(entries, at, None, window, cx, move |ix, window, cx| {
        if let Some(action) = actions.into_iter().nth(ix) {
            window.dispatch_action(action, cx);
        }
    });
}

fn from_menu(
    menu: gpui::OwnedMenu,
    actions: &mut Vec<Box<dyn gpui::Action>>,
    window: &Window,
) -> Entry {
    let mut entries = Vec::new();
    for item in menu.items {
        match item {
            gpui::OwnedMenuItem::Separator => entries.push(Entry::Separator),
            gpui::OwnedMenuItem::Submenu(menu) => entries.push(from_menu(menu, actions, window)),
            // macOS's own (Services).
            gpui::OwnedMenuItem::SystemMenu(_) => {}
            gpui::OwnedMenuItem::Action { action, .. }
                if crate::platform::only_on_mac(&*action) => {}
            gpui::OwnedMenuItem::Action {
                name,
                action,
                checked,
                disabled,
                ..
            } => {
                let keys = window
                    .bindings_for_action(&*action)
                    .last()
                    .and_then(|b| b.keystrokes().first().map(|k| k.inner().clone()));
                entries.push(
                    Item::new(name)
                        .keystroke(keys)
                        .checked(checked)
                        .enabled(!disabled)
                        .into(),
                );
                actions.push(action);
            }
        }
    }
    Entry::Submenu {
        label: menu.name,
        entries: tidy(entries),
    }
}

/// Drops the separators left at the ends and next to each other when what
/// was between them is gone.
fn tidy(entries: Vec<Entry>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for entry in entries {
        let after_nothing = matches!(out.last(), None | Some(Entry::Separator));
        if !(after_nothing && matches!(entry, Entry::Separator)) {
            out.push(entry);
        }
    }
    if matches!(out.last(), Some(Entry::Separator)) {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &'static str) -> Entry {
        Item::new(label).into()
    }

    /// 0 Copy, (separator), Split ▸ [1 Right, 2 Down (off)], 3 Close
    fn sample() -> Vec<Entry> {
        vec![
            item("Copy"),
            Entry::Separator,
            Entry::Submenu {
                label: "Split".into(),
                entries: vec![item("Right"), Item::new("Down").enabled(false).into()],
            },
            item("Close"),
        ]
    }

    #[test]
    fn items_are_numbered_through_submenus() {
        let m = sample();
        assert_eq!(index_of(&m, &[], 0), Some(0));
        assert_eq!(index_of(&m, &[2], 0), Some(1));
        assert_eq!(index_of(&m, &[2], 1), None, "disabled");
        assert_eq!(index_of(&m, &[], 3), Some(3));
        assert_eq!(index_of(&m, &[], 1), None, "a separator");
        assert_eq!(index_of(&m, &[], 2), None, "a submenu");
        assert_eq!(index_of(&m, &[9], 0), None);
        assert_eq!(row_of(&m, 3), Some(3));
        assert_eq!(row_of(&m, 1), None, "inside a submenu");
    }

    #[test]
    fn arrows_skip_what_cant_be_picked() {
        let m = sample();
        assert_eq!(step(&m, None, true), Some(0));
        assert_eq!(step(&m, Some(0), true), Some(2));
        assert_eq!(step(&m, Some(3), true), Some(0));
        assert_eq!(step(&m, Some(0), false), Some(3));
        assert_eq!(step(level(&m, &[2]), Some(0), true), Some(0));
        assert_eq!(step(&[Entry::Separator], None, true), None);
        assert_eq!(step(&[], None, true), None);
    }

    #[test]
    fn separators_only_separate() {
        let line = || Entry::Separator;
        let kept = tidy(vec![line(), item("A"), line(), line(), item("B"), line()]);
        let lines: Vec<bool> = kept.iter().map(|e| matches!(e, Entry::Separator)).collect();
        assert_eq!(lines, [false, true, false]);
        assert!(tidy(vec![line()]).is_empty());
    }

    #[test]
    fn panels_stay_in_the_window() {
        let window = (800., 600.);
        let free = place((100., 100.), (200., 150.), window, None);
        assert_eq!((free.x, free.y), (100., 100.));
        let corner = place((790., 590.), (200., 150.), window, None);
        assert_eq!((corner.x, corner.y), (596., 446.));
        let tall = place((10., 300.), (200., 2000.), window, None);
        assert_eq!((tall.y, tall.h), (4., 592.));
        // No room at the right: the submenu opens to the left.
        let sub = place((792., 446.), (200., 90.), window, Some(corner));
        assert_eq!(sub.x, 596. - 200. + OVERLAP);
    }

    #[test]
    fn every_symbol_has_its_icon() {
        use gpui::AssetSource as _;
        for symbol in [
            "trash",
            "bell.slash",
            "clock.arrow.circlepath",
            "folder.fill",
        ] {
            let path = icon(symbol).unwrap();
            assert!(
                crate::settings::Assets.load(path).unwrap().is_some(),
                "{path}"
            );
        }
        assert_eq!(icon("no.such.symbol"), None);
    }
}
