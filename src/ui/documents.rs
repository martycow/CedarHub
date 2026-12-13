//! The GDD tab: the design documents, the sections of the open one, and its assembled text.

use std::path::Path;

use rune::{Align, El, ScrollSpec, Tx, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;

use super::editor;
use super::icons::{self, icon};
use super::kit::{Item, boxed_input, button, caption, empty, icon_button, in_box, menu, menu_button, more_button, new_button, segment, segments, tag, tiny_button};
use super::record::line;
use super::shell;
use super::theme::Theme;
use super::view::{bars, decorated};
use crate::ai::{Gen, Mode};
use crate::app::{Source, State};
use crate::document::Export;
use crate::find::Ref;
use crate::store::Kind;

/// The field and the button that make a document, at the right of the page's name.
pub fn new_document(s: &State, t: &Theme) -> Vec<El> {
    let field = boxed_input(t, &s.new_title, "document-new", "New document", "New document")
        .on_edit(|s: &mut State| &mut s.new_title)
        .on_submit(|s: &mut State, _| s.add_document());
    let add = new_button(t, "document-add", "New document")
        .on_press_tx(|s: &mut State, tx: &mut Tx| if s.new_title.text.trim().is_empty() { tx.focus("document-new", true) } else { s.add_document() });
    vec![in_box(t, field).w(if t.window.0 < 1100.0 { 180.0 } else { 260.0 }), add]
}

/// The design documents, each with what is out of date in it.
pub fn list(s: &State, t: &Theme) -> El {
    let mut list = col().key("document-list").role("list").label("Design documents").w_full().gap(2.0).padding(8.0);
    if s.root.is_none() {
        list = list.child(text("Choose a project folder first.").font(t.body).color(t.muted));
    } else if s.documents.is_empty() {
        list = list.child(empty(t, "documents-none", "No documents yet", "A design document is a list of blocks put in order. Type a title above.", false));
    }
    for d in &s.documents {
        let (here, id) = (s.document.as_ref() == Some(&d.id), d.id.clone());
        let item = row().key(format!("document:{}", d.id)).role("button").label(d.title.clone()).focusable(true)
            .w_full().min_h(36.0).px(8.0).gap(6.0).items_center().focus_ring(2.0, -2.0, t.focus)
            .child(el().grow(1.0).min_w(0.0).child(text(d.title.clone()).font(if here { t.strong } else { t.body }).color(t.text).truncate()))
            .children(d.stale.then(|| tag(t, "stale", t.warn)))
            .children(s.export_state(&d.id).tag().map(|label| tag(t, label, t.muted)))
            .on_press(move |s: &mut State| s.select_document(&id));
        list = list.child(line(t, here, item));
    }
    let inner = col().key("document-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false));
    col().key("tree-panel").w(s.settings.tree_width as f32).h_full().child(t.frame(t.line_dim, t.panel, inner))
}

/// What the AI provider can be asked about the open document. Each one asks before it sends.
pub fn ai_menu(s: &State, t: &Theme) -> El {
    let spark = || icon(icons::SPARK, (9.0, 9.0), 1.5, t.accent_hi);
    let on = !s.sections.is_empty();
    let ask = |key: &str, label: &str, mode: Mode| Item::new(key, label, move |s, _| s.ask_ai(mode)).glyph(spark()).on(on);
    let mut items = vec![
        Item::head("This document"),
        ask("document-ai-format", "Format, adding nothing...", Mode::Format),
        ask("document-ai-ideas", "Suggestions...", Mode::Suggest),
        ask("document-ai-lore", "Lore check: contradictions...", Mode::Lore),
        Item::head("Into the Inbox"),
        ask("document-ai-tasks", "Tasks it calls for...", Mode::Tasks),
        ask("document-ai-generate", "Ideas, names, gameplay...", Mode::Generate(Gen::Ideas)),
    ];
    if let Some(d) = s.open_document() {
        let source = Source::Item(Ref::Document(d.id.clone()));
        items.push(Item::head("Concepts"));
        items.push(Item::new("document-picture", "Picture from this document", move |s, _| s.picture_from(source.clone())).glyph(spark()).on(on));
    }
    menu(t, "document-ai", "AI tools", Align::End, items)
}

pub fn more_menu(t: &Theme) -> El {
    menu(t, "document-more", "More commands", Align::End, vec![
        Item::new("document-rename", "Rename...", |s, _| s.ask_rename_document()),
        Item::new("document-delete", "Delete...", |s, _| s.ask_delete_document()).danger(),
    ])
}

/// The sections in their order: each a block at the version the document took.
fn sections(s: &State, t: &Theme) -> El {
    let last = s.sections.len().saturating_sub(1);
    let mut list = col().key("sections").role("list").label("Sections").w_full().gap(1.0);
    for (i, section) in s.sections.iter().enumerate() {
        let step = |on: bool, b: El| b.disabled(!on).opacity(if on { 1.0 } else { 0.3 });
        let open = section.block_id.clone();
        let name = el().key(format!("section-open:{i}")).role("link").label(format!("Open the block {}", section.title)).help("Open this block: its text is changed there").focusable(true)
            .grow(1.0).min_w(0.0).focus_ring(2.0, 2.0, t.focus)
            .child(text(section.title.clone()).font(t.body).color(t.ink).truncate())
            .on_press_tx(move |s: &mut State, tx| s.go(&Ref::Record(Kind::Block, open.clone()), tx));
        list = list.child(row().key(format!("section:{i}")).w_full().h(32.0).pl(6.0).gap(6.0).items_center().hover_fill(t.paper_inset)
            .child(el().w(20.0).child(text(format!("{}", i + 1)).font(t.mono_small).color(t.ink_muted)))
            .child(name)
            .child(text(format!("v{}", section.version)).font(t.mono_small).color(if section.stale() { t.paper_warn } else { t.ink_muted }))
            .child(row()
                .child(step(i > 0, tiny_button(t, format!("section-up:{i}"), "Move up", icon(icons::CHEVRON_UP, (5.0, 3.0), 2.0, t.ink_muted))).on_press(move |s: &mut State| s.move_section(i, -1)))
                .child(step(i < last, tiny_button(t, format!("section-down:{i}"), "Move down", icon(icons::CHEVRON_DOWN, (5.0, 3.0), 2.0, t.ink_muted))).on_press(move |s: &mut State| s.move_section(i, 1)))
                .child(tiny_button(t, format!("section-remove:{i}"), "Remove from the document", icons::art(icons::CROSS, 1.5, t.ink_muted)).on_press(move |s: &mut State| s.remove_section(i)))));
        if section.stale() {
            list = list.child(row().w_full().pl(32.0).pb(6.0).child(
                button(t, &format!("section-update:{i}"), &format!("Update to v{}", section.latest), false, true).h(28.0).px(10.0)
                    .help("The block changed: take its newest version").on_press(move |s: &mut State| s.update_sections(Some(i)))));
        }
    }
    if s.sections.is_empty() {
        list = list.child(text("No sections yet. Add design blocks in the order they should read.").font(t.body).color(t.ink_muted).w_full().wrap_anywhere());
    }
    list
}

/// A line that says something is out of date, with what puts it right.
fn warning(t: &Theme, key: &str, words: String, act: Option<El>) -> El {
    row().w_full().px(16.0).py(8.0).gap(10.0).items_center().fill(t.paper_warn.alpha(0.12)).border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
        .child(el().size(8.0, 8.0).fill(t.paper_warn))
        .child(el().grow(1.0).min_w(0.0).child(text(words).key(key.to_string()).font(t.body).color(t.ink).w_full().wrap_anywhere()))
        .children(act)
}

/// The open design document.
pub fn panel(s: &State, t: &Theme) -> El {
    let Some(d) = s.open_document() else {
        let inner = col().w_full().grow(1.0).center().child(empty(t, "document-none", "No document is open", "Pick a document in the list, or make a new one.", true));
        return col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.paper, inner));
    };
    let state = s.export_state(&d.id);
    let (mark, word) = match state {
        Export::Never => (t.ink_muted, "Not exported"),
        Export::Current => (t.paper_good, "Export is current"),
        Export::Behind => (t.paper_warn, "Export is old"),
        Export::Edited => (t.paper_warn, "File was edited"),
        Export::Missing => (t.paper_warn, "File is gone"),
    };
    let head = row().key("document-head").w_full().min_h(50.0).px(16.0).gap(10.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
        .child(el().size(8.0, 8.0).fill(mark)).child(el().shrink().min_w(0.0).child(text(word).font(t.body).color(t.ink_muted).truncate()))
        .child(spacer())
        .child(segments(t, "How the document is shown").key("document-modes")
            .child(segment(t, "document-mode:read", "Read", !s.gdd_source).on_press(|s: &mut State| s.gdd_source = false))
            .child(segment(t, "document-mode:source", "Source", s.gdd_source).on_press(|s: &mut State| s.gdd_source = true)))
        .child(menu_button(s, t, "document-ai", "AI tools", "AI tools: each shows what is sent and asks first", true))
        .child(button(t, "document-export", "Export", true, true).help("Write the document as a Markdown file into documents/").on_press(|s: &mut State| s.export_document()))
        .child(more_button(s, t, "document-more", "More: rename, delete", true));
    let words: usize = s.sections.iter().map(|x| x.body_md.split_whitespace().count()).sum();
    let title = row().w_full().px(22.0).py(14.0).gap(12.0).items_center()
        .child(el().grow(1.0).min_w(0.0).child(text(d.title.clone()).key("document-title").font(t.heading).color(if t.dark_paper { t.title } else { t.ink }).truncate()))
        .child(text(format!("{} {}, {words} words", s.sections.len(), if s.sections.len() == 1 { "section" } else { "sections" })).font(t.body).color(t.ink_muted));

    let file = d.exported.as_ref().map(|(path, _)| path.as_str()).unwrap_or_default();
    let export = match state {
        Export::Never | Export::Current => None,
        Export::Behind => Some(format!("The exported file {file} is older than this document. Export again to bring it up to date.")),
        Export::Edited => Some(format!("The exported file {file} was changed after the export. Exporting again replaces those changes (after a confirmation).")),
        Export::Missing => Some(format!("The exported file {file} is gone. Export again to write it.")),
    };
    let stale = d.stale.then(|| warning(t, "document-stale", "Some blocks changed after they were added.".to_string(),
        Some(button(t, "sections-update", "Update all", false, true).h(30.0).px(12.0).help("Take the newest version of every block").on_press(|s: &mut State| s.update_sections(None)))));

    // The assembled text is read-only: changes are made in the blocks.
    let reading = if s.gdd_source {
        let field = text_input(&s.assembled, t.body).key("document-preview").label("Assembled document (read-only)").color(t.ink)
            .w_full().caret(t.accent_hi, t.focus.alpha(0.45));
        decorated(field, &s.assembled, Path::new(""), t, s)
    } else {
        // The title stands over the page already.
        let text = s.assembled.text.split_once('\n').map_or("", |(_, rest)| rest);
        col().key("document-preview").role("document").label("Assembled document").w_full().child(editor::preview(s, t, text, Path::new("_")))
    };
    let sheet = editor::sheet(s, t, "document-scroll-preview".to_string(), true, reading);
    let outline_head = row().w_full().h(32.0).gap(8.0).items_center()
        .child(caption(t, "Sections", t.ink_muted)).child(spacer())
        .child(icon_button(t, "section-add", "Add a design block as a section", row().gap(6.0).items_center().child(icon(icons::PLUS, (5.0, 5.0), 1.5, t.ink)).child(text("Block").font(t.body).color(t.ink)), true)
            .h(28.0).on_press(|s: &mut State| s.ask_add_section()));
    let list = col().key("sections-scroll").w_full().scroll(ScrollSpec { stick_bottom: false }).child(sections(s, t)).scroll_bar_styled(bars(t, true));
    // The outline stands beside the text, or over it where there is no room beside it.
    let room = shell::content_width(s, t) - s.settings.tree_width as f32;
    let body = if room >= 720.0 {
        row().w_full().grow(1.0).min_h(0.0).border_sides([1.0, 0.0, 0.0, 0.0], t.edge)
            .child(col().w(0.0).grow(1.0).min_w(0.0).h_full().child(sheet))
            .child(col().w(286.0).h_full().px(10.0).py(8.0).gap(4.0).border_sides([0.0, 0.0, 0.0, 1.0], t.edge).child(outline_head).child(list.grow(1.0).min_h(0.0)))
    } else {
        col().w_full().grow(1.0).min_h(0.0)
            .child(col().w_full().px(16.0).pb(10.0).gap(4.0).border_sides([0.0, 0.0, 1.0, 0.0], t.edge).child(outline_head).child(list.max_h(168.0)))
            .child(sheet)
    };
    let inner = col().w_full().grow(1.0).min_h(0.0).child(head)
        .children(stale).children(export.map(|note| warning(t, "document-export-state", note, None)))
        .child(title).child(body);
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.paper, inner))
}

