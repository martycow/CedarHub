//! The Localization section: the texts of the game in two languages, and the open one.

use rune::{Align, El, ScrollSpec, Tx, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;

use super::dialog::{Dialog, close, gap, when, words};
use super::icons::{self, icon};
use super::kit::{Item, boxed_input, button, caption, danger_button, empty, icon_button, in_box, menu, menu_button, more_button, new_button, segment, segments, tag};
use super::shell;
use super::theme::{Cut, Theme};
use super::view::bars;
use crate::app::State;
use crate::texts::{Lang, Only, PAGE, compare, marks};

/// The width of the open text beside the table.
const SIDE: f32 = 380.0;

pub fn head(s: &State, t: &Theme) -> Vec<El> {
    let field = boxed_input(t, &s.texts.name, "text-new", "Key of a new text", "menu.start")
        .on_edit(|s: &mut State| &mut s.texts.name).on_submit(|s: &mut State, _| s.add_text());
    let add = new_button(t, "text-add", "New text").help("Type a key, then Return")
        .on_press_tx(|s: &mut State, tx: &mut Tx| if s.texts.name.text.trim().is_empty() { tx.focus("text-new", true) } else { s.add_text() });
    let mut out = Vec::new();
    if !s.texts.list.is_empty() {
        out.push(menu_button(s, t, "texts-ai", "AI translate", "Translate what is missing or out of date", false));
        out.push(button(t, "texts-export", "Export...", false, false).help("CSV for Unity Localization, and JSON. Shows the files first.").on_press(|s: &mut State| s.export_texts()));
    }
    out.extend([in_box(t, field).w(if t.window.0 < 1100.0 { 150.0 } else { 220.0 }), add, more_button(s, t, "texts-more", "Take texts from a file", false)]);
    out
}

pub fn more_menu(_: &State, t: &Theme) -> El {
    menu(t, "texts-more", "More commands", Align::End, vec![Item::new("texts-import", "Take texts from a CSV file...", |s, tx| s.ask_csv(tx))])
}

pub fn ai_menu(s: &State, t: &Theme) -> El {
    let spark = || icon(icons::SPARK, (9.0, 9.0), 1.5, t.accent_hi);
    let item = |lang: Lang, key: &str, name: &str| {
        let count = s.to_translate(lang).len();
        Item::new(key, name, move |s, _| s.ask_translate(lang)).note(if count == 0 { "nothing to do".to_string() } else { count.to_string() }).on(count > 0).glyph(spark())
    };
    menu(t, "texts-ai", "AI translation", Align::End, vec![item(Lang::En, "texts-ai:en", "Into English..."), item(Lang::Ru, "texts-ai:ru", "Into Russian...")])
}

pub fn page(s: &State, t: &Theme) -> El {
    let d = &s.texts;
    let mut filter = segments(t, "Which texts are shown").key("texts-only");
    for (only, id, name) in Only::ALL {
        let count = d.list.iter().filter(|e| only.fits(e)).count();
        filter = filter.child(segment(t, &format!("texts-only:{id}"), &if only == Only::All || count > 0 { format!("{name} {count}") } else { name.to_string() }, d.only == only).on_press(move |s: &mut State| (s.texts.only, s.texts.shown) = (only, PAGE)));
    }
    let find = boxed_input(t, &d.query, "text-find", "Find a text", "Find text").on_edit(|s: &mut State| &mut s.texts.query);
    let bar = row().w_full().pb(10.0).gap(10.0).items_center().flex_wrap().child(filter).child(spacer()).child(in_box(t, find).w(200.0));
    let waits = d.uncollected.len();
    let banner = (waits > 0).then(|| row().key("texts-waiting").w_full().mb(10.0).px(14.0).py(8.0).gap(12.0).items_center().cut(t.selected, t.accent)
        .child(super::sprites::sprite("dialogues", 16.0, t.scale))
        .child(el().grow(1.0).min_w(0.0).child(text(format!("{waits} text{} of dialogues and data tables {} new here or changed there.", if waits == 1 { "" } else { "s" }, if waits == 1 { "is" } else { "are" })).font(t.body).color(t.text).w_full().wrap_anywhere()))
        .child(button(t, "texts-collect", "Take them in", true, false).help("A new text gets its key; a changed one makes its translation out of date").on_press(|s: &mut State| s.collect_texts())));
    let room = shell::content_width(s, t);
    let beside = room >= 820.0;
    let open = d.entry().map(|_| side(s, t, beside));
    let body = match open {
        Some(open) if !beside => open,
        open => row().w_full().grow(1.0).min_h(0.0).gap(12.0).child(table(s, t, room - if open.is_some() { SIDE + 12.0 } else { 0.0 })).children(open),
    };
    col().grow(1.0).h_full().min_w(0.0).child(bar).children(banner).child(body)
}

fn table(s: &State, t: &Theme, room: f32) -> El {
    let found = s.texts.found();
    let keys = room >= 640.0;
    let mut list = col().key("texts").role("list").label("Texts of the game").w_full();
    if found.is_empty() {
        let (title, about) = if s.root.is_none() {
            ("No project", "Choose a project folder first.")
        } else if s.texts.list.is_empty() {
            ("No texts yet", "Every text players read, in Russian and English. Type a key above, take the texts of dialogues and data tables, or a CSV file.")
        } else if s.texts.only != Only::All && s.texts.query.text.trim().is_empty() {
            ("Nothing here", "No text has this trouble.")
        } else {
            ("Nothing found", "No text holds these words.")
        };
        list = list.child(empty(t, "texts-none", title, about, false));
    }
    let half = |words: &str, missing: &str, stale: bool| el().grow(1.0).w(0.0).min_w(0.0).child(if words.trim().is_empty() {
        text(missing.to_string()).font(t.small).color(t.danger)
    } else {
        text(words.replace('\n', " ")).font(t.body).color(if stale { t.warn } else { t.text }).truncate()
    });
    for e in found.iter().take(s.texts.shown.max(PAGE)) {
        let (id, here) = (e.id, Some(e.id) == s.texts.open);
        let trouble = match e.trouble() {
            Some(Only::Marks) => Some(tag(t, "marks", t.danger)),
            Some(Only::Stale) => Some(tag(t, "old", t.warn)),
            _ => None,
        };
        list = list.child(row().key(format!("text:{}", e.name)).role("button").label(format!("Open {}", e.name)).focusable(true).w_full().h(38.0).px(14.0).gap(14.0).items_center()
            .fill(if here { t.selected } else { t.panel.alpha(0.0) }).hover_fill(t.selected).border_sides([0.0, 0.0, 1.0, 0.0], t.line_dim.alpha(0.5)).focus_ring(2.0, -2.0, t.focus)
            .children(keys.then(|| el().w(190.0).child(text(e.name.clone()).font(t.mono_small).color(t.muted).truncate_head())))
            .child(half(&e.ru, "no Russian", e.stale == "ru")).child(half(&e.en, "no English", e.stale == "en"))
            .child(row().w(50.0).justify_end().children(trouble))
            .on_press(move |s: &mut State| s.open_text(id)));
    }
    let left = found.len().saturating_sub(s.texts.shown.max(PAGE));
    if left > 0 {
        list = list.child(row().padding(10.0).child(button(t, "texts-next", &format!("{left} more texts"), false, false).on_press(|s: &mut State| s.texts.shown = s.texts.shown.max(PAGE) + PAGE)));
    }
    let head = row().w_full().h(32.0).px(14.0).gap(14.0).items_center().fill(t.bar).border_sides([0.0, 0.0, 1.0, 0.0], t.line)
        .children(keys.then(|| el().w(190.0).child(caption(t, "Key", t.muted))))
        .child(el().grow(1.0).w(0.0).child(caption(t, "Russian", t.muted))).child(el().grow(1.0).w(0.0).child(caption(t, "English", t.muted))).child(el().w(50.0));
    let inner = col().w_full().grow(1.0).min_h(0.0).child(head)
        .child(col().key("texts-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)));
    col().grow(1.0).w(0.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.panel, inner))
}

/// The open text: its key, both languages, a note for who translates.
fn side(s: &State, t: &Theme, beside: bool) -> El {
    let Some(e) = s.texts.entry() else { return el() };
    let field = |at: usize, key: &str, label: &str, tall: f32| {
        let field = text_input(&s.texts.fields[at], t.body).key(key.to_string()).label(label.to_string()).color(t.ink).w_full().caret(t.accent_hi, t.focus.alpha(0.45)).on_edit(move |s: &mut State| &mut s.texts.fields[at]);
        in_box(t, if tall > 0.0 { field.min_h(tall) } else { field.single_line().on_submit(|s: &mut State, _| { s.save_text(); }) }).w_full()
    };
    let part = |name: &str, side: Option<El>, inner: El| col().w_full().gap(6.0).child(row().w_full().min_h(20.0).gap(8.0).items_center().child(caption(t, name, t.ink_muted)).child(spacer()).children(side)).child(inner);
    let old = |lang: &str| (e.stale == lang).then(|| tag(t, "out of date", t.paper_warn));
    let (ru, en) = (&s.texts.fields[1].text, &s.texts.fields[2].text);
    let differ = (!ru.trim().is_empty() && !en.trim().is_empty() && marks(ru) != marks(en)).then(|| {
        let list = |words: &str| { let m = marks(words); if m.is_empty() { "none".to_string() } else { m.join(" ") } };
        words(t, format!("The marks differ. Russian: {}. English: {}. The game fills them in, so both need the same.", list(ru), list(en)), t.paper_danger).key("text-marks").role("alert")
    });
    let stale = (!e.stale.is_empty()).then(|| col().w_full().gap(8.0)
        .child(words(t, format!("The {} text changed after the {} one.", if e.stale == "en" { "Russian" } else { "English" }, if e.stale == "en" { "English" } else { "Russian" }), t.paper_warn))
        .child(row().child(button(t, "text-checked", "It still fits", false, true).help("Takes the mark off; the texts stay").on_press(|s: &mut State| s.text_checked()))));
    let armed = s.armed == "text";
    let dirty = s.texts.dirty();
    let head = row().w_full().px(16.0).py(10.0).gap(8.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
        .child(when(dirty, button(t, "text-save", "Save", true, true)).on_press(|s: &mut State| { s.save_text(); }))
        .child(spacer())
        .child(danger_button(t, "text-delete", if armed { "Delete it" } else { "Delete" }, true).on_press(|s: &mut State| if s.second_press("text") { s.delete_text() } else { s.say_again("the text") }))
        .child(icon_button(t, "text-close", "Close; what was typed is kept", icons::art(icons::CROSS, 1.5, t.ink), true).on_press(|s: &mut State| s.close_text()));
    let inner = col().w_full().padding(16.0).gap(14.0)
        .child(part("Key", None, field(0, "text-key", "Key", 0.0)))
        .child(part("Russian", old("ru"), field(1, "text-ru", "Russian", 66.0)))
        .child(part("English", old("en"), field(2, "text-en", "English", 66.0)))
        .children(differ).children(stale)
        .child(part("Note for the translation", None, field(3, "text-note", "Note", 44.0)));
    let inner = col().w_full().grow(1.0).min_h(0.0).child(head).child(col().key("text-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(inner).scroll_bar_styled(bars(t, true)));
    let outer = col().key("text-side").h_full().min_w(0.0).child(t.frame(t.line_dim, t.paper, inner));
    if beside { outer.w(SIDE) } else { outer.grow(1.0) }
}

/// What a CSV file would change.
pub fn incoming(s: &State, t: &Theme) -> El {
    let (new, fill, differ) = compare(&s.texts.incoming, &s.texts.list);
    let same = s.texts.incoming.len() - new - fill - differ;
    let mut body = col().w_full().gap(6.0);
    for (count, what) in [(new, "new"), (fill, "fill in a language that is missing"), (differ, "differ from what is here"), (same, "are here already, the same")] {
        body = body.child(row().gap(12.0).child(el().w(60.0).child(text(count.to_string()).font(t.mono).color(if count > 0 { t.text } else { t.muted }))).child(text(what).font(t.body).color(if count > 0 { t.text } else { t.muted })));
    }
    if differ > 0 {
        body = body.child(el().w_full().pt(8.0).child(words(t, "\"Only what is missing\" leaves the texts you have. \"Take all\" replaces the ones that differ; this cannot be undone.", t.muted)));
    }
    let mut foot = vec![close(t, "Cancel").autofocus(), gap()];
    if differ > 0 {
        foot.push(danger_button(t, "texts-take-all", "Take all", false).on_press(|s: &mut State| s.take_csv(true)));
    }
    foot.push(when(new + fill > 0, button(t, "texts-take", if differ > 0 { "Only what is missing" } else { "Take them in" }, true, false)).on_press(|s: &mut State| s.take_csv(false)));
    Dialog::new(&format!("{} texts in the file", s.texts.incoming.len()), "texts", 560.0).name("Texts from a file").held().open(t, |s: &mut State| s.prompt_cancel(), body, foot)
}
