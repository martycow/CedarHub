//! The Files screen: top bar, tabs, project tree, text editor, status bar and prompts.

use std::path::Path;

use rune_kit::{ScrollBar, ScrollBarStyle};
use rune::{Color, Cursor, Cx, Drag, El, PayloadHover, PayloadHoverPhase, ImageFilter, Key, KeyEvent, LineFill, Phase, ScrollSpec, Span, SpanBox, SurfaceFit, TextEdit, Tx, col, el, row, spacer, text, text_input};

use super::icons::{self, icon, layered};
use super::kit::*;
use super::shell::{self, page_head};
use super::theme::{Cut, Theme, snap_size};
use crate::app::{MediaDrag, Intent, Notice, Prompt, Row, State, Tab};
use crate::store::Kind;
use crate::markdown::{self, Format, Kind as Mark};
use crate::settings::SIZE_STEP;

/// An element key for a project path: path separators would read as key nesting.
pub fn path_key(prefix: &str, rel: &Path) -> String {
    format!("{prefix}:{}", rel.to_string_lossy().replace(['/', '\\'], "|"))
}

/// Remembers where the pointer is during a drag, for the ghost.
pub(super) fn track(s: &mut State, hover: &PayloadHover) {
    if let Some(p) = hover.point() {
        s.drag_at = Some([p.window_x, p.window_y]);
    }
}

/// The mark on the Unity project folder: it is the game itself, and CedarHub only reads it.
pub(super) fn game_badge(t: &Theme, rel: &std::path::Path) -> El {
    el().key(path_key("game-badge", rel)).label("The Unity project of the game: read only").help("The Unity project of the game. CedarHub only reads it.")
        .h(20.0).px(6.0).center().cut(t.violet.alpha(0.14), t.violet.alpha(0.6))
        .child(text("Read only").font(t.small).color(t.violet))
}

/// The context menu of a project tree row, at the point it was asked for and inside the window.
fn tree_menu(s: &State, t: &Theme, window: (f32, f32)) -> El {
    use crate::app::TreeCmd;
    let Some((rel, [x, y])) = &s.tree_menu else { return el() };
    let is_dir = s.rows.iter().any(|r| &r.rel == rel && r.is_dir);
    let locked = s.locked(rel);
    let mut items: Vec<(&str, &str, TreeCmd, bool)> = vec![("open", if is_dir { "Open / close" } else { "Open" }, TreeCmd::Open, true)];
    items.push(("rename", "Rename...", TreeCmd::Rename, !locked));
    if !is_dir {
        items.push(("move", "Move to...", TreeCmd::MoveTo, !locked));
    }
    items.push(("delete", "Delete...", TreeCmd::Delete, !locked));
    items.push(("new-file", "New file here...", TreeCmd::NewFile, !locked));
    items.push(("new-folder", "New folder here...", TreeCmd::NewDir, !locked));
    let (w, h) = (242.0, items.len() as f32 * 32.0 + 12.0);
    let (left, top) = (x.min(window.0 - w - 8.0).max(8.0), y.min(window.1 - h - 8.0).max(8.0));
    let mut menu = col().key("tree-menu").role("menu").label(format!("Commands for {}", rel.display())).w(w).padding(5.0)
        .pin(Some(left), Some(top), None, None).cut(t.bar, t.line).focus_group()
        .modal(true, |s: &mut State| s.tree_menu = None);
    for (i, (id, label, cmd, on)) in items.into_iter().enumerate() {
        let mut item = row().key(format!("tree-menu:{id}")).role("menuitem").label(label.to_string()).focusable(on)
            .w_full().h(32.0).px(10.0).items_center().hover_fill(if on { t.selected } else { t.bar }).focus_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .opacity(if on { 1.0 } else { 0.45 })
            .child(text(label.to_string()).font(t.body).color(if cmd == TreeCmd::Delete { t.danger } else { t.text }))
            .on_press_tx(move |s: &mut State, tx| if on { s.tree_menu_run(cmd, tx) });
        if i == 0 {
            item = item.autofocus();
        }
        menu = menu.child(item);
    }
    menu
}

fn tree_row(s: &State, t: &Theme, r: &Row) -> El {
    // The open file has the bright frame; the row the tree commands act on a dim one.
    let open_here = s.open_rel() == Some(r.rel.as_path());
    let selected = open_here || s.selected.as_deref() == Some(r.rel.as_path());
    let chevron = match (r.is_dir, r.open) {
        (true, true) => icon(icons::CHEVRON_DOWN, (5.0, 3.0), 1.5, t.muted),
        (true, false) => icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 1.5, t.muted),
        _ => el(),
    };
    let glyph = if r.is_dir {
        layered(&[(icons::FOLDER, t.folder), (icons::FOLDER_SHADE, t.folder_shade)], (11.0, 8.0), 1.5)
    } else {
        icon(icons::FILE, (11.0, 10.0), 1.5, t.muted)
    };
    let (rel, is_dir, open) = (r.rel.clone(), r.is_dir, r.open);
    let key_rel = r.rel.clone();
    let menu_rel = r.rel.clone();
    // A file being dragged over this folder row.
    let target = is_dir && s.tree_drop.as_deref() == Some(r.rel.as_path());
    let glyph = if !r.is_dir && crate::app::is_image(&r.name) { icon(icons::ASSETS, (11.0, 8.0), 1.5, t.text) } else { glyph };
    // The folders every project has stand out: an icon of their own, a tint and a stronger name.
    let standard = r.is_dir && s.required(&r.rel);
    let glyph = if standard {
        el().key(path_key("tree-required", &r.rel)).label("Every project has this folder")
            .help("Every project has this folder: it cannot be renamed or deleted. What is inside can.")
            .child(crate::ui::sprites::sprite(crate::ui::sprites::folder(&r.rel), 20.0, t.scale))
    } else { glyph };
    let mut item = row().key(path_key("tree", &r.rel)).role("treeitem").label(r.name.clone()).focusable(true)
        .w_full().h(32.0).pl(6.0 + r.depth as f32 * 18.0).pr(8.0).gap(8.0).items_center()
        .border_sides(if target { [1.0; 4] } else { [0.0, 0.0, 0.0, 3.0] }, if target || open_here { t.accent } else { t.accent.alpha(0.0) })
        .fill(if selected || target { t.selected } else if standard { t.panel.mix(t.violet, 0.03) } else { t.panel })
        .hover_fill(t.selected)
        .focus_ring(2.0, -2.0, t.focus)
        .focus_fill(t.selected)
        .on_secondary_press(move |s: &mut State, p, _| s.open_tree_menu(&menu_rel, p.x, p.y))
        .child(el().size(11.0, 10.0).center().child(chevron))
        .child(glyph)
        .child(el().shrink().min_w(0.0).opacity(if r.unsupported { 0.45 } else { 1.0 })
            .child(text(r.name.clone()).font(if standard { t.strong } else { t.body }).color(if s.game_dirs.contains(&r.rel) { t.accent_hi } else { t.text }).truncate()))
        .children(s.game_dirs.contains(&r.rel).then(|| game_badge(t, &r.rel)))
        // A format CedarHub cannot show: the name is faint and the row says so.
        .children(r.unsupported.then(|| el().key(path_key("tree-unsupported", &r.rel)).label("No preview for this format").help("CedarHub cannot show this format")
            .px(4.0).h(18.0).center().border(1.0, t.line_dim).child(text("?").font(t.small).color(t.muted))))
        .on_press_tx(move |s: &mut State, tx| {
            s.selected = Some(rel.clone());
            if is_dir {
                s.toggle_dir(&rel);
            } else {
                s.request(Intent::Open(rel.clone()), tx)
            }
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
        // A file dragged from the tree (or a gallery tile) drops into this folder.
        let (hover, leave, drop) = (r.rel.clone(), r.rel.clone(), r.rel.clone());
        item = item.expanded(open)
            .on_payload_hover(move |s: &mut State, h: &PayloadHover, _| match h.phase() {
                PayloadHoverPhase::Leave => if s.tree_drop.as_ref() == Some(&leave) { s.tree_drop = None },
                _ => {
                    track(s, h);
                    s.tree_drop = Some(hover.clone());
                }
            })
            .on_payload_drop_as(move |s: &mut State, file: &MediaDrag, _, _| s.move_media(&file.0, &drop));
    } else if !s.locked(&r.rel) {
        let (lift, lift_name) = (r.rel.clone(), r.name.clone());
        item = item.drag_payload(MediaDrag(r.rel.clone())).drag_preview_label(r.name.clone())
            .on_payload_drag_start(move |s: &mut State, _, _| s.lift(&lift_name, Some(&lift)))
            .on_payload_drag_end(|s: &mut State, _, _| {
                s.tree_drop = None;
                s.drop_ghost();
            });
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
            .child(row().child(button(t, "new-root", "New project", false, false)
                .on_press_tx(|s: &mut State, tx| s.request(Intent::NewProject, tx))))
    } else if s.rows.is_empty() {
        col().py(11.0).child(text("This folder is empty.").font(t.body).color(t.muted))
    } else {
        col().key("tree").role("tree").label("Project tree").focus_group().w_full().gap(1.0)
            .children(s.rows.iter().map(|r| tree_row(s, t, r)))
    };
    let has_root = s.root.is_some();
    let art = |shape: El| row().gap(2.0).items_start().child(shape).child(icon(icons::PLUS, (5.0, 5.0), 1.5, t.accent_hi));
    let find = text_input(&s.file_find, t.body).key("file-find").label("Find a file").color(t.ink).placeholder("Find file...", t.ink_muted)
        .single_line().w_full().caret(t.accent_hi, t.focus.alpha(0.45)).on_edit(|s: &mut State| &mut s.file_find);
    let find = in_box(t, row().w_full().gap(8.0).items_center().child(icon(icons::SEARCH, (8.0, 8.0), 1.5, t.muted)).child(el().grow(1.0).min_w(0.0).child(find)))
        // The list of every file is read when the field is entered.
        .on_focus_within_change(|s: &mut State, within, _| if within { s.refresh_links() });
    let tools = row().key("tree-tools").role("toolbar").label("Project tree commands").focus_group().gap(6.0)
        .child(icon_button(t, "tree-new-file", "New file (Cmd+N)", art(icon(icons::FILE, (11.0, 10.0), 1.5, t.text)), false).disabled(!has_root).on_press(|s: &mut State| s.ask_new_file()))
        .child(icon_button(t, "tree-new-dir", "New folder", art(icon(icons::FOLDER_OUTLINE, (11.0, 8.0), 1.5, t.folder)), false).disabled(!has_root).on_press(|s: &mut State| s.ask_new_dir()))
        .child(more_button(s, t, "tree-more", "More: rename, delete, fold all, hide what cannot be shown", false));
    let finding = !s.file_find.text.trim().is_empty() && has_root;
    let body = if finding { found_files(s, t) } else { body };
    let inner = col().w_full().grow(1.0).min_h(0.0)
        .child(col().w_full().px(10.0).pt(10.0).pb(8.0).gap(8.0).border_sides([0.0, 0.0, 1.0, 0.0], t.line_dim)
            .child(tools).child(find))
        .child(col().key("tree-scroll").w_full().grow(1.0).min_h(0.0).py(6.0).scroll(ScrollSpec { stick_bottom: false }).child(el().w_full().px(8.0).child(body)).scroll_bar_styled(bars(t, false)));
    col().key("tree-panel").w(s.settings.tree_width as f32).h_full().child(t.frame(t.line_dim, t.panel, inner))
}

/// The files "Find file" found: the name, and the folder it stands in.
fn found_files(s: &State, t: &Theme) -> El {
    let found = s.found_files();
    let mut list = col().key("found-files").role("list").label("Files found").w_full().gap(2.0);
    if found.is_empty() {
        return list.child(text("No file goes by that.").font(t.body).color(t.muted));
    }
    for rel in found {
        let name = rel.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let place = rel.parent().map(crate::workspace::slashed).unwrap_or_default();
        let here = s.open_rel() == Some(rel.as_path());
        let go = rel.clone();
        list = list.child(col().key(path_key("found", &rel)).role("button").label(name.clone()).focusable(true).w_full().px(8.0).py(5.0)
            .fill(if here { t.selected } else { t.panel }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(text(name).font(t.body).color(t.text).truncate())
            .children((!place.is_empty()).then(|| text(place).font(t.small).color(t.muted).truncate_head()))
            .on_press_tx(move |s: &mut State, tx| s.request(Intent::Open(go.clone()), tx)));
    }
    list
}

/// The rarely used commands of the tree.
fn tree_more_menu(s: &State, t: &Theme) -> El {
    let picked = s.selected.as_ref().is_some_and(|rel| !s.locked(rel));
    menu(t, "tree-more", "Project tree", rune::Align::Start, vec![
        Item::head("What is picked"),
        Item::new("tree-rename", "Rename...", |s, _| s.ask_rename()).on(picked),
        Item::new("tree-delete", "Delete...", |s, _| s.ask_delete()).on(picked).danger(),
        Item::head("The tree"),
        Item::new("tree-collapse", "Fold every folder", |s, _| s.collapse_tree()).on(s.rows.iter().any(|r| r.open)),
        Item::new("tree-filter", "Hide what cannot be shown", |s, _| s.toggle_unsupported()).mark(s.settings.hide_unsupported),
    ])
}

/// The grip between the tree and the editor: drag it, or focus it and press Left / Right.
fn tree_handle(t: &Theme) -> El {
    const KEY_STEP: f32 = 22.0;
    el().key("tree-resize").role("separator").label("Resize project tree").help("Drag to resize the project tree").focusable(true)
        .w(14.0).h_full().center().cursor(Cursor::ResizeColumn)
        .focus_ring(2.0, -2.0, t.focus)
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

/// An editor field as the Wrap setting says: wrapped at its width, or with lines running on.
pub(super) fn unwrapped(s: &State, field: El) -> El {
    if s.settings.text_wrap { field } else { field.nowrap() }
}

/// The scroll viewport of an editor, with its scroll bars: down only while lines wrap, both
/// ways when they run on.
pub(super) fn scroll_text(s: &State, t: &Theme, viewport: El) -> El {
    let viewport = viewport.scroll(ScrollSpec { stick_bottom: false });
    if s.settings.text_wrap {
        viewport.scroll_bar_styled(bars(t, true))
    } else {
        viewport.scroll_xy().scroll_bars_xy_styled(bars(t, true), bars(t, true).horizontal())
    }
}

/// The look of every scroll bar: a thin thumb over the edge of its viewport, shown whenever
/// the content does not fit, brighter under the pointer. `on_paper` picks ink or panel colours.
pub(super) fn bars(t: &Theme, on_paper: bool) -> ScrollBarStyle {
    let (thumb, hover) = if on_paper && !t.dark_paper { (t.ink_muted, t.accent) } else { (t.line_dim, t.muted) };
    ScrollBarStyle::native(thumb, hover).inside().always_visible().webkit_parts(10.0, 2.0, 4.0).min_thumb(33.0)
}

/// Live preview is on for Markdown files small enough to rescan on every edit.
pub fn live_preview(name: &str, edit: &TextEdit) -> bool {
    markdown::is_markdown(name) && edit.text.len() <= 256 * 1024
}

/// Styles the Markdown source in `field` in place: the text stays the raw source, and
/// headings, markers, emphasis, code, quotes and images are drawn over it.
/// Images are looked up relative to the folder of `base`, a path in the project.
pub(super) fn decorated(mut field: El, edit: &TextEdit, base: &Path, t: &Theme, s: &State) -> El {
    let settings = &s.settings;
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
            Mark::Heading(level) => {
                // Titles are the bold face of the pixel font.
                let span = Span::new(a, b).mono().weight(700.0).color(if t.dark_paper { t.title } else { t.ink });
                spans.push(span.size(match level { 1 => h1, 2 => h2, _ => t.card.size }));
            }
            // A marker made of `#` only is a heading's: `#` and `##` grow with their heading.
            Mark::Marker => match (b - a, src[a..b].bytes().all(|c| c == b'#')) {
                (1, true) => spans.push(Span::new(a, b).size(h1).color(t.ink_muted)),
                (2, true) => spans.push(Span::new(a, b).size(h2).color(t.ink_muted)),
                _ => spans.push(Span::new(a, b).color(t.ink_muted)),
            },
            Mark::Bullet => {
                field = field.replace_range(a..b, "\u{25A0}");
                spans.push(Span::new(a, b).color(t.accent));
            }
            Mark::Strong => spans.push(Span::new(a, b).bold()),
            Mark::Emphasis => spans.push(Span::new(a, b).italic()),
            Mark::Link => spans.push(Span::new(a, b).color(t.accent).underline(t.accent)),
            Mark::Code => {
                spans.push(Span::new(a, b).mono().size(t.mono.size));
                field = field.span_box(a..b, SpanBox::new().bg(t.paper_line).radius(0.0));
            }
            Mark::CodeLine => {
                spans.push(Span::new(a, b).mono().size(t.mono.size));
                fills.push(LineFill::new(a, b).bg(t.paper_inset).radius(0.0));
            }
            Mark::TableHead => spans.push(Span::new(a, b).color(t.paper_violet)),
            // A table keeps its columns in a font of one width.
            Mark::TableLine => spans.push(Span::new(a, b).mono().size(t.mono.size)),
            Mark::Quote => fills.push(LineFill::new(a, b).left_bar(2.0, t.paper_violet)),
            Mark::Image { alt } => {
                // `![alt](target)`: the target follows the alt text and `](`.
                let target = src[alt.end + 2..b].trim_end().trim_end_matches(')');
                let target = target.split_once(" \"").map_or(target, |(path, _title)| path);
                if let Some(image) = s.inline_image(base, target)
                    && let Some([w, h]) = image.size().filter(|[w, h]| *w > 0 && *h > 0)
                {
                    // At most 594 x 330 pt and never wider than the text, keeping the shape;
                    // small pixel art is not blurred.
                    let k = (text_room(s, t, src).min(594.0) / w as f32).min(330.0 / h as f32).min(if w.max(h) <= 256 { 4.0 } else { 1.0 });
                    let (dw, dh) = ((w as f32 * k).round(), (h as f32 * k).round());
                    let filter = if w.max(h) <= 256 { ImageFilter::Nearest } else { ImageFilter::Linear };
                    // The line widget is as wide as the text column; the picture keeps its own size in it.
                    let picture = el().role("img").label(src[alt].to_string()).size(dw, dh)
                        .pixels(image.pixels()).image_filter(filter);
                    field = field.line_widget(b, dh + 22.0, row().w_full().h(dh + 22.0).pt(11.0).items_start().child(picture));
                } else {
                    let label = format!("[image: {}]", &src[alt]);
                    let placeholder = el().w_full().h(110.0).mt(11.0).center().fill(t.paper_inset).border(1.0, t.edge).border_dash(6.0, 6.0)
                        .child(text(label).font(t.body).color(t.ink_muted).truncate());
                    field = field.line_widget(b, 132.0, placeholder);
                }
            }
        }
    }
    field.spans(spans).line_fills(fills)
}

/// About how wide the column of the text in view is: the page without the list, the details
/// of a task, the diagrams beside a file, and the margins.
fn text_room(s: &State, t: &Theme, src: &str) -> f32 {
    let listed = match s.tab.kind() {
        Some(kind) => super::record::list_shown(s, t, kind),
        None => !s.wide_text,
    };
    let mut room = shell::content_width(s, t) - if listed { s.settings.tree_width as f32 + 14.0 } else { 0.0 };
    if s.tab == Tab::Tasks && s.details {
        room -= 290.0;
    } else if s.tab == Tab::Files && room >= 620.0 && s.settings.diagrams && src.contains("```mermaid") {
        room /= 2.0;
    }
    (room - 60.0).max(120.0)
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

/// The moving part of a busy indicator: eight cells with a lit one that steps along, drawn
/// from the state's frame counter so it stands still exactly when the app does.
fn busy_cells(t: &Theme, frame: u32, cell: f32) -> El {
    const CELLS: u32 = 8;
    let at = frame % CELLS;
    let mut cells = row().gap(2.0).items_center();
    for i in 0..CELLS {
        // The lit cell leaves a short tail behind it.
        let color = match (at + CELLS - i) % CELLS {
            0 => t.accent_hi,
            1 => t.accent,
            2 => t.muted,
            _ => t.line_dim,
        };
        cells = cells.child(el().w(cell).h(cell).fill(color));
    }
    cells
}

fn elapsed(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// "Something is in work": the moving cells, what is being waited for and for how long, and
/// under it what the provider last reported, when it reports anything. Nothing when `kind`
/// is not running.
pub(super) fn busy(s: &State, t: &Theme, key: &str, kind: crate::app::Busy, label: &str, detail: &str, ink: Color) -> El {
    let Some(secs) = s.busy(kind) else { return el() };
    let mut out = col().key(key.to_string()).role("status").label(format!("{label} {}", elapsed(secs))).w_full().gap(8.0)
        .child(row().w_full().gap(11.0).items_center()
            .child(busy_cells(t, s.busy_frame, 11.0))
            .child(el().grow(1.0).min_w(0.0).child(text(label.to_string()).font(t.body).color(ink).truncate()))
            .child(text(elapsed(secs)).key(format!("{key}-time")).font(t.body).color(ink)));
    if !detail.is_empty() {
        out = out.child(text(detail.to_string()).key(format!("{key}-detail")).font(t.body).color(t.muted).w_full().wrap_anywhere());
    }
    out
}

fn status_bar(s: &State, t: &Theme) -> El {
    let word = |line: String| text(line).font(t.small).color(t.muted);
    let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let mut bar = row().key("status").w_full().h(28.0).px(16.0).gap(16.0).items_center().fill(t.bar)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.bar_line);
    let summary = match s.tab {
        Tab::Documents => Some(count(s.documents.len(), "document")),
        Tab::Inbox => Some(format!("{} waiting", count(s.proposals.len(), "proposal"))),
        Tab::Tasks => Some(format!("{}, {} open", count(s.tasks.len(), "task"), s.tasks.iter().filter(|t| t.status != "done").count())),
        Tab::Blocks => Some(count(s.blocks.len(), "block")),
        Tab::Dialogues => Some(s.talk.dialogue().map_or(count(s.talk.list.len(), "dialogue"), |_| format!("{}, {}", count(s.talk.list.len(), "dialogue"), count(s.talk.nodes.len(), "line")))),
        Tab::Data => Some(count(s.sheets.list.len(), "table")),
        Tab::Texts => Some(count(s.texts.list.len(), "text")),
        Tab::Music => Some(count(s.music.list.len(), "piece")),
        _ => None,
    };
    bar = bar.children(summary.map(|line| word(line).key("record-count")));
    if let Some(doc) = s.doc.as_ref().filter(|_| s.tab == Tab::Files) {
        bar = bar.child(word(file_kind(&doc.name).1.to_string())).child(word("UTF-8".to_string())).child(word(if doc.crlf { "CRLF" } else { "LF" }.to_string()));
        if live_preview(&doc.name, &doc.edit) {
            bar = bar.child(word("Live preview".to_string()).key("live-preview"));
        }
    }
    if let Some(asset) = s.asset.as_ref().filter(|_| s.tab == Tab::Files) {
        bar = bar.child(word(format!("{} {}", file_kind(&asset.name).0, asset.kind.label())));
    }
    // Work in the background shows here from every screen, also when its own panel is hidden.
    {
        use crate::app::Busy;
        let names = [(Busy::Generate, "Generating"), (Busy::Ai, "AI is answering"), (Busy::Chat, "AI chat is answering"), (Busy::Blender, "Blender is working"), (Busy::Unity, "Unity is working"), (Busy::Models, "Asking for models"), (Busy::Update, "Update"), (Busy::Previews, "Blender is drawing model previews"), (Busy::Web, "Waiting for an answer")];
        if let Some((name, secs)) = names.iter().find_map(|(kind, name)| s.busy(*kind).map(|secs| (*name, secs))) {
            bar = bar.child(row().key("status-busy").gap(8.0).items_center()
                .child(busy_cells(t, s.busy_frame, 5.0))
                .child(text(format!("{name} {}", elapsed(secs))).font(t.small).color(t.text)));
        }
    }
    match &s.notice {
        Some(Notice::Error(msg)) => {
            bar = bar.child(row().key("notice-error").role("alert").gap(8.0).items_center().shrink().min_w(0.0)
                .child(el().px(5.0).h(18.0).center().cut(t.danger, t.danger).child(text("Error").font(t.small).color(t.bar)))
                .child(el().min_w(0.0).child(text(msg.clone()).font(t.small).color(t.danger).truncate())));
        }
        Some(Notice::Info(msg)) => bar = bar.child(el().shrink().min_w(0.0).child(text(msg.clone()).key("notice-info").font(t.small).color(t.text).truncate())),
        None => {}
    }
    bar = bar.child(spacer());
    if let Some(root) = &s.root {
        bar = bar.child(el().shrink().min_w(60.0).child(text(root.path().display().to_string()).font(t.small).color(t.muted).truncate_head()));
    }
    if let Some(doc) = s.doc.as_ref().filter(|_| s.tab == Tab::Files) {
        let line = doc.edit.line_of_byte(doc.edit.focus);
        let col = doc.edit.text[doc.edit.line_range(line).start..doc.edit.focus.min(doc.edit.text.len())].chars().count();
        bar = bar.child(text(format!("Ln {}, Col {}", line + 1, col + 1)).key("caret-pos").font(t.mono_small).color(t.muted));
    }
    bar
}

/// The colour a block's status has on the dark frame.
pub(super) fn status_color(t: &Theme, status: &str) -> Color {
    match status {
        "in_progress" => t.info,
        "draft" => t.violet,
        "review" => t.warn,
        "finished" => t.good,
        _ => t.line_dim,
    }
}

/// The status of a design block in the list: nothing for None, an outlined mark while it is
/// worked on, a filled one for Finished.
pub(super) fn status_tag(t: &Theme, status: &str) -> Option<El> {
    let (name, color) = (crate::store::block_status(status), status_color(t, status));
    match status {
        "none" => None,
        "finished" => Some(el().h(20.0).px(7.0).center().cut(color, color).child(text(name).font(t.small).color(t.bar))),
        _ => Some(tag(t, name, color)),
    }
}

/// The `[[...]]` links of the text on screen, the texts that link to it, and names on either
/// side that are not links yet. `None` when there is nothing of it.
pub(super) fn wiki_row(s: &State, t: &Theme) -> Option<El> {
    let (out, back) = (s.links_here(), s.backlinks_here());
    let (named, named_in) = (&s.named.here, s.named_in());
    if out.is_empty() && back.is_empty() && named.is_empty() && named_in.is_empty() {
        return None;
    }
    let chip = |key: String, name: String, to: Option<crate::find::Ref>| {
        let known = to.is_some();
        let chip = row().key(key).role("link").label(if known { format!("Open {name}") } else { format!("Nothing is called {name}") }).focusable(known)
            .h(26.0).px(8.0).items_center().max_w(275.0).cut(t.paper_inset, if known { t.edge } else { t.paper_line }).focus_ring(2.0, 2.0, t.focus)
            .child(text(if known { name } else { format!("{name} ?") }).font(t.body).color(if known { t.ink } else { t.ink_muted }).truncate());
        match to {
            Some(to) => chip.hot(t).on_press_tx(move |s: &mut State, tx| s.go(&to, tx)),
            None => chip.help("Nothing in the project goes by this name yet"),
        }
    };
    let label = |name: &str| caption(t, name, t.ink_muted);
    let mut line = row().key("wiki").w_full().py(8.0).gap(8.0).items_center().flex_wrap();
    if !out.is_empty() {
        line = line.child(label("Links to"));
        for (i, (name, to)) in out.into_iter().take(12).enumerate() {
            line = line.child(chip(format!("wiki-to:{i}"), name, to));
        }
    }
    if !back.is_empty() {
        line = line.child(label("Linked from"));
        for (i, from) in back.into_iter().take(12).enumerate() {
            if let Some(name) = s.ref_title(&from) {
                line = line.child(chip(format!("wiki-from:{i}"), name, Some(from)));
            }
        }
    }
    if !named.is_empty() {
        line = line.child(label("Named here"));
        for (i, mention) in named.iter().take(6).enumerate() {
            let to = mention.to.clone();
            line = line.child(row().key(format!("wiki-add:{i}")).role("button").label(format!("Make {} a link", mention.link)).help("Make the first mention a [[link]]; nothing is written before Save").focusable(true)
                .h(26.0).px(8.0).gap(5.0).items_center().max_w(220.0).cut(t.paper, t.paper_line).hot(t).focus_ring(2.0, 2.0, t.focus)
                .child(text("+").font(t.strong).color(t.accent)).child(text(mention.link.clone()).font(t.body).color(t.ink_muted).truncate())
                .on_press_tx(move |s: &mut State, tx| {
                    s.link_mention(&to);
                    // Back in the text, so that Undo takes the link back.
                    tx.focus(if s.tab == Tab::Files { "editor" } else { "record-body" }, false);
                }));
        }
    }
    if !named_in.is_empty() {
        line = line.child(label("Named in"));
        for (i, from) in named_in.into_iter().take(6).enumerate() {
            if let Some(name) = s.ref_title(&from) {
                line = line.child(chip(format!("wiki-in:{i}"), name, Some(from)).help("It says this name without linking to it"));
            }
        }
    }
    Some(el().w_full().px(22.0).border_sides([1.0, 0.0, 0.0, 0.0], t.edge).child(line.child(spacer())
        .child(button(t, "wiki-graph", "Graph", false, true).label("Link graph").h(26.0).px(10.0).on_press(|s: &mut State| s.ask_graph()))))
}

/// What uses a file of the Unity project, and what it uses, as chips that lead there. `None`
/// for other files.
pub(super) fn unity_ties(s: &State, t: &Theme, rel: &std::path::Path) -> Option<El> {
    const SHOWN: usize = 8;
    let (by, uses) = s.unity_ties(rel)?;
    let mut line = row().key("unity-ties").w_full().gap(8.0).items_center().flex_wrap();
    if by.is_empty() && uses.is_empty() {
        return Some(line.child(text("No asset of the Unity project uses this file. Code may still do.").key("unity-ties-none").font(t.small).color(t.ink_muted).w_full().wrap_anywhere()));
    }
    for (name, key, files) in [("Used by", "unity-by", by), ("Uses", "unity-uses", uses)] {
        if files.is_empty() {
            continue;
        }
        line = line.child(caption(t, name, t.ink_muted));
        for (i, path) in files.iter().take(SHOWN).enumerate() {
            let (go, shown) = (path.to_path_buf(), path.file_name().unwrap_or_default().to_string_lossy().into_owned());
            line = line.child(row().key(format!("{key}:{i}")).role("link").label(format!("Open {shown}")).help(crate::workspace::slashed(path)).focusable(true)
                .h(26.0).px(8.0).items_center().max_w(250.0).cut(t.paper_inset, t.edge).hot(t).focus_ring(2.0, 2.0, t.focus)
                .child(text(shown).font(t.body).color(t.ink).truncate())
                .on_press_tx(move |s: &mut State, tx| s.go(&crate::find::Ref::File(go.clone()), tx)));
        }
        if files.len() > SHOWN {
            line = line.child(text(format!("and {} more", files.len() - SHOWN)).font(t.small).color(t.ink_muted));
        }
    }
    Some(line)
}

// ── Tasks and design blocks ─────────────────────────────────────────────────────────────────

/// A text field of the open record of `kind`: 0 title, 1 body, 2 due date or category, 3 what blocks a task.
pub(super) fn draft_field(s: &mut State, kind: Kind, which: usize) -> &mut TextEdit {
    // The scratch field stands in when no record is open, so the borrow is taken in two steps.
    if s.draft(kind).is_none() {
        return &mut s.scratch;
    }
    let draft = s.draft_slot(kind).as_mut().expect("checked above");
    match which {
        0 => &mut draft.title,
        1 => &mut draft.body,
        3 => &mut draft.blocked,
        _ => &mut draft.extra,
    }
}

/// A row of segments as wide as their counts; nothing when all are zero.
pub(super) fn share_bar(t: &Theme, parts: &[(usize, Color)]) -> El {
    let mut bar = row().w_full().h(12.0).gap(2.0).a11y_hidden();
    if parts.iter().all(|(n, _)| *n == 0) {
        return bar.fill(t.line_dim);
    }
    for (n, color) in parts.iter().filter(|(n, _)| *n > 0) {
        bar = bar.child(el().grow(*n as f32).w(0.0).h_full().fill(*color));
    }
    bar
}

/// The name of a page, over it.
fn page_title(tab: Tab) -> &'static str {
    match tab {
        Tab::Overview => "Overview",
        Tab::Files => "Project files",
        Tab::Tasks => "Tasks",
        Tab::Blocks => "Design blocks",
        Tab::Documents => "GDD",
        Tab::Inbox => "Inbox",
        Tab::Stats => "Statistics",
        Tab::Tools => "Tools",
        Tab::Log => "Dev log",
        Tab::Boards => "Boards",
        Tab::Maps => "World maps",
        Tab::Resources => "Resources",
        Tab::Dialogues => "Dialogues",
        Tab::Data => "Data Tables",
        Tab::Texts => "Localization",
        Tab::Music => "Music",
        Tab::Media => "Media",
        Tab::Generate => "AI concepts",
    }
}

/// What can be done on the page in view, at the right of its name.
fn page_actions(s: &State, t: &Theme) -> Vec<El> {
    match s.tab {
        Tab::Tasks if s.root.is_some() => super::tasks::new_task(s, t),
        Tab::Blocks if s.root.is_some() => super::record::new_block(s, t),
        Tab::Boards | Tab::Maps if s.root.is_some() => super::boards::head(s, t),
        Tab::Resources if s.root.is_some() => super::resources::head(s, t),
        Tab::Documents if s.root.is_some() => super::documents::new_document(s, t),
        Tab::Dialogues if s.root.is_some() => super::dialogues::head(s, t),
        Tab::Data if s.root.is_some() => super::sheets::head(s, t),
        Tab::Texts if s.root.is_some() => super::texts::head(s, t),
        Tab::Music if s.root.is_some() => super::music::head(s, t),
        Tab::Inbox if s.root.is_some() => super::inbox::head(t),
        Tab::Log if s.root.is_some() => super::log::head(s, t),
        Tab::Tools => super::tools::head(s, t),
        Tab::Stats if s.root.is_some() => super::stats::head(s, t),
        _ => Vec::new(),
    }
}

/// The open menu, when its button is in sight.
fn open_menu(s: &State, t: &Theme) -> Option<El> {
    match s.menu.as_deref()? {
        "project" => Some(shell::project_menu(s, t)),
        "ai-text" if s.ai_place().is_some() => Some(super::editor::ai_menu(s, t)),
        "boards" if s.tab.canvas().is_some() => Some(super::boards::list_menu(s, t)),
        "board-put" if s.board.is_some() && s.tab.canvas().is_some() => Some(super::boards::add_menu(s, t)),
        "board-more" if s.board.is_some() && s.tab.canvas().is_some() => Some(super::boards::more_menu(s, t)),
        "board-shapes" if s.board.is_some() && s.tab.canvas().is_some() => Some(super::boards::shapes_menu(s, t)),
        "board-relief" if s.board.is_some() && s.tab == Tab::Maps => Some(super::boards::relief_menu(s, t)),
        "board-elements" if s.board.is_some() && s.tab == Tab::Maps => Some(super::boards::elements_menu(s, t)),
        "board-arrange" if s.board_pick.is_some() && s.tab.canvas().is_some() => Some(super::boards::arrange_menu(s, t)),
        "block-status" if s.block_draft.is_some() => Some(super::record::status_menu(s, t)),
        "block-group" if s.tab == Tab::Blocks && s.group_menu.is_some() => Some(super::record::group_menu(s, t)),
        "block-sort" if s.tab == Tab::Blocks => Some(super::record::sort_menu(s, t)),
        "document-ai" if s.tab == Tab::Documents => Some(super::documents::ai_menu(s, t)),
        "document-more" if s.tab == Tab::Documents => Some(super::documents::more_menu(t)),
        "asset-more" if s.asset.is_some() => Some(super::media::asset_menu(s, t)),
        "media-sort" if s.tab == Tab::Media => Some(super::media::sort_menu(s, t)),
        "media-stars" if s.tab == Tab::Media => Some(super::media::stars_menu(s, t)),
        "tree-more" if s.tab == Tab::Files => Some(tree_more_menu(s, t)),
        "text-more" => Some(super::editor::more_menu(s, t)),
        "task-filter" if s.tab == Tab::Tasks => Some(super::tasks::filter_menu(s, t)),
        "task-goal" if s.tab == Tab::Tasks && s.task_draft.is_some() => Some(super::goals::menu(s, t)),
        "talk-more" if s.tab == Tab::Dialogues && s.talk.open.is_some() => Some(super::dialogues::more_menu(s, t)),
        "talk-speaker" if s.tab == Tab::Dialogues && s.talk.node.is_some() => Some(super::dialogues::speaker_menu(s, t)),
        "sheet-new" if s.tab == Tab::Data => Some(super::sheets::new_menu(s, t)),
        "sheet-more" if s.tab == Tab::Data && s.sheets.open.is_some() => Some(super::sheets::more_menu(s, t)),
        "cell" if s.tab == Tab::Data && s.sheets.cell.is_some() => Some(super::sheets::cell_menu(s, t)),
        id if s.tab == Tab::Music && s.music.open.is_some() && super::music::is_menu(id) => Some(super::music::open_menu(s, t, id)),
        "texts-more" if s.tab == Tab::Texts => Some(super::texts::more_menu(s, t)),
        "texts-ai" if s.tab == Tab::Texts => Some(super::texts::ai_menu(s, t)),
        id if s.tab == Tab::Tools && super::tools::is_menu(id) => Some(super::tools::open_menu(s, t, id)),
        "task-sort" if s.tab == Tab::Tasks => Some(super::tasks::sort_menu(s, t)),
        _ => None,
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let mut t = Theme::of(cx.env().scale, &s.settings.skin, &s.palette_live());
    t.set_fonts(&s.settings.font_ui, &s.settings.font_text);
    t.window = cx.window_size();
    s.turns_begin(cx.system_reduced_motion());
    cx.focus_ring(2.0, 2.0, t.focus);
    let inset = cx.titlebar_inset();
    let (side, main) = match s.tab.kind() {
        None if s.tab == Tab::Documents => (super::documents::list(s, &t), super::documents::panel(s, &t)),
        None if s.tab == Tab::Inbox => (super::inbox::list(s, &t), super::inbox::panel(s, &t)),
        None if s.tab == Tab::Overview => (el(), super::overview::overview_panel(s, &t, cx.env().scale)),
        None if s.tab == Tab::Dialogues => (super::dialogues::list(s, &t), super::dialogues::panel(s, &t)),
        None if s.tab == Tab::Data => (super::sheets::list(s, &t), super::sheets::panel(s, &t)),
        None if s.tab == Tab::Resources => (el(), super::resources::page(s, &t)),
        None if s.tab == Tab::Texts => (el(), super::texts::page(s, &t)),
        None if s.tab == Tab::Music => (el(), super::music::page(s, &t)),
        None if s.tab == Tab::Tools => (el(), super::tools::page(s, &t)),
        None if s.tab == Tab::Stats => (el(), super::stats::page(s, &t)),
        None if s.tab == Tab::Log => (el(), super::log::page(s, &t)),
        None if s.tab.canvas().is_some() => (el(), super::boards::panel(s, &t, cx.env().scale)),
        None if s.tab == Tab::Media => (super::media::folders(s, &t), super::media::gallery(s, &t, cx.env().scale)),
        None if s.tab == Tab::Generate => (super::generate::list(s, &t, cx.env().scale), super::generate::panel(s, &t)),
        None => (tree_panel(s, &t), if let Some(asset) = &s.asset { super::media::asset_panel(s, asset, &t) } else { super::editor::file_panel(s, &t) }),
        Some(Kind::Task) if s.task_draft.is_none() => (el(), super::tasks::page(s, &t)),
        Some(kind) => (super::record::list(s, &t, kind), super::record::panel(s, &t, kind)),
    };
    let body = row().w_full().grow(1.0).min_h(0.0).px(12.0).pb(12.0);
    // Some have no list beside them, and some give way to the text.
    let alone = match s.tab {
        Tab::Overview | Tab::Stats | Tab::Log | Tab::Boards | Tab::Maps | Tab::Resources | Tab::Texts | Tab::Music | Tab::Tools => true,
        Tab::Dialogues => s.talk.list.is_empty() || super::dialogues::narrow(s, &t),
        Tab::Data => s.sheets.list.is_empty() || super::sheets::narrow(s, &t),
        Tab::Tasks => s.task_draft.is_none() || !super::record::list_shown(s, &t, Kind::Task),
        Tab::Blocks => !super::record::list_shown(s, &t, Kind::Block),
        Tab::Files => s.wide_text && s.doc.is_some(),
        Tab::Media => super::media::alone(s),
        Tab::Inbox => super::inbox::alone(s),
        _ => false,
    };
    let body = if alone { body.child(main) } else { body.child(side).child(tree_handle(&t)).child(main) };
    let wide = s.wide_text && match s.tab {
        Tab::Files => s.doc.is_some(),
        Tab::Tasks => s.task_draft.is_some(),
        Tab::Blocks => s.block_draft.is_some(),
        _ => false,
    };
    let page = col().grow(1.0).min_w(0.0).h_full()
        .children((s.tab != Tab::Overview && !wide).then(|| page_head(&t, s.tab, page_title(s.tab), page_actions(s, &t))))
        .child(if s.tab == Tab::Overview || wide { body.pt(12.0) } else { body });
    let middle = if s.focus_shown() { row().w_full().grow(1.0).min_h(0.0).child(super::focus::screen(s, &t)) } else { row().w_full().grow(1.0).min_h(0.0)
        .children((!wide).then(|| shell::sidebar(s, &t, cx.env().scale)))
        .child(page)
        .children(s.settings.chat_open.then(|| {
            let chat = super::chat::panel(s, &t);
            if shell::chat_over(s, &t) { chat.pin(None, Some(0.0), Some(0.0), Some(0.0)) } else { chat }
        })) };
    // The window itself takes a drag wherever no folder or column does: that is how the ghost
    // learns where the pointer is. A drop here does nothing.
    // Pixel text is sharp only at rest on whole pixels: a screen that fades or springs in is
    // soft for its first frames. So every change lands at once (the screenshots of the game's
    // page opt out); colours keep their motion.
    let mut root = col().w_full().h_full().fill(t.bg).instant_changes()
        .on_payload_hover(|s: &mut State, h: &PayloadHover, _| track(s, h))
        .on_payload_drop(|_: &mut State, _, _, _| {})
        .child(shell::top_bar(s, &t, inset))
        .child(middle)
        .child(status_bar(s, &t));
    if let Some(menu) = open_menu(s, &t) {
        root = root.child(menu);
    }
    // What is dragged follows the pointer as a "ghost", set off so it never sits under it.
    if let (Some(ghost), Some([x, y])) = (&s.ghost, s.drag_at) {
        let picture = match ghost.thumb.as_ref().and_then(|rel| s.thumb(rel, cx.env().scale)) {
            Some(image) => el().size(44.0, 44.0).pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear),
            None => super::sprites::sprite(if ghost.file { "doc" } else { "tasks" }, 16.0, t.scale),
        };
        let mut body = row().gap(8.0).items_center().child(picture)
            .child(el().shrink().min_w(0.0).child(text(ghost.label.clone()).font(t.body).color(t.text).truncate()));
        if ghost.more > 0 {
            body = body.child(el().px(6.0).h(20.0).center().cut(t.accent, t.accent).child(text(format!("+{}", ghost.more)).font(t.small).color(on_accent(&t))));
        }
        root = root.child(el().key(if ghost.file { "drag-ghost" } else { "card-ghost" }).a11y_hidden().pin(Some(x + 14.0), Some(y + 14.0), None, None)
            .max_w(330.0).px(10.0).py(7.0).opacity(0.92).cut(t.selected, t.accent).child(body));
    }
    if let Some(prompt) = &s.prompt {
        root = root.child(super::dialogs::prompt(s, &t, prompt));
        if *prompt == Prompt::NewTask && s.calendar.is_some() {
            root = root.child(super::record::calendar(s, &t));
        }
    } else if s.tree_menu.is_some() {
        root = root.child(tree_menu(s, &t, cx.window_size()));
    } else if s.calendar.is_some() && s.tab == Tab::Tasks && s.task_draft.is_some() {
        root = root.child(super::record::calendar(s, &t));
    } else if s.settings_open {
        root = root.child(super::settings::dialog(s, &t));
    }
    root
}

/// Window-wide shortcuts: Cmd+S saves, Cmd+O chooses the project folder, and Cmd+B / Cmd+I
/// make the selection of a Markdown document bold / italic, Cmd+Z / Cmd+Shift+Z undo / redo.
pub fn on_key_capture(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.prompt == Some(Prompt::Palette) && !ev.mods.alt && !ev.mods.cmd && matches!(ev.key, Key::Up | Key::Down) {
        s.palette_step(if ev.key == Key::Up { -1 } else { 1 });
        return true;
    }
    if s.prompt == Some(Prompt::Capture) && ev.key == Key::Enter && (ev.mods.cmd || ev.mods.ctrl) {
        s.capture_keep(false, tx);
        return true;
    }
    if ev.is_command('j') && !ev.mods.shift && s.prompt.is_none() {
        s.ask_capture();
        return true;
    }
    if s.prompt == Some(Prompt::NewTask) && s.calendar.is_none() && ev.key == Key::Enter && (ev.mods.cmd || ev.mods.ctrl) {
        s.new_task_create(false, tx);
        return true;
    }
    if s.prompt.is_some() || ev.mods.alt {
        return false;
    }
    if ev.key == Key::Escape && s.focus_shown() && !s.settings_open && s.menu.is_none() {
        s.focus_hide();
        return true;
    }
    // The names offered for an `@` in the chat: arrows, then Return or Tab.
    if !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.shift && tx.focused().is_some_and(|key| key.ends_with("chat-input")) && !s.chat_picks().is_empty() {
        match ev.key {
            Key::Down => s.chat_pick_step(1),
            Key::Up => s.chat_pick_step(-1),
            Key::Enter | Key::Tab => s.chat_take(s.chat_context.pick),
            Key::Escape => s.chat_shut_picks(),
            _ => return false,
        }
        return true;
    }
    // In a cell of a data table: Tab and the arrows go to the next cell, Esc leaves it.
    if s.tab == Tab::Data && s.sheets.typing && tx.focused().is_some_and(|key| key.ends_with("cell-edit")) && !ev.mods.cmd {
        match ev.key {
            Key::Tab => s.cell_next(0, if ev.mods.shift { -1 } else { 1 }, tx),
            Key::Up => s.cell_next(-1, 0, tx),
            Key::Down => s.cell_next(1, 0, tx),
            Key::Escape => { s.cell_done(true); }
            _ => return false,
        }
        return true;
    }
    // Off macOS the shortcuts are on Ctrl, and in a terminal Ctrl belongs to the program there.
    // Ctrl+K stays the way out.
    if cfg!(not(target_os = "macos")) && ev.mods.ctrl && !ev.is_command('k') && tx.focused().is_some_and(|key| key.ends_with("term-type")) {
        return false;
    }
    if ev.is_command('k') && !s.settings_open {
        // Cmd+K finds and does; Cmd+Shift+K puts a [[...]] link into the text.
        s.ask_palette(ev.mods.shift);
        return true;
    }
    // Undo and redo reach the document even when the focus is on the tree or a button. In
    // Tasks and Blocks the focused field undoes its own text.
    if ev.is_command('z') && s.tab == Tab::Files && s.doc.is_some() && !s.settings_open {
        if ev.mods.shift { s.redo() } else { s.undo() }
        return true;
    }
    let board = s.tab.canvas().is_some() && !s.settings_open && !tx.focused().is_some_and(|key| ["board-typing", "board-new", "board-place", "board-rename-field", "board-path-name"].iter().any(|k| key.ends_with(k)));
    if board && s.tilted() && s.menu.is_none() && s.prompt.is_none() && ev.key == Key::Escape && !tx.focused().is_some_and(|key| key.ends_with("chat-input")) {
        s.tilt_toggle();
        return true;
    }
    // A way that is drawn from point to point: Return ends it, Backspace takes a point back.
    if board && s.desk.run.is_some() && s.menu.is_none() && !ev.mods.cmd && !ev.mods.ctrl && !tx.focused().is_some_and(|key| key.ends_with("chat-input")) {
        match ev.key {
            Key::Enter => s.board_run_done(),
            Key::Backspace | Key::Delete => s.board_run_back(),
            Key::Escape => s.board_run_drop(),
            _ => return false,
        }
        return true;
    }
    // On a board too, unless a text is being typed: a field undoes its own typing.
    if ev.is_command('z') && board {
        s.board_undo(ev.mods.shift);
        return true;
    }
    // Music has its own steps back, and Space plays and stops.
    if s.tab == Tab::Music && !s.settings_open && s.music.open.is_some() && !tx.focused().is_some_and(|key| ["piece-new", "piece-rename-field", "part-name", "state-name", "music-bpm"].iter().any(|k| key.ends_with(k))) {
        if ev.is_command('z') {
            s.song_undo(ev.mods.shift);
            return true;
        }
        if ev.key == Key::Text(" ".to_string()) && !ev.mods.cmd && !ev.mods.shift && tx.focused().is_none() {
            s.music_toggle();
            return true;
        }
    }
    if ev.is_command('l') && !ev.mods.shift && s.tab.canvas().is_some() && !s.settings_open && s.board_pick.is_some() {
        s.board_lock();
        return true;
    }
    if ev.mods.shift {
        if ev.is_command('f') && s.can_format() && !s.settings_open {
            s.beautify();
            return true;
        }
        if ev.is_command('f') && !s.settings_open && s.tab == Tab::Files && s.doc_check().is_some() && s.doc.as_ref().is_some_and(|d| !s.locked(&d.rel)) {
            s.doc_tidy();
            return true;
        }
        return false;
    }
    if ev.is_command('s') {
        s.save();
        true
    } else if ev.is_command('n') && !s.settings_open {
        // A new file in Files, a new task in Tasks; elsewhere the caret goes to the "new block" field.
        if s.tab == Tab::Files { s.ask_new_file() } else if s.tab == Tab::Tasks { s.ask_new_task(None, None) } else if !matches!(s.tab, Tab::Overview | Tab::Inbox | Tab::Stats | Tab::Media | Tab::Generate | Tab::Log | Tab::Boards | Tab::Maps | Tab::Tools) { tx.focus(match s.tab { Tab::Documents => "document-new", Tab::Dialogues => "talk-new", Tab::Data => "sheet-name", Tab::Texts => "text-new", Tab::Music => "piece-new", Tab::Resources => "resource-new", _ => "record-new" }, true) }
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
