//! The parts every screen is made of: buttons, menus, fields, chips, panels' heads, empty
//! places. One look for one job, so a control is known by sight wherever it stands.

use std::rc::Rc;

use rune::{Align, Color, El, ScrollSpec, Side, TextEdit, Tx, col, el, row, text, text_input};
use rune_kit::ScrollBar;

use super::icons::{self, icon};
use super::sprites;
use super::theme::{Cut, Theme};
use crate::app::State;

/// A thin line that stands between two things.
pub fn divider(color: Color, h: f32) -> El {
    el().size(1.0, h).fill(color)
}

/// What stands on a filled accent: the paper of a light skin, the dark window of a dark one.
pub fn on_accent(t: &Theme) -> Color {
    if t.dark_paper { t.bar } else { t.paper }
}

/// The fill, the line and the word of a quiet control, on paper or on the dark frame.
pub fn quiet(t: &Theme, on_paper: bool) -> (Color, Color, Color) {
    if on_paper && !t.dark_paper { (t.paper_inset, t.ink_muted, t.ink) } else { (t.bar, t.line_dim, t.text) }
}

/// A 34 pt button. Primary is the one call to action of its place; the others are quiet.
pub fn button(t: &Theme, key: &str, label: &str, primary: bool, on_paper: bool) -> El {
    let (fill, line, ink) = if primary { (t.accent, t.accent, on_accent(t)) } else { quiet(t, on_paper) };
    el().key(key.to_string()).role("button").label(label.to_string()).focusable(true)
        .h(34.0).px(16.0).center().cut(fill, line).hot(t)
        .focus_ring(2.0, 2.0, t.focus)
        .child(text(label.to_string()).font(t.strong).color(ink))
}

/// A button for what cannot be taken back.
pub fn danger_button(t: &Theme, key: &str, label: &str, on_paper: bool) -> El {
    let (fill, _, _) = quiet(t, on_paper);
    let ink = if on_paper { t.paper_danger } else { t.danger };
    el().key(key.to_string()).role("button").label(label.to_string()).focusable(true)
        .h(34.0).px(16.0).center().cut(fill, ink).hot(t).focus_ring(2.0, 2.0, t.focus)
        .child(text(label.to_string()).font(t.strong).color(ink))
}

/// A button that is only a picture: its name is its tooltip.
pub fn icon_button(t: &Theme, key: &str, name: &str, content: El, on_paper: bool) -> El {
    let (fill, line, _) = quiet(t, on_paper);
    row().key(key.to_string()).role("button").label(name.to_string()).help(name.to_string()).focusable(true)
        .h(32.0).min_w(32.0).px(7.0).gap(3.0).center().cut(fill, line).hot(t)
        .focus_ring(2.0, 2.0, t.focus)
        .child(content)
}

/// A small picture in a line of a list: no frame until the pointer is on it. Its name is its tooltip.
pub fn tiny_button(t: &Theme, key: String, name: &str, content: El) -> El {
    el().key(key).role("button").label(name.to_string()).help(name.to_string()).focusable(true)
        .size(26.0, 26.0).center().hover_fill(t.selected).focus_ring(2.0, -1.0, t.focus)
        .child(content)
}

/// The one filled button of a page's head: a plus and what it makes.
pub fn new_button(t: &Theme, key: &str, label: &str) -> El {
    row().key(key.to_string()).role("button").label(label.to_string()).help("Type a title, then Return").focusable(true)
        .h(34.0).px(14.0).gap(8.0).items_center().cut(t.accent, t.accent).hot(t).focus_ring(2.0, 2.0, t.focus)
        .child(icon(icons::PLUS, (5.0, 5.0), 2.0, on_accent(t)))
        .child(text(label.to_string()).font(t.strong).color(on_accent(t)))
}

/// A 32 pt control with a short word: a stepper or a button of a toolbar.
pub fn small_button(t: &Theme, key: String, label: &str, name: &str) -> El {
    let (fill, line, ink) = quiet(t, false);
    el().key(key).role("button").label(name.to_string()).help(name.to_string()).focusable(true)
        .h(32.0).min_w(32.0).px(10.0).center().cut(fill, line).hot(t)
        .focus_ring(2.0, 2.0, t.focus)
        .child(text(label.to_string()).font(t.body).color(ink))
}

/// One choice of a row of choices.
pub fn choice(t: &Theme, key: String, label: &str, on: bool) -> El {
    let (fill, line, ink) = quiet(t, true);
    let (fill, line, ink) = if !on { (fill, line, ink) } else if t.dark_paper { (t.selected, t.accent, t.text) } else { (t.ink, t.ink, t.paper) };
    el().key(key).role("radio").label(label.to_string()).checked(on).focusable(true)
        .h(28.0).px(10.0).center().cut(fill, line).hot(t)
        .focus_ring(2.0, 2.0, t.focus)
        .child(text(label.to_string()).font(t.body).color(ink))
}

/// Something that is on or off: a box and its words, pressed together.
pub fn toggle(t: &Theme, key: String, label: &str, on: bool) -> El {
    row().key(key).role("switch").label(label.to_string()).checked(on).focusable(true)
        .min_h(28.0).gap(8.0).items_center().hot(t).focus_ring(2.0, 3.0, t.focus)
        .child(el().size(18.0, 18.0).center().cut(if on { t.accent } else { t.bg }, if on { t.accent } else { t.line })
            .children(on.then(|| icon(icons::TICK, (7.0, 5.0), 1.5, on_accent(t)))))
        .child(text(label.to_string()).font(t.body).color(if on { t.text } else { t.muted }))
}

/// A quiet button with the AI spark: what it opens asks before anything is sent.
pub fn ai_button(t: &Theme, key: &str, label: &str, help: &str) -> El {
    let (fill, _, ink) = quiet(t, false);
    row().key(key.to_string()).role("button").label(label.to_string()).help(help.to_string()).focusable(true)
        .h(34.0).px(14.0).gap(9.0).items_center().cut(fill, t.accent).hot(t).focus_ring(2.0, 2.0, t.focus)
        .child(icon(icons::SPARK, (9.0, 9.0), 1.5, t.accent_hi))
        .child(text(label.to_string()).font(t.strong).color(ink))
}

/// One part of a switch between views: the parts stand in one frame, the one in use is filled.
pub fn segment(t: &Theme, key: &str, label: &str, on: bool) -> El {
    let clear = t.panel.alpha(0.0);
    el().key(key.to_string()).role("radio").label(label.to_string()).checked(on).focusable(true)
        .h(28.0).px(12.0).center().cut(if on { t.selected } else { clear }, if on { t.accent } else { clear }).hot(t)
        .focus_ring(2.0, 0.0, t.focus)
        .child(text(label.to_string()).font(if on { t.strong } else { t.body }).color(if on { t.text } else { t.muted }))
}

/// The frame of [`segment`]s.
pub fn segments(t: &Theme, name: &str) -> El {
    row().role("radiogroup").label(name.to_string()).focus_group().h(34.0).px(3.0).gap(2.0).items_center().cut(t.bar, t.line_dim)
}

/// A button that opens the menu `id` (see [`menu`]): its word, and a chevron.
pub fn menu_button(s: &State, t: &Theme, id: &'static str, label: &str, name: &str, on_paper: bool) -> El {
    let open = s.menu.as_deref() == Some(id);
    let (fill, line, ink) = quiet(t, on_paper);
    row().key(format!("menu:{id}")).role("button").label(name.to_string()).help(name.to_string()).expanded(open).focusable(true)
        .h(34.0).px(12.0).gap(8.0).items_center().cut(if open { t.selected } else { fill }, if open { t.accent } else { line }).hot(t)
        .focus_ring(2.0, 2.0, t.focus)
        .child(text(label.to_string()).font(t.strong).color(if open { t.text } else { ink }))
        .child(icon(icons::CHEVRON_DOWN, (5.0, 3.0), 1.5, if open { t.text } else { ink }))
        .on_press(move |s: &mut State| s.toggle_menu(id))
}

/// The button of a menu with what is done rarely.
pub fn more_button(s: &State, t: &Theme, id: &'static str, name: &str, on_paper: bool) -> El {
    let open = s.menu.as_deref() == Some(id);
    let (fill, line, ink) = quiet(t, on_paper);
    let dots = row().gap(3.0).children((0..3).map(|_| el().size(3.0, 3.0).fill(if open { t.text } else { ink })));
    row().key(format!("menu:{id}")).role("button").label(name.to_string()).help(name.to_string()).expanded(open).focusable(true)
        .size(34.0, 34.0).center().cut(if open { t.selected } else { fill }, if open { t.accent } else { line }).hot(t)
        .focus_ring(2.0, 2.0, t.focus)
        .child(dots)
        .on_press(move |s: &mut State| s.toggle_menu(id))
}

type Act = Rc<dyn Fn(&mut State, &mut Tx)>;

/// One line of a menu.
pub struct Item {
    key: String,
    label: String,
    note: String,
    mark: Option<bool>,
    danger: bool,
    on: bool,
    head: bool,
    act: Act,
    glyph: Option<El>,
    /// Drawn in place of a line: a row of things to press that close the menu themselves.
    whole: Option<El>,
}

impl Item {
    pub fn new(key: impl Into<String>, label: impl Into<String>, act: impl Fn(&mut State, &mut Tx) + 'static) -> Item {
        Item { key: key.into(), label: label.into(), note: String::new(), mark: None, danger: false, on: true, head: false, act: Rc::new(act), glyph: None, whole: None }
    }
    /// A caption over the lines that follow.
    pub fn head(label: &str) -> Item {
        Item { head: true, ..Item::new("", label, |_, _| {}) }
    }
    pub fn whole(inner: El) -> Item {
        Item { whole: Some(inner), ..Item::new("", "", |_, _| {}) }
    }
    /// What stands at the right: a key, a count.
    pub fn note(self, note: impl Into<String>) -> Item {
        Item { note: note.into(), ..self }
    }
    pub fn mark(self, on: bool) -> Item {
        Item { mark: Some(on), ..self }
    }
    pub fn danger(self) -> Item {
        Item { danger: true, ..self }
    }
    pub fn on(self, on: bool) -> Item {
        Item { on, ..self }
    }
    pub fn glyph(self, glyph: El) -> Item {
        Item { glyph: Some(glyph), ..self }
    }
}

/// The open menu `id` under its button. A press on a line closes it and does the line.
pub fn menu(t: &Theme, id: &str, name: &str, align: Align, items: Vec<Item>) -> El {
    let mut list = col().w_full().padding(5.0).gap(1.0);
    let (mut first, long) = (true, items.len() > 14);
    for item in items {
        if item.head {
            list = list.child(el().w_full().px(10.0).pt(8.0).pb(4.0).child(text(item.label.to_uppercase()).font(t.caption).color(t.muted)));
            continue;
        }
        if let Some(inner) = item.whole {
            list = list.child(inner);
            continue;
        }
        let (act, on) = (item.act, item.on);
        let ink = if item.danger { t.danger } else { t.text };
        let mut line = row().key(item.key).role(if item.mark.is_some() { "menuitemradio" } else { "menuitem" }).label(item.label.clone()).focusable(on)
            .w_full().min_h(32.0).px(10.0).gap(10.0).items_center().opacity(if on { 1.0 } else { 0.45 })
            .hover_fill(if on { t.selected } else { t.bar.alpha(0.0) }).focus_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .on_press_tx(move |s: &mut State, tx| if on {
                s.menu = None;
                act(s, tx);
            });
        if let Some(marked) = item.mark {
            line = line.checked(marked).child(el().size(10.0, 10.0).center().children(marked.then(|| el().size(8.0, 8.0).fill(t.accent))));
        }
        line = line.children(item.glyph).child(el().grow(1.0).min_w(0.0).child(text(item.label).font(t.body).color(ink).truncate()));
        if !item.note.is_empty() {
            line = line.child(text(item.note).font(t.small).color(t.muted));
        }
        if first && on {
            line = line.autofocus();
            first = false;
        }
        list = list.child(line);
    }
    // A long menu scrolls in a low window.
    if long {
        list = col().key("menu-scroll").w_full().max_h(super::dialogs::tall(t, 160.0, 200.0, 900.0)).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(super::view::bars(t, false));
    }
    col().key("menu").role("menu").label(name.to_string()).min_w(220.0).max_w(360.0)
        .modal(true, |s: &mut State| s.menu = None)
        .anchored(format!("menu:{id}"), Side::Bottom, align, 4.0)
        .child(t.frame_fit(t.line, t.bar, list).focus_group())
}

/// A one-line text field, to stand in [`in_box`].
pub fn boxed_input(t: &Theme, edit: &TextEdit, key: &str, label: &str, hint: &str) -> El {
    text_input(edit, t.body).key(key.to_string()).label(label.to_string()).color(t.ink).placeholder(hint.to_string(), t.ink_muted)
        .single_line().w_full().caret(t.accent_hi, t.focus.alpha(0.45))
}

/// The box of a field: sunk a little into its surface.
pub fn in_box(t: &Theme, field: El) -> El {
    el().px(10.0).py(6.0).min_w(0.0).cut(t.paper_inset, if t.dark_paper { t.line_dim } else { t.ink_muted }).child(field)
}

/// A small mark: a status or a kind.
pub fn tag(t: &Theme, label: &str, color: Color) -> El {
    el().h(20.0).px(7.0).center().cut(color.alpha(0.14), color.alpha(0.75)).child(text(label.to_string()).font(t.small).color(color))
}

/// A tag the user gave: its name on the tag's colour.
pub fn tag_chip(t: &Theme, name: &str, color: i64) -> El {
    let fill = t.tags[color.rem_euclid(t.tags.len() as i64) as usize];
    el().h(20.0).px(7.0).center().cut(fill, fill).child(text(name.to_string()).font(t.small).color(t.on_tag))
}

/// The stars of a file over the lower right corner of its small picture; nothing without any.
pub fn stars(t: &Theme, n: i64) -> Option<El> {
    (n > 0).then(|| row().key("stars").label(format!("{n} of 3 stars")).pin(None, None, Some(2.0), Some(2.0)).h(13.0).px(3.0).gap(2.0).items_center().fill(t.bar.alpha(0.86))
        .children((0..n).map(|_| icon(icons::STAR, (7.0, 7.0), 1.0, rune::color::hex("#FFD170").expect("a colour of the code")))))
}

/// A key of the keyboard.
pub fn keycap(t: &Theme, name: &str) -> El {
    el().h(18.0).px(5.0).center().cut(t.bar, t.line_dim).child(text(name.to_string()).font(t.mono_small).color(t.muted))
}

/// A group's caption, in small capitals.
pub fn caption(t: &Theme, words: &str, color: Color) -> El {
    text(words.to_uppercase()).font(t.caption).color(color)
}

/// An empty place: the sleeping opossum, what is not there yet, and what to do about it.
pub fn empty(t: &Theme, key: &str, title: &str, about: &str, on_paper: bool) -> El {
    let (ink, quiet) = if on_paper { (t.ink, t.ink_muted) } else { (t.text, t.muted) };
    col().w_full().px(12.0).py(24.0).gap(10.0).items_center()
        .child(sprites::opossum(3.0))
        .child(text(title.to_string()).key(key.to_string()).font(t.heading).color(ink))
        .children((!about.is_empty()).then(|| el().w_full().max_w(460.0).child(text(about.to_string()).w_full().font(t.body).color(quiet).align(Align::Center).wrap_anywhere())))
}
