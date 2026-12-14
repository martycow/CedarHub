//! What every text editor has around its text: the saved mark, Edit / Preview, one
//! formatting toolbar, the AI tools, and the menu of what is done rarely. Project files,
//! tasks, blocks and category pages all use it, so a text is edited the same way everywhere.

use std::path::Path;

use rune::{Align, Color, El, ScrollSpec, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;

use super::icons::{self, icon};
use super::kit::{Item, button, divider, empty, icon_button, menu, menu_button, more_button, segment, segments};
use super::read;
use super::shell;
use super::theme::{Cut, Theme};
use super::view::{bars, decorated, live_preview, path_key, scroll_text, unwrapped, wiki_row};
use crate::ai::{Edit, Gen, Mode};
use crate::app::{Source, State, Tab};
use crate::find::Ref;
use crate::markdown::{self, Format};
use crate::store::Kind;

/// Whether what is open is saved: a tick or a filled square, and the word.
/// In a tight head only the mark stands, and the word is its tooltip.
pub fn saved(t: &Theme, dirty: bool, tight: bool) -> El {
    let (mark, word, color) = if dirty { (el().size(8.0, 8.0).fill(t.paper_warn), "Unsaved", t.paper_warn) } else { (icon(icons::TICK, (7.0, 5.0), 1.5, t.paper_good), "Saved", t.ink_muted) };
    row().key("saved-mark").label(word).help(word).gap(7.0).items_center().child(mark).children((!tight).then(|| text(word).font(t.body).color(color)))
}

/// Save: the one filled button of an editor; quiet while there is nothing to write.
pub fn save_button(t: &Theme, key: &str, dirty: bool) -> El {
    button(t, key, "Save", dirty, true).disabled(!dirty).opacity(if dirty { 1.0 } else { 0.55 }).help("Save (Cmd+S)")
}

/// Edit, where the source is typed with its live preview, or Preview, where it only reads.
pub fn mode_switch(s: &State, t: &Theme) -> El {
    segments(t, "How the text is shown").key("text-modes")
        .child(segment(t, "text-mode:edit", "Edit", !s.preview).on_press(|s: &mut State| s.preview = false))
        .child(segment(t, "text-mode:preview", "Preview", s.preview).on_press(|s: &mut State| s.preview = true))
}

/// The whole window for the text, and back.
pub fn wide_button(s: &State, t: &Theme) -> El {
    icon_button(t, "text-wide", if s.wide_text { "Show the sidebar and the list again" } else { "Only the text: hide the sidebar and the list" }, icons::art(icons::WIDE, 2.0, if s.wide_text { t.accent } else { t.ink }), true)
        .checked(s.wide_text).on_press(|s: &mut State| s.wide_text = !s.wide_text)
}

fn glyph(t: &Theme, f: Format) -> El {
    let word = |w: &str| text(w.to_string()).font(t.mono).color(t.ink);
    let art = |rows: &[&str]| icons::art(rows, 1.5, t.ink);
    match f {
        Format::H1 => word("H1"),
        Format::H2 => word("H2"),
        Format::H3 => word("H3"),
        Format::Bold => text("B").font(t.card).color(t.ink),
        Format::Italic => rune::rich("I", vec![rune::Span::new(0, 1).italic()]).font(t.strong).color(t.ink),
        Format::Code => word("<>"),
        Format::Link => art(icons::LINK),
        Format::Bullet => art(icons::LIST),
        Format::Number => art(icons::NUMBERS),
        Format::Check => art(icons::TODO),
        Format::Quote => art(icons::QUOTE),
        Format::Table => art(icons::TABLE),
    }
}

/// The toolbar over a text: undo and redo, the Markdown commands, the AI tools. A press keeps
/// the text focused, so a command applies to the selection and typing goes on.
pub fn toolbar(s: &State, t: &Theme, markdown: bool) -> El {
    let clear = Color::TRANSPARENT;
    let tool = |key: String, name: &str, content: El| el().key(key).role("button").label(name.to_string()).help(name.to_string()).focusable(true).keyboard_focus_only()
        .h(30.0).min_w(30.0).px(5.0).center().cut(clear, clear).hover_fill(t.paper_line).focus_ring(2.0, 0.0, t.focus).child(content);
    let (undo, redo) = s.history();
    let mut bar = row().key("format-bar").role("toolbar").label("Formatting").focus_group().gap(1.0).items_center().flex_wrap().shrink().min_w(0.0)
        .preserve_focus_on_press(true)
        .child(tool("undo".into(), "Undo (Cmd+Z)", icons::art(icons::UNDO, 1.5, t.ink)).disabled(undo == 0).opacity(if undo > 0 { 1.0 } else { 0.35 }).on_press(|s: &mut State| s.undo()))
        .child(tool("redo".into(), "Redo (Cmd+Shift+Z)", icons::art(icons::REDO, 1.5, t.ink)).disabled(redo == 0).opacity(if redo > 0 { 1.0 } else { 0.35 }).on_press(|s: &mut State| s.redo()));
    if markdown {
        for f in Format::ALL {
            if matches!(f, Format::H1 | Format::Bold | Format::Bullet) {
                bar = bar.child(el().px(5.0).child(divider(t.edge, 18.0)));
            }
            bar = bar.child(tool(format!("format:{}", f.id()), f.name(), glyph(t, f)).on_press(move |s: &mut State| s.format(f)));
        }
        // A picture: one of the project's, or a new one from the disk.
        bar = bar
            .child(tool("format:image".into(), "Picture: one of the project's, or a new one from the disk", icons::art(icons::PICTURE, 1.5, t.ink)).on_press(|s: &mut State| s.ask_picture()))
            .child(tool("format:wiki".into(), "Link to a block, a task, a document or a file (Cmd+Shift+K)", text("[[ ]]").font(t.mono_small).color(t.ink)).on_press(|s: &mut State| s.ask_palette(true)));
    }
    let mut line = row().key("text-tools").w_full().py(5.0).gap(8.0).items_center().child(bar).child(spacer());
    if s.ai_place().is_some() {
        line = line.child(menu_button(s, t, "ai-text", "AI tools", "AI tools: each shows what is sent and asks first", true));
    }
    line
}

/// The AI tools of the text in view. Each one asks before anything is sent.
pub fn ai_menu(s: &State, t: &Theme) -> El {
    let spark = || icon(icons::SPARK, (9.0, 9.0), 1.5, t.accent_hi);
    let mut items = vec![
        Item::head("The selection, or the whole text"),
        Item::new("text-ai:develop", "Develop the idea...", |s, _| s.ask_ai_edit(Some(Edit::Develop))).glyph(spark()),
        Item::new("text-ai:format", "Format, adding nothing...", |s, _| s.ask_ai_edit(Some(Edit::Tidy))).glyph(spark()),
        Item::new("text-ai:translate", "Translate RU / EN...", |s, _| s.ask_ai_edit(None)).glyph(spark()),
    ];
    if let Some(d) = s.draft(Kind::Block).filter(|d| s.tab == Tab::Blocks && !d.id.starts_with(crate::app::CATEGORY_PAGE)) {
        let source = Source::Item(Ref::Record(Kind::Block, d.id.clone()));
        items.extend([
            Item::head("This block"),
            Item::new("block-ai", "Propose a revision...", |s, _| s.ask_ai(Mode::Revise)).glyph(spark()),
            Item::new("block-ai-tasks", "Tasks it calls for...", |s, _| s.ask_ai(Mode::Tasks)).glyph(spark()),
            Item::new("block-ai-generate", "Ideas, names, gameplay...", |s, _| s.ask_ai(Mode::Generate(Gen::Ideas))).glyph(spark()),
            Item::new("block-picture", "Picture from this block", move |s, _| s.picture_from(source.clone())).glyph(spark()),
        ]);
    }
    menu(t, "ai-text", "AI tools", Align::End, items)
}

/// The menu of an editor: how the text is shown, tidying it, and, for a record, its end.
pub fn more_menu(s: &State, t: &Theme) -> El {
    let mut items = vec![Item::head("Text"), Item::new("wrap", "Wrap long lines", |s, _| s.toggle_wrap()).mark(s.settings.text_wrap)];
    if s.can_format() {
        items.push(Item::new("beautify", "Beautify tables and spacing", |s, _| s.beautify()).note("Cmd Shift F"));
    }
    if let Some((form, checked)) = s.doc_check().filter(|_| s.tab == Tab::Files) {
        items.push(Item::new("doc-tidy", format!("Format the {}", form.label()), |s, _| s.doc_tidy()).note("Cmd Shift F").on(checked.is_ok() && s.doc.as_ref().is_some_and(|d| !s.locked(&d.rel))));
    }
    match s.tab.kind() {
        None => {
            if let Some(doc) = &s.doc {
                if has_diagrams(&doc.name, &doc.edit.text) {
                    items.push(Item::new("diagrams", "Diagrams beside the text", |s, _| s.toggle_diagrams()).mark(s.settings.diagrams));
                }
                let free = !s.locked(&doc.rel);
                items.push(Item::head("File"));
                items.push(Item::new("doc-rename", "Rename...", |s, _| s.on_open_file(State::ask_rename)).on(free));
                items.push(Item::new("doc-delete", "Delete...", |s, _| s.on_open_file(State::ask_delete)).on(free).danger());
            }
        }
        Some(kind) => {
            items.push(Item::new("wiki-graph-menu", "Link graph", |s, _| s.ask_graph()));
            if s.draft(kind).is_some_and(|d| !d.id.starts_with(crate::app::CATEGORY_PAGE)) {
                items.push(Item::head(if kind == Kind::Task { "Task" } else { "Block" }));
                items.push(Item::new("record-delete", "Delete...", move |s, _| s.ask_delete_record(kind)).danger());
            }
        }
    }
    menu(t, "text-more", "More commands", Align::End, items)
}

fn has_diagrams(name: &str, text: &str) -> bool {
    markdown::is_diagram(name) || (markdown::is_markdown(name) && !markdown::mermaid_blocks(text).is_empty())
}

/// The scrolled place of a text. The text keeps a width that reads well, unless lines run on.
pub fn sheet(s: &State, t: &Theme, key: String, reading: bool, inner: El) -> El {
    let column = if s.settings.text_wrap { col().w_full().max_w(920.0) } else { col().w_full() };
    let viewport = col().key(key).w_full().grow(1.0).min_h(0.0);
    let viewport = viewport.child(column.px(22.0).pt(14.0).pb(40.0).child(inner));
    if reading {
        return viewport.scroll(ScrollSpec { stick_bottom: false }).scroll_bar_styled(bars(t, true));
    }
    col().key("edit-area").w_full().grow(1.0).min_h(0.0)
        .on_focus_within_change(|s: &mut State, within, _| s.editing = within)
        .child(scroll_text(s, t, viewport))
}

/// The preview of `source`, or a word that there is nothing to read.
pub fn preview(s: &State, t: &Theme, source: &str, base: &Path) -> El {
    if source.trim().is_empty() {
        return text("Nothing written yet.").key("text-preview").font(t.body).color(t.ink_muted);
    }
    col().key("text-preview").w_full().child(read::page(s, t, source, base))
}

/// The diagrams of the open file, drawn beside its text; nothing when it has none.
fn diagram_pane(name: &str, source: &str, t: &Theme) -> Option<El> {
    let sources = if markdown::is_diagram(name) { vec![source.to_string()] } else if markdown::is_markdown(name) { markdown::mermaid_blocks(source) } else { Vec::new() };
    if sources.is_empty() {
        return None;
    }
    let style = read::diagram_style(t);
    let mut list = col().w_full().gap(16.0).pr(11.0);
    for (i, src) in sources.iter().enumerate() {
        list = list.child(match rune_mermaid::try_render(src, &style) {
            Ok(drawn) => col().key(format!("diagram:{i}")).role("img").label(format!("Diagram {}", i + 1)).w_full().child(drawn),
            Err(e) => col().key(format!("diagram-error:{i}")).w_full().padding(11.0).cut(t.paper_inset, t.paper_danger)
                .child(text(format!("Diagram {}: {e}", i + 1)).font(t.body).color(t.paper_danger).w_full().wrap_anywhere()),
        });
    }
    Some(col().key("diagram-pane")
        .child(row().w_full().h(32.0).px(12.0).items_center().child(super::kit::caption(t, &if sources.len() == 1 { "Diagram".to_string() } else { format!("{} diagrams", sources.len()) }, t.ink_muted)))
        .child(col().key("diagram-scroll").w_full().grow(1.0).min_h(0.0).padding(12.0).scroll_xy().child(list).scroll_bars_xy_styled(bars(t, true), bars(t, true).horizontal())))
}

/// The editor of the open text file.
pub fn file_panel(s: &State, t: &Theme) -> El {
    let Some(doc) = &s.doc else {
        let (title, about) = if s.root.is_some() { ("No file is open", "Pick a file in the tree, or press Cmd+K to find one.") } else { ("No project yet", "Choose a project folder, or make a new project from its card at the top left.") };
        let inner = col().w_full().grow(1.0).center().child(empty(t, "editor-empty", title, about, true));
        return col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.paper, inner));
    };
    let dirty = doc.dirty();
    let room = shell::content_width(s, t) - if s.wide_text { 0.0 } else { s.settings.tree_width as f32 + 14.0 };
    let tight = room < 620.0;
    let locked = s.locked(&doc.rel);
    let status = if locked { row().key("doc-read-only").child(text("Read only (Unity project)").font(t.body).color(t.paper_warn)) } else { saved(t, dirty, tight) };
    let is_markdown = markdown::is_markdown(&doc.name);
    let place = doc.rel.parent().map(crate::workspace::slashed).unwrap_or_default();
    let mut header = row().key("doc-head").w_full().min_h(50.0).px(16.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
        .child(icon(icons::FILE, (11.0, 10.0), 1.5, t.ink_muted))
        .child(row().shrink().min_w(0.0).gap(6.0).items_center()
            .children((!place.is_empty() && !tight).then(|| el().shrink().min_w(0.0).child(text(format!("{place} /")).font(t.body).color(t.ink_muted).truncate_head())))
            .child(text(doc.name.clone()).key("doc-name").font(t.strong).color(t.ink).truncate()))
        .child(status)
        .child(spacer());
    if is_markdown {
        header = header.child(mode_switch(s, t));
    }
    let header = header.child(wide_button(s, t)).child(save_button(t, "save", dirty).on_press(|s: &mut State| { s.save(); })).child(more_button(s, t, "text-more", "More: wrap, beautify, rename, delete", true));
    let reading = s.preview && is_markdown;
    let field = unwrapped(s, text_input(&doc.edit, t.read).key("editor").label(doc.name.clone()).color(t.ink))
        .w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(|s: &mut State| s.doc_edit())
        // Return in a field without `on_submit` goes to the default button; an editor types a newline.
        .on_submit(|s: &mut State, _| if let Some(doc) = s.doc.as_mut() { doc.edit.insert("\n") })
        // A pasted screenshot becomes a file in attachments/ and an image line.
        .on_input_paste(|s: &mut State, content, _| s.paste_picture(content));
    let key = path_key(if reading { "reader-scroll" } else { "editor-scroll" }, &doc.rel);
    let area = if reading {
        sheet(s, t, key, true, preview(s, t, &doc.edit.text, &doc.rel))
    } else {
        let field = if live_preview(&doc.name, &doc.edit) { decorated(field, &doc.edit, &doc.rel, t, s) } else { field };
        let text = sheet(s, t, key, false, field);
        match diagram_pane(&doc.name, &doc.edit.text, t).filter(|_| s.settings.diagrams) {
            // Two narrow columns read worse than one over the other.
            Some(pane) if tight => col().w_full().grow(1.0).min_h(0.0).child(col().w_full().h(0.0).grow(3.0).min_h(0.0).child(text))
                .child(pane.w_full().h(0.0).grow(2.0).min_h(0.0).border_sides([1.0, 0.0, 0.0, 0.0], t.edge)),
            Some(pane) => row().w_full().grow(1.0).min_h(0.0).child(col().w(0.0).grow(1.0).min_w(0.0).h_full().child(text)).child(pane.w(0.0).grow(1.0).min_w(0.0).h_full().border_sides([0.0, 0.0, 0.0, 1.0], t.edge)),
            None => text,
        }
    };
    let tools = (!reading && !locked).then(|| el().w_full().px(12.0).border_sides([0.0, 0.0, 1.0, 0.0], t.edge).child(toolbar(s, t, is_markdown)));
    // A data file says whether it can be read, and where it cannot.
    let verdict = s.doc_check().filter(|_| !doc.edit.text.trim().is_empty()).map(|(form, checked)| row().w_full().min_h(38.0).px(16.0).py(6.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], t.edge)
        .child(super::tools::verdict(t, "doc-verdict", form, &checked, |s, tx| s.doc_go(tx))));
    let inner = col().w_full().grow(1.0).min_h(0.0).child(header).children(tools).child(area).children(wiki_row(s, t))
        .children(super::view::unity_ties(s, t, &doc.rel).map(|ties| el().w_full().px(22.0).py(8.0).border_sides([1.0, 0.0, 0.0, 0.0], t.edge).child(ties))).children(verdict);
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.paper, inner))
}
