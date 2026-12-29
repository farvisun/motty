//! Questions ("Close this window?") where the system has no alert of its
//! own: a card over the window, drawn as the menus are. Return takes the
//! highlighted answer, the arrows and Tab move it, Esc cancels.

use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, PromptButton,
    PromptResponse, Render, SharedString, Window, div, prelude::*, px,
};

use crate::drawn_menu::Colors;

const WIDTH: f32 = 380.;
/// Answers longer than this together go under each other.
const ROW_CHARS: usize = 34;

/// Draws every question from here on.
pub fn install(cx: &mut App) {
    cx.set_prompt_builder(|_, message, detail, answers, handle, window, cx| {
        let prompt = cx.new(|cx| DrawnPrompt {
            message: message.to_owned().into(),
            detail: detail
                .filter(|d| !d.is_empty())
                .map(|d| d.to_owned().into()),
            cancel: cancel(answers),
            answers: answers.iter().map(|a| a.label().clone()).collect(),
            selected: 0,
            focus: cx.focus_handle(),
        });
        handle.with_view(prompt, window, cx)
    });
}

/// The answer Esc gives: Cancel, or the only one there is.
fn cancel(answers: &[PromptButton]) -> Option<usize> {
    answers
        .iter()
        .position(|a| a.is_cancel() || a.label() == "Cancel")
        .or((answers.len() == 1).then_some(0))
}

struct DrawnPrompt {
    message: SharedString,
    detail: Option<SharedString>,
    answers: Vec<SharedString>,
    cancel: Option<usize>,
    selected: usize,
    focus: FocusHandle,
}

impl EventEmitter<PromptResponse> for DrawnPrompt {}

impl Focusable for DrawnPrompt {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DrawnPrompt {
    /// Answers side by side, the first on the right.
    fn in_a_row(&self) -> bool {
        let chars: usize = self.answers.iter().map(|a| a.chars().count()).sum();
        chars <= ROW_CHARS
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let n = self.answers.len();
        let next = (self.selected + 1) % n;
        let previous = (self.selected + n - 1) % n;
        self.selected = match event.keystroke.key.as_str() {
            "enter" | "space" => return cx.emit(PromptResponse(self.selected)),
            "escape" => {
                if let Some(ix) = self.cancel {
                    cx.emit(PromptResponse(ix));
                }
                return;
            }
            "tab" if event.keystroke.modifiers.shift => previous,
            "tab" | "left" | "down" => next,
            "right" | "up" => previous,
            _ => return,
        };
        cx.notify();
    }
}

impl Render for DrawnPrompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = Colors::of_theme();
        let row = self.in_a_row();
        let accent = gpui::rgb(0x047afe);
        let answers = self.answers.iter().enumerate().map(|(ix, label)| {
            let on = ix == self.selected;
            let hover = c.selected;
            div()
                .id(ix)
                .h(px(30.))
                .px(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .text_size(px(13.))
                .map(|d| {
                    if on {
                        d.bg(accent).text_color(gpui::white())
                    } else {
                        d.bg(c.field).hover(move |s| s.bg(hover))
                    }
                })
                .child(label.clone())
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PromptResponse(ix))))
        });
        let card = div()
            .w(px(WIDTH))
            .max_w_full()
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .rounded(px(12.))
            .border_1()
            .border_color(c.border)
            .bg(c.panel)
            .shadow_lg()
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.message.clone()),
            )
            .children(self.detail.clone().map(|detail| {
                div()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(c.text.opacity(0.7))
                    .child(detail)
            }))
            .child(
                div()
                    .pt(px(10.))
                    .flex()
                    .gap(px(8.))
                    .map(|d| {
                        if row {
                            d.flex_row_reverse()
                        } else {
                            d.flex_col()
                        }
                    })
                    .children(answers),
            );
        div()
            .id("prompt")
            .key_context("Prompt")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .absolute()
            .inset_0()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .p(px(16.))
            .bg(gpui::black().opacity(0.28))
            .font_family(crate::fonts::system_ui(cx))
            .text_color(c.text)
            .child(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_never_agrees() {
        let of = |labels: &[&str]| {
            let answers: Vec<_> = labels.iter().map(|l| PromptButton::new(*l)).collect();
            cancel(&answers)
        };
        assert_eq!(of(&["Close", "Cancel"]), Some(1));
        assert_eq!(of(&["Save", "Cancel", "Don't Save"]), Some(1));
        assert_eq!(of(&["OK"]), Some(0));
        assert_eq!(of(&["Yes", "No"]), None);
        assert_eq!(cancel(&[PromptButton::cancel("Not Now")]), Some(0));
    }
}
