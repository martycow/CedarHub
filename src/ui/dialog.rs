//! The frame every dialog stands in: what it is about at the top, its buttons at the foot, and
//! what is between them scrolling when the window is short.

use rune::{Color, El, ScrollSpec, col, el, row, spacer, text};
use rune_kit::ScrollBar;

use super::icons;
use super::kit::{button, icon_button};
use super::sprites::sprite;
use super::theme::{Cut, Theme};
use super::view::bars;
use crate::app::State;

/// A dialog before it is put together by [`Dialog::open`].
pub struct Dialog<'a> {
    pub title: &'a str,
    /// What assistive technology calls it.
    pub name: &'a str,
    /// A sprite at the left of the title.
    pub art: &'static str,
    /// A sentence under the title.
    pub about: String,
    pub width: f32,
    /// Whether a press outside closes it too.
    pub outside: bool,
    role: &'static str,
}

impl<'a> Dialog<'a> {
    pub fn new(title: &'a str, art: &'static str, width: f32) -> Dialog<'a> {
        Dialog { title, name: title, art, about: String::new(), width, outside: true, role: "dialog" }
    }
    pub fn name(self, name: &'a str) -> Dialog<'a> {
        Dialog { name, ..self }
    }
    pub fn about(self, about: impl Into<String>) -> Dialog<'a> {
        Dialog { about: about.into(), ..self }
    }
    /// Only its own buttons and Esc close it: there is something in it to lose.
    pub fn held(self) -> Dialog<'a> {
        Dialog { outside: false, ..self }
    }
    /// A question that has to be answered before anything else.
    pub fn alert(self) -> Dialog<'a> {
        Dialog { role: "alertdialog", outside: false, ..self }
    }

    /// The dialog over a dimmed window. `close` is what Esc does.
    pub fn open(self, t: &Theme, close: impl Fn(&mut State) + 'static, body: El, foot: Vec<El>) -> El {
        let mut head = col().w_full().px(22.0).pt(18.0).pb(12.0).gap(8.0)
            .child(row().w_full().gap(12.0).items_center()
                .children((!self.art.is_empty()).then(|| sprite(self.art, 24.0, t.scale)))
                .child(el().grow(1.0).min_w(0.0).child(text(self.title.to_string()).key("dialog-title").font(t.heading).color(t.title).w_full().wrap_anywhere())));
        if !self.about.is_empty() {
            head = head.child(text(self.about).key("dialog-about").font(t.body).color(t.muted).w_full().wrap_anywhere());
        }
        let mut frame = col().w_full().cut(t.panel, t.line).padding(t.dot()).child(head);
        // What is fixed over and under the middle leaves it at least a few lines.
        let room = (t.window.1 - 210.0).max(150.0);
        frame = frame.child(col().key("dialog-scroll").w_full().max_h(room).scroll(ScrollSpec { stick_bottom: false })
            .child(col().w_full().px(22.0).pt(4.0).pb(18.0).gap(12.0).child(body)).scroll_bar_styled(bars(t, false)));
        if !foot.is_empty() {
            frame = frame.child(row().w_full().px(22.0).py(12.0).gap(10.0).items_center().flex_wrap().fill(t.bar).border_sides([1.0, 0.0, 0.0, 0.0], t.line_dim).children(foot));
        }
        let dialog = col().key("prompt").role(self.role).label(self.name.to_string()).w(self.width).max_w(t.window.0 - 44.0)
            .modal(self.outside, close)
            .child(frame);
        scrim(t).center().child(dialog)
    }
}

/// The dimmed window under a dialog.
pub fn scrim(t: &Theme) -> El {
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.82))
}

/// The space between the buttons at the left and at the right of a dialog's foot.
pub fn gap() -> El {
    spacer()
}

/// The button that closes a dialog; Esc does the same.
pub fn close(t: &Theme, label: &str) -> El {
    button(t, "prompt-cancel", label, false, false).on_press(|s: &mut State| s.prompt_cancel())
}

/// A list inside a dialog: sunk, with its own scroll.
pub fn well(t: &Theme, key: &str, h: f32, list: El) -> El {
    col().key(key.to_string()).w_full().max_h(h).cut(t.bg, t.line_dim).scroll(ScrollSpec { stick_bottom: false }).child(list.padding(6.0)).scroll_bar_styled(bars(t, false))
}

/// A line of a list inside a dialog, with the accent bar when it is the picked one.
pub fn pick(t: &Theme, key: String, name: String, on: bool) -> El {
    row().key(key).label(name).focusable(true).checked(on)
        .w_full().min_h(32.0).px(10.0).gap(10.0).items_center().fill(if on { t.selected } else { t.selected.alpha(0.0) }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
        .border_sides([0.0, 0.0, 0.0, 3.0], if on { t.accent } else { t.accent.alpha(0.0) })
}

/// A text on the sheet of the editor, scrolling inside its own height.
pub fn paper(t: &Theme, key: String, h: f32, inner: El) -> El {
    col().key(key).w_full().h(h).px(14.0).py(12.0).cut(t.paper, t.edge).scroll(ScrollSpec { stick_bottom: false }).child(inner).scroll_bar_styled(bars(t, true))
}

/// A word that says something about what is in the dialog.
pub fn words(t: &Theme, text_: impl Into<String>, color: Color) -> El {
    text(text_.into()).font(t.body).color(color).w_full().wrap_anywhere()
}

/// A button that may not be pressed yet.
pub fn when(on: bool, button: El) -> El {
    button.disabled(!on).opacity(if on { 1.0 } else { 0.45 })
}

/// The cross that takes one thing off a list.
pub fn cross(t: &Theme, key: String, name: &str) -> El {
    icon_button(t, &key, name, icons::art(icons::CROSS, 1.5, t.muted), false)
}
