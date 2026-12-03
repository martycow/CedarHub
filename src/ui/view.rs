//! The Files screen: top bar, tabs, project tree, text editor, status bar and prompts.

use std::path::Path;

use rune::{Color, Cursor, Cx, Drag, El, ImageFilter, Key, KeyEvent, LineFill, Phase, ScrollSpec, Span, SpanBox, SurfaceFit, TextEdit, Tx, col, el, row, spacer, text, text_input};

use super::icons::{self, icon, layered};
use super::theme::{Theme, snap_size};
use crate::app::{Asset, Doc, Intent, NameOp, Notice, Prompt, Row, State};
use crate::markdown::{self, Format, Kind};
use crate::settings::{H1_STEPS, H2_STEPS, Limits, SIZE_STEP, Smoothing, TREE_WIDTH};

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

/// A 33 pt square control: a stepper or a toolbar button.
fn small_button(t: &Theme, key: String, label: &str, name: &str) -> El {
    el().key(key).role("button").label(name.to_string()).help(name.to_string()).focusable(true)
        .h(33.0).min_w(33.0).px(8.0).center().border(2.0, t.line_dim).fill(t.bar)
        .hover_fill(t.selected)
        .focus_ring(2.0, 2.0, t.focus)
        .child(text(label.to_string()).font(t.body).color(t.text))
}

/// `inset` is what the macOS window buttons cover at the left of the bar (0 elsewhere).
fn top_bar(s: &State, t: &Theme, inset: f32) -> El {
    let project = s.root.as_ref().map(|r| r.name()).unwrap_or_else(|| "Choose folder".to_string());
    let project = row().key("project").role("button").label(format!("Project folder: {project}")).focusable(true)
        .help("Choose project folder (Cmd+O)")
        .h(33.0).px(11.0).gap(22.0).items_center().border(2.0, t.muted).fill(t.bg)
        .focus_ring(2.0, 2.0, t.focus)
        .child(text(project).font(t.body).color(t.text))
        .child(icon(icons::CHEVRON_DOWN, (5.0, 3.0), 2.0, t.text))
        .on_press_tx(|s: &mut State, tx| s.request(Intent::ChooseRoot, tx));
    let settings = el().key("settings").role("button").label("Settings").focusable(true)
        .h(33.0).px(11.0).center().border(2.0, t.line_dim).fill(t.bar).hover_fill(t.selected)
        .focus_ring(2.0, 2.0, t.focus)
        .child(text("Settings").font(t.body).color(t.text))
        .on_press(|s: &mut State| s.settings_open = true);

    // The logo starts after the window buttons, so they never cover it.
    row().key("top-bar").w_full().h(44.0).pl((inset + 16.0).max(22.0)).pr(22.0).gap(16.0).items_center().fill(t.bar)
        .border_sides([0.0, 0.0, 2.0, 0.0], t.bar_line)
        .window_drag()
        .child(row().key("logo").gap(11.0).items_center()
            .child(el().key("logo-icon").child(icon(icons::TREE, (11.0, 8.0), 2.0, t.title)))
            .child(text("CedarHub").font(t.heading).color(t.text)))
        .child(divider(t.line_dim, 22.0))
        .child(project)
        .child(spacer())
        .child(settings)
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
    // The open file has the bright frame; the row the tree commands act on a dim one.
    let open_here = s.open_rel() == Some(r.rel.as_path());
    let selected = open_here || s.selected.as_deref() == Some(r.rel.as_path());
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
    let glyph = if !r.is_dir && crate::app::is_image(&r.name) { icon(icons::ASSETS, (11.0, 8.0), 2.0, t.text) } else { glyph };
    let mut item = row().key(path_key("tree", &r.rel)).role("treeitem").label(r.name.clone()).focusable(true)
        .w_full().h(33.0).pl(6.0 + r.depth as f32 * 22.0).pr(11.0).gap(8.0).items_center()
        .border(2.0, if open_here { t.focus } else if selected { t.line_dim } else { t.focus.alpha(0.0) })
        .fill(if selected { t.selected } else { t.panel })
        .hover_fill(t.selected)
        .focus_ring(2.0, -2.0, t.focus)
        .focus_fill(t.selected)
        .child(el().size(11.0, 10.0).center().child(chevron))
        .child(glyph)
        .child(text(r.name.clone()).font(t.body).color(t.text).truncate())
        .on_press_tx(move |s: &mut State, tx| {
            s.selected = Some(rel.clone());
            if is_dir { s.toggle_dir(&rel) } else { s.request(Intent::Open(rel.clone()), tx) }
        })
        .on_key(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| match ev.key {
            Key::Right if is_dir && !open => { s.set_dir_open(&key_rel, true); true }
            Key::Left if is_dir && open => { s.set_dir_open(&key_rel, false); true }
            // Cmd+Backspace asks to delete the focused row, as in Finder.
            Key::Backspace if ev.mods.cmd => {
                s.selected = Some(key_rel.clone());
                s.ask_delete();
                true
            }
            _ => false,
        });
    if is_dir {
        item = item.expanded(open);
    }
    if open_here && s.dirty() {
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
    let tool = |key: &str, name: &str, on: bool, content: El| {
        row().key(key.to_string()).role("button").label(name.to_string()).help(name.to_string()).focusable(true)
            .disabled(!on).opacity(if on { 1.0 } else { 0.45 })
            .h(33.0).min_w(33.0).px(6.0).gap(2.0).center().border(2.0, t.line_dim).fill(t.bar).hover_fill(t.selected)
            .focus_ring(2.0, 2.0, t.focus)
            .child(content)
    };
    let (has_root, picked) = (s.root.is_some(), s.selected.is_some());
    let tools = row().key("tree-tools").role("toolbar").label("Project tree commands").focus_group().gap(4.0).pt(8.0)
        .child(tool("tree-new-file", "New file (Cmd+N)", has_root, row().gap(2.0).items_start()
            .child(icon(icons::FILE, (11.0, 10.0), 2.0, t.text)).child(icon(icons::PLUS, (5.0, 5.0), 2.0, t.title)))
            .on_press(|s: &mut State| s.ask_new_file()))
        .child(tool("tree-new-dir", "New folder", has_root, row().gap(2.0).items_start()
            .child(icon(icons::FOLDER_OUTLINE, (11.0, 8.0), 2.0, t.text)).child(icon(icons::PLUS, (5.0, 5.0), 2.0, t.title)))
            .on_press(|s: &mut State| s.ask_new_dir()))
        .child(tool("tree-rename", "Rename", picked, icon(icons::PENCIL, (7.0, 7.0), 2.0, t.text))
            .on_press(|s: &mut State| s.ask_rename()))
        .child(tool("tree-delete", "Delete (Cmd+Backspace)", picked, icon(icons::TRASH, (7.0, 8.0), 2.0, t.text))
            .on_press(|s: &mut State| s.ask_delete()));
    let inner = col().w_full().grow(1.0).min_h(0.0).padding(16.0)
        .child(col().w_full().pb(11.0).border_sides([0.0, 0.0, 2.0, 0.0], t.line_dim)
            .child(text("PROJECT TREE").font(t.body).color(t.title))
            .child(tools))
        .child(col().key("tree-scroll").w_full().grow(1.0).min_h(0.0).pt(7.0).scroll(ScrollSpec { stick_bottom: false }).child(body));
    col().key("tree-panel").w(s.settings.tree_width as f32).h_full().child(t.frame(t.line, t.panel, inner))
}

/// The grip between the tree and the editor: drag it, or focus it and press Left / Right.
fn tree_handle(t: &Theme) -> El {
    const KEY_STEP: f32 = 22.0;
    el().key("tree-resize").role("separator").label("Resize project tree").help("Drag to resize the project tree").focusable(true)
        .w(26.0).h_full().center().cursor(Cursor::ResizeColumn)
        .focus_ring(2.0, -6.0, t.focus)
        .child(col().gap(4.0).a11y_hidden().children((0..3).map(|_| el().size(4.0, 4.0).fill(t.line_dim))))
        .on_drag(|s: &mut State, d: &mut Drag, _: &mut Tx| match d.phase {
            Phase::Down => d.data = s.settings.tree_width as f32,
            Phase::Move => s.set_tree_width(d.data + d.dx),
            Phase::Up => {
                if d.cancelled() {
                    s.set_tree_width(d.data);
                }
                s.commit_tree_width();
            }
        })
        .on_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let delta = match ev.key {
                Key::Left => -KEY_STEP,
                Key::Right => KEY_STEP,
                _ => return false,
            };
            s.set_tree_width(s.settings.tree_width as f32 + delta);
            s.commit_tree_width();
            true
        })
}

/// The image viewer: the picture fitted into the panel, with its size in the header.
fn asset_panel(a: &Asset, t: &Theme) -> El {
    let kb = (a.bytes as f32 / 1024.0).ceil();
    let header = row().mx(22.0).h(66.0).gap(16.0).items_center().border_sides([0.0, 0.0, 2.0, 0.0], t.ink)
        .child(icon(icons::ASSETS, (11.0, 8.0), 2.0, t.ink))
        .child(text(a.name.clone()).font(t.heading).color(t.ink).truncate())
        .child(divider(t.ink, 22.0))
        .child(text(format!("{} x {} px", a.size[0], a.size[1])).key("asset-size").font(t.body).color(t.ink_muted))
        .child(spacer())
        .child(text(format!("{kb} KB")).font(t.body).color(t.ink_muted));
    // Small pictures are pixel art: scale them up without blur.
    let filter = if a.size[0].max(a.size[1]) <= 256 { ImageFilter::Nearest } else { ImageFilter::Linear };
    let picture = el().key("asset-image").role("img").label(a.name.clone()).w_full().grow(1.0).min_h(0.0)
        .pixels_fit(a.image.pixels(), SurfaceFit::Fit).image_filter(filter);
    let inner = col().w_full().grow(1.0).min_h(0.0).child(header)
        .child(col().w_full().grow(1.0).min_h(0.0).padding(22.0).child(picture));
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.muted, t.paper, inner))
}

fn editor_panel(s: &State, t: &Theme) -> El {
    if let Some(asset) = &s.asset {
        return asset_panel(asset, t);
    }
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
        .child(history_buttons(s, t))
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
    let field = if live_preview(&doc.name, &doc.edit) { decorated(field, doc, t, s) } else { field };
    let tools = s.can_format();
    // Room under the last line, so the floating toolbar never hides it.
    let viewport = col().key(path_key("editor-scroll", &doc.rel)).w_full().grow(1.0).min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(col().w_full().padding(22.0).pb(if tools { 88.0 } else { 22.0 }).child(field));
    let mut inner = col().w_full().grow(1.0).min_h(0.0).child(header).child(viewport);
    if tools {
        inner = inner.child(row().pin(Some(0.0), None, Some(0.0), Some(18.0)).justify_center().child(format_bar(t)));
    }
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.muted, t.paper, inner))
}

/// Undo and Redo for the open document, in the editor header. A press keeps the editor focused.
fn history_buttons(s: &State, t: &Theme) -> El {
    let (undo, redo) = s.history();
    let one = |key: &str, label: &str, name: &str, on: bool| {
        el().key(key.to_string()).role("button").label(name.to_string()).help(name.to_string()).focusable(true).keyboard_focus_only()
            .disabled(!on).opacity(if on { 1.0 } else { 0.45 })
            .h(38.0).px(11.0).center().border(2.0, t.ink)
            .focus_ring(2.0, 2.0, t.focus)
            .child(text(label.to_string()).font(t.body).color(t.ink))
    };
    row().gap(4.0).preserve_focus_on_press(true)
        .child(one("undo", "Undo", "Undo (Cmd+Z)", undo > 0).on_press(|s: &mut State| s.undo()))
        .child(one("redo", "Redo", "Redo (Cmd+Shift+Z)", redo > 0).on_press(|s: &mut State| s.redo()))
}

/// The floating formatting toolbar of a Markdown document. A press keeps the editor focused,
/// so the command applies to the selection and typing goes on.
fn format_bar(t: &Theme) -> El {
    let mut bar = row().key("format-bar").role("toolbar").label("Formatting").focus_group()
        .padding(4.0).gap(4.0).items_center().fill(t.bar).border(2.0, t.ink)
        .preserve_focus_on_press(true);
    for f in Format::ALL {
        let label = match f {
            Format::H1 => "H1",
            Format::H2 => "H2",
            Format::Bold => "B",
            Format::Italic => "I",
            Format::Code => "<>",
            Format::Bullet => "\u{25A0}",
            Format::Quote => ">",
            Format::Link => "[]",
        };
        if matches!(f, Format::Bold | Format::Bullet) {
            bar = bar.child(divider(t.line_dim, 22.0));
        }
        bar = bar.child(small_button(t, format!("format:{}", f.id()), label, f.name()).keyboard_focus_only()
            .on_press(move |s: &mut State| s.format(f)));
    }
    bar
}

/// Live preview is on for Markdown files small enough to rescan on every edit.
pub fn live_preview(name: &str, edit: &TextEdit) -> bool {
    markdown::is_markdown(name) && edit.text.len() <= 256 * 1024
}

/// Styles the Markdown source in `field` in place: the text stays the raw source, and
/// headings, markers, emphasis, code, quotes and images are drawn over it.
fn decorated(mut field: El, doc: &Doc, t: &Theme, s: &State) -> El {
    let (edit, settings) = (&doc.edit, &s.settings);
    let src = &edit.text;
    let mut spans = Vec::new();
    let mut fills = Vec::new();
    // The line with the caret, as in the design's cursor-line highlight.
    let caret = edit.line_range(edit.line_of_byte(edit.focus));
    if edit.focused && edit.anchor == edit.focus {
        fills.push(LineFill::new(caret.start, caret.end.max(caret.start + 1).min(src.len().max(caret.start))).bg(t.paper_line).radius(0.0));
    }
    let h1 = snap_size(settings.h1_steps as f32 * SIZE_STEP, t.scale);
    let h2 = snap_size(settings.h2_steps as f32 * SIZE_STEP, t.scale);
    for d in markdown::decorate(src) {
        let (a, b) = (d.range.start, d.range.end);
        match d.kind {
            Kind::Heading(1) => spans.push(Span::new(a, b).size(h1)),
            Kind::Heading(2) => spans.push(Span::new(a, b).size(h2)),
            Kind::Heading(_) => spans.push(Span::new(a, b).color(t.accent)),
            // A marker made of `#` only is a heading's: `#` and `##` grow with their heading.
            Kind::Marker => match (b - a, src[a..b].bytes().all(|c| c == b'#')) {
                (1, true) => spans.push(Span::new(a, b).size(h1).color(t.ink_muted)),
                (2, true) => spans.push(Span::new(a, b).size(h2).color(t.ink_muted)),
                _ => spans.push(Span::new(a, b).color(t.ink_muted)),
            },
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
                // `![alt](target)`: the target follows the alt text and `](`.
                let target = src[alt.end + 2..b].trim_end().trim_end_matches(')');
                let target = target.split_once(" \"").map_or(target, |(path, _title)| path);
                if let Some(image) = s.inline_image(&doc.rel, target)
                    && let Some([w, h]) = image.size().filter(|[w, h]| *w > 0 && *h > 0)
                {
                    // At most 594 x 330 pt, keeping the shape; small pixel art is not blurred.
                    let k = (594.0 / w as f32).min(330.0 / h as f32).min(if w.max(h) <= 256 { 4.0 } else { 1.0 });
                    let (dw, dh) = ((w as f32 * k).round(), (h as f32 * k).round());
                    let filter = if w.max(h) <= 256 { ImageFilter::Nearest } else { ImageFilter::Linear };
                    // The line widget is as wide as the text column; the picture keeps its own size in it.
                    let picture = el().role("img").label(src[alt].to_string()).size(dw, dh)
                        .pixels(image.pixels()).image_filter(filter);
                    field = field.line_widget(b, dh + 22.0, row().w_full().h(dh + 22.0).pt(11.0).items_start().child(picture));
                } else {
                    let label = format!("[image: {}]", &src[alt]);
                    let placeholder = el().w_full().h(110.0).mt(11.0).center().fill(t.paper_inset).border(2.0, t.ink_muted).border_dash(6.0, 6.0)
                        .child(text(label).font(t.body).color(t.ink_muted).truncate());
                    field = field.line_widget(b, 132.0, placeholder);
                }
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
    if let Some(asset) = &s.asset {
        let (tag, _) = file_kind(&asset.name);
        bar = bar
            .child(el().px(4.0).py(3.0).border(2.0, t.muted).child(text(tag).font(t.small).color(t.muted)))
            .child(text("Image").font(t.body).color(t.muted));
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

/// The dialog that asks for the name of a new or renamed entry.
fn name_dialog(s: &State, t: &Theme, op: &NameOp) -> El {
    let place = |dir: &std::path::Path| if dir.as_os_str().is_empty() { "the project folder".to_string() } else { dir.display().to_string() };
    let (title, body, action) = match op {
        NameOp::NewFile(dir) => ("New file", format!("Create a file in {}.", place(dir)), "Create"),
        NameOp::NewDir(dir) => ("New folder", format!("Create a folder in {}.", place(dir)), "Create"),
        NameOp::Rename(rel) => ("Rename", format!("New name for {}.", rel.display()), "Rename"),
    };
    let field = text_input(&s.name_edit, t.body).key("name-input").label("Name").color(t.ink).autofocus()
        .w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(|s: &mut State| &mut s.name_edit)
        .on_submit(|s: &mut State, tx| s.name_submit(tx));
    let mut inner = col().w_full().padding(22.0).gap(22.0)
        .child(text(title).font(t.heading).color(t.title))
        .child(text(body).font(t.body).color(t.text))
        .child(el().w_full().px(11.0).py(8.0).fill(t.paper).border(2.0, t.muted).child(field));
    if let Some(why) = &s.name_error {
        inner = inner.child(text(why.clone()).key("name-error").role("alert").font(t.body).color(t.accent_hi));
    }
    let inner = inner.child(row().w_full().gap(16.0)
        .child(button(t, "prompt-cancel", "Cancel", false, false).on_press(|s: &mut State| s.prompt_cancel()))
        .child(spacer())
        .child(button(t, "name-ok", action, true, false).on_press_tx(|s: &mut State, tx| s.name_submit(tx))));
    let dialog = col().key("prompt").role("dialog").label(title).w(560.0)
        .modal(false, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

fn prompt_dialog(s: &State, t: &Theme, prompt: &Prompt) -> El {
    if let Prompt::Name(op) = prompt {
        return name_dialog(s, t, op);
    }
    let name = s.doc.as_ref().map(|d| d.name.clone()).unwrap_or_default();
    let (title, body, buttons) = match prompt {
        Prompt::Name(_) => unreachable!("handled above"),
        Prompt::Delete(rel) => {
            let is_dir = s.rows.iter().any(|r| &r.rel == rel && r.is_dir);
            let how = if s.delete == crate::workspace::Delete::Trash { "It moves to the Trash." } else { "This cannot be undone." };
            let mut body = format!("Delete {}{}? {how}", rel.display(), if is_dir { " and everything in it" } else { "" });
            if s.delete_drops_edits(rel) {
                body.push_str(" Unsaved changes in the open document will be lost.");
            }
            (
                "Delete",
                body,
                row().gap(16.0)
                    .child(button(t, "prompt-cancel", "Cancel", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel()))
                    .child(spacer())
                    .child(button(t, "prompt-delete", "Delete", true, false).on_press(|s: &mut State| s.delete_confirm())),
            )
        }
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

fn stepper(t: &Theme, id: &str, label: &str, steps: u16, limits: Limits, level: u8) -> El {
    let side = |key: String, sign: &str, name: String, on: bool, delta: i32| {
        small_button(t, key, sign, &name).disabled(!on).opacity(if on { 1.0 } else { 0.45 })
            .on_press(move |s: &mut State| s.step_heading(level, delta))
    };
    row().w_full().gap(11.0).items_center()
        .child(text(label.to_string()).font(t.body).color(t.text))
        .child(spacer())
        .child(side(format!("{id}-dec"), "-", format!("Smaller {label}"), steps > limits.min, -1))
        .child(el().w(99.0).center().child(text(format!("{} pt", steps as f32 * SIZE_STEP)).key(format!("{id}-size")).font(t.body).color(t.title)))
        .child(side(format!("{id}-inc"), "+", format!("Larger {label}"), steps < limits.max, 1))
}

fn settings_dialog(s: &State, t: &Theme) -> El {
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
    let inner = col().w_full().padding(22.0).gap(22.0)
        .child(text("Settings").font(t.heading).color(t.title))
        .child(row().w_full().gap(11.0).items_center()
            .child(text("Font smoothing").font(t.body).color(t.text))
            .child(spacer())
            .child(modes))
        .child(stepper(t, "h1", "Heading 1 size", s.settings.h1_steps, H1_STEPS, 1))
        .child(stepper(t, "h2", "Heading 2 size", s.settings.h2_steps, H2_STEPS, 2))
        .child(text(format!("Project tree width: {} pt ({} to {}). Drag its grip.", s.settings.tree_width, TREE_WIDTH.min, TREE_WIDTH.max))
            .font(t.body).color(t.muted))
        .child(row().w_full().child(spacer())
            .child(button(t, "settings-close", "Close", true, false).autofocus().on_press(|s: &mut State| s.settings_open = false)));
    let dialog = col().key("settings-dialog").role("dialog").label("Settings").w(640.0)
        .modal(true, |s: &mut State| s.settings_open = false)
        .child(t.frame_fit(t.line, t.panel, inner));
    el().key("settings-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = Theme::new(cx.env().scale);
    cx.focus_ring(2.0, 2.0, t.focus);
    let inset = cx.titlebar_inset();
    let body = row().w_full().grow(1.0).min_h(0.0).pt(4.0).px(26.0).pb(22.0)
        .child(tree_panel(s, &t))
        .child(tree_handle(&t))
        .child(editor_panel(s, &t));
    let mut root = col().w_full().h_full().fill(t.bg)
        .child(top_bar(s, &t, inset))
        .child(tabs(&t))
        .child(page_header(&t))
        .child(body)
        .child(status_bar(s, &t));
    if let Some(prompt) = &s.prompt {
        root = root.child(prompt_dialog(s, &t, prompt));
    } else if s.settings_open {
        root = root.child(settings_dialog(s, &t));
    }
    root
}

/// Window-wide shortcuts: Cmd+S saves, Cmd+O chooses the project folder, and Cmd+B / Cmd+I
/// make the selection of a Markdown document bold / italic, Cmd+Z / Cmd+Shift+Z undo / redo.
pub fn on_key_capture(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.prompt.is_some() || ev.mods.alt {
        return false;
    }
    // Undo and redo reach the document even when the focus is on the tree or a button.
    if ev.is_command('z') && s.doc.is_some() && !s.settings_open {
        if ev.mods.shift { s.redo() } else { s.undo() }
        return true;
    }
    if ev.mods.shift {
        return false;
    }
    if ev.is_command('s') {
        s.save();
        true
    } else if ev.is_command('n') && !s.settings_open {
        s.ask_new_file();
        true
    } else if ev.is_command('o') {
        s.request(Intent::ChooseRoot, tx);
        true
    } else if s.can_format() && !s.settings_open && (ev.is_command('b') || ev.is_command('i')) {
        s.format(if ev.is_command('b') { Format::Bold } else { Format::Italic });
        true
    } else {
        false
    }
}
