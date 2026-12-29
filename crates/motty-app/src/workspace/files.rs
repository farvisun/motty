//! File editor tabs: opening one (once per file) and asking before one
//! with unsaved changes closes.

use std::path::PathBuf;

use gpui::{Context, PromptLevel, Window, prelude::*};

use super::{Content, Panes, Tab, Workspace, terminal_style};
use crate::editor::{EditorEvent, FileEditor};
use crate::file_kind::FileKind;
use crate::image_view::{ImageEvent, ImageView};
use crate::panes::PaneItem;
use crate::quick_look::{QuickLookEvent, QuickLookView};
use crate::web_pane::{WebPane, WebPaneEvent};

/// Whether `path` is a file (a PDF, an archive) that only another app can
/// show.
pub(super) fn opens_elsewhere(path: &std::path::Path) -> bool {
    !crate::platform::web_views() && crate::file_kind::kind_of(path) == FileKind::QuickLook
}

impl Workspace {
    /// Opens `path` (or an empty Untitled file) in an editor tab; a file
    /// that's already open has its tab brought forward.
    pub fn open_editor(
        &mut self,
        path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = &path {
            crate::folders::record_file(path);
        }
        let open = path.as_deref().and_then(|path| {
            self.tabs
                .iter()
                .filter_map(|t| t.panes())
                .flat_map(|p| p.root.leaves())
                .find(|item| item.path(cx).as_deref() == Some(path))
                .cloned()
        });
        if let Some(item) = open {
            self.reveal_item(&item, window, cx);
            return;
        }
        let item = match path {
            Some(path) if opens_elsewhere(&path) => return cx.open_with_system(&path),
            Some(path) => self.make_file_pane(path, cx),
            None => self.make_editor(None, cx).into(),
        };
        self.tabs
            .push(Tab::holding(Content::Panes(Panes::new(item))));
        self.activate(self.tabs.len() - 1, window, cx);
    }

    /// The pane for a file of its kind: an image, Quick Look (PDFs and
    /// other binaries), or the editor.
    pub(super) fn make_file_pane(&mut self, path: PathBuf, cx: &mut Context<Self>) -> PaneItem {
        let style = terminal_style(&self.config, &self.theme, cx);
        match crate::file_kind::kind_of(&path) {
            FileKind::Image => {
                let view = cx.new(|cx| ImageView::new(path, style, cx));
                self.watch_image(&view, cx);
                view.into()
            }
            FileKind::QuickLook => {
                let view = cx.new(|cx| QuickLookView::new(path, style, cx));
                self.watch_quick_look(&view, cx);
                view.into()
            }
            FileKind::Text => self.make_editor(Some(path), cx).into(),
        }
    }

    pub(super) fn watch_image(&mut self, view: &gpui::Entity<ImageView>, cx: &mut Context<Self>) {
        let subscription = cx.subscribe(view, |_, _, _: &ImageEvent, cx| cx.notify());
        self.pane_subscriptions
            .insert(view.entity_id(), subscription);
    }

    pub(super) fn watch_quick_look(
        &mut self,
        view: &gpui::Entity<QuickLookView>,
        cx: &mut Context<Self>,
    ) {
        let subscription = cx.subscribe(view, |_, _, _: &QuickLookEvent, cx| cx.notify());
        self.pane_subscriptions
            .insert(view.entity_id(), subscription);
    }

    /// A web pane in a new tab, at `url` or with its address field ready.
    pub fn open_web(&mut self, url: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if !crate::platform::web_views() {
            if let Some(url) = url {
                cx.open_url(&url);
            }
            return;
        }
        let empty = url.is_none();
        let web = self.make_web(url, cx);
        self.tabs
            .push(Tab::holding(Content::Panes(Panes::new(web.clone().into()))));
        self.activate(self.tabs.len() - 1, window, cx);
        if empty {
            window.dispatch_action(Box::new(crate::actions::FocusAddress), cx);
        }
    }

    /// A web pane, styled and watched.
    pub(super) fn make_web(
        &mut self,
        url: Option<String>,
        cx: &mut Context<Self>,
    ) -> gpui::Entity<WebPane> {
        let style = terminal_style(&self.config, &self.theme, cx);
        let web = cx.new(|cx| WebPane::new(url, style, cx));
        self.watch_web(&web, cx);
        web
    }

    /// Redraws the tab as the page's title changes.
    pub(super) fn watch_web(&mut self, web: &gpui::Entity<WebPane>, cx: &mut Context<Self>) {
        let subscription = cx.subscribe(web, |_, _, _: &WebPaneEvent, cx| cx.notify());
        self.pane_subscriptions
            .insert(web.entity_id(), subscription);
    }

    /// A file pane for `path`, styled and watched.
    pub(super) fn make_editor(
        &mut self,
        path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> gpui::Entity<FileEditor> {
        let style = terminal_style(&self.config, &self.theme, cx);
        let prefs = self.config.editor;
        let editor = cx.new(|cx| {
            let previews = crate::platform::web_views()
                && path.as_deref().is_some_and(crate::editor::previews);
            let mut editor = FileEditor::new(path, style, cx);
            editor.set_prefs(prefs, cx);
            // Settings › Editor › Default to Preview / Read-Only.
            if previews && prefs.preview_readonly {
                editor.set_read_only(true, cx);
            }
            editor.restore_unsaved(cx);
            editor
        });
        self.watch_editor(&editor, cx);
        editor
    }

    /// Redraws the tab (its title, the unsaved star) as the editor changes.
    pub(super) fn watch_editor(
        &mut self,
        editor: &gpui::Entity<FileEditor>,
        cx: &mut Context<Self>,
    ) {
        let subscription = cx.subscribe(editor, |_, _, _: &EditorEvent, cx| cx.notify());
        self.pane_subscriptions
            .insert(editor.entity_id(), subscription);
    }

    /// Save, Don't Save or Cancel, as a Mac app asks.
    pub(super) fn confirm_close_editor(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(ix) else { return };
        let Some(editor) = tab.dirty_editor(cx) else {
            return;
        };
        let key = super::closing::tab_key(tab);
        self.activate(ix, window, cx);
        let message = format!(
            "Do you want to save the changes you made to {}?",
            editor.read(cx).title()
        );
        let answer = window.prompt(
            PromptLevel::Warning,
            &message,
            Some("Your changes will be lost if you don't save them."),
            &["Save", "Don't Save", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let Ok(choice) = answer.await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(ix) = this
                    .tabs
                    .iter()
                    .position(|t| super::closing::tab_key(t) == key)
                else {
                    return;
                };
                match choice {
                    0 => {
                        editor.update(cx, |e, cx| e.save(window, cx));
                        // An Untitled file is still being named; it stays.
                        if !editor.read(cx).is_dirty() {
                            this.remove_tab(ix, window, cx);
                        }
                    }
                    1 => this.remove_tab(ix, window, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }

    /// A file pane in a split with unsaved changes: Save, Don't Save or
    /// Cancel, then the pane closes.
    pub(super) fn confirm_close_file_pane(
        &mut self,
        editor: gpui::Entity<FileEditor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = format!(
            "Do you want to save the changes you made to {}?",
            editor.read(cx).title()
        );
        let answer = window.prompt(
            PromptLevel::Warning,
            &message,
            Some("Your changes will be lost if you don't save them."),
            &["Save", "Don't Save", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let Ok(choice) = answer.await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let item = editor.clone().into();
                match choice {
                    0 => {
                        editor.update(cx, |e, cx| e.save(window, cx));
                        if !editor.read(cx).is_dirty() {
                            this.close_pane(&item, window, cx);
                        }
                    }
                    1 => this.close_pane(&item, window, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }

    pub(super) fn new_file_editor(
        &mut self,
        _: &crate::actions::NewFileEditor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_editor(None, window, cx);
    }

    pub(super) fn new_web_browser(
        &mut self,
        _: &crate::actions::NewWebBrowser,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_web(None, window, cx);
    }
}
