//! The Files screen: top bar, tabs, project tree, text editor, status bar and prompts.

use std::path::Path;

use rune::{Color, Cx, El, Key, KeyEvent, LineFill, ScrollSpec, Span, SpanBox, TextEdit, Tx, col, el, row, spacer, text, text_input};

use super::icons::{self, icon, layered};
use super::theme::Theme;
use crate::app::{Intent, Notice, Prompt, Row, State};
use crate::markdown::{self, Kind};
use crate::settings::Smoothing;

/// An element key for a project path: path separators would read as key nesting.
pub fn path_key(prefix: &str, rel: &Path) -> String {
    format!("{prefix}:{}", rel.to_string_lossy().replace(['/', '\\'], "|"))
}

fn divider(color: Color, h: f32) -> El {
    el().size(2.0, h).fill(color)
}

/// A 38 pt button. Primary is the orange call to action; secondary is outlined.
fn button(t: &Theme, key: &str, label: &str, primary: bool, on_paper: bool) -> El {
    let (fg, line) = if primary {
        (t.paper, if on_paper { t.ink } else { t.focus.alpha(0.0) })
    } else if on_paper {
        (t.ink, t.ink)
    } else {
        (t.text, t.muted)
    };
    let b = el().key(key.to_string()).role("button").label(label.to_string()).focusable(true)
        .h(38.0).px(22.0).center().border(2.0, line)
        .focus_ring(2.0, 2.0, t.focus)
        .child(text(label.to_string()).font(t.body).color(fg));
    if primary { b.fill(t.accent).hover_fill(t.accent_hi) } else { b }
}

fn top_bar(s: &State, t: &Theme) -> El {
    let project = s.root.as_ref().map(|r| r.name()).unwrap_or_else(|| "Choose folder".to_string());
    let project = row().key("project").role("button").label(format!("Project folder: {project}")).focusable(true)
        .help("Choose project folder (Cmd+O)")
        .h(33.0).px(11.0).gap(22.0).items_center().border(2.0, t.muted).fill(t.bg)
        .focus_ring(2.0, 2.0, t.focus)
        .child(text(project).font(t.body).color(t.text))
        .child(icon(icons::CHEVRON_DOWN, (5.0, 3.0), 2.0, t.text))
        .on_press_tx(|s: &mut State, tx| s.request(Intent::ChooseRoot, tx));

    let mut modes = row().key("smoothing").role("radiogroup").label("Font smoothing").focus_group().gap(4.0);
    for mode in Smoothing::ALL {
        let on = s.settings.font_smoothing == mode;
        modes = modes.child(el().key(format!("smoothing:{}", mode.id())).role("radio").label(mode.label()).focusable(true).checked(on)
            .h(33.0).px(11.0).center()
            .border(2.0, if on { t.muted } else { t.line_dim })
            .fill(if on { t.selected } else { t.bar })
            .focus_ring(2.0, 2.0, t.focus)
            .child(text(mode.label()).font(t.body).color(if on { t.text } else { t.muted }))
            .on_press_tx(move |s: &mut State, tx| s.set_smoothing(mode, tx)));
    }

    row().w_full().h(44.0).px(22.0).gap(16.0).items_center().fill(t.bar)
        .border_sides([0.0, 0.0, 2.0, 0.0], t.bar_line)
        .child(row().gap(11.0).items_center()
            .child(icon(icons::TREE, (11.0, 8.0), 2.0, t.title))
            .child(text("CedarHub").font(t.heading).color(t.text)))
        .child(divider(t.line_dim, 22.0))
        .child(project)
        .child(spacer())
        .child(text("Font smoothing").font(t.body).color(t.muted))
        .child(modes)
}

fn tabs(t: &Theme) -> El {
    let entries: [(&str, &str, (f32, f32), bool); 4] = [
        ("Files", icons::FILE, (11.0, 10.0), true),
        ("Assets", icons::ASSETS, (11.0, 8.0), false),
        ("Blocks", icons::BLOCKS, (11.0, 7.0), false),
        ("Documents", icons::FILE, (11.0, 10.0), false),
    ];
    let mut bar = row().role("tablist").label("Sections").w_full().h(44.0).px(11.0).fill(t.panel)
        .border_sides([0.0, 0.0, 2.0, 0.0], t.line);
    for (name, path, grid, on) in entries {
        let color = if on { t.text } else { t.line_dim };
        // Only Files exists in Stage 1; the other sections are shown disabled.
        bar = bar.child(row().key(format!("tab:{name}")).role("tab").label(name).checked(on).disabled(!on).focusable(on)
            .h(44.0).px(22.0).gap(11.0).items_center()
            .border_sides([0.0, 0.0, if on { 4.0 } else { 0.0 }, 0.0], t.accent_hi)
            .focus_ring(2.0, -4.0, t.focus)
            .child(icon(path, grid, 2.0, color))
            .child(text(name).font(t.body).color(color)));
    }
    bar
}

fn page_header(t: &Theme) -> El {
    let sizes = [2.0, 3.0, 2.0, 4.0, 3.0, 5.0, 3.0, 2.0, 4.0, 6.0, 3.0, 4.0, 2.0, 5.0, 3.0];
    let ridge = row().items_end().a11y_hidden()
        .children(sizes.into_iter().enumerate().map(|(i, k)| icon(icons::TREE, (11.0, 8.0), k, t.ridge[i % 2]).ml(-k)));
    row().w_full().h(66.0).px(26.0).gap(16.0).items_center()
        .child(icon(icons::FOLDER_OUTLINE, (11.0, 8.0), 3.0, t.title))
        .child(text("Project files").font(t.display).color(t.title))
        .child(spacer())
        .child(col().h_full().justify_end().child(ridge))
}

fn tree_row(s: &State, t: &Theme, r: &Row) -> El {
    let selected = s.doc.as_ref().is_some_and(|d| d.rel == r.rel);
    let chevron = match (r.is_dir, r.open) {
        (true, true) => icon(icons::CHEVRON_DOWN, (5.0, 3.0), 2.0, t.muted),
        (true, false) => icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 2.0, t.muted),
        _ => el(),
    };
    let glyph = if r.is_dir {
        layered(&[(icons::FOLDER, t.folder), (icons::FOLDER_SHADE, t.folder_shade)], (11.0, 8.0), 2.0)
    } else {
        icon(icons::FILE, (11.0, 10.0), 2.0, t.text)
    };
    let (rel, is_dir, open) = (r.rel.clone(), r.is_dir, r.open);
    let key_rel = r.rel.clone();
    let mut item = row().key(path_key("tree", &r.rel)).role("treeitem").label(r.name.clone()).focusable(true)
        .w_full().h(33.0).pl(6.0 + r.depth as f32 * 22.0).pr(11.0).gap(8.0).items_center()
        .border(2.0, if selected { t.focus } else { t.focus.alpha(0.0) })
        .fill(if selected { t.selected } else { t.panel })
        .hover_fill(t.selected)
        .focus_ring(2.0, -2.0, t.focus)
        .focus_fill(t.selected)
        .child(el().size(11.0, 10.0).center().child(chevron))
        .child(glyph)
        .child(text(r.name.clone()).font(t.body).color(t.text).truncate())
        .on_press_tx(move |s: &mut State, tx| {
            if is_dir { s.toggle_dir(&rel) } else { s.request(Intent::Open(rel.clone()), tx) }
        });
    if is_dir {
        item = item.expanded(open).on_key(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| match ev.key {
            Key::Right if !open => { s.set_dir_open(&key_rel, true); true }
            Key::Left if open => { s.set_dir_open(&key_rel, false); true }
            _ => false,
        });
    }
    if selected && s.dirty() {
        item = item.child(el().size(8.0, 8.0).fill(t.accent_hi).label("unsaved"));
    }
    item
}

fn tree_panel(s: &State, t: &Theme) -> El {
    let body = if s.root.is_none() {
        col().gap(16.0).py(11.0)
            .child(text("No project folder is open.").font(t.body).color(t.muted))
            .child(row().child(button(t, "choose-root", "Choose folder", true, false)
                .on_press_tx(|s: &mut State, tx| s.request(Intent::ChooseRoot, tx))))
    } else if s.rows.is_empty() {
        col().py(11.0).child(text("This folder is empty.").font(t.body).color(t.muted))
    } else {
        col().key("tree").role("tree").label("Project tree").focus_group().w_full().gap(4.0).padding(4.0)
            .children(s.rows.iter().map(|r| tree_row(s, t, r)))
    };
    let inner = col().w_full().grow(1.0).min_h(0.0).padding(16.0)
        .child(col().w_full().pb(11.0).border_sides([0.0, 0.0, 2.0, 0.0], t.line_dim)
            .child(text("PROJECT TREE").font(t.body).color(t.title)))
        .child(col().key("tree-scroll").w_full().grow(1.0).min_h(0.0).pt(7.0).scroll(ScrollSpec { stick_bottom: false }).child(body));
    col().w(320.0).h_full().child(t.frame(t.line, t.panel, inner))
}

fn editor_panel(s: &State, t: &Theme) -> El {
    let Some(doc) = &s.doc else {
        let hint = if s.root.is_some() { "Select a file in the project tree." } else { "Choose a project folder to start." };
        let inner = col().w_full().grow(1.0).center().child(text(hint).font(t.body).color(t.ink_muted));
        return col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.muted, t.paper, inner));
    };
    let dirty = doc.dirty();
    let status = if dirty {
        row().gap(8.0).items_center()
            .child(el().size(11.0, 11.0).fill(t.accent_hi))
            .child(text("Unsaved").font(t.body).color(t.accent))
    } else {
        row().child(text("Saved").font(t.body).color(t.ink_muted))
    };
    let save = button(t, "save", "Save", true, true).disabled(!dirty).opacity(if dirty { 1.0 } else { 0.45 })
        .on_press(|s: &mut State| { s.save(); });
    let header = row().mx(22.0).h(66.0).gap(16.0).items_center().border_sides([0.0, 0.0, 2.0, 0.0], t.ink)
        .child(icon(icons::FILE, (11.0, 10.0), 2.0, t.ink))
        .child(text(doc.name.clone()).font(t.heading).color(t.ink).truncate())
        .child(divider(t.ink, 22.0))
        .child(status)
        .child(spacer())
        .child(text("Cmd+S").font(t.body).color(t.ink_muted))
        .child(save);
    let field = text_input(&doc.edit, t.body).key("editor").label(doc.name.clone()).color(t.ink)
        .w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(|s: &mut State| match s.doc.as_mut() {
            Some(doc) => &mut doc.edit,
            None => &mut s.scratch,
        })
        // Return in a field without `on_submit` goes to the default button; an editor types a newline.
        .on_submit(|s: &mut State, _| if let Some(doc) = s.doc.as_mut() { doc.edit.insert("\n") });
    let field = if live_preview(&doc.name, &doc.edit) { decorated(field, &doc.edit, t) } else { field };
    let viewport = col().key(path_key("editor-scroll", &doc.rel)).w_full().grow(1.0).min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(col().w_full().padding(22.0).child(field));
    let inner = col().w_full().grow(1.0).min_h(0.0).child(header).child(viewport);
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.muted, t.paper, inner))
}

/// Live preview is on for Markdown files small enough to rescan on every edit.
pub fn live_preview(name: &str, edit: &TextEdit) -> bool {
    markdown::is_markdown(name) && edit.text.len() <= 256 * 1024
}

/// Styles the Markdown source in `field` in place: the text stays the raw source, and
/// headings, markers, emphasis, code, quotes and images are drawn over it.
fn decorated(mut field: El, edit: &TextEdit, t: &Theme) -> El {
    let src = &edit.text;
    let mut spans = Vec::new();
    let mut fills = Vec::new();
    // The line with the caret, as in the design's cursor-line highlight.
    let caret = edit.line_range(edit.line_of_byte(edit.focus));
    if edit.focused && edit.anchor == edit.focus {
        fills.push(LineFill::new(caret.start, caret.end.max(caret.start + 1).min(src.len().max(caret.start))).bg(t.paper_line).radius(0.0));
    }
    for d in markdown::decorate(src) {
        let (a, b) = (d.range.start, d.range.end);
        match d.kind {
            Kind::Heading(1) => spans.push(Span::new(a, b).size(t.display.size)),
            Kind::Heading(2) => spans.push(Span::new(a, b).size(t.heading.size)),
            Kind::Heading(_) => spans.push(Span::new(a, b).color(t.accent)),
            Kind::Marker => spans.push(Span::new(a, b).color(t.ink_muted)),
            Kind::Bullet => {
                field = field.replace_range(a..b, "\u{25A0}");
                spans.push(Span::new(a, b).color(t.accent));
            }
            Kind::Strong => spans.push(Span::new(a, b).color(t.accent)),
            Kind::Emphasis | Kind::Link => spans.push(Span::new(a, b).underline(t.ink)),
            Kind::Code => field = field.span_box(a..b, SpanBox::new().bg(t.paper_line).radius(0.0)),
            Kind::CodeLine => fills.push(LineFill::new(a, b).bg(t.paper_inset).radius(0.0)),
            Kind::Quote => fills.push(LineFill::new(a, b).left_bar(2.0, t.accent)),
            Kind::Image { alt } => {
                let label = format!("[image: {}]", &src[alt]);
                let placeholder = el().w_full().h(110.0).mt(11.0).center().fill(t.paper_inset).border(2.0, t.ink_muted).border_dash(6.0, 6.0)
                    .child(text(label).font(t.body).color(t.ink_muted).truncate());
                field = field.line_widget(b, 132.0, placeholder);
            }
        }
    }
    field.spans(spans).line_fills(fills)
}

fn file_kind(name: &str) -> (String, &'static str) {
    let ext = Path::new(name).extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
    let kind = match ext.as_str() {
        "MD" | "MARKDOWN" => "Markdown",
        "TXT" | "" => "Plain text",
        "JSON" => "JSON",
        "TOML" => "TOML",
        "YAML" | "YML" => "YAML",
        _ => "Text",
    };
    (if ext.is_empty() { "TXT".to_string() } else { ext }, kind)
}

fn status_bar(s: &State, t: &Theme) -> El {
    let sep = || text("|").font(t.body).color(t.line_dim);
    let mut bar = row().key("status").w_full().h(33.0).px(22.0).gap(16.0).items_center().fill(t.bar)
        .border_sides([2.0, 0.0, 0.0, 0.0], t.bar_line);
    if let Some(doc) = &s.doc {
        let (tag, kind) = file_kind(&doc.name);
        bar = bar
            .child(el().px(4.0).py(3.0).border(2.0, t.muted).child(text(tag).font(t.small).color(t.muted)))
            .child(text(kind).font(t.body).color(t.muted))
            .child(sep())
            .child(text("UTF-8").font(t.body).color(t.muted))
            .child(sep())
            .child(text(if doc.crlf { "CRLF" } else { "LF" }).font(t.body).color(t.muted));
        if live_preview(&doc.name, &doc.edit) {
            bar = bar.child(sep()).child(text("Live preview").key("live-preview").font(t.body).color(t.muted));
        }
    }
    match &s.notice {
        Some(Notice::Error(msg)) => {
            bar = bar.child(row().key("notice-error").role("alert").gap(8.0).items_center().shrink()
                .child(el().px(4.0).py(3.0).fill(t.accent_hi).child(text("ERROR").font(t.small).color(t.ink)))
                .child(text(msg.clone()).font(t.body).color(t.text).truncate()));
        }
        Some(Notice::Info(msg)) => bar = bar.child(text(msg.clone()).key("notice-info").font(t.body).color(t.title).truncate()),
        None => {}
    }
    bar = bar.child(spacer());
    if let Some(root) = &s.root {
        bar = bar.child(text(root.path().display().to_string()).font(t.body).color(t.line_dim).truncate_head());
    }
    if let Some(doc) = &s.doc {
        let line = doc.edit.line_of_byte(doc.edit.focus);
        let col = doc.edit.text[doc.edit.line_range(line).start..doc.edit.focus.min(doc.edit.text.len())].chars().count();
        bar = bar.child(text(format!("Ln {}, Col {}", line + 1, col + 1)).key("caret-pos").font(t.body).color(t.muted));
    }
    bar
}

fn prompt_dialog(s: &State, t: &Theme, prompt: &Prompt) -> El {
    let name = s.doc.as_ref().map(|d| d.name.clone()).unwrap_or_default();
    let (title, body, buttons) = match prompt {
        Prompt::Unsaved(_) => (
            "Unsaved changes",
            format!("{name} has unsaved changes."),
            row().gap(16.0)
                .child(button(t, "prompt-cancel", "Cancel", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel()))
                .child(spacer())
                .child(button(t, "prompt-discard", "Discard", false, false).on_press_tx(|s: &mut State, tx| s.prompt_discard(tx)))
                .child(button(t, "prompt-save", "Save", true, false).on_press_tx(|s: &mut State, tx| s.prompt_save(tx))),
        ),
        Prompt::Conflict => (
            "File changed on disk",
            format!("{name} was changed outside CedarHub since it was opened."),
            row().gap(16.0)
                .child(button(t, "prompt-cancel", "Cancel", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel()))
                .child(spacer())
                .child(button(t, "prompt-reload", "Reload", false, false).on_press(|s: &mut State| s.conflict_reload()))
                .child(button(t, "prompt-overwrite", "Overwrite", true, false).on_press(|s: &mut State| s.conflict_overwrite())),
        ),
    };
    let inner = col().w_full().padding(22.0).gap(22.0)
        .child(text(title).font(t.heading).color(t.title))
        .child(text(body).font(t.body).color(t.text))
        .child(buttons.w_full());
    let dialog = col().key("prompt").role("alertdialog").label(title).w(560.0)
        .modal(false, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = Theme::new(cx.env().scale);
    cx.focus_ring(2.0, 2.0, t.focus);
    let body = row().w_full().grow(1.0).min_h(0.0).gap(26.0).pt(4.0).px(26.0).pb(22.0)
        .child(tree_panel(s, &t))
        .child(editor_panel(s, &t));
    let mut root = col().w_full().h_full().fill(t.bg)
        .child(top_bar(s, &t))
        .child(tabs(&t))
        .child(page_header(&t))
        .child(body)
        .child(status_bar(s, &t));
    if let Some(prompt) = &s.prompt {
        root = root.child(prompt_dialog(s, &t, prompt));
    }
    root
}

/// Window-wide shortcuts: Cmd+S saves, Cmd+O chooses the project folder.
pub fn on_key_capture(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.prompt.is_some() || ev.mods.shift || ev.mods.alt {
        return false;
    }
    if ev.is_command('s') {
        s.save();
        true
    } else if ev.is_command('o') {
        s.request(Intent::ChooseRoot, tx);
        true
    } else {
        false
    }
}
