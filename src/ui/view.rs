//! The Files screen: top bar, tabs, project tree, text editor, status bar and prompts.

use std::path::Path;

use rune_kit::{ScrollBar, ScrollBarStyle};
use rune::{Color, Cursor, Curve, Cx, Drag, Easing, Transition, El, PayloadHover, PayloadHoverPhase, ImageFilter, Key, KeyEvent, LineFill, Phase, ScrollSpec, Span, SpanBox, SurfaceFit, TextEdit, Tx, col, el, row, spacer, text, text_input};

use super::icons::{self, icon, layered};
use super::theme::{Theme, snap_size};
use crate::ai::{KeyState, Mode, Provider};
use crate::app::{AiStage, Asset, AssetKind, CardDrag, MediaDrag, Draft, Intent, NameOp, Notice, Prompt, Row, SettingsPage, State, Tab};
use crate::document;
use crate::store::{self, Action, Kind};
use crate::markdown::{self, Format, Kind as Mark};
use crate::settings::{H1_STEPS, H2_STEPS, Limits, SIZE_STEP, Smoothing, TREE_WIDTH};

/// An element key for a project path: path separators would read as key nesting.
pub fn path_key(prefix: &str, rel: &Path) -> String {
    format!("{prefix}:{}", rel.to_string_lossy().replace(['/', '\\'], "|"))
}

/// Remembers where the pointer is during a drag, for the ghost.
fn track(s: &mut State, hover: &PayloadHover) {
    if let Some(p) = hover.point() {
        s.drag_at = Some([p.window_x, p.window_y]);
    }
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
    let unity = (!s.game_dirs.is_empty()).then(|| el().key("unity-editor").role("button").label("Unity editor").focusable(true)
        .help("Run a tool of the running Unity editor through its MCP relay. Each run is confirmed first.")
        .h(33.0).px(11.0).center().border(2.0, t.line_dim).fill(t.bar).hover_fill(t.selected)
        .focus_ring(2.0, 2.0, t.focus)
        .child(text("Unity").font(t.body).color(t.text))
        .on_press(|s: &mut State| s.open_unity_editor()));
    // New commits found: the way to the update is in sight from every screen.
    let update = match &s.update {
        crate::app::UpdateState::Found(found) => Some(el().key("update-chip").role("button").label(format!("Update: {} new commit(s)", found.behind)).focusable(true)
            .help("A newer CedarHub is in the repository. Opens Settings, where the update is started.")
            .h(33.0).px(11.0).center().border(2.0, t.accent_hi).fill(t.bar).hover_fill(t.selected)
            .focus_ring(2.0, 2.0, t.focus)
            .child(text("Update").font(t.body).color(t.accent_hi))
            .on_press(|s: &mut State| {
                s.settings_page = crate::app::SettingsPage::Updates;
                s.open_settings();
            })),
        _ => None,
    };
    let settings = el().key("settings").role("button").label("Settings").focusable(true)
        .h(33.0).px(11.0).center().border(2.0, t.line_dim).fill(t.bar).hover_fill(t.selected)
        .focus_ring(2.0, 2.0, t.focus)
        .child(text("Settings").font(t.body).color(t.text))
        .on_press(|s: &mut State| s.open_settings());

    // The logo starts after the window buttons, so they never cover it.
    row().key("top-bar").w_full().h(44.0).pl((inset + 16.0).max(22.0)).pr(22.0).gap(16.0).items_center().fill(t.bar)
        .border_sides([0.0, 0.0, 2.0, 0.0], t.bar_line)
        .window_drag()
        .child(row().key("logo").gap(11.0).items_center()
            .child(el().key("logo-icon").child(icons::logo(1.0, 3.0)))
            .child(text("CedarHub").font(t.heading).color(t.text)))
        .child(divider(t.line_dim, 22.0))
        .child(project)
        .child(el().key("new-project").role("button").label("New project").help("Make a new, empty project in a few steps").focusable(true)
            .size(33.0, 33.0).center().border(2.0, t.line_dim).fill(t.bar).hover_fill(t.selected).focus_ring(2.0, 2.0, t.focus)
            .child(icon(icons::PLUS, (5.0, 5.0), 2.0, t.text))
            .on_press_tx(|s: &mut State, tx| s.request(Intent::NewProject, tx)))
        .child(spacer())
        .child(row().key("palette-open").role("button").label("Search and commands").help("Find a file, a task, a block, a tag or a command (Cmd+K)").focusable(true)
            .h(33.0).px(11.0).gap(11.0).items_center().border(2.0, t.line_dim).fill(t.bar).hover_fill(t.selected).focus_ring(2.0, 2.0, t.focus)
            .child(text("Search").font(t.body).color(t.text))
            .child(text(if cfg!(target_os = "macos") { "Cmd+K" } else { "Ctrl+K" }).font(t.small).color(t.muted))
            .on_press(|s: &mut State| s.ask_palette(false)))
        .children(update)
        .children(unity)
        .child(el().key("chat-toggle").role("button").label("AI chat").focusable(true).checked(s.settings.chat_open)
            .help(if s.settings.chat_open { "Hide the AI chat" } else { "Show the AI chat beside the work" })
            .h(33.0).px(11.0).center().border(2.0, if s.settings.chat_open { t.muted } else { t.line_dim })
            .fill(if s.settings.chat_open { t.selected } else { t.bar }).hover_fill(t.selected)
            .focus_ring(2.0, 2.0, t.focus)
            .child(text("AI chat").font(t.body).color(t.text))
            .on_press(|s: &mut State| s.toggle_chat()))
        .child(settings)
}

fn tabs(s: &State, t: &Theme) -> El {
    let glyph = |tab: Tab| match tab {
        Tab::Overview => (icons::TREE, (11.0, 8.0)),
        Tab::Tasks => (icons::CHECK, (8.0, 8.0)),
        Tab::Blocks => (icons::BLOCKS, (11.0, 7.0)),
        Tab::Generate => (icons::SPARK, (9.0, 9.0)),
        Tab::Media | Tab::Boards | Tab::Stats => (icons::ASSETS, (11.0, 8.0)),
        Tab::Files => (icons::FOLDER_OUTLINE, (11.0, 8.0)),
        _ => (icons::FILE, (11.0, 10.0)),
    };
    // Every name stays readable in a narrow window (it opens on half of the screen): first the
    // icons go, then the space around the names, and at last the strip takes a second row.
    // (Departure Mono is 7 px wide at 11 px.)
    let letter = crate::ui::theme::snap_size(16.5, t.scale) * 7.0 / 11.0;
    let count = Tab::ALL.len() as f32;
    let names = Tab::ALL.iter().map(|tab| tab.label().chars().count()).sum::<usize>() as f32 * letter + 22.0 + 3.0 * letter;
    let icons_fit = names + count * 65.0 <= t.window.0;
    let side = if icons_fit || names + count * 32.0 <= t.window.0 { 16.0 } else { 8.0 };
    let mut bar = row().role("tablist").label("Sections").focus_group().w_full().min_h(44.0).px(11.0).fill(t.panel).flex_wrap()
        .border_sides([0.0, 0.0, 2.0, 0.0], t.line);
    for tab in Tab::ALL {
        let on = tab == s.tab;
        let color = if on { t.text } else { t.muted };
        let (path, grid) = glyph(tab);
        let mut item = row().key(format!("tab:{}", tab.id())).role("tab").label(tab.label()).checked(on).focusable(true)
            .h(44.0).px(side).gap(11.0).items_center()
            .border_sides([0.0, 0.0, if on { 4.0 } else { 0.0 }, 0.0], t.accent_hi)
            .focus_ring(2.0, -4.0, t.focus)
            .children(icons_fit.then(|| icon(path, grid, 2.0, color)))
            .child(text(tab.label()).font(t.body).color(color))
            .on_press(move |s: &mut State| s.set_tab(tab));
        if tab == Tab::Generate {
            item = item.help("AI pictures, sounds, music and models for concepts and prototypes only, not for the final game");
        }
        // Waiting proposals are counted on the tab, so they are seen from any section.
        if tab == Tab::Inbox && !s.proposals.is_empty() {
            item = item.child(text(s.proposals.len().to_string()).key("inbox-count").font(t.body).color(t.accent_hi));
        }
        bar = bar.child(item);
    }
    bar
}

fn page_header(s: &State, t: &Theme) -> El {
    let sizes = [2.0, 3.0, 2.0, 4.0, 3.0, 5.0, 3.0, 2.0, 4.0, 6.0, 3.0, 4.0, 2.0, 5.0, 3.0];
    let ridge = row().items_end().a11y_hidden()
        .children(sizes.into_iter().enumerate().map(|(i, k)| icon(icons::TREE, (11.0, 8.0), k, t.ridge[i % 2]).ml(-k)));
    let (title, mark) = match s.tab {
        Tab::Overview => ("Overview", icon(icons::TREE, (11.0, 8.0), 3.0, t.title)),
        Tab::Files => ("Project files", icon(icons::FOLDER_OUTLINE, (11.0, 8.0), 3.0, t.title)),
        Tab::Tasks => ("Tasks", icon(icons::CHECK, (8.0, 8.0), 3.0, t.title)),
        Tab::Blocks => ("Design blocks", icon(icons::BLOCKS, (11.0, 7.0), 3.0, t.title)),
        Tab::Documents => ("GDD", icon(icons::FILE, (11.0, 10.0), 3.0, t.title)),
        Tab::Inbox => ("Inbox", icon(icons::FILE, (11.0, 10.0), 3.0, t.title)),
        Tab::Stats => ("Statistics", icon(icons::ASSETS, (11.0, 8.0), 3.0, t.title)),
        Tab::Log => ("Dev log", icon(icons::FILE, (11.0, 10.0), 3.0, t.title)),
        Tab::Boards => ("Boards", icon(icons::ASSETS, (11.0, 8.0), 3.0, t.title)),
        Tab::Media => ("Media", icon(icons::ASSETS, (11.0, 8.0), 3.0, t.title)),
        Tab::Generate => ("Concepts and prototypes only", icon(icons::SPARK, (9.0, 9.0), 3.0, t.title)),
    };
    row().w_full().h(66.0).px(26.0).gap(16.0).items_center()
        .child(mark)
        .child(text(title).key("page-title").font(t.display).color(t.title))
        .child(spacer())
        .child(col().h_full().justify_end().child(ridge))
}

/// The mark on the Unity project folder: it is the game itself, and CedarHub only reads it.
fn game_badge(t: &Theme, rel: &std::path::Path) -> El {
    el().key(path_key("game-badge", rel)).label("The Unity project of the game: read only").help("The Unity project of the game. CedarHub only reads it.")
        .h(18.0).px(4.0).center().border(2.0, t.accent_hi)
        .child(text("GAME · READ ONLY").font(t.small).color(t.accent_hi))
}

/// The folder dialog: the project's folders. With a file, a press moves the file there; with
/// none, a press makes the folder the one generated files are saved into.
fn move_dialog(s: &State, t: &Theme, rel: Option<&std::path::Path>) -> El {
    let saving = rel.is_none();
    let current = s.gen_dir();
    let from = match rel {
        Some(rel) => rel.parent().unwrap_or(std::path::Path::new("")),
        None => current.as_path(),
    };
    let mut list = col().w_full().gap(2.0).role("listbox").label("Folders").focus_group();
    for f in &s.media_folders {
        let (here, locked) = (f.rel == from, s.locked(&f.rel));
        let depth = f.rel.components().count();
        let name = if depth == 0 { "Project folder".to_string() } else { f.rel.file_name().unwrap_or_default().to_string_lossy().into_owned() };
        let to = f.rel.clone();
        // Generated files do not go loose into the project folder itself.
        let off = here || locked || (saving && depth == 0);
        list = list.child(row().key(path_key(if saving { "save-into" } else { "move-to" }, &f.rel)).role("option").label(name.clone()).focusable(!off)
            .w_full().h(33.0).pl(8.0 + depth as f32 * 16.0).pr(8.0).gap(8.0).items_center()
            .fill(t.panel).hover_fill(if off { t.panel } else { t.selected }).focus_ring(2.0, -2.0, t.focus).opacity(if off { 0.45 } else { 1.0 })
            .child(layered(&[(icons::FOLDER, t.folder), (icons::FOLDER_SHADE, t.folder_shade)], (11.0, 8.0), 2.0))
            .child(el().grow(1.0).min_w(0.0).child(text(name).font(t.body).color(t.text).truncate()))
            .children(here.then(|| text(if saving { "picked" } else { "it is here" }).font(t.body).color(t.muted)))
            .children(locked.then(|| text("read only").font(t.body).color(t.muted)))
            .on_press(move |s: &mut State| if off { } else if saving { s.set_gen_dir(&to) } else { s.move_confirm(&to) }));
    }
    let usual = s.usual_gen_dir();
    let usual = usual.as_path();
    if saving && !s.media_folders.iter().any(|f| f.rel == usual) {
        let here = current == usual;
        list = list.child(row().key(path_key("save-into", usual)).role("option").label(format!("{} (made on the first save)", usual.display())).focusable(!here)
            .w_full().h(33.0).pl(24.0).pr(8.0).gap(8.0).items_center().fill(t.panel).hover_fill(if here { t.panel } else { t.selected }).focus_ring(2.0, -2.0, t.focus).opacity(if here { 0.45 } else { 1.0 })
            .child(layered(&[(icons::FOLDER, t.folder), (icons::FOLDER_SHADE, t.folder_shade)], (11.0, 8.0), 2.0))
            .child(el().grow(1.0).min_w(0.0).child(text(usual.display().to_string()).font(t.body).color(t.text).truncate()))
            .child(text(if here { "picked" } else { "made on the first save" }).font(t.body).color(t.muted))
            .on_press(move |s: &mut State| if !here { let usual = s.usual_gen_dir(); s.set_gen_dir(&usual) }));
    }
    let (title, about) = match rel {
        Some(rel) => (format!("Move {}", rel.file_name().unwrap_or_default().to_string_lossy()), "Pick the folder it goes into. Nothing is replaced; links from tasks and blocks follow.".to_string()),
        None => ("Save generated files into".to_string(), format!("Pick the folder new results are saved into; now it is {}. Files saved before stay where they are. A folder is made in the project tree or in Media.", crate::workspace::slashed(&current))),
    };
    let inner = col().w_full().padding(22.0).gap(16.0)
        .child(text(title).font(t.heading).color(t.title))
        .child(text(about).font(t.body).color(t.text).w_full().wrap_anywhere())
        .child(col().key("move-scroll").w_full().max_h(396.0).padding(4.0).border(2.0, t.line_dim).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)))
        .child(row().w_full().child(button(t, "prompt-cancel", "Cancel", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel())));
    let dialog = col().key("prompt").role("dialog").label(if saving { "Folder for generated files" } else { "Move file" }).w(660.0).max_w(t.window.0 - 44.0)
        .modal(false, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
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
    let (w, h) = (242.0, items.len() as f32 * 33.0 + 8.0);
    let (left, top) = (x.min(window.0 - w - 8.0).max(8.0), y.min(window.1 - h - 8.0).max(8.0));
    let mut menu = col().key("tree-menu").role("menu").label(format!("Commands for {}", rel.display())).w(w).padding(2.0)
        .pin(Some(left), Some(top), None, None).fill(t.bar).border(2.0, t.focus).focus_group()
        .modal(true, |s: &mut State| s.tree_menu = None);
    for (i, (id, label, cmd, on)) in items.into_iter().enumerate() {
        let mut item = row().key(format!("tree-menu:{id}")).role("menuitem").label(label.to_string()).focusable(on)
            .w_full().h(33.0).px(11.0).items_center().hover_fill(if on { t.selected } else { t.bar }).focus_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .opacity(if on { 1.0 } else { 0.45 })
            .child(text(label.to_string()).font(t.body).color(if cmd == TreeCmd::Delete { t.accent_hi } else { t.text }))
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
    let menu_rel = r.rel.clone();
    // A file being dragged over this folder row.
    let target = is_dir && s.tree_drop.as_deref() == Some(r.rel.as_path());
    let glyph = if !r.is_dir && crate::app::is_image(&r.name) { icon(icons::ASSETS, (11.0, 8.0), 2.0, t.text) } else { glyph };
    let mut item = row().key(path_key("tree", &r.rel)).role("treeitem").label(r.name.clone()).focusable(true)
        .w_full().h(33.0).pl(6.0 + r.depth as f32 * 22.0).pr(11.0).gap(8.0).items_center()
        .border(2.0, if target { t.accent_hi } else if open_here { t.focus } else if selected { t.line_dim } else { t.focus.alpha(0.0) })
        .fill(if selected || target { t.selected } else { t.panel })
        .hover_fill(t.selected)
        .focus_ring(2.0, -2.0, t.focus)
        .focus_fill(t.selected)
        .on_secondary_press(move |s: &mut State, p, _| s.open_tree_menu(&menu_rel, p.x, p.y))
        .child(el().size(11.0, 10.0).center().child(chevron))
        .child(glyph)
        .child(el().shrink().min_w(0.0).opacity(if r.unsupported { 0.45 } else { 1.0 })
            .child(text(r.name.clone()).font(t.body).color(if s.game_dirs.contains(&r.rel) { t.accent_hi } else { t.text }).truncate()))
        .children(s.game_dirs.contains(&r.rel).then(|| game_badge(t, &r.rel)))
        .children((r.is_dir && s.required(&r.rel)).then(|| el().key(path_key("tree-required", &r.rel)).label("Every project has this folder")
            .help("Every project has this folder: it cannot be renamed or deleted. What is inside can.").child(icon(icons::LOCK, (7.0, 8.0), 1.0, t.muted))))
        // A format CedarHub cannot show: the name is faint and the row says so.
        .children(r.unsupported.then(|| el().key(path_key("tree-unsupported", &r.rel)).label("No preview for this format").help("CedarHub cannot show this format")
            .px(4.0).h(18.0).center().border(2.0, t.line_dim).child(text("?").font(t.small).color(t.muted))))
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
            .on_press(|s: &mut State| s.ask_delete()))
        .child(tool("tree-collapse", "Collapse hierarchy: fold every folder", s.rows.iter().any(|r| r.open), icon(icons::COLLAPSE, (7.0, 7.0), 2.0, t.text))
            .on_press(|s: &mut State| s.collapse_tree()))
        .child(tool("tree-filter", if s.settings.hide_unsupported { "Files CedarHub cannot show are hidden: show them" } else { "Hide files CedarHub cannot show (such as .psd), and folders with only such files" },
            has_root, row().gap(2.0).items_center().child(icon(icons::FILE, (11.0, 10.0), 2.0, t.text)).child(text("?").font(t.small).color(t.title)))
            .checked(s.settings.hide_unsupported).border(2.0, if s.settings.hide_unsupported { t.focus } else { t.line_dim })
            .fill(if s.settings.hide_unsupported { t.selected } else { t.bar })
            .on_press(|s: &mut State| s.toggle_unsupported()));
    let inner = col().w_full().grow(1.0).min_h(0.0).padding(16.0)
        .child(col().w_full().pb(11.0).border_sides([0.0, 0.0, 2.0, 0.0], t.line_dim)
            .child(text("PROJECT TREE").font(t.body).color(t.title))
            .child(tools))
        .child(col().key("tree-scroll").w_full().grow(1.0).min_h(0.0).pt(7.0).scroll(ScrollSpec { stick_bottom: false }).child(body).scroll_bar_styled(bars(t, false)));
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
/// Minutes and seconds of a clip time.
fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// Play / pause, the time, a bar to seek on and Loop, for a sound or a video.
fn player_controls(t: &Theme, p: &rune::Player) -> El {
    let (time, duration) = (p.time(), p.duration());
    let done = duration.filter(|d| *d > 0.0).map_or(0.0, |d| (time / d).clamp(0.0, 1.0)) as f32;
    let state = match p.state() {
        rune::PlayerState::Loading => "Loading".to_string(),
        rune::PlayerState::Failed(e) => format!("Cannot play: {e}"),
        rune::PlayerState::Ended => "Ended".to_string(),
        rune::PlayerState::Playing => "Playing".to_string(),
        rune::PlayerState::Ready => "Paused".to_string(),
        _ => String::new(),
    };
    let bar = row().key("player-bar").role("slider").label("Position in the clip").help("Press or drag to move through the clip").focusable(true)
        .grow(1.0).min_w(0.0).h(26.0).border(2.0, t.ink).fill(t.paper_inset).focus_ring(2.0, 2.0, t.accent_hi)
        .child(el().grow(done.max(0.0001)).w(0.0).h_full().fill(t.ink))
        .child(el().grow((1.0 - done).max(0.0001)).w(0.0).h_full())
        .on_drag(|s: &mut State, d: &mut Drag, _: &mut Tx| if d.w > 0.0 { s.player_seek(d.x / d.w) });
    row().w_full().gap(11.0).items_center()
        .child(button(t, "player-play", if p.is_playing() { "Pause" } else { "Play" }, true, true).autofocus().on_press(|s: &mut State| s.player_toggle()))
        .child(text(format!("{} / {}", clock(time), duration.map_or("-:--".to_string(), clock))).key("player-time").font(t.body).color(t.ink))
        .child(bar)
        .child(el().key("player-loop").role("checkbox").label("Loop").focusable(true).checked(p.looping())
            .h(27.0).px(8.0).center().border(2.0, t.ink).fill(if p.looping() { t.ink } else { t.paper }).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text("Loop").font(t.body).color(if p.looping() { t.paper } else { t.ink }))
            .on_press(|s: &mut State| s.player_loop()))
        .child(el().w(132.0).child(text(state).key("player-state").font(t.body).color(t.ink_muted).truncate()))
}

/// The viewer of a file that is not text: a picture, a sound, a video or a 3D model.
fn asset_panel(s: &State, a: &Asset, t: &Theme) -> El {
    let paper_button = |key: String, name: &str, help: &str| {
        el().key(key).role("button").label(help.to_string()).help(help.to_string()).focusable(true)
            .h(27.0).min_w(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text(name.to_string()).font(t.body).color(t.ink))
    };
    let outside = || {
        let mut out = row().gap(8.0).items_center();
        if s.can_send_to_unity() {
            out = out.child(paper_button("asset-to-unity".to_string(), "Export to Unity", "Copy this file into Assets/CedarHub of the Unity project. Asks first; nothing is replaced.").on_press(|s: &mut State| s.ask_to_unity()));
        }
        if s.to_blender_busy.is_some() {
            out = out.child(el().w(330.0).child(busy(s, t, "asset-to-blender-busy", crate::app::Busy::Blender, "Importing into Blender", "", t.ink_muted)));
        } else if s.can_send_to_blender() {
            out = out.child(paper_button("asset-to-blender".to_string(), "To Blender", "Import this model into the scene open in Blender, through its MCP server. Asks first.").on_press(|s: &mut State| s.ask_to_blender()));
        }
        out.child(paper_button("asset-open-outside".to_string(), "Open outside", &format!("Open the file in the application {} has for it", crate::paths::SYSTEM)).on_press_tx(|s: &mut State, tx| s.open_outside(tx)))
    };
    let back = if s.tab == Tab::Media { "< Back" } else { "Close" };
    let back_help = match s.tab {
        Tab::Media => "Back to the folder",
        Tab::Generate => "Close this file; the form and the list stay",
        _ => "Close this file",
    };
    let mut header = row().mx(22.0).h(66.0).gap(16.0).items_center().border_sides([0.0, 0.0, 2.0, 0.0], t.ink)
        .child(paper_button("asset-close".to_string(), back, back_help).on_press(|s: &mut State| s.close_asset()))
        .child(icon(icons::ASSETS, (11.0, 8.0), 2.0, t.ink))
        .child(el().shrink().min_w(0.0).child(text(a.name.clone()).font(t.heading).color(t.ink).truncate()));
    let body = match &a.kind {
        AssetKind::Image(image) => {
            header = header.child(divider(t.ink, 22.0))
                .child(text(format!("{} x {} px", a.size[0], a.size[1])).key("asset-size").font(t.body).color(t.ink_muted));
            // Previous / Next walk the pictures of the same folder.
            if let Some((at, count)) = s.image_place().filter(|(_, count)| *count > 1) {
                header = header.child(divider(t.ink, 22.0))
                    .child(paper_button("asset-prev".to_string(), "<", "Previous picture in this folder (Left)").on_press_tx(|s: &mut State, tx| s.step_image(-1, tx)))
                    .child(text(format!("{} / {count}", at + 1)).key("asset-place").font(t.body).color(t.ink_muted))
                    .child(paper_button("asset-next".to_string(), ">", "Next picture in this folder (Right)").on_press_tx(|s: &mut State, tx| s.step_image(1, tx)));
            }
            header = header.child(divider(t.ink, 22.0))
                .child(paper_button("asset-colors".to_string(), "Colours", "Take the main colours of this picture: keep them as a block, or make your own skin of them").on_press(|s: &mut State| s.ask_swatches()))
                .child(paper_button("asset-vary".to_string(), "Vary...", "Like this one, but...: open the picture form on this picture's prompt. What you save from it names this picture as its source.").on_press(|s: &mut State| s.ask_variation()));
            // Small pictures are pixel art: scale them up without blur.
            let filter = if a.size[0].max(a.size[1]) <= 256 { ImageFilter::Nearest } else { ImageFilter::Linear };
            col().w_full().grow(1.0).min_h(0.0).padding(22.0)
                .child(el().key("asset-image").role("img").label(a.name.clone()).focusable(true).focus_ring(2.0, 2.0, t.accent_hi).w_full().grow(1.0).min_h(0.0)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(filter)
                    .on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                        Key::Left => { s.step_image(-1, tx); true }
                        Key::Right => { s.step_image(1, tx); true }
                        _ => false,
                    }))
        }
        AssetKind::Sound(p, _) => col().key("asset-sound").w_full().grow(1.0).min_h(0.0).padding(22.0).gap(22.0).justify_center()
            .child(row().w_full().justify_center().a11y_hidden().gap(6.0).items_end()
                .children([3.0f32, 6.0, 4.0, 8.0, 5.0, 7.0, 3.0, 6.0, 9.0, 4.0, 6.0, 3.0].into_iter().map(|k| el().w(11.0).h(k * 11.0).fill(if p.is_playing() { t.ink } else { t.ink_muted }))))
            .child(player_controls(t, p)),
        AssetKind::Video(p, _) => col().key("asset-video").w_full().grow(1.0).min_h(0.0).padding(22.0).gap(16.0)
            .child(el().role("img").label(a.name.clone()).w_full().grow(1.0).min_h(0.0).fill(t.ink).video(p, SurfaceFit::Fit))
            .child(player_controls(t, p)),
        AssetKind::Model(m) => {
            let size = m.mesh.size();
            header = header.child(divider(t.ink, 22.0))
                .child(text(format!("{} triangles, {} points", m.mesh.triangles.len(), m.mesh.positions.len())).key("model-count").font(t.body).color(t.ink_muted));
            let step = |key: &str, label: &str, help: &str| paper_button(key.to_string(), label, help);
            col().w_full().grow(1.0).min_h(0.0).padding(22.0).gap(11.0)
                .child(el().key("model-view").role("img").label(format!("{}, drag to turn", a.name)).help("Drag to turn the model").focusable(true)
                    .w_full().grow(1.0).min_h(0.0).cursor(Cursor::Grab).focus_ring(2.0, 2.0, t.accent_hi)
                    .pixels_fit(&m.pixels, SurfaceFit::Fit).image_filter(ImageFilter::Linear)
                    .on_layout_tx(|s: &mut State, r, tx| s.model_size(r[2] * tx.scale(), r[3] * tx.scale()))
                    .on_drag(|s: &mut State, d: &mut Drag, _: &mut Tx| match d.phase {
                        Phase::Down => s.model_grab = s.asset.as_ref().and_then(|a| match &a.kind { AssetKind::Model(m) => Some(m.view), _ => None }).unwrap_or_default(),
                        phase => s.model_turn(d.dx * 0.012, d.dy * 0.012, phase == Phase::Up),
                    })
                    .on_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
                        let turn = match ev.key {
                            Key::Left => (-0.2, 0.0),
                            Key::Right => (0.2, 0.0),
                            Key::Up => (0.0, -0.2),
                            Key::Down => (0.0, 0.2),
                            _ => return false,
                        };
                        s.model_view(|v| v.turned(turn.0, turn.1));
                        true
                    }))
                .child(row().w_full().gap(8.0).items_center()
                    .child(step("model-zoom-out", "-", "Zoom out").on_press(|s: &mut State| s.model_view(|v| v.zoomed(0.8))))
                    .child(step("model-zoom-in", "+", "Zoom in").on_press(|s: &mut State| s.model_view(|v| v.zoomed(1.25))))
                    .child(step("model-reset", "Reset", "Back to the first view").on_press(|s: &mut State| s.model_view(|_| crate::model::View::default())))
                    .child(el().grow(1.0).min_w(0.0).child(text(format!("Size {:.2} x {:.2} x {:.2}. Drag to turn.", size[0], size[1], size[2])).key("model-size").font(t.body).color(t.ink_muted).truncate()))
                    .child(outside()))
        }
        AssetKind::Foreign => {
            let mut note = col().key("asset-foreign").w_full().grow(1.0).min_h(0.0).padding(44.0).gap(16.0).center();
            if let Some(image) = s.thumb(&a.rel, t.scale) {
                note = note.child(el().key("asset-foreign-picture").role("img").label(a.name.clone()).w_full().grow(1.0).min_h(0.0).pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear));
            }
            note = note.child(text("CedarHub does not read this model format itself. It shows OBJ, STL, glTF and GLB.").font(t.body).color(t.ink_muted).w_full().wrap_anywhere());
            if s.blender_busy.is_some() {
                note = note.child(el().w_full().max_w(560.0).child(busy(s, t, "asset-blender-busy", crate::app::Busy::Blender, "Blender is converting a copy for the viewer", "", t.ink)));
            } else if s.can_preview_with_blender() {
                note = note
                    .child(text("Blender on this computer can convert it for the viewer. It runs without a window, runs no scripts from the file and does not change the file.").font(t.body).color(t.ink_muted).w_full().wrap_anywhere())
                    .child(paper_button("asset-blender".to_string(), "Preview with Blender", "Run Blender without a window to show this model here").on_press(|s: &mut State| s.preview_with_blender()));
            } else if crate::blender::converts(&a.name) {
                note = note.child(text("With Blender installed, CedarHub could show it here.").font(t.body).color(t.ink_muted).w_full().wrap_anywhere());
            }
            note.child(outside())
        }
    };
    header = header.child(spacer());
    if matches!(a.kind, AssetKind::Image(_) | AssetKind::Sound(..) | AssetKind::Video(..)) && s.can_send_to_unity() {
        header = header.child(paper_button("asset-to-unity".to_string(), "Export to Unity", "Copy this file into Assets/CedarHub of the Unity project. Asks first; nothing is replaced.").on_press(|s: &mut State| s.ask_to_unity()));
    }
    header = header.child(text(crate::stats::size(a.bytes as u64)).font(t.body).color(t.ink_muted));
    if !s.locked(&a.rel) {
        header = header.child(paper_button("asset-delete".to_string(), "Delete", &format!("Delete this file. Asks first; it moves to {}.", crate::paths::TRASH)).on_press(|s: &mut State| s.ask_delete_asset()));
    }
    // What the project keeps about the file: stars, when it was made, a description, what it
    // was generated from, comments. All of it is in the project database, not in the file.
    let mut stars = row().key("asset-stars").role("group").label(format!("{} of 3 stars", s.asset_meta.rating)).gap(4.0).items_center();
    for n in 1..=crate::store::MAX_STARS {
        let on = s.asset_meta.rating >= n;
        stars = stars.child(el().key(format!("asset-star:{n}")).role("button").label(format!("{n} of 3 stars; the same again takes the stars away")).focusable(true)
            .size(27.0, 27.0).center().focus_ring(2.0, 2.0, t.accent_hi)
            .child(icon(icons::STAR, (7.0, 7.0), 3.0, if on { t.accent } else { t.ink_muted }))
            .on_press(move |s: &mut State| s.set_rating(n)));
    }
    let label = |name: &str| text(name.to_uppercase()).font(t.small).color(t.ink_muted);
    let mut info = col().key("asset-info").w_full().gap(11.0).pr(11.0)
        .child(col().gap(4.0).child(label("Stars")).child(stars));
    if !s.asset_created.is_empty() {
        info = info.child(col().gap(4.0).child(label("Created")).child(text(s.asset_created.clone()).key("asset-created").font(t.body).color(t.ink)));
    }
    let dirty = s.description_dirty();
    info = info.child(col().w_full().gap(4.0)
        .child(row().w_full().items_center().child(label("Description")).child(spacer())
            .children(dirty.then(|| el().key("asset-desc-save").role("button").label("Save the description").focusable(true)
                .h(22.0).px(6.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text("Save").font(t.small).color(t.ink))
                .on_press(|s: &mut State| s.save_description()))))
        .child(col().w_full().min_h(88.0).max_h(176.0).padding(6.0).fill(t.paper_inset).border(2.0, t.ink_muted).scroll(ScrollSpec { stick_bottom: false })
            .child(text_input(&s.asset_desc, t.body).key("asset-desc").label("Description of this file").color(t.ink)
                .placeholder("What is in it, what it is for. Kept when you move on.".to_string(), t.ink_muted).w_full()
                .caret(t.accent_hi, t.focus.alpha(0.45))
                .on_edit(|s: &mut State| &mut s.asset_desc))
            .scroll_bar_styled(bars(t, true))));
    if !s.asset_meta.prompt.is_empty() {
        info = info.child(col().key("asset-generated").w_full().gap(4.0)
            .child(label("Generated from"))
            .child(text(s.asset_meta.prompt.clone()).key("asset-prompt").font(t.body).color(t.ink).w_full().wrap_anywhere())
            .child(text(s.asset_meta.settings.clone()).key("asset-gen-settings").font(t.body).color(t.ink_muted).w_full().wrap_anywhere()));
    }
    // The history of a generated picture: what it was made from, and what was made from it.
    if !s.asset_meta.parent.is_empty() || !s.asset_children.is_empty() {
        let link = |key: String, path: &str| {
            let (go, name) = (std::path::PathBuf::from(path), path.rsplit('/').next().unwrap_or(path).to_string());
            row().key(key).role("link").label(format!("Open {path}")).help(path.to_string()).focusable(true)
                .w_full().min_h(27.0).px(6.0).items_center().border(2.0, t.ink_muted).fill(t.paper_inset).hover_border(t.accent_hi).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text(name).font(t.body).color(t.ink).truncate())
                .on_press_tx(move |s: &mut State, tx| s.open_media(&go, tx))
        };
        let mut history = col().key("asset-history").w_full().gap(4.0);
        if !s.asset_meta.parent.is_empty() {
            history = history.child(label("Made from")).child(link("asset-parent".to_string(), &s.asset_meta.parent));
        }
        if !s.asset_children.is_empty() {
            history = history.child(label(&format!("Variations ({})", s.asset_children.len())));
            for (i, path) in s.asset_children.iter().take(12).enumerate() {
                history = history.child(link(format!("asset-child:{i}"), path));
            }
        }
        info = info.child(history);
    }
    let mut comments = col().key("asset-comments").role("list").label("Comments").w_full().gap(6.0);
    for c in &s.asset_comments {
        let id = c.id;
        comments = comments.child(col().w_full().gap(2.0).padding(6.0).border(2.0, t.paper_line)
            .child(row().w_full().items_center()
                .child(text(c.at.clone()).font(t.small).color(t.ink_muted))
                .child(spacer())
                .child(el().key(format!("comment-delete:{id}")).role("button").label("Delete this comment").focusable(true)
                    .size(18.0, 18.0).center().focus_ring(2.0, 2.0, t.accent_hi)
                    .child(text("x").font(t.small).color(t.ink_muted))
                    .on_press(move |s: &mut State| s.delete_comment(id))))
            .child(text(c.body.clone()).font(t.body).color(t.ink).w_full().wrap_anywhere()));
    }
    info = info.child(col().w_full().gap(4.0)
        .child(label(&format!("Comments ({})", s.asset_comments.len())))
        .child(comments)
        .child(in_box(t, boxed_input(t, &s.comment_edit, "comment-new", "New comment on this file", "+ comment, Return")
            .on_edit(|s: &mut State| &mut s.comment_edit)
            .on_submit(|s: &mut State, _| s.add_comment())).w_full()));
    let side = col().key("asset-info-scroll").w(308.0).h_full().py(16.0).pl(16.0).border_sides([0.0, 0.0, 0.0, 2.0], t.ink_muted)
        .scroll(ScrollSpec { stick_bottom: false }).child(info).scroll_bar_styled(bars(t, true));
    let body = row().w_full().grow(1.0).min_h(0.0).pr(22.0).child(col().grow(1.0).min_w(0.0).h_full().child(body)).child(side);
    // Tags: kept in the project database, found again by the search in Media.
    let mut tags = row().key("asset-tags").role("group").label("Tags of this file").mx(22.0).py(8.0).gap(6.0).items_center().flex_wrap()
        .border_sides([0.0, 0.0, 2.0, 0.0], t.ink_muted)
        .child(text("Tags").font(t.body).color(t.ink_muted));
    for name in &s.asset_tags {
        let cut = name.clone();
        tags = tags.child(row().gap(0.0).items_center()
            .child(tag_chip(t, name, s.file_tag_color(name)).key(format!("file-tag:{name}")))
            .child(el().key(format!("file-untag:{name}")).role("button").label(format!("Remove the tag {name}")).focusable(true)
                .size(22.0, 22.0).center().border(2.0, t.ink_muted).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text("x").font(t.small).color(t.ink))
                .on_press(move |s: &mut State| s.remove_file_tag(&cut))));
    }
    // A press on the field opens the picker: the tags the project has already, narrowed by
    // what is typed; the typed text itself is offered as a new tag when there is no such tag
    // (Return makes it). A press on a tag keeps the field focused, so several can be picked.
    let mut picker = row().key("file-tag-picker").grow(1.0).min_w(176.0).gap(6.0).items_center().flex_wrap()
        .on_focus_within_change(|s: &mut State, within, _| s.tag_picking = within)
        .child(el().w(176.0).child(in_box(t, boxed_input(t, &s.file_tag_edit, "file-tag-new", "Tag for this file: pick one, or type a new one and press Return", "+ tag, Return")
            .on_edit(|s: &mut State| &mut s.file_tag_edit)
            .on_submit(|s: &mut State, tx| { s.add_file_tag(); tx.focus("file-tag-new", false); })).w_full()));
    if s.tag_picking {
        let (known, fresh) = s.tag_choices();
        if known.is_empty() && fresh.is_none() {
            picker = picker.child(text(if s.file_tag_edit.text.trim().is_empty() { "no other tags yet: type one, Return" } else { "this file has that tag" }).font(t.small).color(t.ink_muted));
        }
        let mut offers = row().key("file-tag-offers").role("listbox").label("Tags of the project").gap(6.0).items_center().flex_wrap().preserve_focus_on_press(true);
        for name in known {
            let pick = name.clone();
            offers = offers.child(el().key(format!("file-tag-pick:{name}")).role("option").label(format!("Add the tag {name}")).focusable(true).keyboard_focus_only()
                .px(6.0).h(22.0).center().border(2.0, t.ink_muted).hover_fill(t.paper_inset).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text(format!("+ {name}")).font(t.small).color(t.ink))
                .on_press(move |s: &mut State| s.pick_file_tag(&pick)));
        }
        if let Some(name) = fresh {
            let pick = name.clone();
            offers = offers.child(el().key("file-tag-create").role("option").label(format!("Create the tag {name} and add it")).focusable(true).keyboard_focus_only()
                .px(6.0).h(22.0).center().fill(t.ink).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text(format!("+ new: {name}")).font(t.small).color(t.paper))
                .on_press(move |s: &mut State| s.pick_file_tag(&pick)));
        }
        picker = picker.child(offers);
    }
    tags = tags.child(picker);
    let inner = col().w_full().grow(1.0).min_h(0.0).child(header).child(tags).child(body);
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.muted, t.paper, inner))
}

/// The diagrams of the open document, drawn from its text as it is in the editor: the whole
/// file for a Mermaid file, each ```` ```mermaid ```` block for Markdown. `None` when there are none.
fn diagram_pane(doc: &crate::app::Doc, t: &Theme) -> Option<El> {
    let sources = if markdown::is_diagram(&doc.name) { vec![doc.edit.text.clone()] } else if markdown::is_markdown(&doc.name) { markdown::mermaid_blocks(&doc.edit.text) } else { Vec::new() };
    if sources.is_empty() {
        return None;
    }
    // The diagram takes the paper and ink of the page and the pixel font.
    let mut style = rune_mermaid::DiagramStyle::neutral(false).min_scale(0.5);
    (style.text, style.muted, style.line) = (t.ink, t.ink_muted, t.ink);
    (style.surface, style.surface_border) = (t.paper_inset, t.ink_muted);
    (style.node_fill, style.node_border, style.cluster_fill) = (t.paper, t.ink, t.paper_line);
    (style.note_fill, style.note_border) = (t.paper_line, t.ink_muted);
    (style.font, style.max_width) = (t.body, 660.0);
    let mut list = col().w_full().gap(16.0).pr(11.0);
    for (i, src) in sources.iter().enumerate() {
        list = list.child(match rune_mermaid::try_render(src, &style) {
            Ok(drawn) => col().key(format!("diagram:{i}")).role("img").label(format!("Diagram {}", i + 1)).w_full().child(drawn),
            Err(e) => col().key(format!("diagram-error:{i}")).w_full().padding(11.0).border(2.0, t.accent)
                .child(text(format!("Diagram {}: {e}", i + 1)).font(t.body).color(t.accent).w_full().wrap_anywhere()),
        });
    }
    Some(col().key("diagram-pane").w(0.0).grow(1.0).min_w(0.0).h_full().border_sides([0.0, 0.0, 0.0, 2.0], t.ink_muted)
        .child(row().w_full().h(33.0).px(11.0).items_center().child(text(if sources.len() == 1 { "DIAGRAM".to_string() } else { format!("{} DIAGRAMS", sources.len()) }).font(t.small).color(t.ink_muted)))
        .child(col().key("diagram-scroll").w_full().grow(1.0).min_h(0.0).padding(11.0).scroll_xy().child(list).scroll_bars_xy_styled(bars(t, true), bars(t, true).horizontal())))
}

/// One card of the game page's dashboard.
fn game_card(t: &Theme, key: &str, title: &str, body: El) -> El {
    col().key(format!("game-{key}")).role("group").label(title.to_string()).w_full().padding(16.0).gap(8.0)
        .border(2.0, t.line).fill(t.panel)
        .child(text(title.to_uppercase()).font(t.body).color(t.title))
        .child(body)
}

/// The game's page: what the game is (fields the user fills in), its screenshots taking turns,
/// and a dashboard of the project.
fn game_panel(s: &State, t: &Theme, page: &crate::app::GamePage, scale: f32) -> El {
    let dirty = page.dirty();
    let name = s.root.as_ref().map(|r| r.name()).unwrap_or_default();
    let status = if dirty {
        row().key("game-unsaved").gap(8.0).items_center()
            .child(el().size(11.0, 11.0).fill(t.accent_hi))
            .child(text("Unsaved").font(t.body).color(t.accent))
    } else {
        row().child(text("Saved").font(t.body).color(t.ink_muted))
    };
    let header = row().mx(22.0).h(66.0).gap(11.0).items_center().border_sides([0.0, 0.0, 2.0, 0.0], t.ink)
        .child(icon(icons::SPARK, (9.0, 9.0), 2.0, t.ink))
        .child(el().shrink().min_w(0.0).child(text(name).key("game-title").font(t.heading).color(t.ink).truncate()))
        .child(divider(t.ink, 22.0))
        .child(status)
        .child(spacer())
        .child(button(t, "game-revert", "Revert", false, true).disabled(!dirty).opacity(if dirty { 1.0 } else { 0.45 })
            .help("Drop the unsaved edits of the description").on_press(|s: &mut State| s.revert_game()))
        .child(button(t, "game-save", "Save", true, true).disabled(!dirty).opacity(if dirty { 1.0 } else { 0.45 })
            .help("Save the description (Cmd+S)").on_press(|s: &mut State| { s.save_game(); }));

    // Screenshots: three panels; every few seconds each one moves on to the next picture.
    let mut shots = row().key("game-shots").role("list").label("Screenshots").w_full().gap(11.0).animated_changes();
    if page.shots.is_empty() {
        shots = shots.child(el().key("game-shots-none").w_full().h(120.0).px(16.0).center().border(2.0, t.ink_muted)
            .child(text("No screenshots yet. Put pictures into a screenshots/ folder of the project and they show here, taking turns.").font(t.body).color(t.ink_muted).w_full().wrap_anywhere()));
    }
    for panel in 0..crate::app::GamePage::PANELS {
        let Some(rel) = page.shot(panel) else { continue };
        let label = rel.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let open = rel.clone();
        let picture = match s.shot(rel, scale) {
            Some(image) => el().w_full().h_full().pixels_fit(image.pixels(), SurfaceFit::Fit),
            None => el().w_full().h_full().center().child(text("?").font(t.heading).color(t.ink_muted)),
        };
        // The picture is keyed by its file, so a turn mounts the new one and unmounts the old
        // one: both are pinned over the panel and cross while one slides in and one fades out.
        let picture = el().key(path_key(&format!("game-shot:{panel}"), rel)).role("img").label(format!("Screenshot {label}"))
            .pin(Some(4.0), Some(4.0), Some(4.0), Some(4.0))
            .transition(Transition::offset(22.0, 0.0).combined(Transition::opacity()))
            .transition_motion(Curve::tween(0.6, Easing::EASE_OUT), Curve::tween(0.45, Easing::EASE_IN))
            .child(picture);
        shots = shots.child(el().key(format!("game-panel:{panel}")).role("button").label(format!("Open the screenshot {label}")).focusable(true)
            .grow(1.0).w(0.0).min_w(0.0).h(198.0).fill(t.bar).border(2.0, t.ink).focus_ring(2.0, 2.0, t.focus)
            .on_press_tx(move |s: &mut State, tx| {
                s.set_tab(Tab::Files);
                s.selected = Some(open.clone());
                s.request(Intent::Open(open.clone()), tx);
            })
            .child(picture));
    }
    let shots_note = (!page.shots.is_empty()).then(|| {
        let from = page.shots[0].parent().map(|p| p.display().to_string()).unwrap_or_default();
        let turns = if page.turns() { format!(", a new one every {} seconds", crate::app::GamePage::TURN_SECONDS) } else { String::new() };
        text(format!("{} pictures from {from}/{turns}", page.shots.len())).key("game-shots-note").font(t.body).color(t.ink_muted)
    });

    // The description.
    let mut fields = col().key("game-fields").role("group").label("About the game").grow(1.4).w(0.0).min_w(0.0).gap(11.0);
    for (i, (id, label, hint)) in crate::game::FIELDS.iter().enumerate() {
        let Some(edit) = page.fields.get(i) else { continue };
        let tall = matches!(*id, "story" | "core_loop" | "setting" | "art_style");
        fields = fields.child(col().w_full().gap(4.0)
            .child(text(label.to_string()).font(t.body).color(t.ink))
            .child(col().key(format!("game-field-scroll:{id}")).w_full().h(if tall { 143.0 } else { 77.0 }).padding(8.0).fill(t.paper_inset).border(2.0, t.ink_muted)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(text_input(edit, t.body).key(format!("game-field:{id}")).label(label.to_string()).color(t.ink)
                    .placeholder(hint.to_string(), t.ink_muted).w_full().caret(t.accent_hi, t.focus.alpha(0.45))
                    .on_edit(move |s: &mut State| &mut s.game_page.as_mut().expect("the page is open").fields[i]))
                .scroll_bar_styled(bars(t, true))));
    }

    // The dashboard.
    let quiet = |n: usize| if n == 0 { t.muted } else { t.text };
    let line = |key: &str, name: &str, value: String, color: Color| row().w_full().gap(11.0).items_center()
        .child(el().grow(1.0).min_w(0.0).child(text(name.to_string()).font(t.body).color(t.muted).truncate()))
        .child(text(value).key(format!("game-stat:{key}")).font(t.body).color(color));
    let k = crate::stats::tracker(&s.tasks, &s.tags, &s.today);
    let status_colors = [t.muted, t.tags[4], t.accent_hi, t.tags[2]];
    let parts: Vec<(usize, Color)> = k.by_status.iter().enumerate().map(|(i, (_, n))| (*n, status_colors[i % status_colors.len()])).collect();
    let mut tasks = col().w_full().gap(6.0)
        .child(row().w_full().gap(11.0).items_end()
            .child(text(k.open.to_string()).key("game-stat:open").font(t.display).color(t.text))
            .child(text(format!("open of {}", k.total)).font(t.body).color(t.muted)))
        .child(share_bar(t, &parts));
    for (i, (name, n)) in k.by_status.iter().enumerate() {
        tasks = tasks.child(row().w_full().gap(8.0).items_center()
            .child(el().size(11.0, 11.0).fill(status_colors[i % status_colors.len()]))
            .child(el().grow(1.0).min_w(0.0).child(text(name.to_string()).font(t.body).color(t.muted)))
            .child(text(n.to_string()).font(t.body).color(quiet(*n))));
    }
    let tasks = tasks
        .child(line("overdue", "Overdue", k.overdue.to_string(), if k.overdue == 0 { t.muted } else { t.accent_hi }))
        .child(line("due-soon", "Due in 7 days", k.due_soon.to_string(), quiet(k.due_soon)))
        .child(line("done-7", "Done in 7 days", k.done_7_days.to_string(), quiet(k.done_7_days)));

    let mut next = col().w_full().gap(4.0);
    let upcoming = s.next_tasks(3);
    if upcoming.is_empty() {
        next = next.child(text("No open tasks.").key("game-next-none").font(t.body).color(t.muted));
    }
    for (i, task) in upcoming.iter().enumerate() {
        let open = task.id.clone();
        let late = task.due_date.as_deref().is_some_and(|d| d < s.today.as_str());
        let due = task.due_date.clone().map(|d| if late { format!("{d} overdue") } else { d }).unwrap_or_default();
        next = next.child(row().key(format!("game-next:{}", i + 1)).role("button").label(format!("Open the task {}", task.title)).focusable(true)
            .w_full().h(33.0).px(8.0).gap(11.0).items_center().hover_fill(t.selected).focus_ring(2.0, 2.0, t.focus)
            .on_press_tx(move |s: &mut State, tx| {
                s.set_tab(Tab::Tasks);
                s.request(Intent::Record(Kind::Task, open.clone()), tx)
            })
            .child(text(format!("{}.", i + 1)).font(t.body).color(t.muted))
            .child(el().grow(1.0).min_w(0.0).child(text(task.title.clone()).font(t.body).color(t.text).truncate()))
            .child(text(due).font(t.body).color(if late { t.accent_hi } else { t.muted })));
    }

    let unity = match &s.unity {
        Some(u) => col().w_full().gap(6.0)
            .child(line("unity-version", "Editor", u.version.clone(), t.text))
            .child(line("unity-scenes", "Scenes", u.scenes.to_string(), t.text))
            .child(line("unity-prefabs", "Prefabs", u.prefabs.to_string(), t.text))
            .child(line("unity-scripts", "Scripts", u.scripts.to_string(), t.text))
            .child(line("unity-assets", "Files in Assets", format!("{} ({})", u.assets, crate::stats::size(u.bytes)), t.text)),
        None => col().w_full().child(text("No Unity project found.").font(t.body).color(t.muted)),
    };

    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let month = crate::spend::summary(&s.spending, now.saturating_sub(30 * 24 * 3600));
    let (requests, results) = month.iter().fold((0, 0), |(a, b), l| (a + l.requests, b + l.results));
    let documents = s.documents.len();
    let work = col().w_full().gap(6.0)
        .child(line("blocks", "Design blocks", s.blocks.len().to_string(), quiet(s.blocks.len())))
        .child(line("documents", "Design documents", documents.to_string(), quiet(documents)))
        .child(line("inbox", "Waiting in the Inbox", s.proposals.len().to_string(), if s.proposals.is_empty() { t.muted } else { t.accent_hi }))
        .child(line("generated", "Generations in 30 days", format!("{requests} requests, {results} results"), quiet(requests as usize)));

    let dashboard = col().key("game-dashboard").role("group").label("Dashboard").grow(1.0).w(0.0).min_w(0.0).gap(11.0)
        .child(game_card(t, "tasks", "Tasks", tasks))
        .child(game_card(t, "next", "Next up", next))
        .child(game_card(t, "unity", "Unity project", unity))
        .child(game_card(t, "work", "Design and generation", work));

    let body = col().w_full().gap(16.0)
        .child(shots)
        .children(shots_note)
        .child(row().w_full().gap(22.0).items_start().child(fields).child(dashboard));
    let inner = col().w_full().grow(1.0).min_h(0.0)
        .child(header)
        .child(col().key("game-scroll").w_full().grow(1.0).min_h(0.0).px(22.0).py(16.0).scroll(ScrollSpec { stick_bottom: false }).child(body).scroll_bar_styled(bars(t, true)));
    col().key("game-page").role("group").label("The game").grow(1.0).h_full().min_w(0.0).child(t.frame(t.line, t.paper, inner))
}

/// The Overview tab: the game's page, or the two ways to a project when none is open.
fn overview_panel(s: &State, t: &Theme, scale: f32) -> El {
    if let Some(page) = &s.game_page {
        return game_panel(s, t, page, scale);
    }
    let inner = col().w_full().grow(1.0).center().gap(22.0)
        .child(text("No project is open.").font(t.heading).color(t.ink))
        .child(row().gap(16.0)
            .child(button(t, "overview-choose", "Open a folder", false, true).on_press_tx(|s: &mut State, tx| s.request(Intent::ChooseRoot, tx)))
            .child(button(t, "overview-new", "New project", true, true).on_press_tx(|s: &mut State, tx| s.request(Intent::NewProject, tx))));
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.muted, t.paper, inner))
}

fn editor_panel(s: &State, t: &Theme) -> El {
    if let Some(asset) = &s.asset {
        return asset_panel(s, asset, t);
    }
    let Some(doc) = &s.doc else {
        let hint = if s.root.is_some() { "Select a file in the project tree." } else { "Choose a project folder to start." };
        let inner = col().w_full().grow(1.0).center().child(text(hint).font(t.body).color(t.ink_muted));
        return col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.muted, t.paper, inner));
    };
    let dirty = doc.dirty();
    let status = if s.locked(&doc.rel) {
        row().key("doc-read-only").child(text("Read only (Unity project)").font(t.body).color(t.accent))
    } else if dirty {
        row().gap(8.0).items_center()
            .child(el().size(11.0, 11.0).fill(t.accent_hi))
            .child(text("Unsaved").font(t.body).color(t.accent))
    } else {
        row().child(text("Saved").font(t.body).color(t.ink_muted))
    };
    let save = button(t, "save", "Save", true, true).disabled(!dirty).opacity(if dirty { 1.0 } else { 0.45 })
        .help("Save (Cmd+S)").on_press(|s: &mut State| { s.save(); });
    let header = row().mx(22.0).h(66.0).gap(11.0).items_center().border_sides([0.0, 0.0, 2.0, 0.0], t.ink)
        .child(icon(icons::FILE, (11.0, 10.0), 2.0, t.ink))
        .child(text(doc.name.clone()).font(t.heading).color(t.ink).truncate())
        .child(divider(t.ink, 22.0))
        .child(status)
        .child(spacer())
        .child(wrap_toggle(s, t, true))
        .child(history_buttons(s, t));
    let has_diagrams = markdown::is_diagram(&doc.name) || (markdown::is_markdown(&doc.name) && !markdown::mermaid_blocks(&doc.edit.text).is_empty());
    let header = if has_diagrams {
        let on = s.settings.diagrams;
        header.child(el().key("diagrams").role("checkbox").label("Show diagrams").help("Draw the Mermaid diagrams of this text beside it").focusable(true).checked(on)
            .h(27.0).px(8.0).center().border(2.0, t.ink).fill(if on { t.ink } else { t.paper }).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text("Diagram").font(t.body).color(if on { t.paper } else { t.ink }))
            .on_press(|s: &mut State| s.toggle_diagrams()))
    } else {
        header
    };
    let header = if s.can_format() { header.child(beautify_button(t)) } else { header }.child(save);
    let ai_row = ai_row(s, t).map(|row| row.mx(22.0).border_sides([0.0, 0.0, 2.0, 0.0], t.ink_muted));
    let field = unwrapped(s, text_input(&doc.edit, t.body).key("editor").label(doc.name.clone()).color(t.ink))
        .w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(|s: &mut State| match s.doc.as_mut() {
            Some(doc) => &mut doc.edit,
            None => &mut s.scratch,
        })
        // Return in a field without `on_submit` goes to the default button; an editor types a newline.
        .on_submit(|s: &mut State, _| if let Some(doc) = s.doc.as_mut() { doc.edit.insert("\n") })
        // A pasted screenshot becomes a file in attachments/ and an image line.
        .on_input_paste(|s: &mut State, content, _| s.paste_picture(content));
    let field = if live_preview(&doc.name, &doc.edit) { decorated(field, &doc.edit, &doc.rel, t, s) } else { field };
    let tools = s.can_format();
    // Room under the last line, so the floating toolbar never hides it.
    let viewport = scroll_text(s, t, col().key(path_key("editor-scroll", &doc.rel)).w_full().grow(1.0).min_h(0.0)
        .child(col().w_full().padding(22.0).pb(if tools && s.editing { 88.0 } else { 22.0 }).child(field)));
    // Diagrams draw beside the text they come from.
    let area = match diagram_pane(doc, t).filter(|_| s.settings.diagrams) {
        Some(pane) => row().w_full().grow(1.0).min_h(0.0).child(col().w(0.0).grow(1.0).min_w(0.0).h_full().child(edit_area(s, t, tools, viewport))).child(pane),
        None => edit_area(s, t, tools, viewport),
    };
    let wiki = wiki_row(s, t);
    let inner = col().w_full().grow(1.0).min_h(0.0).child(header).children(ai_row).children(wiki).child(area);
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.muted, t.paper, inner))
}

/// The Wrap switch of a text editor: on, long lines wrap at the editor width; off, they run on
/// and the editor scrolls sideways. It is one setting for every editor.
fn wrap_toggle(s: &State, t: &Theme, on_paper: bool) -> El {
    let on = s.settings.text_wrap;
    let (fg, line, fill) = match (on_paper, on) {
        (true, true) => (t.paper, t.ink, t.ink),
        (true, false) => (t.ink, t.ink, t.paper),
        (false, true) => (t.text, t.muted, t.selected),
        (false, false) => (t.muted, t.line_dim, t.bar),
    };
    el().key("wrap").role("switch").label("Text wrap").help("Wrap long lines. Off: lines run on and the editor scrolls sideways.").checked(on).focusable(true)
        .h(if on_paper { 38.0 } else { 33.0 }).px(11.0).center().border(2.0, line).fill(fill).focus_ring(2.0, 2.0, t.focus)
        .child(text(if on_paper { "Wrap" } else if on { "On" } else { "Off" }).font(t.body).color(fg))
        .on_press(|s: &mut State| s.toggle_wrap())
}

/// An editor field as the Wrap setting says: wrapped at its width, or with lines running on.
fn unwrapped(s: &State, field: El) -> El {
    if s.settings.text_wrap { field } else { field.nowrap() }
}

/// The scroll viewport of an editor, with its scroll bars: down only while lines wrap, both
/// ways when they run on.
fn scroll_text(s: &State, t: &Theme, viewport: El) -> El {
    let viewport = viewport.scroll(ScrollSpec { stick_bottom: false });
    if s.settings.text_wrap {
        viewport.scroll_bar_styled(bars(t, true))
    } else {
        viewport.scroll_xy().scroll_bars_xy_styled(bars(t, true), bars(t, true).horizontal())
    }
}

/// The look of every scroll bar: a thin thumb over the edge of its viewport, shown whenever
/// the content does not fit, brighter under the pointer. `on_paper` picks ink or panel colours.
fn bars(t: &Theme, on_paper: bool) -> ScrollBarStyle {
    let (thumb, hover) = if on_paper { (t.ink_muted, t.accent) } else { (t.line_dim, t.muted) };
    ScrollBarStyle::native(thumb, hover).inside().always_visible().webkit_parts(10.0, 2.0, 4.0).min_thumb(33.0)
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

/// The AI buttons of a text: the same set wherever text is edited (a file, the notes of a task,
/// the text of a block, a field of the project's overview). They are filled and carry the AI
/// spark, so they are not taken for the plain commands: these send text away, after asking.
fn ai_row(s: &State, t: &Theme) -> Option<El> {
    s.ai_place()?;
    let chip = |id: &str, name: &str, help: &str| row().key(format!("text-ai:{id}")).role("button").label(help.to_string()).help(help.to_string()).focusable(true)
        .h(33.0).pl(8.0).pr(11.0).gap(8.0).items_center().fill(t.bar).border(2.0, t.accent).hover_fill(t.selected).hover_border(t.accent_hi).focus_ring(2.0, 2.0, t.accent_hi)
        .child(icon(icons::SPARK, (9.0, 9.0), 2.0, t.accent_hi))
        .child(text(name.to_string()).font(t.body).color(t.text));
    Some(row().key("text-ai").role("toolbar").label("AI").py(8.0).gap(8.0).items_center().flex_wrap()
        .preserve_focus_on_press(true)
        .child(text("AI").font(t.body).color(t.ink_muted))
        .child(chip("develop", "Develop idea", "AI: develop the selected idea (or the whole text) into a fuller text. Asks first.").on_press(|s: &mut State| s.ask_ai_edit(Some(crate::ai::Edit::Develop))))
        .child(chip("format", "Format", "AI: structure and format the selection (or the whole text), adding nothing. Asks first.").on_press(|s: &mut State| s.ask_ai_edit(Some(crate::ai::Edit::Tidy))))
        .child(chip("translate", "Translate RU/ENG", "AI: translate the selection (or the whole text) into Russian or English. Asks first.").on_press(|s: &mut State| s.ask_ai_edit(None)))
        .child(el().grow(1.0).min_w(0.0).child(text("the selection, or the whole text").font(t.small).color(t.ink_muted).truncate())))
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
    // A picture: one of the project's, or a new one from the disk.
    bar = bar.child(divider(t.line_dim, 22.0))
        .child(small_button(t, "format:image".to_string(), "Img", "Insert a picture: one of the project's, or a new one from the disk").keyboard_focus_only()
            .on_press(|s: &mut State| s.ask_picture()))
        .child(small_button(t, "format:wiki".to_string(), "[[ ]]", "Insert a link to a block, a task, a document or a file (Cmd+Shift+K)").keyboard_focus_only()
            .on_press(|s: &mut State| s.ask_palette(true)));
    bar
}

/// Beautify, in the header of a Markdown editor. A press keeps the editor focused.
fn beautify_button(t: &Theme) -> El {
    let name = "Beautify: align tables and tidy spacing (Cmd+Shift+F)";
    row().preserve_focus_on_press(true)
        .child(el().key("beautify").role("button").label(name).help(name).focusable(true).keyboard_focus_only()
            .h(38.0).px(11.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.focus)
            .child(text("Beautify").font(t.body).color(t.ink))
            .on_press(|s: &mut State| s.beautify()))
}

/// A text viewport with the formatting toolbar floating over its bottom. The toolbar shows
/// only while the focus is in the text or on the toolbar itself.
fn edit_area(s: &State, t: &Theme, tools: bool, viewport: El) -> El {
    let mut area = col().key("edit-area").w_full().grow(1.0).min_h(0.0)
        .on_focus_within_change(|s: &mut State, within, _| s.editing = within)
        .child(viewport);
    if tools && s.editing {
        area = area.child(row().pin(Some(0.0), None, Some(0.0), Some(18.0)).justify_center().child(format_bar(t)));
    }
    area
}

/// Live preview is on for Markdown files small enough to rescan on every edit.
pub fn live_preview(name: &str, edit: &TextEdit) -> bool {
    markdown::is_markdown(name) && edit.text.len() <= 256 * 1024
}

/// Styles the Markdown source in `field` in place: the text stays the raw source, and
/// headings, markers, emphasis, code, quotes and images are drawn over it.
/// Images are looked up relative to the folder of `base`, a path in the project.
fn decorated(mut field: El, edit: &TextEdit, base: &Path, t: &Theme, s: &State) -> El {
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
            Mark::Heading(1) => spans.push(Span::new(a, b).size(h1)),
            Mark::Heading(2) => spans.push(Span::new(a, b).size(h2)),
            Mark::Heading(_) => spans.push(Span::new(a, b).color(t.accent)),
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
            Mark::Strong => spans.push(Span::new(a, b).color(t.accent)),
            Mark::Emphasis | Mark::Link => spans.push(Span::new(a, b).underline(t.ink)),
            Mark::Code => field = field.span_box(a..b, SpanBox::new().bg(t.paper_line).radius(0.0)),
            Mark::CodeLine => fills.push(LineFill::new(a, b).bg(t.paper_inset).radius(0.0)),
            Mark::Quote => fills.push(LineFill::new(a, b).left_bar(2.0, t.accent)),
            Mark::Image { alt } => {
                // `![alt](target)`: the target follows the alt text and `](`.
                let target = src[alt.end + 2..b].trim_end().trim_end_matches(')');
                let target = target.split_once(" \"").map_or(target, |(path, _title)| path);
                if let Some(image) = s.inline_image(base, target)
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
fn busy(s: &State, t: &Theme, key: &str, kind: crate::app::Busy, label: &str, detail: &str, ink: Color) -> El {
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
    let sep = || text("|").font(t.body).color(t.line_dim);
    let mut bar = row().key("status").w_full().h(33.0).px(22.0).gap(16.0).items_center().fill(t.bar)
        .border_sides([2.0, 0.0, 0.0, 0.0], t.bar_line);
    if s.tab == Tab::Documents {
        bar = bar.child(text(format!("{} documents", s.documents.len())).key("record-count").font(t.body).color(t.muted));
    }
    if s.tab == Tab::Inbox {
        bar = bar.child(text(format!("{} proposals waiting", s.proposals.len())).key("record-count").font(t.body).color(t.muted));
    }
    if let Some(kind) = s.tab.kind() {
        let summary = match kind {
            Kind::Task => format!("{} tasks, {} open", s.tasks.len(), s.tasks.iter().filter(|t| t.status != "done").count()),
            _ => format!("{} blocks", s.blocks.len()),
        };
        bar = bar.child(text(summary).key("record-count").font(t.body).color(t.muted));
    }
    if let Some(doc) = s.doc.as_ref().filter(|_| s.tab == Tab::Files) {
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
    if let Some(asset) = s.asset.as_ref().filter(|_| s.tab == Tab::Files) {
        let (tag, _) = file_kind(&asset.name);
        bar = bar
            .child(el().px(4.0).py(3.0).border(2.0, t.muted).child(text(tag).font(t.small).color(t.muted)))
            .child(text(asset.kind.label()).font(t.body).color(t.muted));
    }
    // Work in the background shows here from every screen, also when its own panel is hidden.
    {
        use crate::app::Busy;
        let names = [(Busy::Generate, "Generating"), (Busy::Ai, "AI is answering"), (Busy::Chat, "AI chat is answering"), (Busy::Blender, "Blender is working"), (Busy::Unity, "Unity is working"), (Busy::Models, "Asking for models"), (Busy::Update, "Update"), (Busy::Previews, "Blender is drawing model previews")];
        if let Some((name, secs)) = names.iter().find_map(|(kind, name)| s.busy(*kind).map(|secs| (*name, secs))) {
            bar = bar.child(row().key("status-busy").gap(8.0).items_center()
                .child(busy_cells(t, s.busy_frame, 6.0))
                .child(text(format!("{name} {}", elapsed(secs))).font(t.body).color(t.title)));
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
    if let Some(doc) = s.doc.as_ref().filter(|_| s.tab == Tab::Files) {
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
        NameOp::RenameDocument(_) => ("Rename document", "New title for the design document.".to_string(), "Rename"),
    };
    let field = text_input(&s.name_edit, t.body).key("name-input").label("Name").color(t.ink).autofocus()
        .w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(|s: &mut State| &mut s.name_edit)
        .on_submit(|s: &mut State, tx| s.name_submit(tx));
    let mut inner = col().w_full().padding(22.0).gap(22.0)
        .child(text(title).font(t.heading).color(t.title))
        .child(text(body).font(t.body).color(t.text).w_full().wrap_anywhere())
        .child(el().w_full().px(11.0).py(8.0).fill(t.paper).border(2.0, t.muted).child(field));
    if let Some(why) = &s.name_error {
        inner = inner.child(text(why.clone()).key("name-error").role("alert").font(t.body).color(t.accent_hi).w_full().wrap_anywhere());
    }
    let inner = inner.child(row().w_full().gap(16.0)
        .child(button(t, "prompt-cancel", "Cancel", false, false).on_press(|s: &mut State| s.prompt_cancel()))
        .child(spacer())
        .child(button(t, "name-ok", action, true, false).on_press_tx(|s: &mut State, tx| s.name_submit(tx))));
    let dialog = col().key("prompt").role("dialog").label(title).w(560.0).max_w(t.window.0 - 44.0)
        .modal(false, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

/// The picker of a picture for the text: the project's pictures as tiles, a field that narrows
/// them, and a button for a file from the disk.
fn picture_dialog(s: &State, t: &Theme) -> El {
    let found = s.picture_choices();
    let refs = (s.picture_use == crate::app::PictureUse::Reference).then(|| s.gen_job.as_ref().map(|j| j.refs.as_slice()).unwrap_or_default());
    // The tiles take the size picked here or in Media (one setting, so thumbnails stay sharp).
    let side = s.tile();
    let mut tiles = row().key("pictures").role("listbox").label("Pictures of the project").w_full().gap(8.0).flex_wrap();
    for item in found.iter().take(s.picture_shown) {
        let rel = item.rel.clone();
        let picture = match s.thumb(&item.rel, t.scale) {
            Some(image) => el().size(side, side * 0.75).fill(t.paper).pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear),
            None => el().size(side, side * 0.75).center().border(2.0, t.line_dim).child(text("?").font(t.body).color(t.muted)),
        };
        let folder = item.rel.parent().map(crate::workspace::slashed).filter(|d| !d.is_empty()).unwrap_or_else(|| "project folder".to_string());
        let taken = refs.is_some_and(|refs| refs.iter().any(|r| r.rel.as_ref() == Some(&item.rel)));
        tiles = tiles.child(col().key(path_key("picture", &item.rel)).role("option").checked(taken).label(format!("{} {}", if refs.is_none() { "Insert" } else if taken { "Drop" } else { "Take" }, crate::workspace::slashed(&item.rel))).help(crate::workspace::slashed(&item.rel)).focusable(true)
            .w(side + 12.0).padding(4.0).gap(2.0).border(2.0, if taken { t.accent_hi } else { t.line_dim }).fill(if taken { t.selected } else { t.bar }).hover_fill(t.selected).hover_border(t.accent_hi).focus_ring(2.0, 2.0, t.focus)
            .child(picture)
            .child(text(item.name.clone()).font(t.small).color(t.text).w_full().truncate())
            .child(text(folder).font(t.small).color(t.muted).w_full().truncate())
            .on_press(move |s: &mut State| s.insert_picture(&rel)));
    }
    let mut list = col().w_full().gap(8.0).child(tiles);
    if found.is_empty() {
        list = list.child(text(if s.pictures.is_empty() { "The project has no pictures yet. Take one from the disk: it is copied into attachments/." } else { "No picture has these words in its path." }).key("pictures-none").font(t.body).color(t.muted).w_full().wrap_anywhere());
    }
    if found.len() > s.picture_shown {
        list = list.child(row().child(button(t, "pictures-more", &format!("More ({} left)", found.len() - s.picture_shown), false, false)
            .on_press(|s: &mut State| s.picture_shown += crate::app::PICTURE_PAGE)));
    }
    let search = boxed_input(t, &s.picture_query, "picture-search", "Narrow the pictures by words of the path", "search by name or folder")
        .on_edit(|s: &mut State| { s.picture_shown = crate::app::PICTURE_PAGE; &mut s.picture_query });
    let mut sizes = row().key("picture-tiles").role("radiogroup").label("Preview size").gap(4.0).items_center().child(text("Previews").font(t.body).color(t.muted));
    for (id, label, help) in [("s", "S", "Small previews"), ("", "M", "Middle previews"), ("l", "L", "Large previews")] {
        let on = s.settings.media_tile == id;
        sizes = sizes.child(el().key(format!("picture-tile:{}", if id.is_empty() { "m" } else { id })).role("radio").label(help.to_string()).help(help.to_string()).focusable(true).checked(on)
            .h(27.0).px(8.0).center().border(2.0, t.line_dim).fill(if on { t.text } else { t.bar }).focus_ring(2.0, 2.0, t.focus)
            .child(text(label.to_string()).font(t.body).color(if on { t.bar } else { t.text }))
            .on_press(move |s: &mut State| s.set_media_tile(id)));
    }
    // As large as the window allows, with room around it.
    let (width, height) = ((t.window.0 - 88.0).clamp(704.0, 1320.0), (t.window.1 - 330.0).max(352.0));
    let (title, about, done) = match refs {
        None => ("Insert a picture", "It goes into the text at the caret as a Markdown image on its own line. A picture from the disk is first copied into attachments/ in the project; nothing is replaced.".to_string(), "Cancel"),
        Some(refs) => ("Reference pictures", format!("{} of {} taken. A press takes a picture or drops it again. Pictures are only read: one from the disk is not copied into the project.", refs.len(), crate::leonardo::MAX_REFS), "Done"),
    };
    let failed = match (&s.notice, refs) {
        (Some(crate::app::Notice::Error(e)), Some(_)) => Some(text(e.clone()).key("picture-error").font(t.body).color(t.accent_hi).w_full().wrap_anywhere()),
        _ => None,
    };
    let inner = col().w_full().padding(22.0).gap(11.0)
        .child(text(title).font(t.heading).color(t.title))
        .child(text(about).key("picture-about").font(t.body).color(t.muted).w_full().wrap_anywhere())
        .child(row().w_full().gap(11.0).items_center().child(in_box(t, search).grow(1.0).min_w(0.0)).child(sizes))
        .child(col().key("pictures-scroll").w_full().h(height).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)))
        .children(failed)
        .child(row().w_full().pt(11.0).child(button(t, "prompt-cancel", done, refs.is_some(), false).autofocus().on_press(|s: &mut State| s.prompt_cancel())).child(spacer())
            .child(button(t, "picture-file", "From disk...", refs.is_none(), false).help(if refs.is_none() { "Pick a picture file on this computer; it is copied into the project" } else { "Pick picture files anywhere on this computer" }).on_press_tx(|s: &mut State, tx| s.ask_picture_file(tx))));
    let dialog = col().key("prompt").role("dialog").label(title).w(width).max_w(t.window.0 - 44.0)
        .modal(false, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

/// The palette (Cmd+K): one field, and under it the commands and what the project holds for
/// the words typed. Up and Down move the mark, Return does the marked line.
fn palette_dialog(s: &State, t: &Theme) -> El {
    let found = s.palette_results();
    let at = s.palette_at.min(found.len().saturating_sub(1));
    let mut list = col().key("palette-list").role("listbox").label("Results").w_full().gap(2.0);
    for (i, item) in found.iter().enumerate() {
        let on = i == at;
        let mut line = row().key(format!("palette:{i}")).role("option").label(format!("{}: {}", item.kind, item.title)).checked(on)
            .w_full().min_h(33.0).px(8.0).py(4.0).gap(11.0).items_center()
            .fill(if on { t.selected } else { t.panel }).border(2.0, if on { t.accent_hi } else { t.panel }).hover_fill(t.selected)
            .child(el().w(55.0).child(text(item.kind.to_uppercase()).font(t.small).color(if item.kind == "do" || item.kind == "go" { t.accent_hi } else { t.muted })))
            .child(text(item.title.clone()).font(t.body).color(t.text).max_w(330.0).truncate());
        if !item.line.is_empty() {
            line = line.child(text(item.line.clone()).font(t.small).color(t.muted).w(0.0).grow(1.0).min_w(0.0).truncate());
        }
        list = list.child(line.on_press_tx(move |s: &mut State, tx| s.palette_run(i, tx)));
    }
    if found.is_empty() {
        list = list.child(text("Nothing in the project goes by these words or holds them.").key("palette-none").font(t.body).color(t.muted).w_full().wrap_anywhere());
    }
    let (title, hint) = if s.palette_insert {
        ("Insert a link", "a block, a task, a document or a file")
    } else {
        ("Search and commands", "a command, a file, a task, a block, a tag, or words of a text")
    };
    let field = boxed_input(t, &s.palette_query, "palette-input", title, hint).autofocus()
        .on_edit(|s: &mut State| { s.palette_at = 0; &mut s.palette_query })
        .on_submit(|s: &mut State, tx| { let at = s.palette_at; s.palette_run(at, tx) });
    let inner = col().w_full().padding(16.0).gap(11.0)
        .child(row().w_full().items_center().child(text(title).font(t.heading).color(t.title)).child(spacer())
            .child(text(if s.palette_insert { "Return puts [[name]] at the caret" } else { "Up / Down, Return, Esc" }).font(t.small).color(t.muted)))
        .child(in_box(t, field).w_full())
        .child(list);
    let dialog = col().key("prompt").role("dialog").label(title).w(770.0).max_w(t.window.0 - 44.0)
        .modal(false, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).child(col().w_full().pt(66.0).items_center().child(dialog))
}

/// The main colours of the open picture, with what can be made of them.
fn swatches_dialog(s: &State, t: &Theme) -> El {
    let name = s.asset.as_ref().map(|a| a.name.clone()).unwrap_or_default();
    let mut colors = row().key("swatches").role("list").label("Colours").w_full().gap(8.0).flex_wrap();
    for (i, c) in s.swatches.iter().enumerate() {
        let hex = crate::swatch::hex(*c);
        colors = colors.child(col().key(format!("swatch:{i}")).role("listitem").label(hex.clone()).w(88.0).gap(4.0)
            .child(el().size(88.0, 66.0).fill(rune::color::hex(&hex).unwrap_or(t.paper)).border(2.0, t.line))
            .child(text(hex).font(t.small).color(t.text)));
    }
    let own = crate::ui::theme::parse_palette(&s.settings.skin_custom).is_some();
    let inner = col().w_full().padding(22.0).gap(11.0)
        .child(text("Colours of the picture").font(t.heading).color(t.title))
        .child(text(format!("The main colours of {name}, the ones that cover the most first. Found on this computer; nothing is sent anywhere.")).font(t.body).color(t.muted).w_full().wrap_anywhere())
        .child(colors)
        .children(s.swatch_armed.then(|| text("This replaces the colours of your own skin (Custom). Press again to do it.").key("swatch-warning").font(t.body).color(t.accent_hi).w_full().wrap_anywhere()))
        .child(row().w_full().pt(11.0).gap(11.0)
            .child(button(t, "prompt-cancel", "Close", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel()))
            .child(spacer())
            .child(button(t, "swatch-skin", if s.swatch_armed { "Replace my skin" } else if own { "Use as my skin..." } else { "Use as my skin" }, false, false)
                .help("Make the skin Custom from these colours: a dark frame, light paper, the most vivid colour as the accent").on_press(|s: &mut State| s.swatches_to_skin()))
            .child(button(t, "swatch-block", "Save as block", true, false).help("A new design block of the category Palette with the colours as a table").on_press_tx(|s: &mut State, tx| s.swatches_to_block(tx))));
    let dialog = col().key("prompt").role("dialog").label("Colours of the picture").w(836.0).max_w(t.window.0 - 44.0)
        .modal(false, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

/// The rubber duck: an idea said aloud (with the system's dictation) or typed, to be turned
/// into tasks by the AI provider after the usual confirmation.
fn duck_dialog(s: &State, t: &Theme) -> El {
    let field = col().w_full().h(264.0).padding(8.0).fill(t.paper).border(2.0, t.muted).scroll(ScrollSpec { stick_bottom: false })
        .child(text_input(&s.duck, t.body).key("duck-text").label("What you want to say").color(t.ink)
            .placeholder("Talk it through: what you want to make, what is in the way, what comes first...".to_string(), t.ink_muted).w_full()
            .caret(t.accent_hi, t.focus.alpha(0.45)).autofocus()
            .on_edit(|s: &mut State| &mut s.duck))
        .scroll_bar_styled(bars(t, true));
    let how = if cfg!(target_os = "macos") { "To speak, put the caret in the field and start the system's dictation (the microphone key, or Edit, Start Dictation). CedarHub records no sound: the words come from macOS as text." } else { "To speak, put the caret in the field and start the system's dictation (Win+H). CedarHub records no sound: the words come from the system as text." };
    let inner = col().w_full().padding(22.0).gap(11.0)
        .child(text("Rubber duck").font(t.heading).color(t.title))
        .child(text("Say or type an idea as it comes. \"Tasks...\" asks the AI provider of Settings to turn it into tasks; you see what goes before it is sent, and the tasks wait in the Inbox.").font(t.body).color(t.text).w_full().wrap_anywhere())
        .child(field)
        .child(text(how).key("duck-how").font(t.small).color(t.muted).w_full().wrap_anywhere())
        .child(row().w_full().pt(11.0).gap(11.0)
            .child(button(t, "prompt-cancel", "Close", false, false).on_press(|s: &mut State| s.prompt_cancel()))
            .child(button(t, "duck-clear", "Clear", false, false).on_press(|s: &mut State| s.duck_clear()))
            .child(spacer())
            .child(button(t, "duck-tasks", "Tasks...", true, false).help("Open the confirmation of the AI request. Nothing is sent before Send there.").on_press(|s: &mut State| s.duck_tasks())));
    let dialog = col().key("prompt").role("dialog").label("Rubber duck").w(836.0).max_w(t.window.0 - 44.0)
        .modal(false, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

/// What a block of the list carries while it is dragged: its id.
struct BlockDrag(String);

/// The status of a design block in the list: Draft is quiet, Review stands out in the hot
/// accent, Final is filled.
fn status_tag(t: &Theme, status: &str) -> El {
    match status {
        "final" => el().px(4.0).py(3.0).fill(t.title).border(2.0, t.title).child(text("FINAL").font(t.small).color(t.panel)),
        "review" => tag(t, "review", t.accent_hi),
        other => tag(t, other, t.muted),
    }
}

/// The boards of the project, with the field that makes one.
fn board_list(s: &State, t: &Theme) -> El {
    let field = boxed_input(t, &s.board_new, "board-new", "New board", "New board")
        .on_edit(|s: &mut State| &mut s.board_new)
        .on_submit(|s: &mut State, _| s.add_board());
    let add = row().w_full().gap(4.0).pt(8.0).items_center()
        .child(el().grow(1.0).min_w(0.0).px(8.0).py(5.0).fill(t.paper).border(2.0, t.muted).child(field))
        .child(small_button(t, "board-add".to_string(), "+", "Add (Return)").on_press(|s: &mut State| s.add_board()));
    let mut list = col().key("board-list").role("list").label("Boards").w_full().gap(4.0).padding(4.0);
    if s.root.is_none() {
        list = list.child(text("Choose a project folder first.").font(t.body).color(t.muted));
    } else if s.boards.is_empty() {
        list = list.child(text(if s.board_kind == "map" { "No maps yet. A world map lays the places of the game out and joins them by paths." } else { "No boards yet. A board is a free canvas for pictures and notes." }).font(t.body).color(t.muted).w_full().wrap_anywhere());
    }
    for board in &s.boards {
        let (here, id) = (s.board.as_deref() == Some(board.id.as_str()), board.id.clone());
        list = list.child(row().key(format!("board:{}", board.id)).role("button").label(board.title.clone()).checked(here).focusable(true)
            .w_full().h(33.0).px(6.0).gap(8.0).items_center().border(2.0, if here { t.focus } else { t.focus.alpha(0.0) })
            .fill(if here { t.selected } else { t.panel }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(text(board.title.clone()).font(t.body).color(t.text).w(0.0).grow(1.0).min_w(0.0).truncate())
            .child(text(board.items.to_string()).font(t.small).color(t.muted))
            .on_press(move |s: &mut State| s.open_board(&id)));
    }
    let kind = |id: &'static str, name: &str| {
        let on = s.board_kind == id;
        el().key(format!("board-kind:{id}")).role("radio").label(name.to_string()).checked(on).focusable(true)
            .h(27.0).px(8.0).center().border(2.0, if on { t.focus } else { t.line }).fill(if on { t.selected } else { t.panel }).focus_ring(2.0, 2.0, t.focus)
            .child(text(name.to_string()).font(t.body).color(t.text))
            .on_press(move |s: &mut State| s.set_board_kind(id))
    };
    let inner = col().w_full().grow(1.0).min_h(0.0).padding(16.0)
        .child(text("BOARDS").font(t.body).color(t.title))
        .child(row().key("board-kinds").role("radiogroup").label("Kind of board").w_full().pt(8.0).gap(4.0).child(kind("mood", "Moodboards")).child(kind("map", "World maps")))
        .child(add)
        .child(el().w_full().h(2.0).mt(11.0).fill(t.line_dim))
        .child(col().w_full().grow(1.0).min_h(0.0).pt(8.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)));
    col().w(s.settings.tree_width as f32).h_full().child(t.frame(t.line, t.panel, inner))
}

/// The open board: its toolbars and the canvas. Things are moved and resized by the hand, or
/// picked by a press and moved by steps; the other tools draw over them.
fn board_panel(s: &State, t: &Theme, scale: f32) -> El {
    use crate::app::BOARD_SIZE;
    use crate::board::{self, Hand, Tool};
    use rune::{Align, LineCap, Shape};
    let frame = |inner: El| col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line, t.paper, inner));
    let Some(board) = s.board.as_ref().and_then(|id| s.boards.iter().find(|b| &b.id == id)) else {
        return frame(col().key("board-empty").w_full().grow(1.0).center().padding(22.0)
            .child(text(if s.board_kind == "map" { "Name a map on the left to start one: the places of the game (blocks of the category Place) laid out by hand and joined by paths." } else { "Name a board on the left to start one: a free canvas where pictures of the project and short notes are laid out by hand." }).font(t.body).color(t.ink_muted).max_w(550.0).wrap_anywhere()));
    };
    let paper_button = |key: &str, name: &str, help: &str, on: bool| el().key(key.to_string()).role("button").label(help.to_string()).help(help.to_string()).focusable(on)
        .disabled(!on).opacity(if on { 1.0 } else { 0.3 })
        .h(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
        .child(text(name.to_string()).font(t.body).color(t.ink));
    let picked = s.board_pick.and_then(|id| s.board_items.iter().find(|i| i.id == id));
    let note = boxed_input(t, &s.board_note, "board-note", "A note for the board", if s.board_kind == "map" { "+ note" } else { "note (Return)" })
        .on_edit(|s: &mut State| &mut s.board_note)
        .on_submit(|s: &mut State, _| s.board_add_note());
    let open_target = picked.and_then(|i| match i.kind.as_str() {
        "image" => Some(crate::find::Ref::File(std::path::PathBuf::from(&i.target))),
        "block" => s.blocks.iter().any(|b| b.id == i.target).then(|| crate::find::Ref::Record(crate::store::Kind::Block, i.target.clone())),
        _ => None,
    });
    let map = s.board_kind == "map";
    let mut bar = row().key("board-bar").w_full().px(16.0).py(8.0).gap(8.0).items_center().flex_wrap().border_sides([0.0, 0.0, 2.0, 0.0], t.ink_muted)
        .child(match &s.desk.title {
            Some(edit) => in_box(t, boxed_input(t, edit, "board-rename-field", "The new name of the board", "name (Return)")
                .on_edit(|s: &mut State| match &mut s.desk.title {
                    Some(edit) => edit,
                    None => &mut s.board_new,
                })
                .on_submit(|s: &mut State, _| s.board_rename_done())
                .on_escape(|s: &mut State, _| s.desk.title = None)).w(264.0),
            None => text(board.title.clone()).key("board-title").font(t.heading).color(t.ink).max_w(330.0).truncate(),
        })
        .child(if s.desk.title.is_some() {
            paper_button("board-rename-save", "Save", "Give the board this name (Return; Esc leaves the old one)", true).on_press(|s: &mut State| s.board_rename_done())
        } else {
            paper_button("board-rename", "Rename", "Give this board another name", true).on_press_tx(|s: &mut State, tx| {
                s.board_rename();
                tx.focus("board-rename-field", true);
            })
        })
        .child(paper_button("board-picture", "+ Picture", "Put a picture of the project on the board", true).on_press(|s: &mut State| s.ask_board_picture()))
        .child(paper_button("board-text", "+ Text", "Put a text on the board and type it in place", true).on_press_tx(|s: &mut State, tx| {
            s.board_add_text();
            tx.focus("board-typing", true);
        }))
        .child(paper_button("board-container", "+ Container", "Put a container on the board: an area under the pictures that groups them, with a subtitle or without. With things picked, it is drawn around them.", true).on_press(|s: &mut State| s.board_add_container()))
        .child(in_box(t, note).w(if map { 143.0 } else { 264.0 }));
    if map {
        let place = boxed_input(t, &s.board_place, "board-place", "A place for the map", "+ place")
            .on_edit(|s: &mut State| &mut s.board_place)
            .on_submit(|s: &mut State, _| s.board_add_place());
        bar = bar.child(in_box(t, place).w(154.0))
            .child(paper_button("board-path", if s.board_link.is_some() { "Path: press the other end" } else { "Path" }, "Join the picked thing to another by a path: press Path, then the other thing. The same again removes the path.", picked.is_some()).on_press(|s: &mut State| s.board_path()));
    }
    bar = bar.child(divider(t.ink_muted, 22.0));
    let mut arrows = row().key("board-arrows").gap(4.0);
    for (key, name, help, dx, dy) in [("left", "<", "Move the picked things left", -1.0, 0.0), ("up", "^", "Move the picked things up", 0.0, -1.0), ("down", "v", "Move the picked things down", 0.0, 1.0), ("right", ">", "Move the picked things right", 1.0, 0.0)] {
        arrows = arrows.child(paper_button(&format!("board-move:{key}"), name, help, picked.is_some()).on_press(move |s: &mut State| s.board_nudge(dx, dy)));
    }
    // The second bar: the tools, their colour and width, the size and order of what is picked,
    // and what is shown.
    let (desk, picks) = (&s.desk, s.board_picks());
    let two = picks.len() > 1;
    let chip = |key: String, name: &str, help: &str, on: bool| el().key(key).label(help.to_string()).help(help.to_string()).checked(on).focusable(true)
        .h(27.0).px(8.0).center().border(2.0, if on { t.ink } else { t.ink_muted }).fill(if on { t.ink } else { t.paper }).hover_border(t.ink).focus_ring(2.0, 2.0, t.accent_hi)
        .child(text(name.to_string()).font(t.body).color(if on { t.paper } else { t.ink }));
    bar = bar.child(arrows)
        .child(paper_button("board-open", "Open", "Open the picked picture or block", open_target.is_some()).on_press_tx(move |s: &mut State, tx| if let Some(to) = &open_target { s.go(to, tx) }))
        .child(paper_button("board-remove", "Remove", "Take the picked things off the board; the files of pictures stay", picked.is_some()).on_press(|s: &mut State| s.board_remove()))
        .child(paper_button("board-row", "Row", "Dock the picked things side by side; pictures take one height", two).on_press(|s: &mut State| s.board_line_up(true)))
        .child(paper_button("board-column", "Column", "Dock the picked things one under another; pictures take one width", two).on_press(|s: &mut State| s.board_line_up(false)))
        .child(paper_button("board-join", "Join", "Draw an arrow from the first of two picked things to the second; the same again removes it", picks.len() == 2).on_press(|s: &mut State| s.board_join()))
        .child(divider(t.ink_muted, 22.0))
        .child(chip("board-names".to_string(), "Names", "Show or hide the names of pictures", s.settings.board_names).role("switch").on_press(|s: &mut State| s.toggle_board_names()))
        .child(chip("board-grid".to_string(), "Grid", "Show or hide the grid", s.settings.board_grid).role("switch").on_press(|s: &mut State| s.toggle_board_grid()))
        .child(divider(t.ink_muted, 22.0))
        .child(paper_button("board-undo", "Undo", "Take the last change of this board back (Cmd+Z)", s.board_can_undo()).on_press(|s: &mut State| s.board_undo(false)))
        .child(paper_button("board-redo", "Redo", "Make the change taken back again (Cmd+Shift+Z)", s.board_can_redo()).on_press(|s: &mut State| s.board_undo(true)))
        .child(spacer())
        .child(paper_button("board-delete", if s.board_armed { "Delete: sure?" } else { "Delete board" }, "Delete this board with everything on it, on the second press. Pictures stay in the project.", true).on_press(|s: &mut State| s.delete_board()));
    let color_of = |n: i64| if n <= 0 { t.ink } else { t.tags[(n - 1).rem_euclid(t.tags.len() as i64) as usize] };
    let mut tools = row().key("board-tools").role("radiogroup").label("Tool").gap(4.0);
    let mut shapes = row().key("board-shapes").role("radiogroup").label("Shape").gap(4.0);
    for tool in Tool::ALL {
        if let Some(shape) = tool.shape() {
            let on = desk.tool == tool;
            shapes = shapes.child(el().key(format!("board-tool:{}", tool.name())).role("radio").label(tool.about()).help(tool.about()).checked(on).focusable(true)
                .size(27.0, 27.0).center().border(2.0, if on { t.ink } else { t.ink_muted }).fill(if on { t.ink } else { t.paper }).hover_border(t.ink).focus_ring(2.0, 2.0, t.accent_hi)
                .child(el().size(15.0, 15.0).shape(Shape::new().stroke_with(board::outline(shape, [1.0, 1.0, 13.0, 13.0]), true, 2.0, LineCap::Butt, if on { t.paper } else { t.ink })))
                .on_press(move |s: &mut State| s.set_board_tool(tool)));
            continue;
        }
        tools = tools.child(chip(format!("board-tool:{}", tool.name()), tool.name(), tool.about(), desk.tool == tool).role("radio").on_press(move |s: &mut State| s.set_board_tool(tool)));
    }
    let mut colors = row().key("board-colors").role("radiogroup").label("Colour").gap(4.0);
    for n in 0..board::COLORS {
        let on = desk.color == n;
        let name = if n == 0 { "The ink colour".to_string() } else { format!("Colour {n}") };
        colors = colors.child(el().key(format!("board-color:{n}")).role("radio").label(name).help("The colour of what is drawn next, and of the picked texts, notes and shapes").checked(on).focusable(true)
            .size(27.0, 27.0).center().border(2.0, if on { t.ink } else { t.paper }).focus_ring(2.0, 2.0, t.accent_hi)
            .child(el().size(17.0, 17.0).fill(color_of(n)))
            .on_press(move |s: &mut State| s.set_board_color(n)));
    }
    let mut widths = row().key("board-widths").role("radiogroup").label("Width of the line").gap(4.0);
    for (n, (name, _)) in board::WIDTHS.iter().enumerate() {
        widths = widths.child(chip(format!("board-width:{name}"), name, "The width of what is drawn next", desk.width.0 == n).role("radio").on_press(move |s: &mut State| s.desk.width = board::Width(n)));
    }
    let some = !picks.is_empty();
    let tool_bar = row().key("board-tool-bar").w_full().px(16.0).py(8.0).gap(8.0).items_center().flex_wrap().border_sides([0.0, 0.0, 2.0, 0.0], t.ink_muted)
        .child(tools).child(shapes).child(divider(t.ink_muted, 22.0)).child(colors).child(widths).child(divider(t.ink_muted, 22.0))
        .child(paper_button("board-size:less", "-", "Make the picked things smaller", some).on_press(|s: &mut State| s.board_grow(-1.0)))
        .child(paper_button("board-size:more", "+", "Make the picked things larger", some).on_press(|s: &mut State| s.board_grow(1.0)));
    // What the hand does on the canvas itself, or on the sheet over it while a tool draws.
    let hand = |s: &mut State, d: &mut Drag, tx: &mut Tx| match d.phase {
        Phase::Down => s.board_hand_down([d.x, d.y], tx.mods().shift || tx.mods().cmd || tx.mods().ctrl),
        Phase::Move => s.board_hand_move([d.x, d.y]),
        Phase::Up => s.board_drop(d.cancelled()),
    };
    let mut canvas = el().key("board-canvas").role("group").label(format!("Board {}, {} things, {} lines", board.title, s.board_items.len(), desk.lines.len())).size(BOARD_SIZE.0, BOARD_SIZE.1).fill(t.paper)
        .on_drag(hand);
    if s.settings.board_grid {
        let mut grid = Shape::new();
        for n in 1..(BOARD_SIZE.0 / 44.0) as usize {
            grid = grid.rect([n as f32 * 44.0, 0.0, 1.0, BOARD_SIZE.1], t.paper_line);
        }
        for n in 1..(BOARD_SIZE.1 / 44.0) as usize {
            grid = grid.rect([0.0, n as f32 * 44.0, BOARD_SIZE.0, 1.0], t.paper_line);
        }
        canvas = canvas.shape(grid);
    }
    // Containers come first: they always lie under the other things, and under the paths.
    let (areas, things): (Vec<_>, Vec<_>) = s.board_items.iter().partition(|i| i.kind == "container");
    // Paths: a row of dots from the middle of one thing to the middle of the other, under the things.
    let middle = |id: i64| s.board_item(id).map(|i| { let [x, y, w, h] = s.board_rect(i); (x + w / 2.0, y + h / 2.0) });
    let mut paths = Vec::new();
    for (n, (a, b)) in s.board_edges.iter().enumerate() {
        let (Some(from), Some(to)) = (middle(*a), middle(*b)) else { continue };
        let length = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt();
        let steps = (length / 11.0).floor().max(1.0) as usize;
        let mut dots = Shape::new();
        for k in 0..=steps {
            let f = k as f32 / steps as f32;
            dots = dots.rect([(from.0 + (to.0 - from.0) * f).round() - 2.0, (from.1 + (to.1 - from.1) * f).round() - 2.0, 4.0, 4.0], t.accent);
        }
        paths.push(el().key(format!("board-edge:{n}")).role("img").label("A path").pin(Some(0.0), Some(0.0), None, None).size(BOARD_SIZE.0, BOARD_SIZE.1).shape(dots));
    }
    for item in areas.into_iter().map(Some).chain([None]).chain(things.into_iter().map(Some)) {
        let Some(item) = item else {
            canvas = canvas.children(std::mem::take(&mut paths));
            continue;
        };
        let (on, id) = (picks.contains(&item.id), item.id);
        let [x, y, w, h] = s.board_rect(item);
        let picture = item.kind == "image";
        let (writes, shape) = (board::holds_text(&item.kind), item.kind == "shape");
        let area = item.kind == "container";
        let filled = writes && !area && item.look == 0 && (shape || item.color > 0);
        let ink = match item.ink {
            n if n > board::COLORS => t.paper,
            n if n > 0 => color_of(n - 1),
            _ if filled => t.paper,
            _ if item.look == 2 || area => color_of(item.color),
            _ => t.ink,
        };
        let font = [t.small, t.body, t.heading, t.display][item.text_size.clamp(0, 3) as usize];
        let align = [Align::Start, Align::Center, Align::End][item.align.clamp(0, 2) as usize];
        let (name, body) = match item.kind.as_str() {
            "image" => {
                let rel = std::path::PathBuf::from(&item.target);
                let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let face = match s.board_image(&rel, w.max(h), scale) {
                    Some(image) => el().w_full().h_full().pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear),
                    None => el().w_full().h_full().center().child(text("picture gone").font(t.small).color(t.ink_muted)),
                };
                let caption = s.settings.board_names.then(|| el().key(format!("board-name:{id}")).pin(Some(0.0), None, Some(0.0), Some(0.0)).h(17.0).px(4.0).fill(t.paper_inset)
                    .child(text(name.clone()).font(t.small).color(t.ink).w_full().truncate()));
                (name, el().w_full().h_full().child(face).children(caption))
            }
            "block" => match s.blocks.iter().find(|b| b.id == item.target) {
                Some(block) => {
                    let about = block.body_md.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#') && !l.to_lowercase().starts_with("aliases:")).unwrap_or("").to_string();
                    (block.title.clone(), col().w_full().gap(2.0)
                        .child(text(if block.category.is_empty() { "BLOCK".to_string() } else { block.category.to_uppercase() }).font(t.small).color(t.accent))
                        .child(text(block.title.clone()).font(t.body).color(t.ink).w_full().wrap_anywhere().max_lines(2))
                        .children((!about.is_empty()).then(|| text(about).font(t.small).color(t.ink_muted).w_full().wrap_anywhere().max_lines(3))))
                }
                None => ("block gone".to_string(), col().w_full().child(text("block gone").font(t.small).color(t.ink_muted))),
            },
            _ => (item.body.clone(), match &desk.text {
                Some((open, edit)) if *open == id => col().w_full().child(text_input(edit, font).key("board-typing").label("The text on the board").color(ink).align(align)
                    .placeholder(if area { "Subtitle" } else { "Type here" }.to_string(), ink.alpha(0.7)).w_full().caret(if filled { ink } else { t.accent_hi }, t.focus.alpha(0.45))
                    .on_edit(|s: &mut State| match &mut s.desk.text {
                        Some((_, edit)) => edit,
                        None => &mut s.board_note,
                    })
                    .on_input_change(|s: &mut State, _| s.board_typed())
                    .on_escape(|s: &mut State, _| s.board_text_done())),
                _ if area && item.body.trim().is_empty() => el(),
                _ => col().w_full().child(text(item.body.clone()).font(font).color(ink).align(align).w_full().wrap_anywhere()),
            }),
        };
        let line = match item.kind.as_str() {
            _ if on => t.accent,
            "shape" => t.accent.alpha(0.0),
            _ if writes && item.look == 2 => t.accent.alpha(0.0),
            _ if area && item.color == 0 => t.ink_muted,
            _ if area || writes && item.look == 1 => color_of(item.color),
            "block" | "text" => t.ink,
            _ => t.ink_muted,
        };
        let mut thing = col().key(format!("board-item:{id}")).role("button").label(format!("{}: {name}", item.kind)).checked(on).focusable(true)
            .pin(Some(x), Some(y), None, None).w(w)
            .fill(match item.kind.as_str() {
                "image" => t.paper_inset,
                "shape" => t.paper.alpha(0.0),
                _ if filled => color_of(item.color),
                "container" if item.look == 0 => if item.color > 0 { color_of(item.color).alpha(0.18) } else { t.paper_inset },
                "container" => t.paper.alpha(0.0),
                _ if writes && item.look == 2 => t.paper.alpha(0.0),
                "note" if item.look == 0 => t.paper_line,
                _ => t.paper,
            })
            .focus_ring(2.0, 2.0, t.accent_hi)
            .on_press_tx(move |s: &mut State, tx| {
                // The release of a drag is not a press; a key always is.
                if std::mem::take(&mut s.desk.dragged) && tx.press_point().is_some() {
                    return;
                }
                let mods = tx.mods();
                s.board_press(id, mods.shift || mods.cmd || mods.ctrl);
            })
            .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| match d.phase {
                Phase::Down => s.desk.dragged = false,
                Phase::Move => s.board_drag(id, d.dx, d.dy, tx.mods().shift || tx.mods().cmd || tx.mods().ctrl),
                Phase::Up => s.board_drop(d.cancelled()),
            })
            .child(body);
        thing = if picture {
            // Nothing stands between two docked pictures; the frame shows only when picked.
            thing.h(h).border(2.0, if on { t.accent } else { t.accent.alpha(0.0) }).hover_border(t.ink)
        } else {
            thing.min_h((item.h as f32).max(44.0)).padding(6.0).border(2.0, line).hover_border(t.ink)
                .on_layout(move |s: &mut State, r| { s.desk.heights.insert(id, r[3]); })
        };
        if shape {
            let (which, color) = (item.target.clone(), color_of(item.color));
            // The text stands where the shape is wide: in the middle, in a triangle near its foot.
            thing = if which == "triangle" { thing.justify_end().px(w / 5.0) } else { thing.justify_center().px(if which == "rectangle" { 8.0 } else { w / 6.0 }) };
            thing = thing.shape_with(move |[w, h], _| if filled {
                Shape::new().fill(board::outline(&which, [0.0, 0.0, w, h]), color)
            } else {
                Shape::new().stroke_with(board::outline(&which, [2.0, 2.0, w - 4.0, h - 4.0]), true, 4.0, LineCap::Butt, color)
            });
        }
        if writes {
            thing = thing.help(if area { "Double-click to give it a subtitle. What lies on it moves with it." } else { "Double-click to type in it" }).on_double_press_tx(move |s: &mut State, tx| {
                s.board_edit(id);
                tx.focus("board-typing", true);
            });
        }
        canvas = canvas.child(thing);
    }
    // Strokes, lines and arrows stand over the things.
    let mut drawn = Shape::new();
    let mut draw = |kind: &str, points: &[[f32; 2]], width: f32, color: Color| {
        let mut shape = std::mem::take(&mut drawn).stroke_with(points.to_vec(), false, width, LineCap::Round, color);
        if let ("arrow", [from, to]) = (kind, points) {
            shape = shape.stroke_with(board::head(*from, *to, width).to_vec(), false, width, LineCap::Round, color);
        }
        drawn = shape;
    };
    for line in &desk.lines {
        draw(&line.kind, &s.board_route(line), line.width as f32, color_of(line.color));
    }
    if let Some(Hand::Draw(points)) = &desk.hand
        && points.len() > 1
    {
        let shape = desk.tool.shape().map(|shape| {
            let mut round = board::outline(shape, board::spanned(points[0], points[1]));
            round.push(round[0]);
            round
        });
        draw(if desk.tool == Tool::Arrow { "arrow" } else { "pen" }, shape.as_ref().unwrap_or(points), board::WIDTHS[desk.width.0].1, color_of(desk.color));
    }
    let mut guides = Shape::new();
    if let Some(x) = desk.guides.0 {
        guides = guides.rect([x - 1.0, 0.0, 2.0, BOARD_SIZE.1], t.accent_hi);
    }
    if let Some(y) = desk.guides.1 {
        guides = guides.rect([0.0, y - 1.0, BOARD_SIZE.0, 2.0], t.accent_hi);
    }
    let layer = |key: &str, shape: Shape| el().key(key.to_string()).pin(Some(0.0), Some(0.0), None, None).size(BOARD_SIZE.0, BOARD_SIZE.1).shape(shape);
    canvas = canvas.child(layer("board-lines", drawn).a11y_hidden()).child(layer("board-guides", guides).a11y_hidden());
    if let Some(Hand::Pick(from, to, _)) = &desk.hand {
        canvas = canvas.child(el().key("board-marquee").pin(Some(from[0].min(to[0])), Some(from[1].min(to[1])), None, None).size((to[0] - from[0]).abs(), (to[1] - from[1]).abs())
            .fill(t.accent_hi.alpha(0.15)).border(2.0, t.accent_hi).border_dash(4.0, 4.0));
    }
    if desk.tool != Tool::Move {
        canvas = canvas.child(el().key("board-sheet").label(desk.tool.about()).pin(Some(0.0), Some(0.0), None, None).size(BOARD_SIZE.0, BOARD_SIZE.1).cursor(Cursor::Crosshair).on_drag(hand));
    } else if let ([id], Some(item)) = (&picks[..], picked) {
        // The corner that resizes the picked thing.
        let (id, [x, y, w, h]) = (*id, s.board_rect(item));
        canvas = canvas.child(el().key("board-corner").label("Drag to resize").help("Drag to resize; a picture keeps its shape").pin(Some(x + w - 10.0), Some(y + h - 10.0), None, None).size(16.0, 16.0)
            .fill(t.accent).border(2.0, t.paper).cursor(Cursor::ResizeNwse)
            .on_drag(move |s: &mut State, d: &mut Drag, _: &mut Tx| match d.phase {
                Phase::Down => {}
                Phase::Move => s.board_stretch(id, d.dx, d.dy),
                Phase::Up => s.board_drop(d.cancelled()),
            }));
    }
    // How the picked texts are set: a bar over the foot of the canvas, so nothing moves when it
    // comes and goes.
    let texts = s.board_texts();
    let text_bar = texts.first().map(|first| {
        let mut group = row().key("board-text-bar").role("toolbar").label("How the picked texts look").px(8.0).py(8.0).gap(4.0).items_center().flex_wrap().max_w(t.window.0 - s.settings.tree_width as f32 - 120.0)
            .fill(t.paper).border(2.0, t.ink).child(text("Text").font(t.body).color(t.ink_muted));
        for (n, (name, help)) in [("S", "Small text"), ("M", "Middle text"), ("L", "Large text"), ("XL", "The largest text")].into_iter().enumerate() {
            group = group.child(chip(format!("board-text-size:{name}"), name, help, first.text_size == n as i64).role("radio").on_press(move |s: &mut State| s.board_set_text(|i| i.text_size = n as i64)));
        }
        group = group.child(divider(t.ink_muted, 22.0));
        for (n, (name, help)) in [("Left", "Text at the left"), ("Mid", "Text in the middle"), ("Right", "Text at the right")].into_iter().enumerate() {
            group = group.child(chip(format!("board-text-align:{name}"), name, help, first.align == n as i64).role("radio").on_press(move |s: &mut State| s.board_set_text(|i| i.align = n as i64)));
        }
        group = group.child(divider(t.ink_muted, 22.0));
        for (n, (name, help)) in [("Fill", "Filled with its colour"), ("Frame", "Only a frame in its colour"), ("None", "Neither fill nor frame, the text alone; a shape keeps its frame")].into_iter().enumerate() {
            group = group.child(chip(format!("board-text-look:{name}"), name, help, first.look == n as i64).role("radio").on_press(move |s: &mut State| s.board_set_text(|i| i.look = if i.kind == "shape" { n.min(1) } else { n } as i64)));
        }
        group = group.child(divider(t.ink_muted, 22.0));
        for n in 0..=board::COLORS + 1 {
            let on = first.ink == n;
            let (name, face) = match n {
                0 => ("The colour that reads on the fill".to_string(), text("A").font(t.body).color(t.ink)),
                n if n > board::COLORS => ("Text in the colour of paper".to_string(), el().size(17.0, 17.0).fill(t.paper).border(2.0, t.ink_muted)),
                n => (format!("Text in {}", if n == 1 { "the ink colour".to_string() } else { format!("colour {}", n - 1) }), el().size(17.0, 17.0).fill(color_of(n - 1))),
            };
            group = group.child(el().key(format!("board-text-ink:{n}")).role("radio").label(name.clone()).help(name).checked(on).focusable(true)
                .size(27.0, 27.0).center().border(2.0, if on { t.ink } else { t.paper }).focus_ring(2.0, 2.0, t.accent_hi)
                .child(face).on_press(move |s: &mut State| s.board_set_text(|i| i.ink = n)));
        }
        row().pin(Some(0.0), None, Some(0.0), Some(16.0)).justify_center().child(group)
    });
    let mut places = None;
    if map {
        let free = s.board_places();
        if !free.is_empty() {
            let mut chips = row().key("board-places").role("list").label("Places not on the map").w_full().px(16.0).py(6.0).gap(6.0).items_center().flex_wrap()
                .child(text("Not on the map:").font(t.small).color(t.ink_muted));
            for block in free.iter().take(10) {
                let id = block.id.clone();
                chips = chips.child(el().key(format!("board-place:{}", block.id)).role("button").label(format!("Put {} on the map", block.title)).focusable(true)
                    .h(22.0).px(6.0).center().border(2.0, t.ink_muted).hover_border(t.ink).focus_ring(2.0, 2.0, t.accent_hi)
                    .child(text(format!("+ {}", block.title)).font(t.small).color(t.ink))
                    .on_press(move |s: &mut State| s.board_add_block(&id)));
            }
            places = Some(chips);
        }
    }
    frame(col().w_full().grow(1.0).min_h(0.0).child(bar).child(tool_bar).children(places)
        .child(col().w_full().grow(1.0).min_h(0.0).child(col().key("board-scroll").w_full().grow(1.0).min_h(0.0).scroll_xy().child(canvas).scroll_bars_xy_styled(bars(t, true), bars(t, true).horizontal())).children(text_bar)))
}

/// The link graph: every `[[...]]` link of the texts and every link made by hand, drawn as
/// one diagram.
fn graph_dialog(s: &State, t: &Theme) -> El {
    let (source, count) = s.link_graph();
    let mut style = rune_mermaid::DiagramStyle::neutral(false).min_scale(0.5);
    (style.text, style.muted, style.line) = (t.ink, t.ink_muted, t.ink);
    (style.surface, style.surface_border) = (t.paper, t.paper);
    (style.node_fill, style.node_border, style.cluster_fill) = (t.paper_inset, t.ink, t.paper_line);
    (style.font, style.max_width) = (t.body, 1400.0);
    let drawn = if count == 0 {
        text("Nothing is linked yet. Write [[the name of a block, task, document or file]] in a text and save it, or use \"+ Link\" on a task or a block.").key("graph-none").font(t.body).color(t.ink_muted).w_full().wrap_anywhere()
    } else {
        match rune_mermaid::try_render(&source, &style) {
            Ok(drawn) => col().key("graph").role("img").label(format!("Link graph, {count} links")).child(drawn),
            Err(e) => text(format!("The graph cannot be drawn: {e}")).key("graph-error").font(t.body).color(t.accent).w_full().wrap_anywhere(),
        }
    };
    let inner = col().w_full().padding(22.0).gap(11.0)
        .child(row().w_full().items_center().child(text("Link graph").font(t.heading).color(t.title)).child(spacer())
            .child(text(format!("{count} links{}", if count == 80 { " (the first 80)" } else { "" })).font(t.small).color(t.muted)))
        .child(col().key("graph-scroll").w_full().h((t.window.1 - 242.0).clamp(220.0, 620.0)).padding(11.0).fill(t.paper).border(2.0, t.ink_muted)
            .scroll_xy().child(drawn).scroll_bars_xy_styled(bars(t, true), bars(t, true).horizontal()))
        .child(row().w_full().child(spacer()).child(button(t, "prompt-cancel", "Close", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel())));
    let dialog = col().key("prompt").role("dialog").label("Link graph").w(1100.0).max_w(t.window.0 - 44.0)
        .modal(false, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

/// The `[[...]]` links of the text on screen and the texts that link to it. `None` when
/// there are neither.
fn wiki_row(s: &State, t: &Theme) -> Option<El> {
    let (out, back) = (s.links_here(), s.backlinks_here());
    if out.is_empty() && back.is_empty() {
        return None;
    }
    let chip = |key: String, name: String, to: Option<crate::find::Ref>| {
        let known = to.is_some();
        let chip = row().key(key).role("link").label(if known { format!("Open {name}") } else { format!("Nothing is called {name}") }).focusable(known)
            .h(27.0).px(6.0).items_center().max_w(275.0).border(2.0, if known { t.ink_muted } else { t.paper_line }).fill(t.paper_inset).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text(if known { name } else { format!("{name} ?") }).font(t.body).color(if known { t.ink } else { t.ink_muted }).truncate());
        match to {
            Some(to) => chip.hover_border(t.accent_hi).on_press_tx(move |s: &mut State, tx| s.go(&to, tx)),
            None => chip.help("Nothing in the project goes by this name yet"),
        }
    };
    let label = |name: &str| text(name.to_string()).font(t.small).color(t.ink_muted);
    let mut line = row().key("wiki").w_full().py(8.0).gap(8.0).items_center().flex_wrap();
    if !out.is_empty() {
        line = line.child(label("LINKS TO"));
        for (i, (name, to)) in out.into_iter().take(12).enumerate() {
            line = line.child(chip(format!("wiki-to:{i}"), name, to));
        }
    }
    if !back.is_empty() {
        line = line.child(label("LINKED FROM"));
        for (i, from) in back.into_iter().take(12).enumerate() {
            if let Some(name) = s.ref_title(&from) {
                line = line.child(chip(format!("wiki-from:{i}"), name, Some(from)));
            }
        }
    }
    let line = line.border_sides([0.0, 0.0, 2.0, 0.0], t.ink_muted);
    Some(el().w_full().px(22.0).child(line.child(spacer()).child(el().key("wiki-graph").role("button").label("Link graph").focusable(true).h(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
        .child(text("Graph").font(t.body).color(t.ink)).on_press(|s: &mut State| s.ask_graph()))))
}

fn prompt_dialog(s: &State, t: &Theme, prompt: &Prompt) -> El {
    if let Prompt::Name(op) = prompt {
        return name_dialog(s, t, op);
    }
    if *prompt == Prompt::Link {
        return link_dialog(s, t);
    }
    if *prompt == Prompt::Tags {
        return tags_dialog(s, t);
    }
    if *prompt == Prompt::Picture {
        return picture_dialog(s, t);
    }
    if *prompt == Prompt::Palette {
        return palette_dialog(s, t);
    }
    if *prompt == Prompt::Graph {
        return graph_dialog(s, t);
    }
    if *prompt == Prompt::Swatches {
        return swatches_dialog(s, t);
    }
    if *prompt == Prompt::Sources {
        return sources_dialog(s, t);
    }
    if *prompt == Prompt::Duck {
        return duck_dialog(s, t);
    }
    if *prompt == Prompt::History {
        return history_dialog(s, t);
    }
    if *prompt == Prompt::AddSection {
        return section_dialog(s, t);
    }
    if *prompt == Prompt::Ai {
        return ai_dialog(s, t);
    }
    if let Prompt::MoveTo(rel) = prompt {
        return move_dialog(s, t, Some(rel));
    }
    if *prompt == Prompt::SaveInto {
        return move_dialog(s, t, None);
    }
    if let Prompt::BatchRename(files) = prompt {
        return batch_dialog(s, t, files.len());
    }
    if *prompt == Prompt::Presets {
        return presets_dialog(s, t);
    }
    if *prompt == Prompt::UnityEditor {
        return unity_dialog(s, t);
    }
    if *prompt == Prompt::NewProject {
        return wizard_dialog(s, t);
    }
    let name = s.doc.as_ref().map(|d| d.name.clone()).unwrap_or_default();
    let (title, body, buttons) = match prompt {
        Prompt::Name(_) | Prompt::Link | Prompt::Tags | Prompt::Picture | Prompt::Sources | Prompt::Palette | Prompt::Graph | Prompt::Swatches | Prompt::Duck | Prompt::History | Prompt::AddSection | Prompt::Ai | Prompt::Presets | Prompt::UnityEditor | Prompt::NewProject => unreachable!("handled above"),
        Prompt::DeleteDocument(id) => (
            "Delete",
            format!("Delete the design document \"{}\"? Its blocks stay. This cannot be undone.", s.documents.iter().find(|d| &d.id == id).map(|d| d.title.clone()).unwrap_or_default()),
            row().gap(16.0)
                .child(button(t, "prompt-cancel", "Cancel", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel()))
                .child(spacer())
                .child(button(t, "prompt-delete", "Delete", true, false).on_press(|s: &mut State| s.delete_document_confirm())),
        ),
        Prompt::BatchRename(_) | Prompt::MoveTo(_) | Prompt::SaveInto => unreachable!("handled above"),
        Prompt::DeleteMany(files) => {
            let how = if s.delete == crate::workspace::Delete::Trash { format!("They move to {}.", crate::paths::TRASH) } else { "This cannot be undone.".to_string() };
            let names: Vec<String> = files.iter().take(6).map(|f| f.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
            let more = if files.len() > 6 { format!(" and {} more", files.len() - 6) } else { String::new() };
            (
                "Delete",
                format!("Delete {} files: {}{more}? {how}", files.len(), names.join(", ")),
                row().gap(16.0)
                    .child(button(t, "prompt-cancel", "Cancel", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel()))
                    .child(spacer())
                    .child(button(t, "prompt-delete", "Delete", true, false).on_press(|s: &mut State| s.delete_many_confirm())),
            )
        }
        Prompt::ToUnity(rel) => (
            "Copy into Unity",
            format!("Copy {} into {}/ of the Unity project? Nothing is replaced and the file here stays. Unity imports the copy and writes its .meta file when its window is next active.", rel.display(), s.unity_import_dir().unwrap_or_default().display()),
            row().gap(16.0)
                .child(button(t, "prompt-cancel", "Cancel", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel()))
                .child(spacer())
                .child(button(t, "prompt-to-unity", "Copy", true, false).on_press(|s: &mut State| s.to_unity_confirm())),
        ),
        Prompt::GitInit => (
            "Create a git repository",
            format!("Run git init in {}? It adds a hidden .git folder and, when there is none, a .gitignore that leaves out what Unity and the system make anew. Nothing is committed and nothing goes online.", s.root.as_ref().map(|r| r.path().display().to_string()).unwrap_or_default()),
            row().gap(16.0)
                .child(button(t, "prompt-cancel", "Cancel", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel()))
                .child(spacer())
                .child(button(t, "prompt-git-init", "Create", true, false).on_press(|s: &mut State| s.git_init_confirm())),
        ),
        Prompt::Update => (
            "Update CedarHub",
            format!("Take the new commits (git pull --ff-only in {}), build a release there and replace {}? It takes a few minutes and writes outside the project: only that app is replaced. CedarHub keeps running; the new build starts when you quit and open it again.",
                s.update_repo.as_ref().map(|r| r.display().to_string()).unwrap_or_default(), s.update_dest.as_ref().map(|d| d.join("CedarHub.app").display().to_string()).unwrap_or_default()),
            row().gap(16.0)
                .child(button(t, "prompt-cancel", "Cancel", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel()))
                .child(spacer())
                .child(button(t, "prompt-update", "Update", true, false).on_press(|s: &mut State| s.update_confirm())),
        ),
        Prompt::ToBlender(rel) => (
            "Import into Blender",
            format!("Import {} into the scene open in Blender? CedarHub starts the Blender MCP server ({}) and runs one import in the running Blender. Blender must be open with the MCP add-on started. The .blend file changes only when you save in Blender.", rel.display(), s.settings.blender_mcp),
            row().gap(16.0)
                .child(button(t, "prompt-cancel", "Cancel", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel()))
                .child(spacer())
                .child(button(t, "prompt-to-blender", "Import", true, false).on_press(|s: &mut State| s.to_blender_confirm())),
        ),
        Prompt::ExportOver(rel) => (
            "Replace the file",
            format!("{} exists already. Replace it with this document?", rel.display()),
            row().gap(16.0)
                .child(button(t, "prompt-cancel", "Cancel", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel()))
                .child(spacer())
                .child(button(t, "prompt-replace", "Replace", true, false).on_press(|s: &mut State| s.export_replace())),
        ),
        Prompt::DeleteRecord(kind, id) => {
            let (what, title) = match kind {
                Kind::Task => ("task", s.tasks.iter().find(|t| &t.id == id).map(|t| t.title.clone())),
                _ => ("block", s.blocks.iter().find(|b| &b.id == id).map(|b| b.title.clone())),
            };
            (
                "Delete",
                format!("Delete the {what} \"{}\" with its links? This cannot be undone.", title.unwrap_or_default()),
                row().gap(16.0)
                    .child(button(t, "prompt-cancel", "Cancel", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel()))
                    .child(spacer())
                    .child(button(t, "prompt-delete", "Delete", true, false).on_press(|s: &mut State| s.delete_record_confirm())),
            )
        }
        Prompt::Delete(rel) => {
            let is_dir = s.is_folder(rel);
            let how = if s.delete == crate::workspace::Delete::Trash { format!("It moves to {}.", crate::paths::TRASH) } else { "This cannot be undone.".to_string() };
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
        Prompt::Unsaved(intent) => (
            "Unsaved changes",
            match intent {
                Intent::Open(_) => format!("{name} has unsaved changes."),
                Intent::Board => format!("\"{}\" has unsaved changes.", s.draft(Kind::Task).map(|d| d.title.text.clone()).unwrap_or_default()),
                Intent::Record(kind, _) => format!("\"{}\" has unsaved changes.", s.draft(*kind).map(|d| d.title.text.clone()).unwrap_or_default()),
                _ => {
                    let mut dirty = Vec::new();
                    if s.doc_dirty() {
                        dirty.push(name.clone());
                    }
                    dirty.extend(crate::app::RECORD_KINDS.into_iter().filter_map(|k| s.draft(k)).filter(|d| d.dirty()).map(|d| format!("\"{}\"", d.title.text)));
                    format!("Unsaved changes in {}.", dirty.join(", "))
                }
            },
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
        .child(text(body).key("prompt-body").font(t.body).color(t.text).w_full().wrap_anywhere())
        .child(buttons.w_full());
    let dialog = col().key("prompt").role("alertdialog").label(title).w(560.0).max_w(t.window.0 - 44.0)
        .modal(false, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

fn stepper(t: &Theme, id: &str, label: &str, steps: u16, limits: Limits, level: u8) -> El {
    let side = |key: String, sign: &str, name: String, on: bool, delta: i32| {
        small_button(t, key, sign, &name).disabled(!on).opacity(if on { 1.0 } else { 0.45 })
            .on_press(move |s: &mut State| s.step_heading(level, delta))
    };
    row().gap(11.0).items_center()
        .child(side(format!("{id}-dec"), "-", format!("Smaller {label}"), steps > limits.min, -1))
        .child(el().w(99.0).center().child(text(format!("{} pt", steps as f32 * SIZE_STEP)).key(format!("{id}-size")).font(t.body).color(t.title)))
        .child(side(format!("{id}-inc"), "+", format!("Larger {label}"), steps < limits.max, 1))
}

/// One setting: its name and what it does at the left, its control at the right, a line under
/// it. In a narrow window the control goes under the words.
fn setting(t: &Theme, name: &str, about: &str, control: El) -> El {
    let narrow = t.window.0 < 1100.0;
    let words = col().gap(4.0)
        .child(text(name.to_string()).font(t.body).color(t.text).w_full().wrap_anywhere())
        .children((!about.is_empty()).then(|| text(about.to_string()).font(t.body).color(t.muted).w_full().wrap_anywhere()));
    let line = if narrow { col().gap(11.0).child(words.w_full()) } else { row().gap(33.0).items_start().child(words.w(374.0)) };
    line.w_full().py(16.0).border_sides([0.0, 0.0, 2.0, 0.0], t.line_dim)
        .child(if narrow { control.w_full() } else { col().grow(1.0).min_w(0.0).child(control) })
}

/// The AI part of the settings dialog: provider, model, LM Studio address and the API key.
fn ai_settings(s: &State, t: &Theme) -> El {
    let provider = s.settings.ai_provider;
    let mut providers = row().key("ai-provider").role("radiogroup").label("AI provider").focus_group().gap(4.0).flex_wrap();
    for p in Provider::ALL {
        let on = provider == p;
        providers = providers.child(el().key(format!("provider:{}", p.id())).role("radio").label(p.label()).focusable(true).checked(on)
            .h(33.0).px(11.0).center()
            .border(2.0, if on { t.muted } else { t.line_dim })
            .fill(if on { t.selected } else { t.bar })
            .focus_ring(2.0, 2.0, t.focus)
            .child(text(p.label()).font(t.body).color(if on { t.text } else { t.muted }))
            .on_press(move |s: &mut State| s.set_provider(p)));
    }
    let model_hint = match (provider.default_model(), provider) {
        ("", Provider::ClaudeCode) => "the CLI default",
        ("", _) => "the first loaded model",
        (model, _) => model,
    };
    let note = if provider.service().is_some() {
        format!("The key is kept in {}, never in a file. Text is sent only after you confirm it.", crate::paths::KEY_STORE)
    } else if provider == Provider::ClaudeCode {
        "Uses the claude command installed on this computer and its own sign-in. It runs without tools.".to_string()
    } else {
        "A local server: the text stays on this computer. Start the server in LM Studio first.".to_string()
    };
    let mut out = col().w_full()
        .child(setting(t, "Provider", "One answers at a time.", col().w_full().gap(8.0).child(providers)
            .child(text(note).key("ai-note").font(t.body).color(t.muted).w_full().wrap_anywhere())));
    let mut models = col().w_full().gap(8.0)
        .child(in_box(t, boxed_input(t, &s.model_edit, "ai-model", "Model", model_hint).on_edit(|s: &mut State| &mut s.model_edit)).w_full());
    // The claude command cannot be asked for its models; it takes these names for the latest ones.
    let fixed: Vec<String> = crate::ai::CLAUDE_CODE_MODELS.iter().map(|m| m.to_string()).collect();
    let list = if provider.lists_models() { &s.model_lists[provider.index()] } else { &fixed };
    if provider.lists_models() {
        use crate::app::ModelsState;
        let (state, color) = match &s.models_state {
            ModelsState::Loading => ("asking the provider".to_string(), t.muted),
            ModelsState::Failed(e) => (e.clone(), t.accent),
            ModelsState::Idle if list.is_empty() => ("not loaded yet".to_string(), t.muted),
            ModelsState::Idle => (format!("{} listed; press one to use it", list.len()), t.muted),
        };
        models = models.child(row().w_full().gap(11.0).items_center()
            .child(el().grow(1.0).min_w(0.0).child(text(state).key("ai-models-state").font(t.body).color(color).truncate()))
            .child(button(t, "ai-models-load", if list.is_empty() { "Load models" } else { "Refresh" }, false, false)
                .help("Ask the provider which models it offers. Only the key goes with the request, no project text.")
                .on_press(|s: &mut State| s.load_models())));
    } else {
        models = models.child(row().w_full().gap(11.0).items_center()
            .child(el().grow(1.0).min_w(0.0).child(text("the names the claude command takes for its latest models; press one, or type a full model name").key("ai-models-state").font(t.body).color(t.muted).w_full().wrap_anywhere())));
    }
    if !list.is_empty() {
        let current = s.model_edit.text.trim();
        let mut rows = col().w_full().gap(2.0).role("listbox").label("Models").focus_group();
        for id in list {
            let (on, pick) = (id == current, id.clone());
            rows = rows.child(row().key(format!("ai-model-pick:{id}")).role("option").label(id.clone()).checked(on).focusable(true)
                .w_full().h(27.0).px(8.0).gap(8.0).items_center().fill(if on { t.selected } else { t.bar }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
                .child(el().size(11.0, 11.0).border(2.0, if on { t.accent_hi } else { t.line_dim }).fill(if on { t.accent_hi } else { t.bar }))
                .child(text(id.clone()).font(t.body).color(if on { t.text } else { t.muted }).truncate())
                .on_press(move |s: &mut State| s.pick_model(&pick)));
        }
        models = models.child(col().key("ai-models").w_full().max_h(176.0).padding(4.0).border(2.0, t.line_dim)
            .scroll(ScrollSpec { stick_bottom: false }).child(rows).scroll_bar_styled(bars(t, false)));
    }
    if provider == Provider::LmStudio {
        out = out.child(setting(t, "Server address", "Where LM Studio listens.", in_box(t, boxed_input(t, &s.lm_url_edit, "ai-url", "LM Studio server address", crate::ai::LM_STUDIO_URL).on_edit(|s: &mut State| &mut s.lm_url_edit)).w_full()));
    }
    if provider.service().is_some() {
        let (state, color) = match &s.key_state {
            KeyState::Stored => (format!("stored in {}", crate::paths::KEY_STORE_SHORT), t.title),
            KeyState::Missing => ("none stored".to_string(), t.accent),
            KeyState::Failed(e) => (e.clone(), t.accent),
            KeyState::Checking | KeyState::Unknown => ("checking".to_string(), t.muted),
        };
        let field = boxed_input(t, &s.key_edit, "ai-key", "New API key", "paste a new key").secure()
            .on_edit(|s: &mut State| &mut s.key_edit)
            .on_submit(|s: &mut State, _| s.save_key());
        out = out.child(setting(t, "API key", "From the provider's own site. A new one replaces the old.", col().w_full().gap(8.0)
            .child(text(state).key("ai-key-state").font(t.body).color(color).w_full().wrap_anywhere())
            .child(row().w_full().gap(11.0).items_center()
            .child(in_box(t, field).grow(1.0))
            .child(button(t, "ai-key-save", "Save key", false, false).on_press(|s: &mut State| s.save_key()))
            .child(button(t, "ai-key-remove", "Remove", false, false).on_press(|s: &mut State| s.remove_key())))));
    }
    out.child(setting(t, "Model", "Empty takes the default shown in the field.", models))
}

/// The batch rename dialog: a rule, and the names it gives before anything is renamed.
fn batch_dialog(s: &State, t: &Theme, count: usize) -> El {
    let field = text_input(&s.batch_rule, t.body).key("batch-rule").label("Rule").color(t.ink).autofocus()
        .w_full().single_line().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(|s: &mut State| { s.batch_error = None; &mut s.batch_rule })
        .on_submit(|s: &mut State, _| s.batch_rename_confirm());
    let preview = s.batch_preview();
    let mut list = col().key("batch-preview").w_full().gap(4.0);
    match &preview {
        Ok(names) => {
            for (old, new) in names.iter().take(8) {
                list = list.child(row().w_full().gap(11.0).items_center()
                    .child(el().grow(1.0).w(0.0).min_w(0.0).child(text(old.clone()).font(t.body).color(t.muted).truncate()))
                    .child(text(">").font(t.body).color(t.muted))
                    .child(el().grow(1.0).w(0.0).min_w(0.0).child(text(new.clone()).font(t.body).color(if old == new { t.muted } else { t.text }).truncate())));
            }
            if names.len() > 8 {
                list = list.child(text(format!("and {} more", names.len() - 8)).font(t.body).color(t.muted));
            }
        }
        Err(e) => list = list.child(text(e.clone()).key("batch-error").role("alert").font(t.body).color(t.accent_hi).w_full().wrap_anywhere()),
    }
    let inner = col().w_full().padding(22.0).gap(16.0)
        .child(text(format!("Rename {count} files")).font(t.heading).color(t.title))
        .child(text("{name} is the old name, {n} a number from 1 ({n:03} gives 001). Each file keeps its extension. Links from tasks and blocks follow.").font(t.body).color(t.text).w_full().wrap_anywhere())
        .child(el().w_full().px(11.0).py(8.0).fill(t.paper).border(2.0, t.muted).child(field))
        .child(list)
        .child(row().w_full().gap(16.0)
            .child(button(t, "prompt-cancel", "Cancel", false, false).on_press(|s: &mut State| s.prompt_cancel()))
            .child(spacer())
            .child(button(t, "batch-ok", "Rename", true, false).disabled(preview.is_err()).opacity(if preview.is_err() { 0.45 } else { 1.0 }).on_press(|s: &mut State| s.batch_rename_confirm())));
    let dialog = col().key("prompt").role("dialog").label("Rename files").w(660.0).max_w(t.window.0 - 44.0)
        .modal(false, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

/// Settings: one media provider key (state, a field for a new one, Save and Remove).
fn media_key_row(s: &State, t: &Theme, key: crate::app::MediaKey) -> El {
    let slot = &s.media_keys[key.index()];
    let id = key.id();
    let (state, color) = match &slot.state {
        KeyState::Stored => (format!("stored in {}", crate::paths::KEY_STORE_SHORT), t.title),
        KeyState::Missing => ("none stored".to_string(), t.accent),
        KeyState::Failed(e) => (e.clone(), t.accent),
        KeyState::Checking | KeyState::Unknown => ("checking".to_string(), t.muted),
    };
    let field = boxed_input(t, &slot.edit, id, &format!("New: {}", key.title()), "paste a new key").secure()
        .on_edit(move |s: &mut State| &mut s.media_keys[key.index()].edit)
        .on_submit(move |s: &mut State, _| s.save_media_key(key));
    setting(t, key.title(), key.about(), col().w_full().gap(8.0)
        .child(text(state).key(format!("{id}-state")).font(t.body).color(color).w_full().wrap_anywhere())
        .child(row().w_full().gap(11.0).items_center()
            .child(in_box(t, field).grow(1.0))
            .child(button(t, &format!("{id}-save"), "Save key", false, false).on_press(move |s: &mut State| s.save_media_key(key)))
            .child(button(t, &format!("{id}-remove"), "Remove", false, false).on_press(move |s: &mut State| s.remove_media_key(key)))))
}

/// Settings: the MCP server other programs start (`cedarhub --mcp`). The server reads these
/// choices from the settings file at every request.
fn mcp_settings(s: &State, t: &Theme) -> El {
    let switch = |key: &str, name: &str, on: bool| el().key(key.to_string()).role("switch").label(name.to_string()).checked(on).focusable(true)
        .h(33.0).px(11.0).center().border(2.0, if on { t.muted } else { t.line_dim }).fill(if on { t.selected } else { t.bar })
        .focus_ring(2.0, 2.0, t.focus)
        .child(text(if on { "On" } else { "Off" }).font(t.body).color(if on { t.text } else { t.muted }));
    let (on, propose) = (s.settings.mcp, s.settings.mcp_proposals);
    let note = |words: &str| text(words.to_string()).font(t.body).color(t.muted).w_full().wrap_anywhere();
    let hidden = s.settings.mcp_hidden();
    let tools = crate::mcp::tool_names();
    let group = |key: &str, read: bool| {
        let mut chips = row().key(key.to_string()).role("group").label(if read { "Tools that only read" } else { "Tools that propose or ask" }).w_full().gap(6.0).flex_wrap();
        for (name, _) in tools.iter().filter(|(_, r)| *r == read) {
            let shown = !hidden.contains(name);
            let pick = name.clone();
            chips = chips.child(el().key(format!("mcp-tool:{name}")).role("switch").label(format!("The tool {name}")).checked(shown).focusable(true)
                .h(27.0).px(8.0).center().border(2.0, if shown { t.muted } else { t.line_dim }).fill(if shown { t.selected } else { t.bar })
                .focus_ring(2.0, 2.0, t.focus)
                .child(text(name.clone()).font(t.small).color(if shown { t.text } else { t.muted }))
                .on_press(move |s: &mut State| s.toggle_mcp_tool(&pick)));
        }
        chips
    };
    let both = |control: El, words: El| col().w_full().gap(8.0).child(row().child(control)).child(words);
    let out = col().w_full()
        .child(setting(t, "Server", "An AI client starts it itself; nothing listens on the network.", both(
            switch("mcp-toggle", "MCP server", on).on_press(|s: &mut State| s.toggle_mcp()),
            note(if on { "On: a client that starts the server gets the tools switched on below." } else { "Off: a client that starts the server gets no tools, and every call is refused." }).key("mcp-state"))))
        .child(setting(t, "Proposals", "Tasks, blocks and notes an AI client suggests.", both(
            switch("mcp-proposals", "Proposals through MCP", propose).on_press(|s: &mut State| s.toggle_mcp_proposals()),
            note(if propose { "On: a client may leave proposals for the Inbox. Nothing is done before you apply one there." } else { "Off: read-only, unless the client starts the server with --allow-proposals." }))))
        .child(setting(t, &format!("Tools that only read ({})", tools.iter().filter(|(_, r)| *r).count()), "A press switches a tool off or on. A client asks for the list when it connects: reconnect it after a change.", group("mcp-tools-read", true)))
        .child(setting(t, &format!("Tools that propose ({})", tools.iter().filter(|(_, r)| !*r).count()), "They work only while proposals are allowed.", group("mcp-tools-write", false)));
    let connect = match (s.mcp_command(), s.mcp_config()) {
        (Some(command), Some(config)) => {
            let line = command.clone();
            col().w_full().gap(8.0)
                .child(text(command).key("mcp-command").font(t.small).color(t.muted).w_full().wrap_anywhere())
                .child(row().w_full().gap(8.0).flex_wrap()
                    .child(button(t, "mcp-copy-command", if s.mcp_copied == 1 { "Copied" } else { "Copy command" }, false, false).on_press_tx(move |s: &mut State, tx| { tx.copy(line.clone()); s.mcp_copied = 1; }))
                    .child(button(t, "mcp-copy-config", if s.mcp_copied == 2 { "Copied" } else { "Copy JSON config" }, false, false).on_press_tx(move |s: &mut State, tx| { tx.copy(config.clone()); s.mcp_copied = 2; })))
        }
        _ => note("Choose a project folder to see the command a client starts the server with."),
    };
    out.child(setting(t, "Connect a client", "The command, or the entry of its settings file, for this project.", connect))
}

/// Settings: the keys of the media providers and the commands of the Blender and Unity servers.
fn generation_settings(s: &State, t: &Theme) -> El {
    let mut out = col().w_full();
    for key in crate::app::MediaKey::ALL {
        out = out.child(media_key_row(s, t, key));
    }
    out
        .child(setting(t, "Blender MCP server", "The command that starts it. 3D models are made by the Blender add-on, which holds its own sign-in.",
            in_box(t, boxed_input(t, &s.blender_mcp_edit, "blender-mcp", "Blender MCP server command", crate::blender::MCP_COMMAND).on_edit(|s: &mut State| &mut s.blender_mcp_edit)).w_full()))
        .child(setting(t, "Previews of 3D models", if s.blender.is_some() { "Blender draws a picture of every model once, in the background and without a window. The pictures are kept outside the project." } else { "Needs Blender, which was not found on this computer." },
            row().child(el().key("model-previews").role("switch").label("Previews of 3D models by Blender").checked(s.settings.model_previews).focusable(true)
                .h(33.0).px(11.0).center().border(2.0, if s.settings.model_previews { t.muted } else { t.line_dim }).fill(if s.settings.model_previews { t.selected } else { t.bar })
                .focus_ring(2.0, 2.0, t.focus)
                .child(text(if s.settings.model_previews { "On" } else { "Off" }).font(t.body).color(if s.settings.model_previews { t.text } else { t.muted }))
                .on_press(|s: &mut State| s.toggle_model_previews()))))
        .child(setting(t, "Unity MCP relay", "The command that starts it. Empty takes the relay Unity installed.",
            in_box(t, boxed_input(t, &s.unity_mcp_edit, "unity-mcp", "Unity MCP relay command", "the relay Unity installed (~/.unity/relay)").on_edit(|s: &mut State| &mut s.unity_mcp_edit)).w_full()))
        .child(text(format!("OpenAI pictures use the key of the AI provider section. Keys are kept in {}, and a prompt is sent only when you press Send.", crate::paths::KEY_STORE)).font(t.body).color(t.muted).w_full().wrap_anywhere().pt(16.0))
}

/// The media generation dialog: the prompt and where it goes, then the wait, then the result.
fn generate_panel(s: &State, t: &Theme) -> El {
    use crate::app::GenStage;
    use crate::generate::{IMAGE_SIZES, Via, What};
    use crate::leonardo;
    // A saved file is looked at here, next to the list, until Close.
    if let (true, Some(asset)) = (s.media_view, &s.asset) {
        return asset_panel(s, asset, t);
    }
    let Some(job) = &s.gen_job else {
        let about = "Pick what to generate at the left. You write the prompt (or have AI write one from a brief and reference pictures), look at the settings, and press Send; only then does anything leave this computer. The result is shown first and becomes a file in the project only when you save it.";
        let inner = col().w_full().padding(22.0).gap(11.0)
            .child(row().gap(11.0).items_center().child(icon(icons::SPARK, (9.0, 9.0), 3.0, t.accent_hi)).child(text("Nothing is being generated").key("gen-empty").font(t.heading).color(t.title)))
            .child(el().w_full().max_w(770.0).child(text("For concepts and for checking prototypes only. Nothing made here belongs in the final game: its assets are made by people.").key("gen-purpose").font(t.body).color(t.accent_hi).w_full().wrap_anywhere()))
            .child(el().w_full().max_w(770.0).child(text(about).font(t.body).color(t.muted).w_full().wrap_anywhere()));
        return col().grow(1.0).min_w(0.0).h_full().child(t.frame(t.line, t.panel, inner));
    };
    let request = job.request(&s.settings.blender_mcp);
    let via = (job.what == What::Image).then_some(job.via);
    let line = |name: &str, value: String| row().w_full().gap(11.0).items_start()
        .child(el().w(121.0).child(text(name.to_string()).font(t.body).color(t.muted)))
        .child(col().grow(1.0).min_w(0.0).child(text(value).font(t.body).color(t.text).w_full().wrap_anywhere()));
    let cancel = |label: &str| button(t, "gen-cancel", label, false, false).on_press(|s: &mut State| s.gen_cancel());
    let send = |label: &str| button(t, "gen-send", label, true, false).on_press(|s: &mut State| s.gen_send());
    // A compact choice button; the picked one is filled.
    let pick = |key: String, label: &str, picked: bool| {
        let b = el().key(key).role("radio").label(label.to_string()).focusable(true)
            .h(33.0).px(8.0).center().border(2.0, if picked { t.accent } else { t.line_dim })
            .focus_ring(2.0, 2.0, t.focus)
            .child(text(label.to_string()).font(t.body).color(if picked { t.paper } else { t.text }));
        if picked { b.fill(t.accent) } else { b.fill(t.bar).hover_fill(t.selected) }
    };
    let group = |name: &str, choices: El| row().w_full().gap(11.0).items_start()
        .child(el().w(121.0).pt(8.0).child(text(name.to_string()).font(t.body).color(t.muted)))
        .child(choices.grow(1.0).min_w(0.0));
    let choices = |key: &str, label: &str| row().key(key.to_string()).role("radiogroup").label(label.to_string()).gap(8.0).items_center().flex_wrap();
    let title = format!("Generate: {}", job.what.label().to_lowercase());
    let head = row().w_full().pb(11.0).gap(11.0).items_center()
        .child(icon(icons::SPARK, (9.0, 9.0), 3.0, t.accent_hi))
        .child(text(title).key("gen-title").font(t.heading).color(t.title))
        .child(el().grow(1.0).min_w(0.0).pl(11.0).child(text(format!("{}, {}", request.provider(), request.model())).key("gen-provider").font(t.body).color(t.text).truncate()));
    let about = line("Goes to", request.destination().to_string());
    let variation = job.parent.as_ref().map(|parent| row().key("gen-parent").w_full().gap(8.0).items_center().px(8.0).py(4.0).border(2.0, t.accent)
        .child(text("VARIATION OF").font(t.small).color(t.accent_hi))
        .child(text(crate::workspace::slashed(parent)).font(t.body).color(t.text).w(0.0).grow(1.0).min_w(0.0).truncate())
        .child(small_button(t, "gen-parent-drop".to_string(), "x", "Not a variation: an ordinary generation").on_press(|s: &mut State| s.drop_variation())));
    let mut inner = col().w_full().gap(11.0);
    let editing = matches!(job.stage, GenStage::Edit | GenStage::Failed(_));
    if editing {
        let mut options = col().key("gen-options").w_full().gap(8.0);
        match job.what {
            What::Image => {
                let mut sources = choices("gen-via", "Where the picture comes from");
                for source in Via::ALL {
                    sources = sources.child(pick(format!("gen-via:{}", source.id()), source.label(), job.via == source).on_press(move |s: &mut State| s.gen_via(source)));
                }
                options = options.child(group("Source", sources));
                // The game's style: its words go after every prompt, so concepts look alike.
                {
                    let picked = s.game_style().map(|style| style.name.clone());
                    let mut styles = choices("gen-game-styles", "Game style").child(pick("gen-game-style:none".to_string(), "None", picked.is_none()).on_press(|s: &mut State| s.pick_style("")));
                    for style in &s.styles {
                        let name = style.name.clone();
                        styles = styles.child(pick(format!("gen-game-style:{}", style.name), &style.name, picked.as_deref() == Some(style.name.as_str()))
                            .help(format!("{} ({})", style.text, style.model))
                            .on_press(move |s: &mut State| s.pick_style(&name)));
                    }
                    let words = boxed_input(t, &job.style_text, "gen-style-text", "Style words: they go after your prompt on Send", "style words, added after every prompt")
                        .on_edit(|s: &mut State| &mut s.gen_job.as_mut().expect("the form is open").style_text);
                    let name = boxed_input(t, &job.style_name, "gen-style-name", "Name for a new style", "name")
                        .on_edit(|s: &mut State| &mut s.gen_job.as_mut().expect("the form is open").style_name);
                    let mut keep = row().w_full().gap(8.0).items_center().flex_wrap()
                        .child(el().w(176.0).child(in_box(t, name).w_full()))
                        .child(small_button(t, "gen-style-save".to_string(), "Save style", "Keeps the style words and the Leonardo model with its settings as a new style. A style is never replaced.")
                            .on_press(|s: &mut State| s.save_style()));
                    if picked.is_some() {
                        keep = keep.child(small_button(t, "gen-style-delete".to_string(), if s.style_delete_armed { "Really delete?" } else { "Delete style" }, "Deletes the picked style. Pictures made with it stay.")
                            .on_press(|s: &mut State| s.delete_style()));
                    }
                    options = options.child(group("Game", col().w_full().gap(8.0).child(styles).child(in_box(t, words).w_full()).child(keep)));
                }
                match job.via {
                    Via::OpenAi => {
                        let mut sizes = choices("gen-sizes", "Size");
                        for (i, size) in IMAGE_SIZES.iter().enumerate() {
                            sizes = sizes.child(pick(format!("gen-size:{size}"), size, i == job.size).on_press(move |s: &mut State| s.gen_set(|j| j.size = i)));
                        }
                        options = options.child(group("Size", sizes));
                    }
                    Via::Leonardo => {
                        let picked = &job.leonardo;
                        let model = picked.model();
                        let mut models = choices("gen-models", "Model");
                        for (i, m) in leonardo::MODELS.iter().enumerate() {
                            models = models.child(pick(format!("gen-model:{}", m.id), m.label, i == picked.model).on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.set_model(i))));
                        }
                        options = options.child(group("Model", models));
                        // "Default" leaves a setting out of the request, so the model uses its own.
                        if !model.levels.is_empty() {
                            let mut levels = choices("gen-levels", "Quality").child(pick("gen-level:default".to_string(), "Default", picked.level.is_none()).on_press(|s: &mut State| s.gen_set(|j| j.leonardo.level = None)));
                            for (i, level) in model.levels.iter().enumerate() {
                                let label = level.replace('_', " ").to_lowercase();
                                levels = levels.child(pick(format!("gen-level:{level}"), &label, picked.level == Some(i)).on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.level = Some(i))));
                            }
                            options = options.child(group("Quality", levels));
                        }
                        if !model.styles.is_empty() {
                            let mut styles = choices("gen-styles", "Style").child(pick("gen-style:default".to_string(), "Default", picked.style.is_none()).on_press(|s: &mut State| s.gen_set(|j| j.leonardo.style = None)));
                            for i in model.styles.iter().copied() {
                                let name = leonardo::STYLES[i].0;
                                styles = styles.child(pick(format!("gen-style:{name}"), name, picked.style == Some(i)).on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.style = Some(i))));
                            }
                            options = options.child(group("Style", styles));
                        }
                        let mut plans = choices("gen-complexities", "Complexity").child(pick("gen-complexity:default".to_string(), "Default", picked.complexity.is_none()).on_press(|s: &mut State| s.gen_set(|j| j.leonardo.complexity = None)));
                        for (i, complexity) in leonardo::COMPLEXITY.iter().enumerate() {
                            plans = plans.child(pick(format!("gen-complexity:{complexity}"), &complexity.to_lowercase(), picked.complexity == Some(i))
                                .help("How much the model plans the picture before it draws. Higher takes longer.")
                                .on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.complexity = Some(i))));
                        }
                        options = options.child(group("Complexity", plans));
                        let mut sizes = choices("gen-sizes", "Size");
                        let own = picked.custom.is_some();
                        let (least, most, step) = leonardo::OWN_SIZE;
                        if model.fixed_sizes() {
                            // Three sizes per ratio: the ratio is picked first, then how large.
                            let scales = leonardo::SCALES.len();
                            let (ratio, scale) = (picked.size / scales, picked.size % scales);
                            let mut ratios = choices("gen-ratios", "Ratio");
                            for (i, name) in model.ratios.iter().enumerate() {
                                ratios = ratios.child(pick(format!("gen-ratio:{name}"), name, i == ratio).on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.size = i * scales + scale)));
                            }
                            options = options.child(group("Ratio", ratios));
                            for (i, name) in leonardo::SCALES.iter().enumerate() {
                                let at = ratio * scales + i;
                                let (w, h) = model.sizes[at];
                                sizes = sizes.child(pick(format!("gen-size:{w}x{h}"), &format!("{name} {w}x{h}"), i == scale).on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.size = at)));
                            }
                        } else {
                            for (i, (w, h)) in model.sizes.iter().enumerate() {
                                sizes = sizes.child(pick(format!("gen-size:{w}x{h}"), &format!("{w}x{h}"), !own && i == picked.size)
                                    .on_press(move |s: &mut State| s.gen_set(|j| (j.leonardo.size, j.leonardo.custom) = (i, None))));
                            }
                            sizes = sizes.child(pick("gen-size:custom".to_string(), "Custom", own)
                                .help(format!("A size of your own: each side from {least} to {most}, in steps of {step}."))
                                .on_press(|s: &mut State| s.gen_custom_size()));
                        }
                        options = options.child(group("Size", sizes));
                        if own {
                            let (w, h) = request.leonardo.dimensions();
                            let side = |edit: &TextEdit, key: &str, label: &str| el().w(88.0).child(in_box(t, boxed_input(t, edit, key, label, "px")));
                            let sides = row().w_full().gap(8.0).items_center().flex_wrap()
                                .child(side(&job.width, "gen-width", "Width in pixels").on_edit(|s: &mut State| &mut s.gen_job.as_mut().expect("the form is open").width))
                                .child(text("x").font(t.body).color(t.muted))
                                .child(side(&job.height, "gen-height", "Height in pixels").on_edit(|s: &mut State| &mut s.gen_job.as_mut().expect("the form is open").height));
                            let sent = text(format!("Goes as {w}x{h}. This model takes sides from {least} to {most} in steps of {step}, the longer one at most three times the shorter.")).key("gen-size-sent").font(t.body).color(t.muted).w_full().wrap_anywhere();
                            options = options.child(group("Own size", col().w_full().gap(8.0).child(sides).child(sent)));
                        }
                        let mut counts = choices("gen-counts", "How many pictures");
                        for (i, count) in leonardo::COUNTS.iter().enumerate() {
                            counts = counts.child(pick(format!("gen-count:{count}"), &count.to_string(), i == picked.count).on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.count = i)));
                        }
                        options = options.child(group("Pictures", counts));
                        let (rewrite, clear) = (picked.enhance, picked.transparency);
                        options = options.child(group("More", row().w_full().gap(8.0).items_center().flex_wrap()
                            .child(pick("gen-enhance".to_string(), if rewrite { "Prompt rewrite: on" } else { "Prompt rewrite: off" }, rewrite)
                                .help("On lets Leonardo rewrite your prompt before it draws. Off sends it as written.")
                                .on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.enhance = !rewrite)))
                            .child(pick("gen-transparency".to_string(), if clear { "Transparent: on" } else { "Transparent: off" }, clear)
                                .help("On asks for the subject on a transparent background.")
                                .on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.transparency = !clear)))));
                    }
                }
            }
            What::Model => {
                options = options.child(text("One object per request: describe a single thing, in English. Blender must be open with the MCP add-on started.").font(t.body).color(t.muted).w_full().wrap_anywhere());
            }
            What::Sound | What::Music => {
                let mut lengths = choices("gen-lengths", "Length");
                for (i, seconds) in job.what.lengths().iter().enumerate() {
                    let label = if *seconds == 0 { "Auto".to_string() } else if *seconds >= 60 { format!("{} min", seconds / 60) } else { format!("{seconds} s") };
                    lengths = lengths.child(pick(format!("gen-seconds:{seconds}"), &label, i == job.seconds).on_press(move |s: &mut State| s.gen_set(|j| j.seconds = i)));
                }
                options = options.child(group("Length", lengths));
                if job.what == What::Music {
                    let on = job.instrumental;
                    options = options
                        .child(group("Voice", row().child(pick("gen-instrumental".to_string(), if on { "Instrumental: on" } else { "Instrumental: off" }, on)
                            .help("On asks for music without a voice. Off lets the model sing when the prompt asks for it.")
                            .on_press(move |s: &mut State| s.gen_set(|j| j.instrumental = !on)))))
                        .child(text("Say the genre, mood, tempo, instruments and where it plays in the game. Do not name artists or songs: the service refuses such prompts. ElevenLabs may ask for a paid plan for music.").font(t.body).color(t.muted).w_full().wrap_anywhere());
                }
            }
        }
        let (label, hint) = ("What to generate", if job.what == What::Image { "Describe the picture, or let Write prompt do it." } else { "Describe it. Only this text is sent." });
        let field = col().key("gen-prompt-scroll").w_full().padding(11.0).fill(t.paper).border(2.0, t.ink)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(text_input(&job.prompt, t.body).key("gen-prompt").label(label.to_string()).color(t.ink)
                .placeholder(hint.to_string(), t.ink_muted).w_full()
                .caret(t.accent_hi, t.focus.alpha(0.45))
                .on_edit(|s: &mut State| &mut s.gen_job.as_mut().expect("the form is open").prompt))
            .scroll_bar_styled(bars(t, true));
        // Too narrow for two columns: the prompt comes first, the settings under it, and all of
        // it scrolls while Send stays in sight.
        let narrow = t.window.0 - (s.settings.tree_width as f32) < 900.0;
        let field = if narrow { field.h(132.0) } else { field.grow(1.0).min_h(66.0) };
        let mut right = if narrow { col().w_full() } else { col().w(418.0).h_full() }.gap(11.0);
        let writer = (job.what == What::Image).then(|| prompt_writer(s, t, job));
        right = right.children(variation).child(text("PROMPT").font(t.body).color(t.title)).child(field);
        if let GenStage::Failed(e) = &job.stage {
            right = right.child(el().w_full().child(text(e.clone()).key("gen-error").font(t.body).color(t.accent).w_full().wrap_anywhere()));
        }
        let note = if narrow {
            "Concepts only. Nothing is sent before Send; Send costs money."
        } else {
            "Concepts and prototypes only, not for the final game. Nothing is sent before Send. Send costs money on the provider's account. Do not ask for a copy of someone else's work."
        };
        let foot = row().w_full().pt(16.0).gap(22.0).items_center()
            .child(el().grow(1.0).min_w(0.0).child(text(note).key("gen-before").font(t.body).color(t.muted).w_full().wrap_anywhere()))
            .child(cancel("Close"))
            .child(send(if matches!(job.stage, GenStage::Failed(_)) { "Try again" } else { "Send" }));
        let form = col().key("gen-form").role("group").label("Generate media").w_full().grow(1.0).min_h(0.0).padding(22.0)
            .child(head);
        let scroller = |inner: El| col().key("gen-options-scroll").min_w(0.0).scroll(ScrollSpec { stick_bottom: false }).child(inner.pr(16.0)).scroll_bar_styled(bars(t, false));
        let form = if narrow {
            form.child(scroller(col().w_full().gap(16.0).child(about).children(writer).child(right).child(options)).w_full().grow(1.0).min_h(0.0))
        } else {
            // What to show and the settings scroll at the left; the prompt and Send stay in sight.
            form.child(about).child(row().w_full().grow(1.0).min_h(0.0).pt(16.0).gap(22.0)
                .child(scroller(col().w_full().gap(16.0).children(writer).child(options)).grow(1.0).h_full()).child(right))
        };
        let form = form.child(foot);
        return col().grow(1.0).min_w(0.0).h_full().child(t.frame(t.line, t.panel, form));
    } else if job.stage == GenStage::Waiting {
        if via == Some(Via::Leonardo) {
            inner = inner.child(line("Settings", request.leonardo.summary()));
        }
        inner = inner
            .child(line("Prompt", request.prompt.clone()))
            .child(el().w_full().py(22.0).child(busy(s, t, "gen-waiting", crate::app::Busy::Generate, &format!("Sent to {}. Waiting for the result.", request.provider()), &crate::generate::progress(), t.title)))
            .child(row().w_full().child(cancel("Cancel")));
    } else {
        let result = job.results.get(job.shown);
        let bytes = result.map_or(0, |r| r.bytes.len() as u64);
        let shown = match result.and_then(|r| r.image.as_ref()) {
            Some((image, size)) => col().key("gen-picture").w_full().h(330.0).center().fill(t.paper).border(2.0, t.ink)
                .child(el().role("img").label("The generated picture").w(300.0 * (size[0] as f32 / size[1].max(1) as f32).min(2.0)).h(300.0).pixels_fit(image.pixels(), SurfaceFit::Fit)),
            None => col().key("gen-sound").w_full().padding(22.0).fill(t.paper).border(2.0, t.ink)
                .child(text(match job.what {
                    What::Model => format!("{} of GLB arrived; the model is also in the Blender scene. Save it to see it in the viewer.", crate::stats::size(bytes)),
                    _ => format!("{} of MP3 arrived. Save it to hear it in the player.", crate::stats::size(bytes)),
                }).font(t.body).color(t.ink).w_full().wrap_anywhere()),
        };
        inner = inner
            .child(line("Prompt", request.prompt.clone()))
            .child(shown);
        let several = job.results.len() > 1;
        if several {
            let mut shots = choices("gen-results", "Which picture is shown");
            for i in 0..job.results.len() {
                shots = shots.child(pick(format!("gen-result:{}", i + 1), &(i + 1).to_string(), i == job.shown).on_press(move |s: &mut State| s.gen_show(i)));
            }
            let size = result.and_then(|r| r.image.as_ref()).map_or(String::new(), |(_, size)| format!("{}x{}, {}", size[0], size[1], crate::stats::size(bytes)));
            inner = inner.child(row().w_full().gap(11.0).items_center().child(shots).child(text(size).font(t.body).color(t.muted)));
        }
        let note = format!("AI-generated: a concept, not an asset of the final game. Save writes a new file into {}/ in the project; nothing is replaced.", crate::workspace::slashed(&s.gen_dir()));
        let mut buttons = row().w_full().pt(11.0).gap(11.0).child(cancel("Discard"))
            .child(button(t, "gen-dir", "Folder...", false, false).on_press(|s: &mut State| s.ask_gen_dir()))
            .child(spacer());
        if several {
            buttons = buttons.child(button(t, "gen-keep-all", &format!("Save all {}", job.results.len()), false, false).on_press_tx(|s: &mut State, tx| s.gen_keep(true, tx)));
        }
        inner = inner
            .child(el().w_full().child(text(note).key("gen-note").font(t.body).color(t.accent).w_full().wrap_anywhere()))
            .child(buttons.child(button(t, "gen-keep", if several { "Save this one" } else { "Save to project" }, true, false).on_press_tx(|s: &mut State, tx| s.gen_keep(false, tx))));
    }
    // Waiting and the result: one column that scrolls when the window is short.
    let page = col().w_full().max_w(990.0).padding(22.0).gap(11.0).child(head).child(about).child(inner);
    let scroll = col().key("gen-scroll").role("group").label("Generate media").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(page).scroll_bar_styled(bars(t, false));
    col().grow(1.0).min_w(0.0).h_full().child(t.frame(t.line, t.panel, scroll))
}

/// A button that starts an AI request: the spark marks it apart from the plain commands.
fn ai_button(t: &Theme, key: &str, label: &str, help: &str) -> El {
    row().key(key.to_string()).role("button").label(label.to_string()).help(help.to_string()).focusable(true)
        .h(38.0).px(16.0).gap(11.0).items_center().border(2.0, t.accent_hi).fill(t.bar).hover_fill(t.selected)
        .focus_ring(2.0, 2.0, t.focus)
        .child(icon(icons::SPARK, (9.0, 9.0), 2.0, t.accent_hi))
        .child(text(label.to_string()).font(t.body).color(t.text))
}

/// The prompt writer of the picture form: a brief, reference pictures, and a request to the
/// AI provider that writes a prompt for the model picked at the left.
fn prompt_writer(s: &State, t: &Theme, job: &crate::app::GenJob) -> El {
    let brief = col().key("gen-brief-scroll").w_full().h(60.0).padding(8.0).fill(t.paper).border(2.0, t.ink)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(text_input(&job.brief, t.body).key("gen-brief").label("In a few words, what you want".to_string()).color(t.ink)
            .placeholder("In a few words: what should be in the picture?".to_string(), t.ink_muted).w_full()
            .caret(t.accent_hi, t.focus.alpha(0.45))
            .on_edit(|s: &mut State| &mut s.gen_job.as_mut().expect("the form is open").brief))
        .scroll_bar_styled(bars(t, true));
    // What the project says about it.
    let mut sources = row().key("gen-sources").role("list").label("Taken from the project").w_full().gap(8.0).items_center().flex_wrap()
        .child(small_button(t, "gen-source-add".to_string(), "+ From project", "Pick blocks, design documents, tasks, text files or the game's description: the picture is made from what they say.")
            .on_press(|s: &mut State| s.ask_sources()));
    let mut taken = 0;
    for (i, source) in s.gen_sources.iter().enumerate() {
        let Some((name, kind)) = s.source_name(source) else { continue };
        taken += 1;
        let drop = source.clone();
        sources = sources.child(row().key(format!("gen-source:{}", i + 1)).role("listitem").label(format!("{name}, {kind}")).help(format!("{name} ({kind})")).h(33.0).pl(8.0).gap(8.0).items_center().border(2.0, t.accent_hi).max_w(220.0)
            .child(el().min_w(0.0).child(text(name.clone()).font(t.body).color(t.text).truncate()))
            .child(el().key(format!("gen-source-drop:{}", i + 1)).role("button").label(format!("Leave out {name}")).focusable(true)
                .size(29.0, 29.0).center().hover_fill(t.selected).focus_ring(2.0, 0.0, t.focus)
                .child(text("x").font(t.body).color(t.muted))
                .on_press(move |s: &mut State| s.toggle_source(&drop))));
    }
    let mut refs = row().key("gen-refs").role("list").label("Reference pictures").w_full().gap(8.0).items_center().flex_wrap();
    if job.refs.len() < crate::leonardo::MAX_REFS {
        refs = refs
            .child(small_button(t, "gen-ref-add".to_string(), "+ Reference", "Pick reference pictures among the pictures of the project.").on_press(|s: &mut State| s.gen_pick_refs()))
            .child(small_button(t, "gen-ref-disk".to_string(), "From disk...", "Pick reference pictures anywhere on this computer (PNG, JPEG, WebP or GIF). They are only read; a large one is made smaller in memory.").on_press_tx(|s: &mut State, tx| s.gen_ask_ref(tx)));
    }
    for (i, r) in job.refs.iter().enumerate() {
        refs = refs.child(row().key(format!("gen-ref:{}", i + 1)).role("listitem").label(r.name.clone()).help(format!("{} ({})", r.name, crate::stats::size(r.bytes))).h(48.0).border(2.0, t.line_dim).items_center()
            .child(el().size(58.0, 44.0).fill(t.paper).pixels_fit(r.thumb.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear))
            .child(el().key(format!("gen-ref-drop:{}", i + 1)).role("button").label(format!("Remove the reference {}", r.name)).focusable(true)
                .size(22.0, 44.0).center().hover_fill(t.selected).focus_ring(2.0, 0.0, t.focus)
                .child(text("x").font(t.body).color(t.muted))
                .on_press(move |s: &mut State| s.gen_drop_ref(i))));
    }
    // Where the references go is said as soon as there is one.
    let note = (!job.refs.is_empty()).then(|| {
        let most = crate::ai::MAX_PICTURES;
        let writer = if s.settings.ai_provider == crate::ai::Provider::ClaudeCode { "the prompt writer gets none".to_string() } else if job.refs.len() > most { format!("the first {most} go with Write prompt") } else { "they go with Write prompt".to_string() };
        let model = if job.via == crate::generate::Via::Leonardo { "all go to Leonardo with Send" } else { "OpenAI gets none with Send" };
        text(format!("References: {writer}, {model}.")).key("gen-refs-note").font(t.small).color(t.accent_hi).w_full().wrap_anywhere()
    });
    let mut shots = row().key("gen-shots").role("radiogroup").label("Kind of picture").w_full().gap(4.0).flex_wrap();
    for (i, (id, name, about)) in crate::generate::SHOTS.iter().enumerate() {
        let on = i == job.shot;
        shots = shots.child(el().key(format!("gen-shot:{id}")).role("radio").label(name.to_string()).help(format!("The writer is asked for {about}.")).focusable(true).checked(on)
            .h(27.0).px(6.0).center().border(2.0, t.line_dim).fill(if on { t.text } else { t.bar }).focus_ring(2.0, 2.0, t.focus)
            .child(text(name.to_string()).font(t.body).color(if on { t.bar } else { t.text }))
            .on_press(move |s: &mut State| s.gen_set(|j| j.shot = i)));
    }
    let provider = s.settings.ai_provider.label();
    let mut foot = row().w_full().gap(8.0).items_center();
    if taken > 0 {
        foot = foot.child(small_button(t, "gen-sources-put".to_string(), "Put text in", "Puts what the picked parts of the project say into the prompt, shortened, without AI. Undo takes it back.").on_press(|s: &mut State| s.put_sources()));
    }
    col().key("gen-writer").role("group").label("Prompt writer").w_full().padding(11.0).gap(8.0).border(2.0, t.line_dim)
        .child(row().w_full().gap(8.0).items_center()
            .child(text("WHAT TO SHOW").font(t.body).color(t.title))
            .child(el().grow(1.0).min_w(0.0).child(text(format!("prompt written by {provider}")).font(t.body).color(t.muted).truncate())))
        .child(sources)
        .child(refs)
        .children(note)
        .child(brief)
        .child(shots)
        .children(cast_row(s, t, job))
        .child(foot.child(spacer()).child(ai_button(t, "gen-write", "Write prompt", "Ask the AI provider of Settings to write a prompt for the picked model from the brief, what is picked from the project and the references. You see what is sent and confirm first; the reply only fills the prompt field.")
            .on_press(|s: &mut State| s.ask_prompt())))
}

/// The picker of what a picture takes from the project: the game's description, blocks, design
/// documents, tasks and text files, narrowed by words.
fn sources_dialog(s: &State, t: &Theme) -> El {
    use crate::app::Source;
    use crate::find::Ref;
    const SHOWN: usize = 80;
    let found = s.source_choices();
    let mut list = col().key("sources").role("listbox").label("Parts of the project").w_full().gap(2.0);
    let mut heading = String::new();
    for source in found.iter().take(SHOWN) {
        let Some((name, _)) = s.source_name(source) else { continue };
        let block = match source {
            Source::Item(Ref::Record(Kind::Block, id)) => s.blocks.iter().find(|b| b.id == *id),
            _ => None,
        };
        let group = match (source, block) {
            (Source::Game, _) => "OVERVIEW".to_string(),
            (_, Some(b)) if b.category.trim().is_empty() => "BLOCKS".to_string(),
            (_, Some(b)) => format!("BLOCKS: {}", b.category.trim().to_uppercase()),
            (Source::Item(Ref::Document(_)), _) => "DESIGN DOCUMENTS".to_string(),
            (Source::Item(Ref::File(_)), _) => "TEXT FILES".to_string(),
            _ => "TASKS".to_string(),
        };
        if group != heading {
            list = list.child(text(group.clone()).font(t.small).color(t.muted).pt(6.0));
            heading = group;
        }
        let on = s.gen_sources.contains(source);
        let card = block.and_then(|b| s.cards.iter().find(|c| c.id == b.id));
        let extra = match card {
            Some(card) if !card.refs.is_empty() => format!("card, {} pic", card.refs.len()),
            Some(_) => "card".to_string(),
            None => String::new(),
        };
        let pick = source.clone();
        list = list.child(row().key(format!("source:{name}")).role("option").label(name.clone()).focusable(true).checked(on)
            .w_full().h(29.0).px(8.0).gap(11.0).items_center().fill(if on { t.selected } else { t.panel }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(el().size(11.0, 11.0).border(2.0, if on { t.accent_hi } else { t.muted }).fill(if on { t.accent_hi } else { t.accent_hi.alpha(0.0) }))
            .child(text(name.clone()).font(t.body).color(t.text).w(0.0).grow(1.0).min_w(0.0).truncate())
            .child(text(extra).font(t.small).color(t.muted))
            .on_press(move |s: &mut State| s.toggle_source(&pick)));
    }
    if found.is_empty() {
        list = list.child(text("Nothing with a text goes by these words.").key("sources-none").font(t.body).color(t.muted).w_full().wrap_anywhere());
    }
    if found.len() > SHOWN {
        list = list.child(text(format!("{} more: type a word to narrow the list.", found.len() - SHOWN)).font(t.body).color(t.muted));
    }
    let search = boxed_input(t, &s.source_query, "source-search", "Narrow the list by words", "search by name, category or kind").autofocus()
        .on_edit(|s: &mut State| &mut s.source_query);
    let inner = col().w_full().padding(22.0).gap(11.0)
        .child(text("From the project").font(t.heading).color(t.title))
        .child(text("What you tick tells the picture what it is about. Nothing is sent from here: Write prompt shows the whole text before it goes.").font(t.body).color(t.muted).w_full().wrap_anywhere())
        .child(in_box(t, search).w_full())
        .child(col().key("sources-scroll").w_full().h((t.window.1 - 330.0).clamp(220.0, 528.0)).scroll(ScrollSpec { stick_bottom: false }).child(list.pr(16.0)).scroll_bar_styled(bars(t, false)))
        .child(row().w_full().pt(11.0).gap(11.0).items_center()
            .child(text(format!("{} picked", s.gen_sources.len())).key("sources-count").font(t.body).color(t.muted)).child(spacer())
            .child(button(t, "prompt-cancel", "Done", true, false).on_press(|s: &mut State| s.prompt_cancel())));
    let dialog = col().key("prompt").role("dialog").label("From the project").w(704.0).max_w(t.window.0 - 44.0)
        .modal(false, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

/// The cards the form uses, each a switch, and what happens with them.
fn cast_row(s: &State, t: &Theme, job: &crate::app::GenJob) -> Option<El> {
    let cast = s.gen_cast();
    if cast.is_empty() {
        return None;
    }
    let mut chips = row().key("gen-cards").role("list").label("Cards named").w_full().gap(8.0).items_center().flex_wrap()
        .child(text("Cards").font(t.body).color(t.muted));
    for (card, on) in &cast {
        let id = card.id.clone();
        let pictures = if card.refs.is_empty() { String::new() } else { format!(" · {} pic", card.refs.len()) };
        let help = if card.text.is_empty() { format!("The card {} has no description yet. Press to switch it {}.", card.name, if *on { "off" } else { "on" }) } else { format!("{} This goes to the prompt writer, and after the prompt on Send unless a written prompt has it. Press to switch the card {}.", card.line(), if *on { "off" } else { "on" }) };
        chips = chips.child(row().key(format!("gen-card:{}", card.name)).role("switch").label(format!("Card {}: {}", card.name, if *on { "on" } else { "off" })).help(help).focusable(true)
            .h(33.0).px(8.0).gap(8.0).items_center().max_w(260.0).border(2.0, if *on { t.accent_hi } else { t.line_dim }).hover_fill(t.selected).focus_ring(2.0, 2.0, t.focus)
            .child(el().size(11.0, 11.0).border(2.0, if *on { t.accent_hi } else { t.muted }).fill(if *on { t.accent_hi } else { t.accent_hi.alpha(0.0) }))
            .child(el().min_w(0.0).child(text(format!("{}{pictures}", card.name)).font(t.body).color(if *on { t.text } else { t.muted }).truncate()))
            .on_press(move |s: &mut State| s.gen_toggle_card(&id)));
    }
    let on: Vec<&crate::cards::Card> = cast.iter().filter(|(_, on)| *on).map(|(card, _)| *card).collect();
    let pictures: usize = on.iter().map(|c| c.refs.len()).sum();
    let note = if on.is_empty() {
        "No card is on: the names go as they are written.".to_string()
    } else {
        let words = "Described in the prompt for you.";
        match (pictures, job.via) {
            (0, _) => words.to_string(),
            (_, crate::generate::Via::Leonardo) => format!("{words} Up to {} of {pictures} card picture(s) go to Leonardo as references.", crate::leonardo::MAX_REFS),
            _ => format!("{words} Card pictures go only to Leonardo: they stay here."),
        }
    };
    Some(col().w_full().gap(4.0).child(chips).child(text(note).key("gen-cards-note").font(t.body).color(t.muted).w_full().wrap_anywhere()))
}

/// The Generate tab's side: what can be generated, and the files generated so far.
/// `name` in at most `room` characters: the start, `..` and the end, so a number or an
/// extension at the end stays in sight.
pub fn squeeze(name: &str, room: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= room || room < 8 {
        return name.to_string();
    }
    let tail = (room - 2) / 2;
    let head = room - 2 - tail;
    format!("{}..{}", chars[..head].iter().collect::<String>(), chars[chars.len() - tail..].iter().collect::<String>())
}

fn generate_list(s: &State, t: &Theme, scale: f32) -> El {
    use crate::generate::What;
    let kinds: [(What, &str, &str, &str, usize); 4] = [
        (What::Image, "image", "AI image", "OpenAI, Leonardo", 4),
        (What::Model, "model", "AI 3D", "Blender MCP", 2),
        (What::Sound, "sound", "AI sound", "ElevenLabs", 6),
        (What::Music, "music", "AI music", "ElevenLabs", 0),
    ];
    let mut starts = col().key("gen-kinds").role("radiogroup").label("What to generate").w_full().gap(8.0);
    for (what, id, name, about, tint) in kinds {
        let on = s.gen_job.as_ref().is_some_and(|j| j.what == what);
        let tint = t.tags[tint % t.tags.len()];
        starts = starts.child(row().key(format!("gen-start:{id}")).role("radio").label(format!("{name}. {about}")).checked(on).focusable(true)
            .help("Opens the form. Nothing is sent before Send, and the result is saved only if you keep it.")
            .w_full().h(46.0).gap(11.0).items_center().border(2.0, if on { t.accent_hi } else { t.line })
            .fill(if on { t.selected } else { t.bar }).hover_fill(t.selected).focus_ring(2.0, 2.0, t.focus)
            .child(el().w(8.0).h_full().fill(tint))
            .child(icon(icons::SPARK, (9.0, 9.0), 3.0, if on { t.accent_hi } else { tint }))
            .child(col().grow(1.0).min_w(0.0)
                .child(text(name).font(t.body).color(if on { t.title } else { t.text }))
                .child(text(about).font(t.body).color(t.muted).truncate()))
            .on_press(move |s: &mut State| s.ask_generate(what)));
    }
    let dir = crate::workspace::slashed(&s.gen_dir());
    let mut list = col().key("generated").role("list").label("Generated files").w_full().gap(4.0).pr(14.0);
    if s.generated.is_empty() {
        list = list.child(text(format!("Saved results appear here, in {dir}/.")).font(t.body).color(t.muted).w_full().wrap_anywhere());
    }
    // Files of one prompt stand under its words, said once; a row then says what differs:
    // the number, the format, the size and when it was saved.
    // (Departure Mono is 7 px wide at 11 px.)
    let letter = crate::ui::theme::snap_size(16.5, t.scale) * 7.0 / 11.0;
    let room = (((s.settings.tree_width as f32) - 116.0) / letter).floor().max(12.0) as usize;
    let open = s.asset.as_ref().filter(|_| s.media_view).map(|a| a.rel.clone());
    let mut series = String::new();
    for (at, item) in s.generated.iter().enumerate().take(s.generated_shown) {
        let rel = item.rel.clone();
        let (words, number) = crate::media::series(&item.name);
        if at == 0 || words != series {
            let count = s.generated.iter().filter(|i| crate::media::series(&i.name).0 == words).count();
            list = list.child(col().key(format!("generated-series:{words}")).role("heading").label(format!("{words}, {count} files")).w_full().pt(if at == 0 { 0.0 } else { 8.0 }).pb(2.0).gap(2.0)
                .border_sides([if at == 0 { 0.0 } else { 2.0 }, 0.0, 0.0, 0.0], t.line_dim)
                .child(text(words.clone()).font(t.body).color(t.title).w_full().wrap_anywhere().max_lines(2))
                .child(text(if count == 1 { "1 file".to_string() } else { format!("{count} files") }).font(t.small).color(t.muted)));
            series = words;
        }
        let on = open.as_deref() == Some(item.rel.as_path());
        let picture = match matches!(item.kind, crate::media::Kind::Image | crate::media::Kind::Model).then(|| s.thumb(&item.rel, scale)).flatten() {
            Some(image) => el().size(44.0, 44.0).fill(t.paper).pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear),
            None => el().size(44.0, 44.0).center().border(2.0, t.line_dim).child(text(item.kind.label().chars().take(3).collect::<String>().to_uppercase()).font(t.small).color(t.muted)),
        };
        let format = item.name.rsplit_once('.').map_or(String::new(), |(_, ext)| ext.to_uppercase());
        let what = format!("No. {} · {format} · {}", number.unwrap_or(1), crate::stats::size(item.bytes));
        let when = s.generated_when.get(at).cloned().unwrap_or_default();
        list = list.child(row().key(path_key("generated", &item.rel)).role("button").label(format!("{}, {}", item.name, item.kind.label())).help(item.name.clone()).focusable(true).checked(on)
            .w_full().h(52.0).px(4.0).gap(8.0).items_center().border(2.0, if on { t.accent_hi } else { t.panel })
            .fill(if on { t.selected } else { t.panel }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(picture)
            .child(col().grow(1.0).min_w(0.0).gap(2.0)
                .child(text(what).font(t.body).color(if on { t.title } else { t.text }).truncate())
                .child(text(when).font(t.body).color(t.muted).truncate()))
            .on_press_tx(move |s: &mut State, tx| s.open_media(&rel, tx)));
    }
    if s.generated.len() > s.generated_shown {
        list = list.child(row().w_full().pt(4.0).child(button(t, "generated-more", &format!("More ({} left)", s.generated.len() - s.generated_shown), false, false)
            .on_press(|s: &mut State| s.generated_shown += crate::app::MEDIA_PAGE)));
    }
    let inner = col().w_full().grow(1.0).min_h(0.0).padding(16.0).gap(11.0)
        .child(row().w_full().pb(8.0).border_sides([0.0, 0.0, 2.0, 0.0], t.line_dim).child(text("AI CONCEPTS").font(t.body).color(t.title)))
        .child(starts)
        .child(col().w_full().pt(11.0).pb(8.0).gap(4.0).border_sides([0.0, 0.0, 2.0, 0.0], t.line_dim)
            .child(row().w_full().gap(8.0).items_center()
                .child(el().grow(1.0).min_w(0.0).child(text("SAVED IN").font(t.body).color(t.title).truncate()))
                .child(small_button(t, "generated-folder".to_string(), "Folder...", "Pick the project folder new results are saved into").on_press(|s: &mut State| s.ask_gen_dir())))
            .child(text(squeeze(&format!("{dir}/"), room + 5)).key("generated-dir").font(t.body).color(t.muted).truncate()))
        .child(col().key("generated-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)));
    col().w(s.settings.tree_width as f32).h_full().child(t.frame(t.line, t.panel, inner))
}

/// The AI request dialog: what is sent and where, then the wait, then the reply to review.
fn ai_dialog(s: &State, t: &Theme) -> El {
    let Some(job) = &s.ai_job else { return el() };
    let line = |name: &str, value: String| row().w_full().gap(11.0).items_start()
        .child(el().w(121.0).child(text(name.to_string()).font(t.body).color(t.muted)))
        .child(col().grow(1.0).min_w(0.0).child(text(value).font(t.body).color(t.text).w_full().wrap_anywhere()));
    // Read-only: these fields have no edit handler.
    let boxed = |key: &str, label: &str, edit: &TextEdit| col().key(format!("{key}-scroll")).w_full().h(264.0).padding(11.0).fill(t.paper).border(2.0, t.ink)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(text_input(edit, t.body).key(key.to_string()).label(label.to_string()).color(t.ink).w_full().caret(t.accent_hi, t.focus.alpha(0.45)))
        .scroll_bar_styled(bars(t, true));
    let cancel = |label: &str| button(t, "prompt-cancel", label, false, false).on_press(|s: &mut State| s.prompt_cancel());
    let send = |label: &str| button(t, "ai-send", label, true, false).on_press(|s: &mut State| s.ai_send());
    let mut inner = col().w_full().padding(22.0).gap(11.0)
        .child(el().pb(11.0).child(text(job.ask.mode.title()).font(t.heading).color(t.title)))
        .child(line("Provider", job.ask.provider.label().to_string()))
        .child(line("Model", job.ask.model_label()))
        .child(line("Goes to", job.ask.destination()));
    inner = match &job.stage {
        AiStage::Confirm => inner
            .children(match job.ask.mode {
                Mode::Edit(picked @ (crate::ai::Edit::Russian | crate::ai::Edit::English)) | Mode::Devlog(picked) => Some(row().key("ai-languages").role("radiogroup").label("Language of the result").w_full().gap(8.0).items_center()
                    .child(el().w(113.0).child(text("Into").font(t.body).color(t.muted)))
                    .children([(crate::ai::Edit::Russian, "Russian"), (crate::ai::Edit::English, "English")].into_iter().map(|(into, label)| button(t, &format!("ai-language:{}", into.id()), label, into == picked, false)
                        .on_press(move |s: &mut State| s.ai_language(into))))),
                Mode::Generate(picked) => Some(row().key("ai-kinds").role("radiogroup").label("What to generate").w_full().gap(8.0).items_center()
                    .child(el().w(113.0).child(text("Generate").font(t.body).color(t.muted)))
                    .children(crate::ai::Gen::ALL.into_iter().map(|g| button(t, &format!("ai-kind:{}", g.label()), g.label(), g == picked, false)
                        .on_press(move |s: &mut State| s.ai_pick(g))))),
                _ => None,
            })
            .child(line("Sends", format!("{}: {} characters. Nothing has been sent yet.", job.subject, job.ask.text.chars().count())))
            .child(boxed("ai-preview", "The text that will be sent (read-only)", &job.preview))
            .child(row().w_full().pt(11.0).child(cancel("Cancel").autofocus()).child(spacer()).child(send("Send"))),
        AiStage::Waiting => inner
            .child(el().w_full().py(22.0).child(busy(s, t, "ai-waiting", crate::app::Busy::Ai, &format!("Sent to {}. Waiting for the reply.", job.ask.provider.label()), "The provider answers once, with the whole text, so there is no progress to show until then.", t.title)))
            .child(row().w_full().child(cancel("Cancel").autofocus())),
        AiStage::Failed(e) => inner
            .child(el().w_full().py(11.0).child(text(e.clone()).key("ai-error").font(t.body).color(t.accent).w_full().wrap_anywhere()))
            .child(row().w_full().child(cancel("Close").autofocus()).child(spacer()).child(send("Try again"))),
        AiStage::Done => {
            let (note, keep) = match job.ask.mode {
                Mode::Edit(_) => ("A proposal. It replaces the text that was sent, in the editor only: the file changes on Save, and Undo takes it back.", "Put into editor"),
                Mode::Format => ("AI text, source-only by instruction. Check it against the document before you rely on it.", "Save as file"),
                Mode::Suggest => ("AI suggestions, not design. Your blocks do not change.", "Save as file"),
                Mode::Revise => ("A proposal. Lines marked (AI) say something your text did not. It replaces the editor text; the block changes only on Save, and Undo takes it back.", "Put into editor"),
                Mode::Tasks => ("AI suggestions. Each line that starts with `-` becomes a task proposal in the Inbox; nothing is a task until you apply it there.", "Send to Inbox"),
                Mode::Lore => ("An AI check, not a verdict: it can miss contradictions and name ones that are not. Your blocks do not change.", "Save as file"),
                Mode::Devlog(_) => ("Written by AI from the commit messages. Check it before you publish it: a short message leaves it guessing.", "Save as file"),
                Mode::Duck => ("AI suggestions. Each line that starts with `-` becomes a task proposal in the Inbox; nothing is a task until you apply it there.", "Send to Inbox"),
                Mode::Chat => ("", "Close"),
                Mode::Prompt => ("A prompt written by AI. It only fills the prompt field of the form, where you can edit it; nothing is generated before you press Send there.", "Use as prompt"),
                Mode::Generate(_) => ("AI material, not design. It becomes a block proposal in the Inbox; nothing is a block until you apply it there, and your blocks do not change.", "Send to Inbox"),
            };
            inner
                .child(el().w_full().child(text(note).key("ai-note").font(t.body).color(t.accent).w_full().wrap_anywhere()))
                .child(boxed("ai-result", "The reply (read-only)", &job.result))
                .child(row().w_full().pt(11.0).child(cancel("Discard").autofocus()).child(spacer())
                    .child(button(t, "ai-keep", keep, true, false).on_press(|s: &mut State| s.ai_keep())))
        }
    };
    let dialog = col().key("prompt").role("dialog").label(job.ask.mode.title()).w(770.0).max_w(t.window.0 - 44.0)
        .modal(true, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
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
    // Skins: each chip carries its own colours, so the choice is seen before it is made.
    let mut skins = row().key("skins").role("radiogroup").label("Skin").focus_group().gap(8.0).flex_wrap();
    let custom = s.skin_is_custom();
    for skin in &crate::ui::theme::SKINS {
        let on = !custom && crate::ui::theme::skin(&s.settings.skin).id == skin.id;
        let look = Theme::new(t.scale, skin.id);
        let id = skin.id;
        skins = skins.child(row().key(format!("skin:{id}")).role("radio").label(skin.label).focusable(true).checked(on)
            .h(38.0).pl(6.0).pr(11.0).gap(8.0).items_center()
            .border(2.0, if on { t.focus } else { t.line_dim })
            .fill(look.panel)
            .focus_ring(2.0, 2.0, t.focus)
            .child(row().a11y_hidden()
                .child(el().size(11.0, 22.0).fill(look.paper))
                .child(el().size(11.0, 22.0).fill(look.accent_hi))
                .child(el().size(11.0, 22.0).fill(look.title))
                .child(el().size(11.0, 22.0).fill(look.line)))
            .child(text(skin.label).font(t.body).color(look.text))
            .on_press(move |s: &mut State| s.set_skin(id)));
    }
    // The one skin the user makes: its chip shows its colours once it exists.
    {
        let look = Theme::of(t.scale, crate::ui::theme::CUSTOM, &s.palette_live());
        let made = crate::ui::theme::parse_palette(&s.settings.skin_custom).is_some();
        let mut chip = row().key("skin:custom").role("radio").label("Custom: your own colours").focusable(true).checked(custom)
            .help("Your own skin. The first press copies the skin in use; then every colour can be changed.")
            .h(38.0).pl(6.0).pr(11.0).gap(8.0).items_center()
            .border(2.0, if custom { t.focus } else { t.line_dim })
            .fill(if made { look.panel } else { t.bar })
            .focus_ring(2.0, 2.0, t.focus);
        if made {
            chip = chip.child(row().a11y_hidden()
                .child(el().size(11.0, 22.0).fill(look.paper))
                .child(el().size(11.0, 22.0).fill(look.accent_hi))
                .child(el().size(11.0, 22.0).fill(look.title))
                .child(el().size(11.0, 22.0).fill(look.line)));
        }
        skins = skins.child(chip.child(text("Custom").font(t.body).color(if made { look.text } else { t.muted }))
            .on_press(|s: &mut State| s.set_skin(crate::ui::theme::CUSTOM)));
    }
    // The palette of the user's skin: a field per colour. A valid colour shows at once.
    let palette = (custom && s.palette_edits.len() == 22).then(|| {
        let live = s.palette_live();
        let colors = crate::ui::theme::parse_palette(&live);
        let mut cells = row().key("palette").role("group").label("Colours of your skin").w_full().gap(8.0).flex_wrap();
        for (i, name) in crate::ui::theme::NAMES.iter().enumerate() {
            let typed = crate::ui::theme::valid_hex(&s.palette_edits[i].text);
            let swatch = match typed.as_deref().and_then(rune::color::hex) {
                Some(color) => el().size(22.0, 22.0).fill(color).border(2.0, t.line),
                None => el().size(22.0, 22.0).center().border(2.0, t.accent_hi).child(text("?").font(t.small).color(t.accent_hi)),
            };
            cells = cells.child(row().w(286.0).gap(6.0).items_center()
                .child(swatch.a11y_hidden())
                .child(el().w(132.0).child(text(*name).font(t.body).color(t.text).truncate()))
                .child(el().w(110.0).child(in_box(t, boxed_input(t, &s.palette_edits[i], &format!("palette:{i}"), &format!("{name}, as #RRGGBB"), "#RRGGBB")
                    .on_edit(move |s: &mut State| &mut s.palette_edits[i])
                    .on_submit(|s: &mut State, _| s.palette_keep())).w_full())));
        }
        let mut copies = row().key("palette-copies").w_full().gap(6.0).items_center().flex_wrap().child(text("Start again from").font(t.body).color(t.muted));
        for skin in &crate::ui::theme::SKINS {
            let (id, armed) = (skin.id, s.palette_armed == Some(skin.id));
            let label = if armed { format!("Press again: replace with {}", skin.label) } else { skin.label.to_string() };
            copies = copies.child(small_button(t, format!("palette-copy:{id}"), &label, &format!("Replace your colours with those of {}. Takes two presses.", skin.label))
                .on_press(move |s: &mut State| s.palette_copy(id)));
        }
        let weak = colors.as_ref().map(|c| crate::ui::theme::issues(&c.each_ref().map(String::as_str))).unwrap_or_default();
        let mut body = col().key("palette-card").w_full().gap(11.0)
            .child(text("Your skin: type a colour as #RRGGBB. A valid colour shows at once; Return, another skin or closing Settings keeps it.").font(t.body).color(t.muted).w_full().wrap_anywhere())
            .child(cells)
            .child(copies);
        if !weak.is_empty() {
            let more = if weak.len() > 4 { format!(" and {} more", weak.len() - 4) } else { String::new() };
            body = body.child(text(format!("Hard to read: {}{more}.", weak.iter().take(4).cloned().collect::<Vec<_>>().join("; "))).key("palette-weak").font(t.body).color(t.accent_hi).w_full().wrap_anywhere());
        }
        body
    });
    // One section at a time, in one column: the sections stand on tabs above it.
    let page = s.settings_page;
    let mut strip = row().key("settings-pages").role("tablist").label("Sections of the settings").focus_group().w_full().flex_wrap()
        .border_sides([0.0, 0.0, 2.0, 0.0], t.line);
    for p in SettingsPage::ALL {
        let on = p == page;
        strip = strip.child(row().key(format!("settings-page:{}", p.id())).role("tab").label(p.title().0).checked(on).focusable(true)
            .h(44.0).px(16.0).items_center().border_sides([0.0, 0.0, if on { 4.0 } else { 2.0 }, 0.0], if on { t.accent_hi } else { t.line })
            .fill(if on { t.selected } else { t.panel }).hover_fill(t.selected).focus_ring(2.0, -4.0, t.focus)
            .child(text(p.title().0).font(t.body).color(if on { t.title } else { t.muted }))
            .on_press(move |s: &mut State| s.settings_page = p));
    }
    let content = match page {
        SettingsPage::Appearance => {
            let mut look = col().w_full().child(setting(t, "Skin", "Only the colours change. Custom is your own, made from the skin in use.", skins));
            if let Some(palette) = palette {
                look = look.child(el().w_full().py(16.0).border_sides([0.0, 0.0, 2.0, 0.0], t.line_dim).child(palette));
            }
            look.child(setting(t, "Font smoothing", "Off keeps the pixel letters sharp.", row().child(modes)))
                .child(setting(t, "Project tree width", "Drag the grip beside the tree to change it.",
                    text(format!("{} pt ({} to {})", s.settings.tree_width, TREE_WIDTH.min, TREE_WIDTH.max)).font(t.body).color(t.title)))
        }
        SettingsPage::Editor => col().w_full()
            .child(setting(t, "Text wrap", "Off lets long lines run on, and the editor scrolls sideways.", row().child(wrap_toggle(s, t, false))))
            .child(setting(t, "Heading 1 size", "Lines that start with #.", stepper(t, "h1", "Heading 1 size", s.settings.h1_steps, H1_STEPS, 1)))
            .child(setting(t, "Heading 2 size", "Lines that start with ##.", stepper(t, "h2", "Heading 2 size", s.settings.h2_steps, H2_STEPS, 2))),
        SettingsPage::Ai => ai_settings(s, t),
        SettingsPage::Generation => generation_settings(s, t),
        SettingsPage::Mcp => mcp_settings(s, t),
        SettingsPage::Updates => update_settings(s, t),
    };
    // The dialog keeps one size whatever the section holds; a long one scrolls.
    // In a narrow window the tabs take two lines and so do the words under them.
    let head = if t.window.0 < 1100.0 { 396.0 } else { 330.0 };
    let room = (t.window.1 - head).clamp(176.0, 660.0);
    let inner = col().w_full().padding(22.0).gap(16.0)
        .child(row().w_full().gap(16.0).items_end()
            .child(text("Settings").font(t.heading).color(t.title))
            .child(spacer())
            .child(text(format!("CedarHub {}", crate::VERSION)).key("settings-version").font(t.body).color(t.muted)))
        .child(strip)
        .child(text(page.title().1).key("settings-about").font(t.body).color(t.muted).w_full().wrap_anywhere())
        .child(col().key("settings-scroll").w_full().h(room).scroll(ScrollSpec { stick_bottom: false })
            .child(col().key(format!("settings-{}", page.id())).role("group").label(page.title().0).w_full().pr(22.0).child(content))
            .scroll_bar_styled(bars(t, false)))
        .child(row().w_full().child(spacer())
            .child(button(t, "settings-close", "Close", true, false).autofocus().on_press(|s: &mut State| s.close_settings())));
    let dialog = col().key("settings-dialog").role("dialog").label("Settings").w(1320.0).max_w(t.window.0 - 44.0)
        .modal(true, |s: &mut State| s.close_settings())
        .child(t.frame_fit(t.line, t.panel, inner));
    el().key("settings-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

/// Settings: the version, looking for newer ones, and the repository they come from.
fn update_settings(s: &State, t: &Theme) -> El {
    let repo = match &s.update_repo {
        Ok(repo) => text(repo.display().to_string()).key("update-repo").font(t.body).color(t.text),
        Err(e) => text(e.clone()).key("update-repo-missing").font(t.body).color(t.accent_hi),
    };
    col().w_full()
        .child(setting(t, "Installed", "The version and the commit of this build.", text(format!("CedarHub {}", crate::VERSION)).font(t.body).color(t.title)))
        .child(setting(t, "Updates", "Looking only counts new commits. Installing asks first.", update_row(s, t)))
        .child(setting(t, "Repository", "Updates are built from this folder. When it is moved, CedarHub looks for it in the usual places; if it is somewhere else, choose it here.",
            col().w_full().gap(8.0).child(repo.w_full().wrap_anywhere())
                .child(row().child(button(t, "update-repo-choose", "Choose repository...", false, false).on_press_tx(|s: &mut State, tx| s.ask_update_repo(tx))))))
}

/// Settings: looking for new commits and updating the installed app.
fn update_row(s: &State, t: &Theme) -> El {
    use crate::app::{Busy, UpdateState};
    let installed = s.update_dest.is_some();
    let mut line = row().key("update-row").w_full().gap(11.0).items_center().flex_wrap();
    let say = |words: String, color: Color| el().grow(1.0).min_w(220.0).child(text(words).key("update-state").font(t.body).color(color).w_full().wrap_anywhere());
    let check = || button(t, "update-check", "Check for updates", false, false)
        .help("Fetches the commits of the repository named below and counts the new ones. Nothing is built or installed.")
        .on_press(|s: &mut State| s.check_update());
    line = match &s.update {
        UpdateState::Idle => line.child(say("Not looked for yet.".to_string(), t.muted)).child(check()),
        UpdateState::Checking => line.child(el().grow(1.0).min_w(220.0).child(busy(s, t, "update-busy", Busy::Update, "Looking for new commits.", "", t.title))),
        UpdateState::UpToDate => line.child(say("This is the newest build.".to_string(), t.muted)).child(check()),
        UpdateState::Found(found) => {
            let more = if found.behind as usize > found.subjects.len() { " ..." } else { "" };
            let line = line.child(say(format!("{} new commit(s): {}{more}", found.behind, found.subjects.join("; ")), t.text)).child(check());
            if installed {
                line.child(button(t, "update-install", "Update...", true, false).help("Asks first, then takes the new commits, builds and replaces the installed app.").on_press(|s: &mut State| s.ask_update()))
            } else {
                line
            }
        }
        UpdateState::Installing => line.child(el().grow(1.0).min_w(220.0).child(busy(s, t, "update-busy", Busy::Update, "Taking the new commits, building and installing. A release build takes a few minutes.", "", t.title))),
        UpdateState::Installed(lines) => line.child(say(format!("Updated. Quit CedarHub and open it again to use the new build (MCP clients too). {lines}"), t.accent_hi)),
        UpdateState::Failed(e) => line.child(say(e.clone(), t.accent)).child(check()),
    };
    if !installed && !matches!(s.update, UpdateState::Checking) {
        line = line.child(el().w_full().child(text("This CedarHub runs from the repository, not as an installed app, so there is nothing to replace: take new commits with git pull.").key("update-not-installed").font(t.body).color(t.muted).w_full().wrap_anywhere()));
    } else if installed {
        let on = s.settings.update_check;
        line = line.child(el().key("update-auto").role("button").label("Look for updates when CedarHub starts").focusable(true).checked(on)
            .h(33.0).px(8.0).center().border(2.0, t.line_dim).fill(if on { t.selected } else { t.bar }).hover_fill(t.selected).focus_ring(2.0, 2.0, t.focus)
            .child(text(if on { "At start: on" } else { "At start: off" }).font(t.body).color(t.text))
            .on_press(|s: &mut State| s.toggle_update_check()));
    }
    line
}

/// The Unity editor dialog: connect, pick a tool, write its arguments, confirm, read the answer.
fn unity_dialog(s: &State, t: &Theme) -> El {
    use crate::app::UnityStage;
    let Some(job) = &s.unity_editor else { return el() };
    let close = || button(t, "prompt-cancel", "Close", false, false).on_press(|s: &mut State| s.prompt_cancel());
    let picked = job.picked.and_then(|at| job.tools.get(at));
    let mut inner = col().w_full().padding(22.0).gap(16.0)
        .child(text("Unity editor").font(t.heading).color(t.title))
        .child(text("CedarHub starts the Unity MCP relay, which talks to the Unity editor open on this project. The tools are the editor's own. A tool runs only after you confirm it, and what it does is done in Unity: undo it there.").font(t.body).color(t.muted).w_full().wrap_anywhere());
    let boxed = |key: &str, label: &str, edit: &rune::TextEdit, h: f32, editable: bool| {
        let field = text_input(edit, t.body).key(key.to_string()).label(label.to_string()).color(t.ink).w_full().caret(t.accent_hi, t.focus.alpha(0.45));
        let field = if editable { field.on_edit(|s: &mut State| { let job = s.unity_editor.as_mut().expect("the dialog is open"); job.error = None; &mut job.arguments }) } else { field.read_only(true) };
        col().key(format!("{key}-scroll")).w_full().h(h).padding(11.0).fill(t.paper).border(2.0, t.ink)
            .scroll(ScrollSpec { stick_bottom: false }).child(field).scroll_bar_styled(bars(t, true))
    };
    match &job.stage {
        UnityStage::Idle | UnityStage::Listing => {
            let waiting = job.stage == UnityStage::Listing;
            inner = inner
                .child(text(if waiting { "Asking the editor for its tools..." } else { "Nothing is started yet. Unity must be open on this project with its MCP server on; the first time, Unity asks you to approve CedarHub." })
                    .key("unity-note").font(t.body).color(t.text).w_full().wrap_anywhere())
                .child(row().w_full().gap(16.0).child(close()).child(spacer())
                    .child(button(t, "unity-connect", "Connect", true, false).disabled(waiting).opacity(if waiting { 0.45 } else { 1.0 }).autofocus().on_press(|s: &mut State| s.unity_connect())));
        }
        UnityStage::Failed(e) => {
            inner = inner
                .child(text(e.clone()).key("unity-error").role("alert").font(t.body).color(t.accent_hi).w_full().wrap_anywhere())
                .child(row().w_full().gap(16.0).child(close()).child(spacer())
                    .children((!job.tools.is_empty()).then(|| button(t, "unity-back", "Back to the tools", false, false).on_press(|s: &mut State| s.unity_back())))
                    .child(button(t, "unity-connect", "Connect again", true, false).on_press(|s: &mut State| s.unity_connect())));
        }
        UnityStage::Ready => {
            let mut list = col().w_full().gap(2.0).role("listbox").label("Tools of the Unity editor").focus_group();
            for (i, tool) in job.tools.iter().enumerate() {
                let on = job.picked == Some(i);
                list = list.child(row().key(format!("unity-tool:{}", tool.name)).role("option").label(tool.name.clone()).checked(on).focusable(true)
                    .w_full().h(27.0).px(8.0).gap(8.0).items_center().fill(if on { t.selected } else { t.panel }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
                    .child(el().grow(1.0).min_w(0.0).child(text(tool.name.clone()).font(t.body).color(if on { t.text } else { t.muted }).truncate()))
                    .children(tool.read_only.then(|| tag(t, "reads", t.title)))
                    .on_press(move |s: &mut State| s.unity_pick(i)));
            }
            let mut detail = col().grow(1.0).min_w(0.0).gap(11.0);
            match picked {
                Some(tool) => {
                    let about: String = tool.description.chars().take(600).collect();
                    let optional = crate::unity::optional_arguments(&tool.schema);
                    detail = detail
                        .child(text(tool.name.clone()).key("unity-picked").font(t.body).color(t.title).truncate())
                        .child(col().w_full().max_h(110.0).scroll(ScrollSpec { stick_bottom: false })
                            .child(text(if about.is_empty() { "The editor gives no description.".to_string() } else { about }).font(t.body).color(t.text).w_full().wrap_anywhere()).scroll_bar_styled(bars(t, false)))
                        .child(text("Arguments (JSON)").font(t.body).color(t.muted))
                        .child(boxed("unity-arguments", "Arguments as JSON", &job.arguments, 154.0, true))
                        .children((!optional.is_empty()).then(|| text(format!("Also takes: {}", optional.join(", "))).font(t.body).color(t.muted).w_full().wrap_anywhere()));
                }
                None => detail = detail.child(text("Pick a tool on the left.").font(t.body).color(t.muted)),
            }
            if let Some(e) = &job.error {
                detail = detail.child(text(e.clone()).key("unity-error").role("alert").font(t.body).color(t.accent_hi).w_full().wrap_anywhere());
            }
            inner = inner
                .child(row().w_full().gap(22.0).items_start()
                    .child(col().key("unity-tools").w(330.0).h(396.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)))
                    .child(detail))
                .child(row().w_full().gap(16.0).child(close())
                    .child(button(t, "unity-connect", "Refresh tools", false, false).on_press(|s: &mut State| s.unity_connect()))
                    .child(spacer())
                    .child(button(t, "unity-ask-run", "Run...", true, false).disabled(picked.is_none()).opacity(if picked.is_some() { 1.0 } else { 0.45 })
                        .help("Shows what would run. Nothing runs before the next press.").on_press(|s: &mut State| s.unity_ask_run())));
        }
        UnityStage::Confirm | UnityStage::Running => {
            let waiting = job.stage == UnityStage::Running;
            let name = picked.map(|tool| tool.name.clone()).unwrap_or_default();
            let reads = picked.is_some_and(|tool| tool.read_only);
            inner = inner
                .child(text(if waiting { format!("Running {name} in Unity...") } else { format!("Run {name} in the Unity editor with these arguments?") }).key("unity-confirm").font(t.body).color(t.text).w_full().wrap_anywhere())
                .child(boxed("unity-arguments-shown", "The arguments that are sent", &job.arguments, 198.0, false))
                .child(text(if reads { "The editor says this tool only reads. That is its own word." } else { "This tool can change the project open in Unity. CedarHub cannot undo it: use Undo in Unity or your version control." })
                    .key("unity-warning").font(t.body).color(if reads { t.muted } else { t.accent }).w_full().wrap_anywhere())
                .child(row().w_full().gap(16.0)
                    .child(if waiting { close() } else { button(t, "unity-back", "Back", false, false).autofocus().on_press(|s: &mut State| s.unity_back()) })
                    .child(spacer())
                    .child(button(t, "unity-run", "Run in Unity", true, false).disabled(waiting).opacity(if waiting { 0.45 } else { 1.0 }).on_press(|s: &mut State| s.unity_run())));
        }
        UnityStage::Done => {
            inner = inner
                .child(text(format!("{} answered:", picked.map(|tool| tool.name.as_str()).unwrap_or("The tool"))).font(t.body).color(t.text))
                .child(boxed("unity-result", "The answer (read-only)", &job.result, 330.0, false))
                .child(row().w_full().gap(16.0).child(close()).child(spacer())
                    .child(button(t, "unity-back", "Back to the tools", true, false).autofocus().on_press(|s: &mut State| s.unity_back())));
        }
    }
    let dialog = col().key("prompt").role("dialog").label("Unity editor").w(1100.0).max_w(t.window.0 - 44.0)
        .modal(true, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

/// The block presets dialog: the presets on the left, the blocks of the shown one on the right.
fn presets_dialog(s: &State, t: &Theme) -> El {
    let mut list = col().w(264.0).gap(4.0).role("listbox").label("Presets").focus_group();
    for (i, p) in s.presets.iter().enumerate() {
        let on = i == s.preset_at;
        list = list.child(row().key(format!("preset:{}", p.name)).role("option").label(format!("{}, {} blocks", p.name, p.blocks.len())).checked(on).focusable(true)
            .w_full().h(33.0).px(8.0).gap(8.0).items_center().fill(if on { t.selected } else { t.panel }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(el().grow(1.0).min_w(0.0).child(text(p.name.clone()).font(t.body).color(if on { t.text } else { t.muted }).truncate()))
            .children(p.user.then(|| tag(t, "mine", t.title)))
            .child(text(p.blocks.len().to_string()).font(t.body).color(t.muted))
            .on_press(move |s: &mut State| s.pick_preset(i)));
    }
    let shown = s.presets.get(s.preset_at);
    let new = shown.map_or(0, |p| p.blocks.iter().filter(|b| !s.has_block_titled(&b.title)).count());
    let mut blocks = col().w_full().gap(0.0);
    for b in shown.into_iter().flat_map(|p| &p.blocks) {
        let here = s.has_block_titled(&b.title);
        blocks = blocks.child(row().w_full().h(27.0).gap(11.0).items_center()
            .child(el().w(132.0).child(text(b.category.clone()).font(t.body).color(t.ink_muted).truncate()))
            .child(el().grow(1.0).min_w(0.0).child(text(b.title.clone()).font(t.body).color(if here { t.ink_muted } else { t.ink }).truncate()))
            .children(here.then(|| text("here already").font(t.body).color(t.ink_muted))));
    }
    let preview = col().grow(1.0).min_w(0.0).gap(11.0)
        .child(text(shown.map(|p| p.about.clone()).unwrap_or_default()).key("preset-about").font(t.body).color(t.text).w_full().wrap_anywhere())
        .child(col().key("preset-blocks").w_full().h(330.0).padding(11.0).fill(t.paper).border(2.0, t.ink)
            .scroll(ScrollSpec { stick_bottom: false }).child(blocks).scroll_bar_styled(bars(t, true)));
    let field = boxed_input(t, &s.preset_name, "preset-name", "Preset name", "its name")
        .on_edit(|s: &mut State| { s.preset_error = None; &mut s.preset_name })
        .on_submit(|s: &mut State, _| s.preset_save());
    let can_save = !s.blocks.is_empty();
    let mut inner = col().w_full().padding(22.0).gap(16.0)
        .child(text("Block presets").font(t.heading).color(t.title))
        .child(text("A preset is a set of prepared, empty blocks for the parts of a game. Adding one creates only the blocks this project does not have yet, each with headings to fill in.").font(t.body).color(t.muted).w_full().wrap_anywhere())
        .child(row().w_full().gap(22.0).items_start()
            .child(col().key("preset-list").w(280.0).h(374.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)))
            .child(preview))
        .child(row().w_full().gap(11.0).items_center()
            .child(text("Save this project's blocks as a preset").font(t.body).color(if can_save { t.text } else { t.muted }))
            .child(in_box(t, field).grow(1.0))
            .child(button(t, "preset-save", "Save preset", false, false).disabled(!can_save).opacity(if can_save { 1.0 } else { 0.45 })
                .help("Keeps the titles, categories and headings of the blocks, not their texts").on_press(|s: &mut State| s.preset_save())));
    if let Some(e) = &s.preset_error {
        inner = inner.child(text(e.clone()).key("preset-error").role("alert").font(t.body).color(t.accent_hi).w_full().wrap_anywhere());
    }
    let mut buttons = row().w_full().gap(16.0)
        .child(button(t, "prompt-cancel", "Close", false, false).on_press(|s: &mut State| s.prompt_cancel()));
    if shown.is_some_and(|p| p.user) {
        buttons = buttons.child(button(t, "preset-delete", if s.preset_delete_armed { "Really delete?" } else { "Delete preset" }, false, false)
            .help("Deletes this preset of yours. Blocks already added stay.").on_press(|s: &mut State| s.preset_delete()));
    }
    let label = if new == 0 { "Nothing to add".to_string() } else { format!("Add {new} blocks") };
    inner = inner.child(buttons.child(spacer())
        .child(button(t, "preset-add", &label, true, false).disabled(new == 0).opacity(if new == 0 { 0.45 } else { 1.0 }).on_press(|s: &mut State| s.preset_apply())));
    let dialog = col().key("prompt").role("dialog").label("Block presets").w(990.0).max_w(t.window.0 - 44.0)
        .modal(true, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

/// The new project wizard: name and place, the game in a few words, the first blocks, a check.
fn wizard_dialog(s: &State, t: &Theme) -> El {
    use crate::app::Wizard;
    let Some(w) = &s.wizard else { return el() };
    let mut steps = row().key("wizard-steps").role("list").label("Steps").w_full().gap(8.0);
    for (i, name) in Wizard::STEPS.iter().enumerate() {
        let (on, past) = (i == w.step, i < w.step);
        steps = steps.child(col().grow(1.0).w(0.0).min_w(0.0).gap(6.0).label(format!("Step {} of {}: {name}{}", i + 1, Wizard::STEPS.len(), if on { ", current" } else { "" }))
            .child(el().w_full().h(6.0).fill(if on { t.accent_hi } else if past { t.title } else { t.line_dim }))
            .child(text(format!("{}. {name}", i + 1)).font(t.body).color(if on { t.title } else { t.muted }).truncate()));
    }
    let words = |line: &str| text(line.to_string()).font(t.body).color(t.muted).w_full().wrap_anywhere();
    let name = w.name.text.trim().to_string();
    let target = w.target();
    let page = match w.step {
        0 => {
            let field = boxed_input(t, &w.name, "wizard-name", "Project name", "the name of the game or its working title")
                .on_edit(|s: &mut State| {
                    let w = s.wizard.as_mut().expect("the wizard is open");
                    w.error = None;
                    &mut w.name
                })
                .on_submit(|s: &mut State, _| s.wizard_step(true)).autofocus();
            col().w_full().gap(11.0)
                .child(text("Name").font(t.body).color(t.text))
                .child(in_box(t, field).w_full())
                .child(text("Place").font(t.body).color(t.text).pt(11.0))
                .child(row().w_full().gap(11.0).items_center()
                    .child(el().grow(1.0).min_w(0.0).px(8.0).py(8.0).border(2.0, t.line_dim).child(text(w.parent.display().to_string()).key("wizard-place").font(t.body).color(t.text).w_full().wrap_anywhere()))
                    .child(button(t, "wizard-browse", "Browse...", false, false).on_press_tx(|s: &mut State, tx| s.wizard_ask_place(tx))))
                .child(words("CedarHub makes a new folder with this name there. An existing folder is never used or changed."))
        }
        1 => {
            let mut page = col().w_full().gap(11.0).child(words("Everything here is optional and can be changed later in Overview."));
            for (at, field) in Wizard::FIELDS.iter().enumerate() {
                let (id, label, hint) = crate::game::FIELDS[*field];
                let edit = boxed_input(t, &w.fields[at], &format!("wizard-field:{id}"), label, hint)
                    .on_edit(move |s: &mut State| &mut s.wizard.as_mut().expect("the wizard is open").fields[at]);
                page = page.child(row().w_full().gap(11.0).items_center()
                    .child(el().w(110.0).child(text(label).font(t.body).color(t.text)))
                    .child(in_box(t, edit).grow(1.0)));
            }
            page
        }
        2 => {
            let mut list = row().key("wizard-presets").role("radiogroup").label("Block preset").w_full().gap(8.0).flex_wrap();
            let chip = |key: String, name: String, about: String, on: bool| {
                let b = el().key(key).role("radio").label(name.clone()).checked(on).focusable(true).help(about)
                    .h(33.0).px(11.0).center().border(2.0, if on { t.accent } else { t.line_dim }).focus_ring(2.0, 2.0, t.focus)
                    .child(text(name).font(t.body).color(if on { t.paper } else { t.text }));
                if on { b.fill(t.accent) } else { b.fill(t.bar).hover_fill(t.selected) }
            };
            list = list.child(chip("wizard-preset:none".to_string(), "None".to_string(), "Start without blocks".to_string(), w.preset.is_none())
                .on_press(|s: &mut State| if let Some(w) = s.wizard.as_mut() { w.preset = None }));
            for (i, p) in s.presets.iter().enumerate() {
                list = list.child(chip(format!("wizard-preset:{}", p.name), format!("{} ({})", p.name, p.blocks.len()), p.about.clone(), w.preset == Some(i))
                    .on_press(move |s: &mut State| if let Some(w) = s.wizard.as_mut() { w.preset = Some(i) }));
            }
            let picked = w.preset.and_then(|i| s.presets.get(i));
            let note = picked.map_or("The project starts with no design blocks. A preset can be added later in Blocks.".to_string(), |p| {
                let titles: Vec<&str> = p.blocks.iter().map(|b| b.title.as_str()).collect();
                format!("{} {}", p.about, titles.join(", "))
            });
            col().w_full().gap(16.0)
                .child(words("A preset is a set of empty design blocks with headings to fill in."))
                .child(list)
                .child(text(note).key("wizard-preset-note").font(t.body).color(t.text).w_full().wrap_anywhere())
        }
        _ => {
            let line = |label: &str, value: String| row().w_full().gap(11.0).items_start()
                .child(el().w(110.0).child(text(label.to_string()).font(t.body).color(t.muted)))
                .child(col().grow(1.0).min_w(0.0).child(text(value).font(t.body).color(t.text).w_full().wrap_anywhere()));
            let mut page = col().w_full().gap(11.0)
                .child(line("New folder", target.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|_| name.clone())))
                .child(line("Inside it", crate::workspace::REQUIRED_DIRS.join(", ")));
            for (at, field) in Wizard::FIELDS.iter().enumerate() {
                let value = w.fields[at].text.trim();
                if !value.is_empty() {
                    page = page.child(line(crate::game::FIELDS[*field].1, value.to_string()));
                }
            }
            page.child(line("Blocks", w.preset.and_then(|i| s.presets.get(i)).map_or("none".to_string(), |p| format!("{} ({} blocks)", p.name, p.blocks.len()))))
                .child(words("Create writes this and opens the project. The project open now stays as it is on disk."))
        }
    };
    let last = w.step + 1 == Wizard::STEPS.len();
    let mut inner = col().w_full().padding(22.0).gap(16.0)
        .child(text("New project").font(t.heading).color(t.title))
        .child(steps)
        .child(col().key("wizard-page").w_full().h(286.0).scroll(ScrollSpec { stick_bottom: false }).child(page.pr(14.0)).scroll_bar_styled(bars(t, false)));
    if let Some(e) = &w.error {
        inner = inner.child(text(e.clone()).key("wizard-error").role("alert").font(t.body).color(t.accent_hi).w_full().wrap_anywhere());
    }
    let inner = inner.child(row().w_full().gap(16.0)
        .child(button(t, "prompt-cancel", "Cancel", false, false).on_press(|s: &mut State| s.prompt_cancel()))
        .child(spacer())
        .children((w.step > 0).then(|| button(t, "wizard-back", "Back", false, false).on_press(|s: &mut State| s.wizard_step(false))))
        .child(button(t, "wizard-next", if last { "Create project" } else { "Next" }, true, false).on_press(|s: &mut State| s.wizard_step(true))));
    let dialog = col().key("prompt").role("dialog").label("New project").w(880.0).max_w(t.window.0 - 44.0)
        .modal(false, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

// ── Tasks and design blocks ─────────────────────────────────────────────────────────────────

/// A text field of the open record of `kind`: 0 title, 1 body, 2 due date or category.
fn draft_field(s: &mut State, kind: Kind, which: usize) -> &mut TextEdit {
    // The scratch field stands in when no record is open, so the borrow is taken in two steps.
    if s.draft(kind).is_none() {
        return &mut s.scratch;
    }
    let draft = s.draft_slot(kind).as_mut().expect("checked above");
    match which {
        0 => &mut draft.title,
        1 => &mut draft.body,
        _ => &mut draft.extra,
    }
}

/// A one-line text field in a box, on paper or on a panel.
fn boxed_input(t: &Theme, edit: &TextEdit, key: &str, label: &str, hint: &str) -> El {
    text_input(edit, t.body).key(key.to_string()).label(label.to_string()).color(t.ink).placeholder(hint.to_string(), t.ink_muted)
        .single_line().w_full().caret(t.accent_hi, t.focus.alpha(0.45))
}

fn in_box(t: &Theme, field: El) -> El {
    el().px(8.0).py(5.0).min_w(0.0).fill(t.paper_inset).border(2.0, t.ink_muted).child(field)
}

/// A small tag: a status or a kind letter.
fn tag(t: &Theme, label: &str, color: Color) -> El {
    el().px(4.0).py(3.0).border(2.0, color).child(text(label.to_uppercase()).font(t.small).color(color))
}

/// A tag of a task: its name on the tag's colour.
fn tag_chip(t: &Theme, name: &str, color: i64) -> El {
    el().h(22.0).px(6.0).center().fill(t.tags[color.rem_euclid(t.tags.len() as i64) as usize])
        .child(text(name.to_string()).font(t.small).color(t.paper))
}

/// The task board: one column per status, a card per task. A card opens its task; its arrows
/// move it to the next column.
fn board(s: &State, t: &Theme) -> El {
    let last = store::TASK_STATUSES.len() - 1;
    let mut columns = row().key("board").w_full().grow(1.0).min_h(0.0).padding(16.0).gap(11.0);
    for (i, (status, name)) in store::TASK_STATUSES.into_iter().enumerate() {
        let tasks: Vec<_> = s.board_tasks().filter(|x| x.status == status).collect();
        let mut cards = col().w_full().gap(8.0).padding(8.0);
        // While a card is held over another column, its ghost stands where it would land:
        // the columns are ordered by priority, then by age.
        let moved = s.dragging.as_deref().and_then(|id| s.tasks.iter().find(|x| x.id == id)).filter(|x| s.drop_status == Some(status) && x.status != status);
        let landing = |task: &store::Task| col().key("card-landing").a11y_hidden().w_full().padding(8.0).gap(6.0).opacity(0.55)
            .fill(t.paper_inset).border(2.0, t.accent_hi)
            .child(text(task.title.clone()).font(t.body).color(t.ink).w_full().wrap_anywhere().max_lines(3))
            .child(text(format!("moves to {name}")).font(t.small).color(t.ink_muted));
        let mut landed = false;
        for task in &tasks {
            if let Some(m) = moved.filter(|m| !landed && (m.priority, &task.created_at) > (task.priority, &m.created_at)) {
                cards = cards.child(landing(m));
                landed = true;
            }
            let arrow = |key: String, label: &str, help: &str, on: bool| el().key(key).role("button").label(help.to_string()).help(help.to_string()).focusable(on)
                .disabled(!on).opacity(if on { 1.0 } else { 0.25 })
                .size(22.0, 22.0).center().border(2.0, t.ink_muted).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text(label.to_string()).font(t.small).color(t.ink));
            let (open, left, right) = (task.id.clone(), task.id.clone(), task.id.clone());
            let mut marks = row().w_full().gap(4.0).items_center().flex_wrap()
                .child(text(format!("#{}", task.number)).key(format!("card-number:{}", task.id)).font(t.small).color(t.ink_muted));
            if task.milestone {
                marks = marks.child(text("MILESTONE").font(t.small).color(t.accent));
            }
            for name in &task.tags {
                marks = marks.child(tag_chip(t, name, s.tag_color(name)));
            }
            if let Some(due) = &task.due_date {
                let late = s.overdue(task);
                marks = marks.child(text(if late { format!("late {due}") } else { due.clone() }).font(t.small).color(if late { t.accent } else { t.ink_muted }));
            }
            let (subs, subs_done) = s.subtasks(&task.id).fold((0, 0), |(n, done), sub| (n + 1, done + usize::from(sub.status == "done")));
            if subs > 0 {
                marks = marks.child(text(format!("sub {subs_done}/{subs}")).key(format!("card-subs:{}", task.id)).font(t.small).color(t.ink_muted));
            }
            let title = row().key(format!("card:{}", task.id)).role("button").label(format!("Open {}", task.title)).focusable(true)
                .w_full().focus_ring(2.0, 2.0, t.accent_hi)
                .child(text(task.title.clone()).font(t.body).color(if status == "done" { t.ink_muted } else { t.ink }).w_full().wrap_anywhere().max_lines(3))
                .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, open.clone()), tx));
            let foot = row().w_full().gap(4.0).items_center()
                .child(text("!".repeat(task.priority as usize)).font(t.body).color(t.accent))
                .child(spacer())
                .child(arrow(format!("card-left:{}", task.id), "<", "Move to the column on the left", i > 0).on_press(move |s: &mut State| s.move_task(&left, -1)))
                .child(arrow(format!("card-right:{}", task.id), ">", "Move to the column on the right", i < last).on_press(move |s: &mut State| s.move_task(&right, 1)));
            // The stripe takes the colour of the first tag.
            let stripe = task.tags.first().map_or(t.ink_muted, |name| t.tags[s.tag_color(name).rem_euclid(t.tags.len() as i64) as usize]);
            // The whole card can be dragged to another column; a plain press still opens it.
            let (drag_id, start_id, lift_title) = (task.id.clone(), task.id.clone(), task.title.clone());
            let press_id = task.id.clone();
            let lifted = s.dragging.as_deref() == Some(task.id.as_str());
            cards = cards.child(col().key(format!("card-box:{}", task.id)).w_full().padding(8.0).gap(6.0).fill(t.paper_inset).border(2.0, t.ink_muted).border_sides([2.0, 2.0, 2.0, 6.0], stripe)
                .hover_fill(t.paper).hover_border(t.ink)
                .opacity(if lifted { 0.45 } else { 1.0 })
                // A press anywhere on the card opens the task, not only on its title.
                .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, press_id.clone()), tx))
                .drag_payload(CardDrag(drag_id)).drag_preview_label(task.title.clone())
                .on_payload_drag_start(move |s: &mut State, _, _| {
                    s.lift(&lift_title, None);
                    s.dragging = Some(start_id.clone());
                })
                .on_payload_drag_end(|s: &mut State, _, _| {
                    s.dragging = None;
                    s.drop_status = None;
                    s.drop_ghost();
                })
                .child(title).child(marks).child(foot));
        }
        if let Some(m) = moved.filter(|_| !landed) {
            cards = cards.child(landing(m));
        } else if tasks.is_empty() {
            cards = cards.child(text("Nothing here.").font(t.small).color(t.ink_muted));
        }
        let target = s.drop_status == Some(status) && s.dragging.is_some();
        columns = columns.child(col().key(format!("column:{status}")).role("list").label(format!("{name}, {} tasks", tasks.len()))
            .grow(1.0).w(0.0).min_w(0.0).h_full().border(2.0, if target { t.accent_hi } else { t.ink_muted })
            .fill(if target { t.paper_inset } else { t.paper })
            .on_payload_hover(move |s: &mut State, hover: &PayloadHover, _| match hover.phase() {
                PayloadHoverPhase::Leave => if s.drop_status == Some(status) { s.drop_status = None },
                _ => {
                    s.drop_status = Some(status);
                    track(s, hover);
                }
            })
            .on_payload_drop_as(move |s: &mut State, card: &CardDrag, _, _| s.drop_task(&card.0, status))
            .child(row().w_full().h(33.0).px(8.0).gap(8.0).items_center().fill(t.ink)
                .child(text(name.to_uppercase()).font(t.body).color(t.paper))
                .child(spacer())
                .child(text(tasks.len().to_string()).key(format!("column-count:{status}")).font(t.body).color(t.paper)))
            .child(col().key(format!("column-scroll:{status}")).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(cards).scroll_bar_styled(bars(t, true))));
    }
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line, t.paper, col().w_full().grow(1.0).min_h(0.0).child(task_view_switch(s, t)).child(columns)))
}

/// Board or Timeline: how the tasks are shown while none is open.
fn task_view_switch(s: &State, t: &Theme) -> El {
    use crate::app::TaskView;
    let chip = |view: TaskView, name: &str| {
        let on = s.task_view == view;
        el().key(format!("task-view:{}", name.to_lowercase())).role("radio").label(name.to_string()).checked(on).focusable(true)
            .h(27.0).px(11.0).center().border(2.0, t.ink).fill(if on { t.ink } else { t.paper }).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text(name.to_string()).font(t.body).color(if on { t.paper } else { t.ink }))
            .on_press(move |s: &mut State| s.set_task_view(view))
    };
    row().key("task-views").role("radiogroup").label("View").w_full().px(16.0).pt(11.0).gap(4.0).items_center()
        .child(chip(TaskView::Board, "Board")).child(chip(TaskView::Timeline, "Timeline"))
        .child(spacer())
        .child(el().key("duck-open").role("button").label("Rubber duck: say or type an idea and get tasks from it").help("Rubber duck: say or type an idea and get tasks from it").focusable(true)
            .h(27.0).px(11.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text("Duck").font(t.body).color(t.ink))
            .on_press(|s: &mut State| s.ask_duck()))
}

/// The timeline: the tasks that have a due date on a line of days, a bar from the day a task
/// was made to the day it is due, milestones as filled marks, today as a column.
fn timeline_panel(s: &State, t: &Theme) -> El {
    const DAY: f32 = 11.0;
    const NAMES: f32 = 264.0;
    let line = s.timeline();
    let frame = |inner: El| col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line, t.paper, col().w_full().grow(1.0).min_h(0.0).child(task_view_switch(s, t)).child(inner)));
    if line.rows.is_empty() {
        return frame(col().key("timeline-empty").w_full().grow(1.0).center().padding(22.0)
            .child(text("No task has a due date yet. Give a task a due date and it stands on the timeline; a milestone is a task marked \"Milestone\".").font(t.body).color(t.ink_muted).max_w(550.0).wrap_anywhere()));
    }
    let width = line.days as f32 * DAY;
    // The head: a label at every Monday, the day of the month, and the month where it changes.
    let store_day = |offset: i64| s.day_of(&line.start, offset);
    let mut head = row().w(width).h(33.0);
    let mut at = 0;
    while at < line.days {
        let (date, weekday) = store_day(at);
        let to_monday = (7 - weekday) % 7;
        if to_monday > 0 {
            head = head.child(el().w(to_monday.min(line.days - at) as f32 * DAY));
            at += to_monday;
            continue;
        }
        let label = if date.get(8..10).is_some_and(|d| d <= "07") || at < 7 { format!("{}-{}", &date[5..7], &date[8..10]) } else { date[8..10].to_string() };
        head = head.child(el().w(7.0 * DAY).h_full().border_sides([0.0, 0.0, 0.0, 2.0], t.paper_line).pl(4.0).items_center().child(text(label).font(t.small).color(t.ink_muted)));
        at += 7;
    }
    let mut names = col().w(NAMES).child(el().h(33.0).pl(8.0).items_center().child(text("TASK").font(t.small).color(t.ink_muted)));
    let mut tracks = col().w(width).child(head);
    for (task, made, due) in &line.rows {
        let done = task.status == "done";
        let late = !done && *due < line.today;
        let color = if done { t.ink_muted } else if late { t.accent } else { t.ink };
        let open = task.id.clone();
        names = names.child(row().key(format!("timeline:{}", task.id)).role("button").label(format!("Open {}", task.title)).focusable(true)
            .w_full().h(33.0).px(8.0).gap(8.0).items_center().hover_fill(t.paper_inset).focus_ring(2.0, -2.0, t.accent_hi)
            .child(text(format!("#{}", task.number)).font(t.small).color(t.ink_muted))
            .child(text(task.title.clone()).font(t.body).color(color).truncate())
            .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, open.clone()), tx)));
        // The bar ends in the due day; a milestone is one tall filled mark on its day.
        let bar = if task.milestone {
            row().w_full().h_full().items_center().child(el().w(*due as f32 * DAY))
                .child(el().key(format!("milestone:{}", task.id)).size(DAY, 22.0).fill(if done { t.ink_muted } else { t.accent }).border(2.0, t.ink))
                .child(text(task.due_date.clone().unwrap_or_default()).font(t.small).color(t.ink_muted).ml(6.0))
        } else {
            row().w_full().h_full().items_center().child(el().w(*made as f32 * DAY))
                .child(el().w((*due - *made + 1) as f32 * DAY).h(11.0).fill(if done { t.paper_line } else { color }))
                .child(text(if late { format!("late {}", task.due_date.clone().unwrap_or_default()) } else { task.due_date.clone().unwrap_or_default() }).font(t.small).color(if late { t.accent } else { t.ink_muted }).ml(6.0))
        };
        tracks = tracks.child(el().w(width).h(33.0).border_sides([2.0, 0.0, 0.0, 0.0], t.paper_line).child(bar));
    }
    // Today: one column through every row.
    let today = (0..line.days).contains(&line.today).then(|| el().key("timeline-today").a11y_hidden().pin(Some(line.today as f32 * DAY), Some(0.0), None, Some(0.0)).w(DAY).fill(t.accent_hi.alpha(0.3)));
    let chart = row().key("timeline").role("list").label(format!("Timeline, {} tasks", line.rows.len())).padding(16.0)
        .child(names.border_sides([0.0, 2.0, 0.0, 0.0], t.ink_muted))
        .child(el().w(width).child(tracks).children(today));
    let mut foot = String::from("The marked column is today. A bar runs from the day a task was made to its due date.");
    if line.undated > 0 {
        foot.push_str(&format!(" {} open tasks have no due date and are not shown.", line.undated));
    }
    frame(col().w_full().grow(1.0).min_h(0.0)
        .child(col().key("timeline-scroll").w_full().grow(1.0).min_h(0.0).scroll_xy().child(chart).scroll_bars_xy_styled(bars(t, true), bars(t, true).horizontal()))
        .child(text(foot).key("timeline-foot").font(t.small).color(t.ink_muted).px(16.0).py(8.0).w_full().wrap_anywhere()))
}

/// The dev log: a card per day, week or month with what was done, added, committed and generated.
fn log_panel(s: &State, t: &Theme) -> El {
    let frame = |inner: El| col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line, t.panel, inner));
    if s.root.is_none() {
        return frame(col().w_full().grow(1.0).center().child(text("Choose a project folder first.").font(t.body).color(t.muted)));
    }
    let source = match &s.repo {
        Some(repo) => format!("Commits from {}", repo.display()),
        None => "No git repository in the project folder: the log shows tasks and generated files only.".to_string(),
    };
    let mut views = row().key("log-views").role("radiogroup").label("What the log shows").gap(4.0);
    for (id, name, view) in [("days", "Days", crate::app::LogView::Days), ("weeks", "Weeks", crate::app::LogView::Weeks), ("months", "Months", crate::app::LogView::Months), ("commits", "Commits", crate::app::LogView::Commits)] {
        let on = s.log_view == view;
        views = views.child(button(t, &format!("log-view:{id}"), name, on, false).checked(on).on_press(move |s: &mut State| s.set_log_view(view)));
    }
    if s.log_view == crate::app::LogView::Commits {
        return frame(commits_panel(s, t, views));
    }
    let head = row().w_full().gap(11.0).items_center()
        .child(views)
        .child(text(format!("{} {source}", match s.log_view { crate::app::LogView::Weeks => "The last 12 weeks.", crate::app::LogView::Months => "The last 12 months.", _ => "The last 30 days." })).key("log-source").font(t.small).color(t.muted).w(0.0).grow(1.0).min_w(0.0).wrap_anywhere())
        .child(button(t, "log-refresh", "Refresh", false, false).on_press(|s: &mut State| s.refresh_log()));
    let mut days = col().key("log").role("list").label("Days").w_full().gap(16.0);
    if s.log.is_empty() {
        days = days.child(text("Nothing happened in this time: no task made or done, no commit, no generated file.").key("log-empty").font(t.body).color(t.muted).w_full().wrap_anywhere());
    }
    for day in &s.log {
        let section = |name: &str, count: usize| text(format!("{name} ({count})")).font(t.small).color(t.ink_muted);
        let mut card = col().key(format!("log-day:{}", day.date)).role("group").label(day.date.clone()).w_full().padding(16.0).gap(8.0).fill(t.paper).border(2.0, t.ink_muted);
        let (date, entry) = (day.date.clone(), day.date.clone());
        let now = match &day.span {
            Some((from, to)) => (from <= &s.today && &s.today <= to).then_some("so far"),
            None => (day.date == s.today).then_some("today"),
        };
        let what = match s.log_view { crate::app::LogView::Weeks => "week", crate::app::LogView::Months => "month", _ => "day" };
        // A month can hold very much: the card shows the first lines, the note and the AI get all.
        let shown = if day.span.is_some() { 12 } else { usize::MAX };
        let rest = |count: usize| (count > shown).then(|| text(format!("+{} more", count - shown)).font(t.small).color(t.ink_muted));
        card = card.child(row().w_full().gap(11.0).items_center().flex_wrap()
            .child(text(format!("{}{}", day.date, now.map(|n| format!("  {n}")).unwrap_or_default())).font(t.heading).color(t.ink))
            .children(day.span.as_ref().map(|(from, to)| text(format!("{from} to {to}")).font(t.body).color(t.ink_muted)))
            .child(spacer())
            .children((!day.commits.is_empty() || !day.done.is_empty()).then(|| el().key(format!("log-ai:{}", day.date)).role("button").label(format!("AI dev log of the {what}")).focusable(true)
                .help("The AI provider writes an entry for players from the commits and the finished tasks. Shows what is sent and asks first.")
                .h(27.0).px(8.0).center().border(2.0, t.accent).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text("AI dev log...").font(t.body).color(t.ink))
                .on_press(move |s: &mut State| s.ask_log_devlog(&entry))))
            .child(el().key(format!("log-note:{}", day.date)).role("button").label(format!("{} the note of the {what}", if day.note.is_some() { "Open" } else { "Write" })).focusable(true)
                .help(format!("devlog/{}.md: made from everything of this {what}, then yours to edit. An existing note is only opened.", day.date))
                .h(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text(if day.note.is_some() { "Open note" } else { "Write note" }).font(t.body).color(t.ink))
                .on_press_tx(move |s: &mut State, tx| s.open_log_note(&date, tx))));
        for (name, list) in [("DONE", &day.done), ("NEW TASKS", &day.added)] {
            if list.is_empty() {
                continue;
            }
            card = card.child(section(name, list.len()));
            for (number, title, id) in list.iter().take(shown) {
                let open = id.clone();
                card = card.child(row().key(format!("log-task:{}:{id}", name.to_lowercase())).role("link").label(format!("Open {title}")).focusable(true)
                    .w_full().min_h(22.0).gap(8.0).items_center().hover_fill(t.paper_inset).focus_ring(2.0, 2.0, t.accent_hi)
                    .child(text(format!("#{number}")).font(t.small).color(t.ink_muted))
                    .child(text(title.clone()).font(t.body).color(t.ink).truncate())
                    .on_press_tx(move |s: &mut State, tx| s.go(&crate::find::Ref::Record(Kind::Task, open.clone()), tx)));
            }
            card = card.children(rest(list.len()));
        }
        if !day.commits.is_empty() {
            card = card.child(section("COMMITS", day.commits.len()));
            for c in day.commits.iter().take(shown) {
                card = card.child(commit_line(s, t, c));
            }
            card = card.children(rest(day.commits.len()));
        }
        if !day.generated.is_empty() {
            card = card.child(section("GENERATED", day.generated.len()));
            let mut files = row().w_full().gap(8.0).flex_wrap();
            for rel in day.generated.iter().take(12) {
                let open = rel.clone();
                files = files.child(el().key(path_key("log-file", rel)).role("link").label(format!("Open {}", crate::workspace::slashed(rel))).focusable(true)
                    .h(27.0).px(6.0).center().max_w(275.0).border(2.0, t.ink_muted).fill(t.paper_inset).focus_ring(2.0, 2.0, t.accent_hi)
                    .child(text(rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).font(t.small).color(t.ink).truncate())
                    .on_press_tx(move |s: &mut State, tx| s.go(&crate::find::Ref::File(open.clone()), tx)));
            }
            if day.generated.len() > 12 {
                files = files.child(text(format!("+{} more", day.generated.len() - 12)).font(t.small).color(t.ink_muted));
            }
            card = card.child(files);
        }
        days = days.child(card);
    }
    frame(col().w_full().grow(1.0).min_h(0.0).padding(16.0).gap(11.0).child(head)
        .child(col().key("log-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(days.pr(11.0)).scroll_bar_styled(bars(t, false))))
}

/// The commits of the repository: the working folder's state, a period, and the commits to
/// look into and to tick for a dev log.
fn commits_panel(s: &State, t: &Theme, views: El) -> El {
    use crate::app::COMMIT_DAYS;
    let desk = &s.commit_desk;
    let page = col().w_full().grow(1.0).min_h(0.0).padding(16.0).gap(11.0);
    let refresh = button(t, "log-refresh", "Refresh", false, false).on_press(|s: &mut State| s.refresh_log());
    let Some(repo) = &s.repo else {
        return page.child(row().w_full().gap(11.0).items_center().child(views).child(spacer()).child(refresh))
            .child(col().w_full().grow(1.0).center().gap(16.0)
                .child(text("The project folder is not a git repository yet.").key("git-none").font(t.body).color(t.text))
                .child(el().w_full().max_w(620.0).child(text("Git keeps the history of the project: what changed, when and why. With it the log shows your commits, and a dev log can be made from them.").font(t.body).color(t.muted).w_full().wrap_anywhere()))
                .child(button(t, "git-init", "Create repository...", true, false).on_press(|s: &mut State| s.ask_git_init())));
    };
    let state = match &desk.status {
        None => "reading the folder".to_string(),
        Some(status) if status.changes.is_empty() => format!("{}, everything is committed", status.branch),
        Some(status) => format!("{}, {} not committed yet", status.branch, if status.changes.len() == 1 { "1 file".to_string() } else { format!("{} files", status.changes.len()) }),
    };
    let head = row().w_full().gap(11.0).items_center()
        .child(views)
        .child(text(format!("{}: {state}", repo.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())).key("git-state").font(t.body).color(t.muted).w(0.0).grow(1.0).min_w(0.0).truncate())
        .child(refresh);
    let all = s.period_commits();
    let count = desk.picked.len();
    let mut periods = row().key("commit-periods").role("radiogroup").label("Commits of").gap(4.0);
    for days in COMMIT_DAYS {
        let on = desk.days == days;
        let (id, name) = days.map_or(("all".to_string(), "All".to_string()), |d| (d.to_string(), format!("{d} days")));
        periods = periods.child(button(t, &format!("commit-days:{id}"), &name, on, false).checked(on).on_press(move |s: &mut State| s.set_commit_days(days)));
    }
    let off = |b: El, on: bool| if on { b } else { b.disabled(true).opacity(0.45) };
    let bar = row().w_full().gap(8.0).items_center().flex_wrap()
        .child(periods)
        .child(off(button(t, "commit-all", if count > 0 && count == all.len() { "Select none" } else { "Select all" }, false, false), !all.is_empty()).on_press(|s: &mut State| s.pick_all_commits()))
        .child(text(if count == 0 { format!("{} commits. Tick some for a dev log.", all.len()) } else { format!("{count} of {} ticked", all.len()) }).key("commit-count").font(t.body).color(t.muted))
        .child(spacer())
        .child(off(button(t, "devlog-list", "Dev log as a list", false, false).help("Writes the ticked commits by day into a new file of devlog/ and opens it. No AI."), count > 0).on_press_tx(|s: &mut State, tx| s.devlog_list(tx)))
        .child(off(button(t, "devlog-ai", "AI dev log...", true, false).help("The AI provider writes an entry for players from the ticked commits. Shows what is sent and asks first."), count > 0).on_press(|s: &mut State| s.ask_devlog()));
    let mut list = col().key("commits").role("list").label("Commits").w_full().padding(11.0).gap(2.0).fill(t.paper).border(2.0, t.ink_muted);
    let change = |c: &crate::gitlog::Change| row().w_full().gap(8.0)
        .child(text(c.what.to_string()).font(t.small).color(t.accent))
        .child(text(c.path.clone()).font(t.small).color(t.ink).w(0.0).grow(1.0).min_w(0.0).wrap_anywhere());
    let more = |n: usize| (n > 0).then(|| text(format!("and {n} more")).font(t.small).color(t.ink_muted));
    if let Some(status) = desk.status.as_ref().filter(|st| !st.changes.is_empty()) {
        list = list.child(col().key("git-changes").w_full().pb(11.0).gap(2.0)
            .child(text("NOT COMMITTED YET").font(t.small).color(t.ink_muted))
            .children(status.changes.iter().take(8).map(change)).children(more(status.changes.len().saturating_sub(8))));
    }
    if all.is_empty() {
        list = list.child(text("No commits in this period.").key("commits-empty").font(t.body).color(t.ink_muted));
    }
    let mut day = "";
    for c in all.iter().take(desk.shown) {
        if c.day != day {
            day = &c.day;
            list = list.child(text(if *day == s.today { format!("{day}  today") } else { day.to_string() }).font(t.body).color(t.ink).pt(6.0).pb(2.0));
        }
        let ticked = desk.picked.contains(&c.hash);
        let (pick, open) = (c.hash.clone(), c.hash.clone());
        let opened = desk.open.as_ref().filter(|(hash, _)| *hash == c.hash);
        list = list.child(row().w_full().gap(8.0).items_center()
            .child(el().key(format!("commit-pick:{}", c.hash)).role("checkbox").label(format!("Tick {}", c.subject)).focusable(true).checked(ticked)
                .size(16.0, 16.0).center().border(2.0, t.ink).fill(if ticked { t.ink } else { t.paper }).focus_ring(2.0, 2.0, t.accent_hi)
                .children(ticked.then(|| icon(icons::CHECK, (8.0, 8.0), 1.0, t.paper)))
                .on_press_tx(move |s: &mut State, tx| { let range = tx.mods().shift; s.pick_commit(&pick, range) }))
            .child(commit_line(s, t, c).w(0.0).grow(1.0).min_w(0.0).hover_fill(t.paper_inset))
            .child(el().key(format!("commit-open:{}", c.hash)).role("button").label(if opened.is_some() { "Hide the files" } else { "Show the whole message and the files" }).focusable(true)
                .h(22.0).px(6.0).center().border(2.0, t.ink_muted).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text(if opened.is_some() { "Less" } else { "More" }).font(t.small).color(t.ink))
                .on_press(move |s: &mut State| s.open_commit(&open))));
        if let Some((_, files)) = opened {
            list = list.child(col().key("commit-files").w_full().pl(24.0).py(6.0).gap(2.0)
                .child(text(format!("{}, {} {}", c.author, c.day, c.time)).font(t.small).color(t.ink_muted))
                .children((!c.body.is_empty()).then(|| text(c.body.clone()).font(t.body).color(t.ink).w_full().wrap_anywhere()))
                .children(files.iter().take(40).map(change)).children(more(files.len().saturating_sub(40))));
        }
    }
    if all.len() > desk.shown {
        list = list.child(row().pt(8.0).child(button(t, "commits-more", &format!("More ({} left)", all.len() - desk.shown), false, true).on_press(|s: &mut State| s.commit_desk.shown += crate::app::MEDIA_PAGE)));
    }
    page.child(head).child(bar)
        .child(col().key("commits-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(col().w_full().pr(11.0).child(list)).scroll_bar_styled(bars(t, false)))
}

/// One commit on paper: its hash, time and first line, and the tasks its message names.
fn commit_line(s: &State, t: &Theme, c: &crate::gitlog::Commit) -> El {
    let mut line = row().key(format!("commit:{}", c.hash)).w_full().min_h(22.0).gap(8.0).items_center()
        .child(text(c.hash.clone()).font(t.small).color(t.accent))
        .child(text(c.time.clone()).font(t.small).color(t.ink_muted))
        .child(text(c.subject.clone()).font(t.body).color(t.ink).shrink().min_w(0.0).truncate());
    for number in &c.tasks {
        if let Some(task) = s.tasks.iter().find(|x| x.number == *number) {
            let open = task.id.clone();
            line = line.child(el().key(format!("commit-task:{}:{number}", c.hash)).role("link").label(format!("Open the task {}", task.title)).focusable(true)
                .h(22.0).px(4.0).center().border(2.0, t.ink_muted).fill(t.paper_inset).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text(format!("#{number}")).font(t.small).color(t.ink))
                .on_press_tx(move |s: &mut State, tx| s.go(&crate::find::Ref::Record(Kind::Task, open.clone()), tx)));
        }
    }
    line
}

/// The list of tasks or blocks, with the field that adds one.
fn record_list(s: &State, t: &Theme, kind: Kind) -> El {
    let (heading, hint) = match kind {
        Kind::Task => ("TASKS", "New task"),
        _ => ("DESIGN BLOCKS", "New block"),
    };
    let open = s.draft(kind).map(|d| d.id.as_str());
    let field = boxed_input(t, &s.new_title, "record-new", hint, hint)
        .on_edit(|s: &mut State| &mut s.new_title)
        .on_submit(|s: &mut State, tx| s.add_record(tx));
    let add = row().w_full().gap(4.0).pt(8.0).items_center()
        .child(el().grow(1.0).min_w(0.0).px(8.0).py(5.0).fill(t.paper).border(2.0, t.muted).child(field))
        .child(small_button(t, "record-add".to_string(), "+", "Add (Return)").on_press_tx(|s: &mut State, tx| s.add_record(tx)));
    let frame = |id: &str, inner: El| {
        let here = open == Some(id);
        inner.w_full().items_center()
            .border(2.0, if here { t.focus } else { t.focus.alpha(0.0) })
            .fill(if here { t.selected } else { t.panel }).hover_fill(t.selected)
    };
    let main = |id: &str, title: &str, dim: bool| {
        let id = id.to_string();
        row().key(format!("record:{id}")).role("button").label(title.to_string()).focusable(true)
            .grow(1.0).min_w(0.0).h(33.0).px(6.0).gap(8.0).items_center()
            .focus_ring(2.0, -2.0, t.focus)
            .child(text(title.to_string()).font(t.body).color(if dim { t.line } else { t.text }).truncate())
            .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(kind, id.clone()), tx))
    };
    let mut list = col().key("record-list").role("list").label(heading).w_full().gap(4.0).padding(4.0);
    if s.root.is_none() {
        list = list.child(text("Choose a project folder first.").font(t.body).color(t.muted));
    } else if kind == Kind::Task {
        if s.tasks.is_empty() {
            list = list.child(text("No tasks yet.").font(t.body).color(t.muted));
        }
        // A task is followed by the tasks that stand under it, set in.
        let rows: Vec<&store::Task> = s.board_tasks().flat_map(|task| std::iter::once(task).chain(s.subtasks(&task.id))).collect();
        for task in rows {
            let done = task.status == "done";
            let (id, next) = (task.id.clone(), if done { "todo" } else { "done" });
            let mark = match task.status.as_str() {
                "done" => "x",
                "doing" => "~",
                "backlog" => ".",
                _ => "",
            };
            let check = el().key(format!("task-check:{}", task.id)).role("checkbox").label(format!("Done: {}", task.title)).checked(done).focusable(true)
                .size(22.0, 22.0).ml(if task.parent.is_some() { 28.0 } else { 6.0 }).center().border(2.0, t.muted).fill(t.bar).focus_ring(2.0, 2.0, t.focus)
                .child(text(mark).font(t.body).color(t.title))
                .on_press(move |s: &mut State| s.set_status(Kind::Task, &id, next));
            let mut body = main(&task.id, &task.title, done);
            if task.priority > 0 {
                body = body.child(text("!".repeat(task.priority as usize)).font(t.body).color(t.accent_hi));
            }
            list = list.child(frame(&task.id, row().gap(2.0).child(check).child(body)));
        }
    } else {
        if s.blocks.is_empty() {
            list = list.child(text("No design blocks yet.").font(t.body).color(t.muted));
        }
        // Ordered by category (or by hand, which keeps the categories), the list is in
        // groups, each under its category's name: the chevron folds a group, the name opens
        // the category's page.
        let by = s.block_sort().0;
        let grouped = matches!(by, crate::store::BlockSort::Category | crate::store::BlockSort::Custom);
        let custom = by == crate::store::BlockSort::Custom;
        let mut group: Option<String> = None;
        for block in &s.blocks {
            let category = block.category.trim();
            let key = category.to_lowercase();
            if grouped && group.as_deref() != Some(key.as_str()) {
                let first = group.is_none();
                group = Some(key.clone());
                let name = if category.is_empty() { "No category" } else { category };
                let count = s.blocks.iter().filter(|b| b.category.trim().to_lowercase() == key).count();
                let folded = s.block_group_folded(&key);
                let page = format!("{}{key}", crate::app::CATEGORY_PAGE);
                let here = open == Some(page.as_str());
                let (fold, go) = (key.clone(), page.clone());
                list = list.child(row().key(format!("block-group:{name}")).role("heading").label(format!("{name}, {count} blocks")).w_full().pt(if first { 0.0 } else { 11.0 }).pb(4.0).gap(4.0).items_center()
                    .child(el().key(format!("block-fold:{name}")).role("button").label(format!("{} {name}", if folded { "Unfold" } else { "Fold" })).checked(!folded).focusable(true)
                        .size(22.0, 27.0).center().focus_ring(2.0, -2.0, t.focus)
                        .child(if folded { icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 3.0, t.muted) } else { icon(icons::CHEVRON_DOWN, (5.0, 3.0), 3.0, t.muted) })
                        .on_press(move |s: &mut State| s.toggle_block_group(&fold)))
                    .child(row().key(format!("block-page:{name}")).role("link").label(format!("Open the page of {name}")).help("The page of this category: an overview in text and pictures").focusable(true)
                        .grow(1.0).min_w(0.0).h(27.0).px(4.0).gap(8.0).items_center()
                        .border(2.0, if here { t.focus } else { t.focus.alpha(0.0) }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
                        .child(el().grow(1.0).min_w(0.0).child(text(name.to_uppercase()).font(t.body).color(t.title).truncate()))
                        .child(text(count.to_string()).font(t.body).color(t.muted))
                        .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Block, go.clone()), tx))));
            }
            if grouped && s.block_group_folded(&key) {
                continue;
            }
            let mut body = main(&block.id, &block.title, false).child(status_tag(t, &block.status));
            if custom {
                let (id, lift) = (block.id.clone(), block.title.clone());
                body = body.drag_payload(BlockDrag(id)).drag_preview_label(block.title.clone())
                    .on_payload_drag_start(move |s: &mut State, _, _| s.lift(&lift, None))
                    .on_payload_drag_end(|s: &mut State, _, _| s.drop_ghost());
            }
            let mut item = frame(&block.id, row().child(body));
            if custom {
                // In the hand-set order a block is dragged onto another of its category: it lands
                // above it when dropped on its upper half, below on its lower half.
                let target = block.id.clone();
                item = item
                    .on_payload_hover(|s: &mut State, hover: &PayloadHover, _| track(s, hover))
                    .on_payload_drop_as(move |s: &mut State, moved: &BlockDrag, at, _| {
                        s.move_block(&moved.0, &target, at.y > at.h / 2.0);
                        s.drop_ghost();
                    });
                if open == Some(block.id.as_str()) {
                    item = item.child(small_button(t, "block-up".to_string(), "^", "Move this block up in its category").on_press(|s: &mut State| s.step_block(-1)))
                        .child(small_button(t, "block-down".to_string(), "v", "Move this block down in its category").on_press(|s: &mut State| s.step_block(1)));
                }
            }
            list = list.child(item);
        }
    }
    let mut top = col().w_full().pb(11.0).border_sides([0.0, 0.0, 2.0, 0.0], t.line_dim)
        .child(text(heading).font(t.body).color(t.title))
        .child(add);
    if kind == Kind::Block {
        top = top.child(row().w_full().pt(8.0).gap(8.0).flex_wrap().child(button(t, "block-presets", "Presets", false, false)
            .help("Add a set of prepared, empty blocks for a genre, or save this project's blocks as a preset")
            .on_press(|s: &mut State| s.open_presets()))
            .child(button(t, "block-card", "+ Card", false, false)
                .help("A card describes one character, object, place or creature once: a block of the category Character, Object, Place or Creature, with an Aliases line and pictures attached with + File. A picture prompt that names it gets the description and the pictures.")
                .on_press(|s: &mut State| s.new_card())));
    }
    if kind == Kind::Block && s.blocks.len() > 1 {
        let (by, descending) = s.block_sort();
        let mut sorts = row().key("block-sorts").role("radiogroup").label("Order of the blocks").w_full().pt(8.0).gap(4.0).items_center().flex_wrap()
            .child(text("Sort").font(t.body).color(t.muted));
        for sort in crate::store::BlockSort::ALL {
            let on = by == sort;
            let label = if on { format!("{} {}", sort.label(), if descending { "v" } else { "^" }) } else { sort.label().to_string() };
            sorts = sorts.child(el().key(format!("block-sort:{}", sort.label())).role("radio").label(format!("Order by {}", sort.label().to_lowercase())).checked(on).focusable(true)
                .h(27.0).px(6.0).center().border(2.0, if on { t.accent_hi } else { t.line_dim }).fill(t.bar).hover_fill(t.selected).focus_ring(2.0, 2.0, t.focus)
                .help("Order the list by this; press again to turn the order around")
                .child(text(label).font(t.body).color(if on { t.title } else { t.text }))
                .on_press(move |s: &mut State| s.set_block_sort(sort)));
        }
        top = top.child(sorts);
    }
    if kind == Kind::Task && !s.tags.is_empty() {
        // Narrow the board and the list to one tag; a second press shows everything again.
        let mut chips = row().key("tag-filter").role("group").label("Show one tag").w_full().pt(8.0).gap(4.0).items_center().flex_wrap();
        for g in &s.tags {
            let (name, on) = (g.name.clone(), s.tag_filter.as_ref() == Some(&g.name));
            chips = chips.child(tag_chip(t, &g.name, g.color).key(format!("filter:{}", g.name)).role("button").label(format!("Show only {} ({} tasks)", g.name, g.tasks))
                .checked(on).focusable(true).focus_ring(2.0, 2.0, t.focus).opacity(if on || s.tag_filter.is_none() { 1.0 } else { 0.45 })
                .on_press(move |s: &mut State| s.set_tag_filter(Some(name.clone()))));
        }
        chips = chips.child(el().key("tags-edit").role("button").label("Edit tags").help("Rename, recolour or delete tags").focusable(true)
            .h(22.0).px(6.0).center().border(2.0, t.line_dim).fill(t.bar).hover_fill(t.selected).focus_ring(2.0, 2.0, t.focus)
            .child(text("Edit...").font(t.small).color(t.text))
            .on_press(|s: &mut State| s.open_tag_editor()));
        top = top.child(chips);
    }
    let inner = col().w_full().grow(1.0).min_h(0.0).padding(16.0)
        .child(top)
        .child(col().key("record-scroll").w_full().grow(1.0).min_h(0.0).pt(7.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)));
    col().key("record-panel").w(s.settings.tree_width as f32).h_full().child(t.frame(t.line, t.panel, inner))
}

/// One choice of a row of choices on paper.
fn choice(t: &Theme, key: String, label: &str, on: bool) -> El {
    el().key(key).role("radio").label(label.to_string()).checked(on).focusable(true)
        .h(27.0).px(8.0).center().border(2.0, if on { t.ink } else { t.ink_muted })
        .fill(if on { t.ink } else { t.paper })
        .focus_ring(2.0, 2.0, t.accent_hi)
        .child(text(label.to_string()).font(t.body).color(if on { t.paper } else { t.ink }))
}

/// The editor of the open task or block.
fn record_panel(s: &State, t: &Theme, kind: Kind) -> El {
    if let Some(d) = s.draft(kind).filter(|d| kind == Kind::Block && d.id.starts_with(crate::app::CATEGORY_PAGE)) {
        return category_panel(s, t, d);
    }
    let Some(d) = s.draft(kind) else {
        let hint = match kind {
            Kind::Task => "Add a task or select one.",
            _ => "Add a design block or select one.",
        };
        let inner = col().w_full().grow(1.0).center().child(text(hint).font(t.body).color(t.ink_muted));
        return col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.muted, t.paper, inner));
    };
    let dirty = d.dirty();
    let status = if dirty {
        row().gap(8.0).items_center().child(el().size(11.0, 11.0).fill(t.accent_hi)).child(text("Unsaved").font(t.body).color(t.accent))
    } else {
        row().child(text("Saved").font(t.body).color(t.ink_muted))
    };
    let save = button(t, "record-save", "Save", true, true).disabled(!dirty).opacity(if dirty { 1.0 } else { 0.45 })
        .on_press(move |s: &mut State| { s.save_record(kind); });
    let title = text_input(&d.title, t.heading).key("record-title").single_line().label("Title").color(t.ink)
        .w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(move |s: &mut State| draft_field(s, kind, 0))
        .on_submit(move |s: &mut State, _| { s.save_record(kind); });
    let header = row().mx(22.0).min_h(66.0).py(8.0).gap(16.0).items_center().border_sides([0.0, 0.0, 2.0, 0.0], t.ink)
        .children((kind == Kind::Task).then(|| el().key("task-board").role("button").label("Back to the board").help("Back to the board").focusable(true)
            .h(38.0).px(11.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.focus)
            .child(text("< Back").font(t.body).color(t.ink))
            .on_press_tx(|s: &mut State, tx| s.request(Intent::Board, tx))))
        .child(match kind {
            Kind::Task => icon(icons::CHECK, (8.0, 8.0), 2.0, t.ink),
            _ => icon(icons::BLOCKS, (11.0, 7.0), 2.0, t.ink),
        })
        .child(el().grow(1.0).min_w(0.0).child(title))
        .child(status);
    let header = header
        .child(history_buttons(s, t))
        .child(beautify_button(t))
        .child(save);

    let label = |name: &str| text(name.to_string()).font(t.body).color(t.ink_muted);
    let id = d.id.clone();
    let (current, statuses) = match kind {
        Kind::Task => (s.tasks.iter().find(|x| x.id == id).map(|x| x.status.clone()), &store::TASK_STATUSES[..]),
        _ => (s.blocks.iter().find(|x| x.id == id).map(|x| x.status.clone()), &store::BLOCK_STATUSES[..]),
    };
    let mut status_row = row().role("radiogroup").label("Status").focus_group().gap(4.0).items_center();
    for &(value, name) in statuses {
        let id = id.clone();
        status_row = status_row.child(choice(t, format!("status:{value}"), name, current.as_deref() == Some(value))
            .on_press(move |s: &mut State| s.set_status(kind, &id, value)));
    }
    let paper_button = |key: &str, name: &str| {
        el().key(key.to_string()).role("button").label(name.to_string()).focusable(true)
            .h(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text(name.to_string()).font(t.body).color(t.ink))
    };
    let mut meta = row().w_full().gap(11.0).items_center().flex_wrap();
    if matches!(kind, Kind::Task | Kind::Block) {
        meta = meta.child(label("Status")).child(status_row);
    }
    if kind == Kind::Task {
        let priority = s.tasks.iter().find(|x| x.id == id).map_or(0, |x| x.priority);
        let mut row_ = row().role("radiogroup").label("Priority").focus_group().gap(4.0).items_center();
        for (value, name) in store::PRIORITIES {
            let id = id.clone();
            row_ = row_.child(choice(t, format!("priority:{value}"), name, priority == value).on_press(move |s: &mut State| s.set_priority(&id, value)));
        }
        let due = boxed_input(t, &d.extra, "record-extra", "Due date", "YYYY-MM-DD")
            .on_edit(move |s: &mut State| draft_field(s, kind, 2))
            .on_submit(move |s: &mut State, _| { s.save_record(kind); });
        // The field keeps its width (the row wraps instead), so the date never breaks in two.
        meta = meta.child(row().gap(11.0).items_center().child(label("Priority")).child(row_)).child(row().gap(11.0).items_center().child(label("Due")).child(in_box(t, due).w(187.0).min_w(187.0)
            // A press on the field opens the calendar too; the date can still be typed.
            .on_any_press(|s: &mut State, _, p: rune::PointerEvent, _| if p.x >= 0.0 && p.y >= 0.0 && p.x <= p.w && p.y <= p.h && s.calendar.is_none() { s.open_calendar() }))
            .child(paper_button("due-calendar", "Calendar").help("Pick the due date from a calendar").on_press(|s: &mut State| s.open_calendar())));
        // Tags are written at once: press a tag to change its colour, x to take it off.
        let mut tags = row().key("task-tags").gap(4.0).items_center().flex_wrap().child(label("Tags"));
        for name in s.tasks.iter().find(|x| x.id == id).map(|x| x.tags.clone()).unwrap_or_default() {
            let (paint, cut) = (name.clone(), name.clone());
            tags = tags.child(row().items_center()
                .child(tag_chip(t, &name, s.tag_color(&name)).key(format!("tag:{name}")).role("button").label(format!("Change the colour of {name}")).focusable(true)
                    .focus_ring(2.0, 2.0, t.accent_hi).on_press(move |s: &mut State| s.cycle_tag_color(&paint)))
                .child(el().key(format!("untag:{name}")).role("button").label(format!("Remove the tag {name}")).focusable(true)
                    .h(22.0).px(6.0).center().border(2.0, t.ink_muted).focus_ring(2.0, 2.0, t.accent_hi)
                    .child(text("x").font(t.small).color(t.ink_muted))
                    .on_press(move |s: &mut State| s.remove_tag(&cut))));
        }
        let new_tag = boxed_input(t, &s.tag_edit, "tag-new", "Tag: pick one, or type a new one and press Return", "+ tag")
            .on_edit(|s: &mut State| &mut s.tag_edit)
            .on_submit(|s: &mut State, tx| { s.add_tag(); tx.focus("tag-new", false); });
        // A press on the field opens the picker of the tags other tasks have; a new one is
        // typed and made by Return.
        let mut picker = row().key("tag-picker").gap(4.0).items_center().flex_wrap()
            .on_focus_within_change(|s: &mut State, within, _| s.tag_picking = within)
            .child(in_box(t, new_tag).w(132.0).min_w(132.0));
        if s.tag_picking {
            let (known, fresh) = s.task_tag_choices();
            let mut offers = row().key("tag-offers").role("listbox").label("Tags of other tasks").gap(4.0).items_center().flex_wrap().preserve_focus_on_press(true);
            if known.is_empty() && fresh.is_none() {
                offers = offers.child(text(if s.tag_edit.text.trim().is_empty() { "no other tags yet: type one, Return" } else { "this task has that tag" }).font(t.small).color(t.ink_muted));
            }
            for name in known {
                let pick = name.clone();
                offers = offers.child(row().key(format!("tag-pick:{name}")).role("option").label(format!("Add the tag {name}")).focusable(true).keyboard_focus_only()
                    .gap(2.0).items_center().focus_ring(2.0, 2.0, t.accent_hi)
                    .child(text("+").font(t.small).color(t.ink_muted))
                    .child(tag_chip(t, &name, s.tag_color(&name)))
                    .on_press(move |s: &mut State| s.pick_tag(&pick)));
            }
            if let Some(name) = fresh {
                let pick = name.clone();
                offers = offers.child(el().key("tag-create").role("option").label(format!("Create the tag {name} and add it")).focusable(true).keyboard_focus_only()
                    .px(6.0).h(22.0).center().fill(t.ink).focus_ring(2.0, 2.0, t.accent_hi)
                    .child(text(format!("+ new: {name}")).font(t.small).color(t.paper))
                    .on_press(move |s: &mut State| s.pick_tag(&pick)));
            }
            picker = picker.child(offers);
        }
        meta = meta.child(tags.child(picker));
    } else {
        let version = s.blocks.iter().find(|x| x.id == id).map_or(1, |x| x.version);
        let category = boxed_input(t, &d.extra, "record-extra", "Category", "e.g. mechanic")
            .on_edit(move |s: &mut State| draft_field(s, kind, 2))
            .on_submit(move |s: &mut State, _| { s.save_record(kind); });
        // Typed, or picked from the categories other blocks have: they show while the field
        // (or one of them) has the focus.
        let mut field = row().key("category-picker").gap(4.0).items_center().flex_wrap()
            .on_focus_within_change(|s: &mut State, within, _| s.category_picking = within)
            .child(in_box(t, category).w(264.0).min_w(264.0));
        if s.category_picking {
            let mut offers = row().key("category-offers").role("listbox").label("Categories of other blocks").gap(4.0).items_center().flex_wrap().preserve_focus_on_press(true);
            let choices = s.category_choices();
            if choices.is_empty() {
                offers = offers.child(text("type a new category, or Return").font(t.small).color(t.ink_muted));
            }
            for name in choices {
                let pick = name.clone();
                offers = offers.child(el().key(format!("category-pick:{name}")).role("option").label(format!("Category {name}")).focusable(true).keyboard_focus_only()
                    .h(22.0).px(6.0).center().border(2.0, t.ink_muted).fill(t.paper_inset).hover_border(t.ink).focus_ring(2.0, 2.0, t.accent_hi)
                    .child(text(name.clone()).font(t.small).color(t.ink))
                    .on_press(move |s: &mut State| s.pick_category(&pick)));
            }
            field = field.child(offers);
        }
        meta = meta.child(row().gap(11.0).items_center().child(label("Category")).child(field))
            .child(text(format!("Version {version}")).key("record-version").font(t.body).color(t.ink_muted))
            .child(el().key("record-history").role("button").label("Version history").focusable(true)
                .h(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text("History").font(t.body).color(t.ink))
                .on_press(|s: &mut State| s.ask_history()))
            .child(el().key("block-ai").role("button").label("AI revision").focusable(true)
                .help("Ask the AI provider to propose a revision of this block. You confirm before anything is sent, and review it before it reaches the editor.")
                .h(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text("AI revise").font(t.body).color(t.ink))
                .on_press(|s: &mut State| s.ask_ai(Mode::Revise)))
            .child(el().key("block-ai-tasks").role("button").label("AI tasks").focusable(true)
                .help("Ask the AI provider which tasks this block calls for. You confirm before anything is sent; the tasks wait in the Inbox.")
                .h(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text("AI tasks").font(t.body).color(t.ink))
                .on_press(|s: &mut State| s.ask_ai(Mode::Tasks)))
            .child(el().key("block-ai-generate").role("button").label("AI generate").focusable(true)
                .help("Ask the AI provider for ideas, hypotheses, names or gameplay situations from this block. You pick which and confirm before anything is sent; the reply waits in the Inbox.")
                .h(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text("AI generate").font(t.body).color(t.ink))
                .on_press(|s: &mut State| s.ask_ai(Mode::Generate(crate::ai::Gen::Ideas))))
            .child({
                let source = crate::app::Source::Item(crate::find::Ref::Record(Kind::Block, d.id.clone()));
                el().key("block-picture").role("button").label("Picture from this block").focusable(true)
                    .help("Opens the picture form in Concepts Only with this block (as saved last) as what the picture shows. Nothing is sent.")
                    .h(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
                    .child(text("AI picture").font(t.body).color(t.ink))
                    .on_press(move |s: &mut State| s.picture_from(source.clone()))
            });
    }

    let mut links = row().key("links").w_full().gap(8.0).items_center().flex_wrap().child(label("Links"));
    for link in &d.links {
        let (go, cut, letter) = (link.clone(), link.id.clone(), match link.kind {
            Kind::Task => "task",
            Kind::Block => "block",
            Kind::File => "file",
            Kind::Document => "document",
        });
        links = links.child(row().h(27.0).items_center().border(2.0, t.ink_muted).fill(t.paper_inset)
            .child(row().key(format!("link:{}", link.id)).role("link").label(format!("Open {letter} {}", link.title)).focusable(true)
                .h_full().px(6.0).gap(6.0).items_center().max_w(330.0).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text(letter.to_uppercase()).font(t.small).color(t.accent))
                .child(text(link.title.clone()).font(t.body).color(t.ink).truncate())
                .on_press_tx(move |s: &mut State, tx| s.follow(&go, tx)))
            .child(el().key(format!("unlink:{}", link.id)).role("button").label(format!("Remove the link to {}", link.title)).focusable(true)
                .h_full().px(6.0).center().border_sides([0.0, 0.0, 0.0, 2.0], t.ink_muted).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text("x").font(t.body).color(t.ink_muted))
                .on_press(move |s: &mut State| s.unlink(&cut))));
    }
    links = links.child(paper_button("link-add", "+ Link").on_press(|s: &mut State| s.ask_link()))
        .child(paper_button("link-file", "+ File").help("Attach a file: one in the project is linked, any other is copied into attachments/")
            .on_press_tx(|s: &mut State, tx| s.ask_attach(tx)))
        .child(spacer())
        // Delete stands apart from the quiet buttons of the row: it is the one that destroys.
        .child(el().key("record-delete").role("button").label("Delete").focusable(true)
            .h(27.0).px(11.0).center().fill(t.accent).border(2.0, t.ink).hover_fill(t.accent_hi).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text("Delete").font(t.body).color(t.paper))
            .on_press(move |s: &mut State| s.ask_delete_record(kind)));
    // Subtasks: one level. A task that stands under another names it and takes none itself.
    let above = s.tasks.iter().find(|x| x.id == id).and_then(|x| x.parent.clone());
    let subtasks = (kind == Kind::Task).then(|| match above.and_then(|p| s.tasks.iter().find(|x| x.id == p)) {
        Some(parent) => {
            let go = parent.id.clone();
            row().key("subtasks").w_full().gap(8.0).items_center().child(label("Subtask of"))
                .child(row().key("task-parent").role("link").label(format!("Open the task {}", parent.title)).focusable(true)
                    .h(27.0).px(6.0).items_center().max_w(440.0).border(2.0, t.ink_muted).fill(t.paper_inset).focus_ring(2.0, 2.0, t.accent_hi)
                    .child(text(parent.title.clone()).font(t.body).color(t.ink).truncate())
                    .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, go.clone()), tx)))
        }
        None => {
            let mut list = col().key("subtasks").role("list").label("Subtasks").w_full().gap(4.0);
            for sub in s.subtasks(&id) {
                let done = sub.status == "done";
                let (check_id, open_id, next) = (sub.id.clone(), sub.id.clone(), if done { "todo" } else { "done" });
                list = list.child(row().w_full().gap(8.0).items_center()
                    .child(el().key(format!("subtask-check:{}", sub.id)).role("checkbox").label(format!("Done: {}", sub.title)).checked(done).focusable(true)
                        .size(22.0, 22.0).center().border(2.0, t.ink).fill(t.paper_inset).focus_ring(2.0, 2.0, t.accent_hi)
                        .child(text(if done { "x" } else { "" }).font(t.body).color(t.ink))
                        .on_press(move |s: &mut State| s.set_status(Kind::Task, &check_id, next)))
                    .child(row().key(format!("subtask:{}", sub.id)).role("link").label(format!("Open the subtask {}", sub.title)).focusable(true)
                        .shrink().min_w(0.0).h(27.0).px(6.0).items_center().hover_fill(t.paper_inset).focus_ring(2.0, 2.0, t.accent_hi)
                        .child(text(sub.title.clone()).font(t.body).color(if done { t.ink_muted } else { t.ink }).truncate())
                        .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, open_id.clone()), tx)))
                    .child(text(store::TASK_STATUSES.iter().find(|(v, _)| *v == sub.status).map_or("", |(_, n)| n)).font(t.small).color(t.ink_muted)));
            }
            let new_sub = boxed_input(t, &s.subtask_edit, "subtask-new", "New subtask", "+ subtask (Return)")
                .on_edit(|s: &mut State| &mut s.subtask_edit)
                .on_submit(|s: &mut State, _| s.add_subtask());
            row().w_full().gap(11.0).items_start().child(el().h(27.0).center().child(label("Subtasks")))
                .child(list.grow(1.0).w(0.0).min_w(0.0).child(in_box(t, new_sub).w(330.0).max_w(330.0)))
        }
    });
    let tracked = s.tasks.iter().find(|x| x.id == id).filter(|_| kind == Kind::Task).map(|task| {
        let found = s.task_commits(task.number);
        let mut list = col().key("task-commits").role("list").label("Commits").grow(1.0).w(0.0).min_w(0.0).gap(2.0);
        for c in found.iter().take(8) {
            list = list.child(row().key(format!("task-commit:{}", c.hash)).w_full().min_h(22.0).gap(8.0).items_center()
                .child(text(c.hash.clone()).font(t.small).color(t.accent))
                .child(text(format!("{} {}", c.day, c.time)).font(t.small).color(t.ink_muted))
                .child(text(c.subject.clone()).font(t.body).color(t.ink).shrink().min_w(0.0).truncate()));
        }
        if found.is_empty() {
            list = list.child(el().min_h(27.0).items_center().child(text(if s.repo.is_some() { format!("None yet. A commit whose message has #{} shows here.", task.number) } else { format!("No git repository in the project folder. This task is #{}.", task.number) }).font(t.small).color(t.ink_muted)));
        } else if found.len() > 8 {
            list = list.child(text(format!("+{} older", found.len() - 8)).font(t.small).color(t.ink_muted));
        }
        row().key("task-track").w_full().gap(11.0).items_start()
            .child(el().h(27.0).center().child(label("Commits")))
            .child(list)
            .child(el().key("task-number").h(27.0).px(6.0).center().child(text(format!("#{}", task.number)).font(t.body).color(t.ink_muted)))
            .child(el().key("task-milestone").role("switch").label("Milestone").checked(task.milestone).focusable(true)
                .help("A milestone stands on the timeline as a filled mark on its due date")
                .h(27.0).px(8.0).center().border(2.0, t.ink).fill(if task.milestone { t.ink } else { t.paper }).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text("Milestone").font(t.body).color(if task.milestone { t.paper } else { t.ink }))
                .on_press(|s: &mut State| s.toggle_milestone()))
    });
    let meta = col().mx(22.0).py(11.0).gap(11.0).border_sides([0.0, 0.0, 2.0, 0.0], t.ink_muted).child(meta).children(subtasks).children(tracked).child(links);

    let body = unwrapped(s, text_input(&d.body, t.body).key("record-body").label(if kind == Kind::Task { "Notes" } else { "Body" }).color(t.ink))
        .placeholder(match kind {
            Kind::Task => "Notes (Markdown)",
            _ => "Describe this part of the game (Markdown)",
        }, t.ink_muted)
        .w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(move |s: &mut State| draft_field(s, kind, 1))
        .on_submit(move |s: &mut State, _| draft_field(s, kind, 1).insert("\n"))
        .on_input_paste(|s: &mut State, content, _| s.paste_picture(content));
    // Pictures are looked up from the project folder.
    let body = if d.body.text.len() <= 256 * 1024 { decorated(body, &d.body, Path::new("_"), t, s) } else { body };
    let viewport = scroll_text(s, t, col().key(format!("record-scroll:{}", d.id)).w_full().grow(1.0).min_h(0.0)
        .child(col().w_full().padding(22.0).pb(if s.editing { 88.0 } else { 22.0 }).child(body)));
    let ai = ai_row(s, t).map(|row| row.mx(22.0).border_sides([0.0, 0.0, 2.0, 0.0], t.ink_muted));
    let wiki = wiki_row(s, t);
    let inner = col().w_full().grow(1.0).min_h(0.0).child(header).child(meta).children(ai).children(wiki).child(edit_area(s, t, true, viewport));
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.muted, t.paper, inner))
}

/// The page of a category of blocks: an overview in Markdown with pictures (Img, or a pasted
/// screenshot), saved by Save, and the blocks of the category.
fn category_panel(s: &State, t: &Theme, d: &crate::app::Draft) -> El {
    let kind = Kind::Block;
    let dirty = d.dirty();
    let status = if dirty {
        row().gap(8.0).items_center().child(el().size(11.0, 11.0).fill(t.accent_hi)).child(text("Unsaved").font(t.body).color(t.accent))
    } else {
        row().child(text("Saved").font(t.body).color(t.ink_muted))
    };
    let save = button(t, "record-save", "Save", true, true).disabled(!dirty).opacity(if dirty { 1.0 } else { 0.45 })
        .on_press(move |s: &mut State| { s.save_record(kind); });
    let header = row().mx(22.0).min_h(66.0).py(8.0).gap(16.0).items_center().border_sides([0.0, 0.0, 2.0, 0.0], t.ink)
        .child(icon(icons::BLOCKS, (11.0, 7.0), 2.0, t.ink))
        .child(el().grow(1.0).min_w(0.0).child(text(d.title.text.clone()).key("category-title").font(t.heading).color(t.ink).truncate()))
        .child(status)
        .child(history_buttons(s, t))
        .child(beautify_button(t))
        .child(save);
    let key = d.id[crate::app::CATEGORY_PAGE.len()..].to_string();
    let mut blocks = row().key("category-blocks").role("list").label("Blocks of this category").w_full().gap(6.0).items_center().flex_wrap()
        .child(text("Blocks").font(t.body).color(t.ink_muted));
    for block in s.blocks.iter().filter(|b| b.category.trim().to_lowercase() == key) {
        let id = block.id.clone();
        blocks = blocks.child(row().key(format!("category-block:{}", block.id)).role("link").label(format!("Open the block {}", block.title)).focusable(true)
            .h(27.0).px(6.0).gap(6.0).items_center().max_w(330.0).border(2.0, t.ink_muted).fill(t.paper_inset).hover_border(t.ink).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text(block.title.clone()).font(t.body).color(t.ink).truncate())
            .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Block, id.clone()), tx)));
    }
    let meta = col().mx(22.0).py(11.0).gap(8.0).border_sides([0.0, 0.0, 2.0, 0.0], t.ink_muted)
        .child(text("The page of this category: what it is about, how its parts fit, pictures. It is not part of any design document.").font(t.small).color(t.ink_muted).w_full().wrap_anywhere())
        .child(blocks);
    let body = unwrapped(s, text_input(&d.body, t.body).key("record-body").label("Page of the category").color(t.ink))
        .placeholder("An overview of this category (Markdown). Img or a pasted screenshot puts a picture in.", t.ink_muted)
        .w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(move |s: &mut State| draft_field(s, kind, 1))
        .on_submit(move |s: &mut State, _| draft_field(s, kind, 1).insert("\n"))
        .on_input_paste(|s: &mut State, content, _| s.paste_picture(content));
    let body = if d.body.text.len() <= 256 * 1024 { decorated(body, &d.body, Path::new("_"), t, s) } else { body };
    let viewport = scroll_text(s, t, col().key(format!("record-scroll:{}", d.id)).w_full().grow(1.0).min_h(0.0)
        .child(col().w_full().padding(22.0).pb(if s.editing { 88.0 } else { 22.0 }).child(body)));
    let ai = ai_row(s, t).map(|row| row.mx(22.0).border_sides([0.0, 0.0, 2.0, 0.0], t.ink_muted));
    let inner = col().w_full().grow(1.0).min_h(0.0).child(header).child(meta).children(ai).child(edit_area(s, t, true, viewport));
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.muted, t.paper, inner))
}

/// The calendar of the open task's due date: one month, Monday first. A press on a day puts
/// the date into the Due field.
fn calendar_popup(s: &State, t: &Theme) -> El {
    let Some((year, month)) = s.calendar else { return el() };
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (days, first) = store::month_shape(year, month);
    let picked = s.task_draft.as_ref().map(|d| d.extra.text.trim().to_string()).unwrap_or_default();
    let cell = 38.0;
    let step = |key: &str, label: &str, name: &str, by: i32| el().key(key.to_string()).role("button").label(name.to_string()).help(name.to_string()).focusable(true)
        .size(33.0, 33.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
        .child(text(label.to_string()).font(t.body).color(t.ink))
        .on_press(move |s: &mut State| s.calendar_step(by));
    let head = row().w_full().gap(8.0).items_center()
        .child(step("calendar-prev", "<", "The month before", -1))
        .child(el().grow(1.0).center().child(text(format!("{} {year}", MONTHS[(month - 1) as usize])).key("calendar-month").font(t.body).color(t.ink)))
        .child(step("calendar-next", ">", "The month after", 1));
    let mut grid = col().key("calendar-days").role("grid").label("Days").focus_group().gap(2.0)
        .child(row().gap(2.0).children(["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].into_iter().map(|d| el().size(cell, 22.0).center().child(text(d).font(t.small).color(t.ink_muted)))));
    let (mut day, mut weeks) = (1, 0);
    while day <= days {
        let mut week = row().gap(2.0);
        for slot in 0..7 {
            if (day == 1 && slot < first) || day > days {
                week = week.child(el().size(cell, 33.0));
                continue;
            }
            let date = format!("{year:04}-{month:02}-{day:02}");
            let (here, today) = (date == picked, date == s.today);
            week = week.child(el().key(format!("calendar-day:{date}")).role("button").label(date.clone()).focusable(true)
                .size(cell, 33.0).center().border(2.0, if today { t.accent_hi } else if here { t.ink } else { t.paper_line })
                .fill(if here { t.ink } else { t.paper }).hover_fill(if here { t.ink } else { t.paper_inset }).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text(day.to_string()).font(t.body).color(if here { t.paper } else { t.ink }))
                .on_press(move |s: &mut State| s.pick_due(&date)));
            day += 1;
        }
        grid = grid.child(week);
        weeks += 1;
    }
    // Always six rows, so the dialog keeps its height (and its top) from month to month.
    while weeks < 6 {
        grid = grid.child(row().gap(2.0).child(el().size(cell, 33.0)));
        weeks += 1;
    }
    let today = s.today.clone();
    let foot = row().w_full().gap(8.0).items_center()
        .child(el().key("calendar-today").role("button").label("Today").focusable(true).disabled(today.is_empty())
            .h(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text("Today").font(t.body).color(t.ink)).on_press(move |s: &mut State| s.pick_due(&today)))
        .child(el().key("calendar-clear").role("button").label("No due date").focusable(true)
            .h(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text("No date").font(t.body).color(t.ink)).on_press(|s: &mut State| s.pick_due("")))
        .child(spacer())
        .child(el().key("calendar-close").role("button").label("Close the calendar").focusable(true)
            .h(27.0).px(8.0).center().border(2.0, t.ink_muted).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text("Close").font(t.body).color(t.ink_muted)).on_press(|s: &mut State| s.calendar = None));
    let panel = col().key("calendar").role("dialog").label("Due date").padding(11.0).gap(8.0).fill(t.paper).border(2.0, t.ink)
        .focus_group().modal(true, |s: &mut State| s.calendar = None)
        .child(head).child(grid).child(foot);
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().child(el().padding(4.0).fill(t.line).child(panel))
}

/// The tag editor: every tag of tasks and of files with its count; a tag is renamed (a name
/// another tag has joins the two), recoloured (task tags) or deleted on the second press.
fn tags_dialog(s: &State, t: &Theme) -> El {
    let quiet = |key: String, label: &str, name: String| el().key(key).role("button").label(name).focusable(true)
        .h(27.0).px(8.0).center().border(2.0, t.line_dim).fill(t.bar).hover_fill(t.selected).focus_ring(2.0, 2.0, t.focus)
        .child(text(label.to_string()).font(t.body).color(t.text));
    let line = |files: bool, name: &str, color: i64, count: i64| {
        let id = format!("{}:{name}", if files { "file" } else { "task" });
        let (paint, rename, doom) = (name.to_string(), name.to_string(), name.to_string());
        let uses = format!("{count} {}", match (files, count == 1) {
            (true, true) => "file",
            (true, false) => "files",
            (false, true) => "task",
            (false, false) => "tasks",
        });
        if s.tag_rename.as_ref() == Some(&(files, name.to_string())) {
            let field = text_input(&s.tag_rename_edit, t.body).key("tag-rename-field").label(format!("New name of {name}")).color(t.text)
                .single_line().w_full().caret(t.accent_hi, t.focus.alpha(0.45)).autofocus()
                .on_edit(|s: &mut State| &mut s.tag_rename_edit)
                .on_submit(|s: &mut State, _| s.apply_tag_rename());
            return row().key(format!("tag-row:{id}")).w_full().gap(8.0).items_center()
                .child(el().grow(1.0).min_w(0.0).px(8.0).py(5.0).fill(t.bar).border(2.0, t.focus).child(field))
                .child(quiet("tag-rename-ok".to_string(), "OK", "Rename (Return)".to_string()).on_press(|s: &mut State| s.apply_tag_rename()))
                .child(quiet("tag-rename-cancel".to_string(), "Cancel", "Keep the name".to_string()).on_press(|s: &mut State| s.tag_rename = None));
        }
        let doomed = s.tag_doomed.as_ref() == Some(&(files, name.to_string()));
        let mut chip = tag_chip(t, name, color).key(format!("tag-color:{id}"));
        if !files {
            chip = chip.role("button").label(format!("Change the colour of {name}")).help("Press to change the colour").focusable(true)
                .focus_ring(2.0, 2.0, t.focus).on_press(move |s: &mut State| s.cycle_tag_color(&paint));
        }
        row().key(format!("tag-row:{id}")).w_full().gap(8.0).items_center()
            .child(chip)
            .child(text(uses).font(t.body).color(t.muted))
            .child(spacer())
            .child(quiet(format!("tag-rename:{id}"), "Rename", format!("Rename the tag {name}")).on_press(move |s: &mut State| s.start_tag_rename(files, &rename)))
            .child(el().key(format!("tag-delete:{id}")).role("button").label(format!("Delete the tag {name}")).focusable(true)
                .h(27.0).px(8.0).center().border(2.0, if doomed { t.accent_hi } else { t.line_dim }).fill(if doomed { t.accent_hi } else { t.bar }).focus_ring(2.0, 2.0, t.focus)
                .child(text(if doomed { "Sure?" } else { "Delete" }).font(t.body).color(if doomed { t.bar } else { t.text }))
                .on_press(move |s: &mut State| s.delete_tag(files, &doom)))
    };
    let mut list = col().w_full().gap(6.0);
    list = list.child(text("TASK TAGS").font(t.body).color(t.title));
    if s.tags.is_empty() {
        list = list.child(text("No task has a tag yet.").font(t.body).color(t.muted));
    }
    for g in &s.tags {
        list = list.child(line(false, &g.name, g.color, g.tasks));
    }
    list = list.child(el().h(11.0)).child(text("FILE TAGS").font(t.body).color(t.title));
    if s.media_tags.is_empty() {
        list = list.child(text("No file has a tag yet.").font(t.body).color(t.muted));
    }
    for (name, count) in &s.media_tags {
        list = list.child(line(true, name, s.file_tag_color(name), *count));
    }
    let inner = col().w_full().padding(22.0).gap(16.0)
        .child(text("Tags").font(t.heading).color(t.title))
        .child(text("Renaming a tag to the name of another one joins the two. Deleting takes the tag off every task or file; the tasks and files stay.").font(t.body).color(t.muted).w_full().wrap_anywhere())
        .child(col().key("tags-scroll").w_full().max_h(396.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)))
        .child(row().w_full().child(spacer()).child(button(t, "prompt-cancel", "Close", false, false).on_press(|s: &mut State| s.prompt_cancel())));
    let dialog = col().key("prompt").role("dialog").label("Tags").w(640.0).max_w(t.window.0 - 44.0)
        .modal(true, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

/// The dialog that picks what the open task or block links to.
fn link_dialog(s: &State, t: &Theme) -> El {
    let draft: Option<&Draft> = s.tab.kind().and_then(|kind| s.draft(kind));
    let taken = |id: &str| draft.is_some_and(|d| d.id == id || d.links.iter().any(|l| l.id == id));
    let pick = |key: String, kind: &str, title: String| {
        row().key(key).role("button").label(format!("Link to {kind} {title}")).focusable(true)
            .w_full().h(33.0).px(8.0).gap(8.0).items_center().fill(t.panel).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(tag(t, kind, t.muted))
            .child(text(title).font(t.body).color(t.text).truncate())
    };
    let mut list = col().w_full().gap(4.0);
    let mut any = false;
    if let Some(rel) = s.link_file_candidate().filter(|rel| !draft.is_some_and(|d| d.links.iter().any(|l| l.kind == Kind::File && Path::new(&l.title) == rel))) {
        let file = rel.clone();
        list = list.child(pick("pick-file".to_string(), "file", rel.display().to_string()).on_press(move |s: &mut State| s.link_to(None, Some(file.clone()))));
        any = true;
    }
    let others = s.blocks.iter().map(|b| (&b.id, &b.title, "block"))
        .chain(s.documents.iter().map(|d| (&d.id, &d.title, "document")))
        .chain(s.tasks.iter().map(|x| (&x.id, &x.title, "task")));
    for (id, title, kind) in others {
        if !taken(id) {
            let other = id.clone();
            list = list.child(pick(format!("pick:{id}"), kind, title.clone()).on_press(move |s: &mut State| s.link_to(Some(other.clone()), None)));
            any = true;
        }
    }
    if !any {
        list = list.child(text("Nothing to link to yet. Add a task or a block, or open a file in Files.").font(t.body).color(t.muted));
    }
    let inner = col().w_full().padding(22.0).gap(22.0)
        .child(text("Link to").font(t.heading).color(t.title))
        .child(text("Files: open one in the Files section first, then come back.").font(t.body).color(t.muted))
        .child(col().key("pick-scroll").w_full().max_h(297.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)))
        .child(row().w_full().child(button(t, "prompt-cancel", "Cancel", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel())));
    let dialog = col().key("prompt").role("dialog").label("Link to").w(640.0).max_w(t.window.0 - 44.0)
        .modal(true, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

/// The list of design documents, with the field that adds one.
fn document_list(s: &State, t: &Theme) -> El {
    let field = boxed_input(t, &s.new_title, "document-new", "New document", "New document")
        .on_edit(|s: &mut State| &mut s.new_title)
        .on_submit(|s: &mut State, _| s.add_document());
    let add = row().w_full().gap(4.0).pt(8.0).items_center()
        .child(el().grow(1.0).min_w(0.0).px(8.0).py(5.0).fill(t.paper).border(2.0, t.muted).child(field))
        .child(small_button(t, "document-add".to_string(), "+", "Add (Return)").on_press(|s: &mut State| s.add_document()));
    let mut list = col().key("document-list").role("list").label("Design documents").w_full().gap(4.0).padding(4.0);
    if s.root.is_none() {
        list = list.child(text("Choose a project folder first.").font(t.body).color(t.muted));
    } else if s.documents.is_empty() {
        list = list.child(text("No design documents yet.").font(t.body).color(t.muted));
    }
    for d in &s.documents {
        let (here, id) = (s.document.as_ref() == Some(&d.id), d.id.clone());
        let mut item = row().key(format!("document:{}", d.id)).role("button").label(d.title.clone()).focusable(true)
            .w_full().h(37.0).px(6.0).gap(8.0).items_center()
            .border(2.0, if here { t.focus } else { t.focus.alpha(0.0) })
            .fill(if here { t.selected } else { t.panel }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(el().grow(1.0).min_w(0.0).child(text(d.title.clone()).font(t.body).color(t.text).truncate()))
            .on_press(move |s: &mut State| s.select_document(&id));
        if d.stale {
            item = item.child(tag(t, "stale", t.accent_hi));
        }
        if let Some(label) = s.export_state(&d.id).tag() {
            item = item.child(tag(t, label, t.muted));
        }
        list = list.child(item);
    }
    let inner = col().w_full().grow(1.0).min_h(0.0).padding(16.0)
        .child(col().w_full().pb(11.0).border_sides([0.0, 0.0, 2.0, 0.0], t.line_dim)
            .child(text("GDD").font(t.body).color(t.title))
            .child(add))
        .child(col().key("document-scroll").w_full().grow(1.0).min_h(0.0).pt(7.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)));
    col().key("tree-panel").w(s.settings.tree_width as f32).h_full().child(t.frame(t.line, t.panel, inner))
}

/// The open design document: its sections (blocks at a version) and the assembled text.
fn document_panel(s: &State, t: &Theme) -> El {
    let Some(d) = s.open_document() else {
        let inner = col().w_full().grow(1.0).center().child(text("Add a design document or select one.").font(t.body).color(t.ink_muted));
        return col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.muted, t.paper, inner));
    };
    let paper_button = |key: String, name: &str, help: &str| {
        el().key(key).role("button").label(help.to_string()).help(help.to_string()).focusable(true)
            .h(27.0).min_w(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text(name.to_string()).font(t.body).color(t.ink))
    };
    let dim = |on: bool, b: El| b.disabled(!on).opacity(if on { 1.0 } else { 0.45 });
    let header = row().mx(22.0).h(72.0).gap(11.0).items_center().border_sides([0.0, 0.0, 2.0, 0.0], t.ink)
        .child(icon(icons::FILE, (11.0, 10.0), 2.0, t.ink))
        .child(el().grow(1.0).min_w(0.0).child(text(d.title.clone()).key("document-title").font(t.heading).color(t.ink).truncate()))
        .child(paper_button("document-rename".to_string(), "Rename", "Rename the document").on_press(|s: &mut State| s.ask_rename_document()))
        .child(paper_button("document-delete".to_string(), "Delete", "Delete the document").on_press(|s: &mut State| s.ask_delete_document()))
        .child(button(t, "document-export", "Export", true, true).help("Write the document as a Markdown file into documents/")
            .on_press(|s: &mut State| s.export_document()));

    let last = s.sections.len().saturating_sub(1);
    let mut sections = col().key("sections").role("list").label("Sections").w_full().gap(4.0);
    for (i, section) in s.sections.iter().enumerate() {
        let mut line = row().key(format!("section:{i}")).w_full().h(33.0).gap(8.0).items_center()
            .child(text(format!("{}.", i + 1)).font(t.body).color(t.ink_muted))
            .child(el().grow(1.0).min_w(0.0).child(text(section.title.clone()).font(t.body).color(t.ink).truncate()))
            .child(tag(t, &format!("v{}", section.version), t.ink_muted));
        if section.stale() {
            line = line.child(tag(t, "stale", t.accent))
                .child(paper_button(format!("section-update:{i}"), &format!("Update to v{}", section.latest), "Take the newest version of the block")
                    .on_press(move |s: &mut State| s.update_sections(Some(i))));
        }
        line = line
            .child(dim(i > 0, paper_button(format!("section-up:{i}"), "^", "Move up")).on_press(move |s: &mut State| s.move_section(i, -1)))
            .child(dim(i < last, paper_button(format!("section-down:{i}"), "v", "Move down")).on_press(move |s: &mut State| s.move_section(i, 1)))
            .child(paper_button(format!("section-remove:{i}"), "x", "Remove from the document").on_press(move |s: &mut State| s.remove_section(i)));
        sections = sections.child(line);
    }
    if s.sections.is_empty() {
        sections = sections.child(text("No sections yet. Add design blocks in the order they should read.").font(t.body).color(t.ink_muted));
    }
    let mut tools = row().w_full().gap(8.0).items_center()
        .child(paper_button("section-add".to_string(), "+ Block", "Add a design block as a section").on_press(|s: &mut State| s.ask_add_section()));
    if d.stale {
        tools = tools.child(paper_button("sections-update".to_string(), "Update all", "Take the newest version of every block").on_press(|s: &mut State| s.update_sections(None)))
            .child(text("Some blocks changed after they were added.").key("document-stale").font(t.body).color(t.accent));
    }
    let has_text = !s.sections.is_empty();
    tools = tools.child(spacer())
        .child(dim(has_text, paper_button("document-ai-format".to_string(), "AI format", "Ask the AI provider to format this document, adding nothing. You confirm before anything is sent."))
            .on_press(|s: &mut State| s.ask_ai(Mode::Format)))
        .child(dim(has_text, paper_button("document-ai-ideas".to_string(), "AI ideas", "Ask the AI provider for suggestions about this document. You confirm before anything is sent."))
            .on_press(|s: &mut State| s.ask_ai(Mode::Suggest)))
        .child(dim(has_text, paper_button("document-ai-lore".to_string(), "AI lore check", "Ask the AI provider where this document contradicts itself, with a glossary of its names. You confirm before anything is sent."))
            .on_press(|s: &mut State| s.ask_ai(Mode::Lore)))
        .child(dim(has_text, paper_button("document-ai-tasks".to_string(), "AI tasks", "Ask the AI provider which tasks this document calls for. You confirm before anything is sent; the tasks wait in the Inbox."))
            .on_press(|s: &mut State| s.ask_ai(Mode::Tasks)))
        .child(dim(has_text, paper_button("document-ai-generate".to_string(), "AI generate", "Ask the AI provider for ideas, hypotheses, names or gameplay situations from this document. You pick which and confirm before anything is sent; the reply waits in the Inbox."))
            .on_press(|s: &mut State| s.ask_ai(Mode::Generate(crate::ai::Gen::Ideas))))
        .child({
            let source = crate::app::Source::Item(crate::find::Ref::Document(d.id.clone()));
            dim(has_text, paper_button("document-picture".to_string(), "AI picture", "Opens the picture form in Concepts Only with this document as what the picture shows. Nothing is sent."))
                .on_press(move |s: &mut State| s.picture_from(source.clone()))
        });
    let mut meta = col().mx(22.0).py(11.0).gap(11.0).border_sides([0.0, 0.0, 2.0, 0.0], t.ink_muted)
        .child(col().key("sections-scroll").w_full().max_h(185.0).scroll(ScrollSpec { stick_bottom: false }).child(sections).scroll_bar_styled(bars(t, true)))
        .child(tools);
    let file = d.exported.as_ref().map(|(path, _)| path.as_str()).unwrap_or_default();
    let export = match s.export_state(&d.id) {
        document::Export::Never | document::Export::Current => None,
        document::Export::Behind => Some(format!("The exported file {file} is older than this document. Export again to bring it up to date.")),
        document::Export::Edited => Some(format!("The exported file {file} was changed after the export. Exporting again replaces those changes (after a confirmation).")),
        document::Export::Missing => Some(format!("The exported file {file} is gone. Export again to write it.")),
    };
    if let Some(note) = export {
        meta = meta.child(text(note).key("document-export-state").font(t.body).color(t.accent).w_full().wrap_anywhere());
    }

    // The assembled text is read-only: it has no edit handler, and changes are made in the blocks.
    let preview = text_input(&s.assembled, t.body).key("document-preview").label("Assembled document (read-only)").color(t.ink)
        .w_full().caret(t.accent_hi, t.focus.alpha(0.45));
    let preview = decorated(preview, &s.assembled, Path::new(""), t, s);
    let inner = col().w_full().grow(1.0).min_h(0.0)
        .child(header)
        .child(meta)
        .child(col().key("document-scroll-preview").w_full().grow(1.0).min_h(0.0).px(22.0).py(16.0).scroll(ScrollSpec { stick_bottom: false }).child(preview).scroll_bar_styled(bars(t, true)));
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line, t.paper, inner))
}

/// One line of a statistics card: a name and its number.
fn stat(t: &Theme, key: &str, name: &str, value: String, color: Color) -> El {
    row().w_full().gap(11.0).items_center()
        .child(el().grow(1.0).min_w(0.0).child(text(name.to_string()).font(t.body).color(t.muted).truncate()))
        .child(text(value).key(format!("stat:{key}")).font(t.body).color(color))
}

/// A row of segments as wide as their counts; nothing when all are zero.
fn share_bar(t: &Theme, parts: &[(usize, Color)]) -> El {
    let mut bar = row().w_full().h(11.0).a11y_hidden();
    if parts.iter().all(|(n, _)| *n == 0) {
        return bar.fill(t.line_dim);
    }
    for (n, color) in parts.iter().filter(|(n, _)| *n > 0) {
        bar = bar.child(el().grow(*n as f32).w(0.0).h_full().fill(*color));
    }
    bar
}

/// Statistics: what generation cost, per provider, for the last 30 days and in all.
fn spending(s: &State, t: &Theme) -> El {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut out = col().w_full().gap(8.0);
    if s.spending.is_empty() {
        return out.child(text("Nothing generated through a paid provider yet. Requests are counted from this version on.").key("spending-none").font(t.body).color(t.muted).w_full().wrap_anywhere());
    }
    for (key, title, since) in [("month", "Last 30 days", now.saturating_sub(30 * 24 * 3600)), ("all", "All time", 0)] {
        out = out.child(text(title).font(t.body).color(t.muted));
        let lines = crate::spend::summary(&s.spending, since);
        if lines.is_empty() {
            out = out.child(text("Nothing.").font(t.body).color(t.muted));
        }
        for line in lines {
            out = out.child(row().key(format!("spending:{key}:{}", line.provider)).w_full().gap(11.0).items_start()
                .child(el().w(198.0).child(text(line.provider.clone()).font(t.body).color(t.text).truncate()))
                .child(el().w(286.0).child(text(format!("{} requests, {} results", line.requests, line.results)).font(t.body).color(t.text).truncate()))
                .child(el().grow(1.0).min_w(0.0).child(text(line.cost()).font(t.body).color(if line.reported == 0 { t.muted } else { t.accent_hi }).w_full().wrap_anywhere())));
        }
    }
    out.child(text("Only what a provider itself reports is counted: Leonardo names API credits, OpenAI names tokens, and a provider that names nothing is counted by requests only. CedarHub holds no price list, so nothing here is turned into money; the provider's own billing page has the money.")
        .key("spending-note").font(t.body).color(t.muted).w_full().wrap_anywhere())
}

fn stat_card(t: &Theme, key: &str, title: &str, body: El) -> El {
    col().key(format!("stats-{key}")).role("group").label(title.to_string()).grow(1.0).w(0.0).min_w(0.0).padding(16.0).gap(11.0)
        .border(2.0, t.line).fill(t.panel)
        .child(text(title.to_uppercase()).font(t.body).color(t.title))
        .child(body)
}

/// Gallery: every folder of the project. A press shows its media; a tile dropped on a folder
/// moves the file there.
fn media_list(s: &State, t: &Theme) -> El {
    let mut list = col().key("media-folders").role("list").label("Folders").w_full().gap(2.0).padding(4.0);
    if s.root.is_none() {
        list = list.child(text("Choose a project folder first.").font(t.body).color(t.muted));
    }
    for (f, parent) in s.media_tree() {
        let (here, target) = (f.rel == s.media_dir, s.media_drag.is_some() && s.media_drop.as_ref() == Some(&f.rel));
        let depth = f.rel.components().count();
        let name = if depth == 0 { s.root.as_ref().map(|r| r.name()).unwrap_or_default() } else { f.rel.file_name().unwrap_or_default().to_string_lossy().into_owned() };
        let (open, hover, leave, drop, fold) = (f.rel.clone(), f.rel.clone(), f.rel.clone(), f.rel.clone(), f.rel.clone());
        let folded = s.media_collapsed.contains(&f.rel);
        let game = s.game_dirs.contains(&f.rel);
        let chevron = if parent {
            el().key(path_key("media-fold", &f.rel)).role("button").label(if folded { format!("Show the folders in {name}") } else { format!("Hide the folders in {name}") }).focusable(true)
                .size(22.0, 27.0).center().focus_ring(2.0, 0.0, t.focus)
                .child(if folded { icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 2.0, t.muted) } else { icon(icons::CHEVRON_DOWN, (5.0, 3.0), 2.0, t.muted) })
                .on_press(move |s: &mut State| s.toggle_media_folder(&fold))
        } else {
            el().size(22.0, 27.0)
        };
        list = list.child(row().key(path_key("media-folder", &f.rel)).role("button").label(format!("{name}, {} media files", f.items)).focusable(true)
            .w_full().h(33.0).pl(2.0 + depth as f32 * 16.0).pr(8.0).gap(4.0).items_center()
            .border(2.0, if target { t.accent_hi } else if here { t.focus } else { t.focus.alpha(0.0) })
            .fill(if here || target { t.selected } else { t.panel }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(chevron)
            .child(layered(&[(icons::FOLDER, t.folder), (icons::FOLDER_SHADE, t.folder_shade)], (11.0, 8.0), 2.0))
            .child(el().grow(1.0).min_w(0.0).pl(4.0).child(text(name).font(t.body).color(if game { t.accent_hi } else if f.items == 0 && !here { t.muted } else { t.text }).truncate()))
            .children(game.then(|| game_badge(t, &f.rel)))
            .child(text(if f.items == 0 { String::new() } else { f.items.to_string() }).font(t.body).color(t.muted))
            .on_press(move |s: &mut State| s.open_media_dir(&open))
            .on_payload_hover(move |s: &mut State, h: &PayloadHover, _| match h.phase() {
                PayloadHoverPhase::Leave => if s.media_drop.as_ref() == Some(&leave) { s.media_drop = None },
                _ => {
                    track(s, h);
                    s.media_drop = Some(hover.clone());
                }
            })
            .on_payload_drop_as(move |s: &mut State, file: &MediaDrag, _, _| s.move_media(&file.0, &drop)));
    }
    if s.media_partial {
        list = list.child(text("The project has more folders than the list shows.").font(t.body).color(t.accent_hi).w_full().wrap_anywhere());
    }
    let inner = col().w_full().grow(1.0).min_h(0.0).padding(16.0)
        .child(row().w_full().pb(8.0).gap(8.0).items_center().border_sides([0.0, 0.0, 2.0, 0.0], t.line_dim)
            .child(text("FOLDERS").font(t.body).color(t.title))
            .child(spacer())
            .child(el().key("media-fold-all").role("button").label(if s.media_collapsed.is_empty() { "Collapse hierarchy: fold every folder" } else { "Unfold every folder" })
                .help(if s.media_collapsed.is_empty() { "Collapse hierarchy: fold every folder" } else { "Unfold every folder" }).focusable(true)
                .h(33.0).min_w(33.0).px(8.0).center().border(2.0, t.line_dim).fill(t.bar).hover_fill(t.selected).focus_ring(2.0, 2.0, t.focus)
                .child(icon(icons::COLLAPSE, (7.0, 7.0), 2.0, t.text))
                .on_press(|s: &mut State| s.fold_media_tree()))
            .child(small_button(t, "media-new-folder".to_string(), "+", "New folder in the shown folder").on_press(|s: &mut State| s.ask_media_folder()))
            .children((!s.media_dir.as_os_str().is_empty() && !s.locked(&s.media_dir)).then(|| small_button(t, "media-delete-folder".to_string(), "Del", "Delete the shown folder and everything in it (asks first)")
                .on_press(|s: &mut State| s.ask_delete_media_folder()))))
        .child(col().key("media-folders-scroll").w_full().grow(1.0).min_h(0.0).pt(8.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)));
    col().w(s.settings.tree_width as f32).h_full().child(t.frame(t.line, t.panel, inner))
}

/// Gallery: the media of the shown folder as tiles, with the order and the kind filter above.
fn media_panel(s: &State, t: &Theme, scale: f32) -> El {
    // An opened file is shown here, in place of the tiles, until Back.
    if let (true, Some(asset)) = (s.media_view, &s.asset) {
        return asset_panel(s, asset, t);
    }
    let chip = |key: String, label: &str, on: bool| el().key(key).role("radio").label(label.to_string()).focusable(true).checked(on)
        .h(27.0).px(8.0).center().border(2.0, t.ink).fill(if on { t.ink } else { t.paper }).focus_ring(2.0, 2.0, t.accent_hi)
        .child(text(label.to_string()).font(t.body).color(if on { t.paper } else { t.ink }));
    let mut kinds = row().gap(4.0).items_center().child(chip("media-kind:all".to_string(), "All", s.media_filter.is_none()).on_press(|s: &mut State| s.set_media_filter(None)));
    for k in crate::media::Kind::ALL {
        if s.media_items.iter().any(|i| i.kind == k) {
            kinds = kinds.child(chip(format!("media-kind:{}", k.label()), k.label(), s.media_filter == Some(k)).on_press(move |s: &mut State| s.set_media_filter(Some(k))));
        }
    }
    let mut sorts = row().gap(4.0).items_center().child(text("Sort").font(t.body).color(t.ink_muted));
    for by in crate::media::Sort::ALL {
        let on = s.media_sort == by;
        let label = if on { format!("{} {}", by.label(), if s.media_desc { "v" } else { "^" }) } else { by.label().to_string() };
        sorts = sorts.child(chip(format!("media-sort:{}", by.label()), &label, on).help("Order by this; press again to turn the order around").on_press(move |s: &mut State| s.set_media_sort(by)));
    }
    let shown: Vec<_> = s.shown_media().collect();
    let searching = s.media_found.is_some();
    let title = if searching { format!("Found: {}", s.media_query.text.trim()) } else if s.media_dir.as_os_str().is_empty() { "Project folder".to_string() } else { s.media_dir.display().to_string() };
    // The search goes through the media of the whole project: names and tags.
    let paper_button = |key: &str, label: &str, help: &str| el().key(key.to_string()).role("button").label(help.to_string()).help(help.to_string()).focusable(true)
        .h(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
        .child(text(label.to_string()).font(t.body).color(t.ink));
    let mut search = row().key("media-search-row").w_full().gap(8.0).items_center()
        .child(el().grow(1.0).min_w(0.0).max_w(440.0).child(in_box(t, boxed_input(t, &s.media_query, "media-search", "Search the project's media by name and tag", "Search: words of a name, or #tag")
            .on_edit(|s: &mut State| &mut s.media_query)
            .on_submit(|s: &mut State, _| s.search_media())).w_full()))
        .child(paper_button("media-find", "Find", "Look through the media of the whole project").on_press(|s: &mut State| s.search_media()));
    if searching {
        search = search.child(paper_button("media-search-clear", "Clear", "Back to the folder").on_press(|s: &mut State| s.clear_search()));
    }
    let mut header = col().mx(22.0).py(11.0).gap(11.0).border_sides([0.0, 0.0, 2.0, 0.0], t.ink)
        .child(row().w_full().gap(11.0).items_center()
            .child(el().grow(1.0).min_w(0.0).child(text(title).key("media-title").font(t.heading).color(t.ink).truncate()))
            .child(text(format!("{} files, {}", shown.len(), crate::stats::size(shown.iter().map(|i| i.bytes).sum()))).key("media-count").font(t.body).color(t.ink_muted)))
        .child(search);
    if !s.media_tags.is_empty() {
        let mut chips = row().key("media-tags").role("group").label("File tags").w_full().gap(4.0).items_center().flex_wrap()
            .child(text("Tags").font(t.body).color(t.ink_muted));
        for (name, count) in s.media_tags.iter().take(40) {
            let (pick, on) = (name.clone(), s.media_query.text.trim().eq_ignore_ascii_case(&format!("#{name}")) && searching);
            let mut chip = tag_chip(t, &format!("{name} {count}"), s.file_tag_color(name)).key(format!("media-tag:{name}")).role("button")
                .label(format!("Show the {count} files tagged {name}")).focusable(true).focus_ring(2.0, 2.0, t.accent_hi);
            if on {
                chip = chip.border(2.0, t.ink);
            }
            chips = chips.child(chip.on_press(move |s: &mut State| s.search_tag(&pick)));
        }
        chips = chips.child(el().key("media-tags-edit").role("button").label("Edit tags").help("Rename or delete tags").focusable(true)
            .h(22.0).px(6.0).center().border(2.0, t.ink_muted).hover_fill(t.paper_inset).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text("Edit...").font(t.small).color(t.ink))
            .on_press(|s: &mut State| s.open_tag_editor()));
        header = header.child(chips);
    }
    // Stars: at least so many, or none at all. Tile size: small, middle, large.
    let mut stars = row().key("media-stars").role("radiogroup").label("Stars").gap(4.0).items_center().child(text("Stars").font(t.body).color(t.ink_muted))
        .child(chip("media-stars:any".to_string(), "Any", s.media_stars.is_none()).on_press(|s: &mut State| s.set_media_stars(None)));
    for (n, label, help) in [(1, "1+", "One star or more"), (2, "2+", "Two stars or more"), (3, "3", "Three stars"), (0, "None", "Files without stars")] {
        stars = stars.child(chip(format!("media-stars:{n}"), label, s.media_stars == Some(n)).help(help).on_press(move |s: &mut State| s.set_media_stars(Some(n))));
    }
    let mut sizes = row().key("media-tiles").role("radiogroup").label("Tile size").gap(4.0).items_center().child(text("Tiles").font(t.body).color(t.ink_muted));
    for (id, label, help) in [("s", "S", "Small tiles"), ("", "M", "Middle tiles"), ("l", "L", "Large tiles")] {
        sizes = sizes.child(chip(format!("media-tile:{}", if id.is_empty() { "m" } else { id }), label, s.settings.media_tile == id).help(help).on_press(move |s: &mut State| s.set_media_tile(id)));
    }
    let header = header.child(row().w_full().gap(16.0).items_center().flex_wrap().child(kinds).child(spacer()).child(sorts))
        .child(row().w_full().gap(16.0).items_center().flex_wrap().child(stars).child(spacer()).child(sizes));
    // The file commands act on the ticked tiles. The Unity project is only read, so it gets none.
    let locked = !searching && s.locked(&s.media_dir);
    let picked = s.picked().len();
    let command = |key: &str, label: &str, help: &str, on: bool| el().key(key.to_string()).role("button").label(help.to_string()).help(help.to_string()).focusable(on).disabled(!on)
        .h(27.0).px(8.0).center().border(2.0, t.ink).opacity(if on { 1.0 } else { 0.4 }).focus_ring(2.0, 2.0, t.accent_hi)
        .child(text(label.to_string()).font(t.body).color(t.ink));
    let header = if locked {
        header.child(row().key("media-read-only").w_full().gap(11.0).items_center()
            .child(game_badge(t, &s.media_dir))
            .child(text("The Unity project of the game. CedarHub only reads it: change it in Unity.").font(t.body).color(t.ink_muted)))
    } else {
        header.child(row().key("media-commands").w_full().gap(8.0).items_center().flex_wrap()
            .child(command("media-pick-all", if picked > 0 && picked == shown.len() { "Select none" } else { "Select all" }, "Tick every file shown, or none", !shown.is_empty()).on_press(|s: &mut State| s.pick_all()))
            .child(text(if picked == 0 { "Tick files to change them".to_string() } else { format!("{picked} selected") }).key("media-picked").font(t.body).color(t.ink_muted))
            .child(spacer())
            .child(command("media-rename", "Rename", "Rename the one ticked file", picked == 1).on_press(|s: &mut State| s.ask_media_rename()))
            .child(command("media-batch", "Rename by rule", "Rename the ticked files by a rule", picked > 0).on_press(|s: &mut State| s.ask_batch_rename()))
            .child(command("media-delete", "Delete", "Delete the ticked files", picked > 0).on_press(|s: &mut State| s.ask_media_delete())))
    };

    let tile = s.tile();
    let mut grid = row().key("media-grid").w_full().flex_wrap().gap(11.0);
    for item in shown.iter().take(s.media_shown) {
        let thumb = matches!(item.kind, crate::media::Kind::Image | crate::media::Kind::Model).then(|| s.thumb(&item.rel, scale)).flatten();
        let picture = match item.kind {
            crate::media::Kind::Model if thumb.is_some() => el().key(path_key("media-model", &item.rel)).size(tile, tile * 0.75).fill(t.paper)
                .children(thumb.map(|image| el().w_full().h_full().pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear))),
            crate::media::Kind::Image => match thumb {
                Some(image) => el().size(tile, tile * 0.75).pixels_fit(image.pixels(), SurfaceFit::Fit),
                None => el().size(tile, tile * 0.75).center().child(text("?").font(t.heading).color(t.ink_muted)),
            },
            kind => {
                let (word, color) = match kind {
                    crate::media::Kind::Sound => ("SOUND", t.tags[1]),
                    crate::media::Kind::Video => ("VIDEO", t.tags[3]),
                    _ if s.preview_waits(&item.rel) => ("DRAWING", t.tags[2]),
                    _ => ("MODEL", t.tags[2]),
                };
                el().size(tile, tile * 0.75).center().fill(t.paper).border(2.0, color).child(text(word).font(t.body).color(color))
            }
        };
        let (open, drag, start, pick) = (item.rel.clone(), item.rel.clone(), item.rel.clone(), item.rel.clone());
        let lifted = s.media_drag.as_ref() == Some(&item.rel);
        let lift_name = item.name.clone();
        let ticked = s.media_picked.contains(&item.rel);
        let face = col().key(path_key("media", &item.rel)).role("button").label(format!("Open {}", item.name)).help("Press to open; drag onto a folder to move it there").focusable(true)
            .w_full().gap(6.0).focus_ring(2.0, 2.0, t.accent_hi)
            .child(picture)
            .child(text(item.name.clone()).font(t.small).color(t.ink).truncate())
            // Shift ticks a range, Cmd ticks this one; a plain press opens.
            .on_press_tx(move |s: &mut State, tx| {
                let mods = tx.mods();
                if locked {
                    s.open_media(&open, tx)
                } else if mods.shift {
                    s.pick_range(&open)
                } else if mods.cmd || mods.ctrl {
                    s.toggle_pick(&open)
                } else {
                    s.open_media(&open, tx)
                }
            })
            .drag_payload(MediaDrag(drag)).drag_preview_label(item.name.clone())
            .on_payload_drag_start(move |s: &mut State, _, _| {
                s.lift(&lift_name, Some(&start));
                s.media_drag = Some(start.clone());
            })
            .on_payload_drag_end(|s: &mut State, _, _| {
                (s.media_drag, s.media_drop) = (None, None);
                s.drop_ghost();
            });
        let tick = el().key(path_key("media-pick", &item.rel)).role("checkbox").label(format!("Select {}", item.name)).focusable(true).checked(ticked)
            .size(16.0, 16.0).center().border(2.0, t.ink).fill(if ticked { t.ink } else { t.paper }).focus_ring(2.0, 2.0, t.accent_hi)
            .children(ticked.then(|| icon(icons::CHECK, (8.0, 8.0), 1.0, t.paper)))
            .on_press_tx(move |s: &mut State, tx| if tx.mods().shift { s.pick_range(&pick) } else { s.toggle_pick(&pick) });
        let place = item.rel.clone();
        grid = grid.child(col().key(path_key("media-tile", &item.rel)).w(tile + 20.0)
            .on_layout(move |s: &mut State, r| { s.media_rects.insert(place.clone(), r); }).padding(8.0).gap(6.0).fill(if ticked { t.paper } else { t.paper_inset }).border(2.0, if ticked { t.ink } else { t.ink_muted }).hover_fill(t.paper)
            .opacity(if lifted { 0.45 } else { 1.0 })
            .child(face)
            .child(row().w_full().gap(6.0).items_center()
                .children((!locked).then_some(tick))
                .child(text(crate::stats::size(item.bytes)).font(t.small).color(t.ink_muted))
                .child(spacer())
                .children((0..s.stars(&item.rel)).map(|_| icon(icons::STAR, (7.0, 7.0), 1.0, t.accent)))));
    }
    let mut body = col().key("media-body").w_full().gap(16.0).pr(16.0)
        .on_layout(|s: &mut State, r| s.media_origin = [r[0], r[1]]);
    if !locked && !shown.is_empty() {
        // A drag that starts between the tiles draws a rectangle; the tiles it touches are
        // ticked (added to the ticked ones while Shift or Cmd is held).
        body = body.on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| {
            let at = [s.media_origin[0] + d.x, s.media_origin[1] + d.y];
            match d.phase {
                Phase::Down => {
                    let mods = tx.mods();
                    s.marquee_start(at, mods.shift || mods.cmd || mods.ctrl);
                }
                Phase::Move => s.marquee_move(at),
                Phase::Up => s.marquee = None,
            }
        });
    }
    if shown.is_empty() {
        body = body.child(text(if s.root.is_none() { "Choose a project folder first." } else { "No pictures, sounds, videos or models in this folder." }).key("media-empty").font(t.body).color(t.ink_muted));
    } else {
        body = body.child(grid);
    }
    if shown.len() > s.media_shown {
        body = body.child(row().w_full().gap(11.0).items_center()
            .child(el().key("media-more").role("button").label("Show more").focusable(true)
                .h(27.0).px(8.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
                .child(text("More").font(t.body).color(t.ink))
                .on_press(|s: &mut State| s.media_shown += crate::app::MEDIA_PAGE))
            .child(text(format!("Showing {} of {}", s.media_shown, shown.len())).font(t.body).color(t.ink_muted)));
    }
    // The rectangle stands over the tiles.
    if let Some(([x0, y0, x1, y1], _)) = s.marquee.as_ref().filter(|_| !locked) {
        let (x, y) = (x0.min(*x1) - s.media_origin[0], y0.min(*y1) - s.media_origin[1]);
        body = body.child(el().key("media-marquee").absolute(x, y).size((x1 - x0).abs(), (y1 - y0).abs())
            .fill(t.accent_hi.alpha(0.15)).border(2.0, t.accent_hi).border_dash(4.0, 4.0));
    }
    let inner = col().w_full().grow(1.0).min_h(0.0)
        .child(header)
        .child(col().key("media-scroll").w_full().grow(1.0).min_h(0.0).px(22.0).py(16.0).scroll(ScrollSpec { stick_bottom: false }).child(body).scroll_bar_styled(bars(t, true)));
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line, t.paper, inner))
}

/// Statistics: the tracker, the design texts and the project's files in numbers. It only reads.
fn stats_panel(s: &State, t: &Theme) -> El {
    if s.root.is_none() {
        let inner = col().w_full().grow(1.0).center().child(text("Choose a project folder first.").font(t.body).color(t.muted));
        return col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line, t.panel, inner));
    }
    let quiet = |n: usize| if n == 0 { t.muted } else { t.text };
    let alarm = |n: usize| if n == 0 { t.muted } else { t.accent_hi };
    let body = || col().w_full().gap(6.0);

    // Tracker.
    let k = crate::stats::tracker(&s.tasks, &s.tags, &s.today);
    let status_colors = [t.muted, t.tags[4], t.accent_hi, t.tags[2]];
    let parts: Vec<(usize, Color)> = k.by_status.iter().enumerate().map(|(i, (_, n))| (*n, status_colors[i % status_colors.len()])).collect();
    let mut tracker = body()
        .child(row().w_full().gap(11.0).items_end()
            .child(text(k.open.to_string()).key("stat:open").font(t.display).color(t.text))
            .child(text(format!("open of {}", k.total)).font(t.body).color(t.muted)))
        .child(share_bar(t, &parts));
    for (i, (name, n)) in k.by_status.iter().enumerate() {
        tracker = tracker.child(row().w_full().gap(8.0).items_center()
            .child(el().size(11.0, 11.0).fill(status_colors[i % status_colors.len()]))
            .child(el().grow(1.0).min_w(0.0).child(text(name.to_string()).font(t.body).color(t.muted)))
            .child(text(n.to_string()).key(format!("stat:status-{}", store::TASK_STATUSES[i].0)).font(t.body).color(quiet(*n))));
    }
    let tracker = tracker
        .child(el().w_full().h(2.0).fill(t.line_dim))
        .child(stat(t, "overdue", "Overdue", k.overdue.to_string(), alarm(k.overdue)))
        .child(stat(t, "due-soon", "Due in 7 days", k.due_soon.to_string(), quiet(k.due_soon)))
        .child(stat(t, "high", "High priority, open", k.high_priority.to_string(), quiet(k.high_priority)))
        .child(stat(t, "no-date", "Open, no due date", k.no_due_date.to_string(), quiet(k.no_due_date)));

    let mut pace = body()
        .child(stat(t, "done-7", "Done in 7 days", k.done_7_days.to_string(), quiet(k.done_7_days)))
        .child(stat(t, "done-30", "Done in 30 days", k.done_30_days.to_string(), quiet(k.done_30_days)))
        .child(stat(t, "created-7", "Created in 7 days", k.created_7_days.to_string(), quiet(k.created_7_days)));
    if let Some((title, day)) = &k.oldest_open {
        pace = pace.child(el().w_full().h(2.0).fill(t.line_dim))
            .child(text("Oldest open task").font(t.body).color(t.muted))
            .child(text(format!("{title} (since {day})")).key("stat:oldest").font(t.body).color(t.text).w_full().wrap_anywhere());
    }

    let mut tags = body();
    if k.by_tag.is_empty() {
        tags = tags.child(text("No tags yet.").font(t.body).color(t.muted));
    }
    for (name, color, open, all) in &k.by_tag {
        tags = tags.child(row().w_full().gap(11.0).items_center()
            .child(tag_chip(t, name, *color))
            .child(spacer())
            .child(text(format!("{open} open / {all}")).key(format!("stat:tag-{name}")).font(t.body).color(quiet(*all))));
    }
    let tags = tags.child(stat(t, "untagged", "Without a tag", k.untagged.to_string(), quiet(k.untagged)));

    // Design texts.
    let b = crate::stats::blocks(&s.blocks);
    let mut blocks = body()
        .child(stat(t, "blocks", "Blocks", b.total.to_string(), quiet(b.total)))
        .child(share_bar(t, &[(b.draft, t.muted), (b.review, t.accent_hi), (b.done, t.tags[2])]))
        .child(stat(t, "blocks-draft", "Draft", b.draft.to_string(), quiet(b.draft)))
        .child(stat(t, "blocks-review", "In review", b.review.to_string(), quiet(b.review)))
        .child(stat(t, "blocks-final", "Final", b.done.to_string(), quiet(b.done)))
        .child(el().w_full().h(2.0).fill(t.line_dim))
        .child(stat(t, "words", "Words", b.words.to_string(), quiet(b.words)))
        .child(stat(t, "versions", "Versions stored", b.versions.to_string(), quiet(b.versions as usize)))
        .child(stat(t, "blocks-empty", "Empty blocks", b.empty.to_string(), alarm(b.empty)));
    if let Some((title, n)) = &b.most_revised {
        blocks = blocks.child(text(format!("Most revised: {title} (v{n})")).font(t.body).color(t.muted).w_full().wrap_anywhere());
    }

    let stale = s.documents.iter().filter(|d| d.stale).count();
    let count = |state: document::Export| s.documents.iter().filter(|d| s.export_state(&d.id) == state).count();
    let (behind, edited, missing, never) = (count(document::Export::Behind), count(document::Export::Edited), count(document::Export::Missing), count(document::Export::Never));
    let documents = body()
        .child(stat(t, "documents", "GDD documents", s.documents.len().to_string(), quiet(s.documents.len())))
        .child(stat(t, "stale", "With stale sections", stale.to_string(), alarm(stale)))
        .child(el().w_full().h(2.0).fill(t.line_dim))
        .child(stat(t, "export-current", "Exports current", count(document::Export::Current).to_string(), quiet(count(document::Export::Current))))
        .child(stat(t, "export-behind", "Exports behind", behind.to_string(), alarm(behind)))
        .child(stat(t, "export-edited", "Export file edited", edited.to_string(), alarm(edited)))
        .child(stat(t, "export-missing", "Export file gone", missing.to_string(), alarm(missing)))
        .child(stat(t, "export-never", "Never exported", never.to_string(), quiet(never)))
        .child(el().w_full().h(2.0).fill(t.line_dim))
        .child(stat(t, "proposals", "Proposals waiting", s.proposals.len().to_string(), alarm(s.proposals.len())));

    // Files.
    let f = s.files.clone().unwrap_or_default();
    let mut files = body()
        .child(row().w_full().gap(11.0).items_end()
            .child(text(crate::stats::size(f.bytes)).key("stat:bytes").font(t.display).color(t.text))
            .child(text(format!("in {} files, {} folders", f.files, f.folders)).key("stat:files").font(t.body).color(t.muted)));
    let kind_parts: Vec<(usize, Color)> = f.kinds.iter().enumerate().map(|(i, (_, _, bytes))| ((*bytes / 1024).max(1) as usize, t.tags[i % t.tags.len()])).collect();
    files = files.child(share_bar(t, &kind_parts));
    for (i, (name, n, bytes)) in f.kinds.iter().enumerate() {
        files = files.child(row().w_full().gap(8.0).items_center()
            .child(el().size(11.0, 11.0).fill(t.tags[i % t.tags.len()]))
            .child(el().grow(1.0).min_w(0.0).child(text(name.to_string()).font(t.body).color(t.muted).truncate()))
            .child(text(format!("{n} / {}", crate::stats::size(*bytes))).key(format!("stat:kind-{name}")).font(t.body).color(t.text)));
    }
    files = files.child(stat(t, "empty-files", "Empty files", f.empty.to_string(), alarm(f.empty as usize)));
    if f.partial {
        files = files.child(text(format!("The project has more than {} entries; the numbers cover the first ones.", crate::stats::MAX_ENTRIES)).font(t.body).color(t.accent_hi).w_full().wrap_anywhere());
    }

    let mut heavy = body();
    if f.heaviest.is_empty() {
        heavy = heavy.child(text("No files yet.").font(t.body).color(t.muted));
    }
    for (i, (rel, bytes)) in f.heaviest.iter().enumerate() {
        let (open, name) = (rel.clone(), rel.to_string_lossy().into_owned());
        heavy = heavy.child(row().key(format!("heavy:{i}")).role("button").label(format!("Open {name}")).focusable(true)
            .w_full().h(33.0).px(6.0).gap(11.0).items_center().hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(el().grow(1.0).min_w(0.0).child(text(name).font(t.body).color(t.text).truncate()))
            .child(text(crate::stats::size(*bytes)).font(t.body).color(if i == 0 { t.accent_hi } else { t.muted }))
            .on_press_tx(move |s: &mut State, tx| {
                s.set_tab(Tab::Files);
                s.selected = Some(open.clone());
                s.request(Intent::Open(open.clone()), tx);
            }));
    }
    if let Some((folder, bytes)) = &f.largest_folder {
        heavy = heavy.child(el().w_full().h(2.0).fill(t.line_dim))
            .child(stat(t, "largest-folder", &format!("Largest folder: {}", folder.to_string_lossy()), crate::stats::size(*bytes), t.text));
    }

    // Unity project, when the folder holds one.
    let unity = s.unity.as_ref().map(|u| {
        let at = if u.dir.as_os_str().is_empty() { "the project folder".to_string() } else { u.dir.to_string_lossy().into_owned() };
        let n = |v: u64| if v == 0 { t.muted } else { t.text };
        let mut numbers = body()
            .child(row().w_full().gap(11.0).items_end()
                .child(text(u.version.clone()).key("stat:unity-version").font(t.display).color(t.text))
                .child(text(format!("editor, in {at}")).font(t.body).color(t.muted)))
            .child(stat(t, "unity-scenes", "Scenes", u.scenes.to_string(), n(u.scenes)))
            .child(stat(t, "unity-prefabs", "Prefabs", u.prefabs.to_string(), n(u.prefabs)))
            .child(stat(t, "unity-scripts", "Scripts", u.scripts.to_string(), n(u.scripts)))
            .child(stat(t, "unity-materials", "Materials", u.materials.to_string(), n(u.materials)))
            .child(stat(t, "unity-shaders", "Shaders", u.shaders.to_string(), n(u.shaders)))
            .child(stat(t, "unity-animations", "Animations", u.animations.to_string(), n(u.animations)))
            .child(el().w_full().h(2.0).fill(t.line_dim))
            .child(stat(t, "unity-assets", "Files in Assets", format!("{} / {}", u.assets, crate::stats::size(u.bytes)), n(u.assets)));
        if u.partial {
            numbers = numbers.child(text(format!("Assets has more than {} entries; the numbers cover the first ones.", crate::unity::MAX_ENTRIES)).font(t.body).color(t.accent_hi).w_full().wrap_anywhere());
        }
        let mut lists = body().child(text("Build scenes").font(t.body).color(t.muted));
        if u.build_scenes.is_empty() {
            lists = lists.child(text("None in the build list.").font(t.body).color(t.muted));
        }
        for (i, scene) in u.build_scenes.iter().enumerate() {
            lists = lists.child(text(format!("{i}  {scene}")).font(t.body).color(t.text).w_full().truncate());
        }
        lists = lists.child(el().w_full().h(2.0).fill(t.line_dim))
            .child(stat(t, "unity-packages", "Packages", u.packages.len().to_string(), n(u.packages.len() as u64)));
        for (name, version) in &u.packages {
            lists = lists.child(row().w_full().gap(8.0).items_center()
                .child(el().grow(1.0).min_w(0.0).child(text(name.trim_start_matches("com.unity.").to_string()).font(t.body).color(t.muted).truncate()))
                .child(text(version.clone()).font(t.body).color(t.text)));
        }
        row().w_full().gap(16.0).items_start()
            .child(stat_card(t, "unity", "Unity project (read only)", numbers))
            .child(stat_card(t, "unity-lists", "Unity build and packages", lists))
    });

    let head = row().w_full().gap(11.0).items_center()
        .child(text(if s.today.is_empty() { "Numbers as of the last refresh.".to_string() } else { format!("As of {}. Hidden entries (names starting with a dot) and links are not counted.", s.today) }).font(t.body).color(t.muted))
        .child(spacer())
        .child(button(t, "stats-refresh", "Refresh", false, false).help("Read the records and count the files again").on_press(|s: &mut State| s.refresh_stats()));
    let grid = col().w_full().gap(16.0).pr(22.0).pb(4.0)
        .child(head)
        .child(row().w_full().gap(16.0).items_start()
            .child(stat_card(t, "tracker", "Tracker", tracker))
            .child(col().grow(1.0).w(0.0).min_w(0.0).gap(16.0)
                .child(stat_card(t, "pace", "Pace", pace).grow(0.0).w_full())
                .child(stat_card(t, "tags", "Tags", tags).grow(0.0).w_full()))
            .child(stat_card(t, "blocks", "Design blocks", blocks))
            .child(stat_card(t, "documents", "GDD and Inbox", documents)))
        .child(row().w_full().child(stat_card(t, "spending", "Generation spending", spending(s, t))))
        .children(unity)
        .child(row().w_full().gap(16.0).items_start()
            .child(stat_card(t, "files", "Files and assets", files))
            .child(stat_card(t, "heavy", "Heaviest files", heavy)));
    col().key("stats").grow(1.0).h_full().min_w(0.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(grid).scroll_bar_styled(bars(t, false))
}

/// The proposals MCP clients left, oldest first.
fn inbox_list(s: &State, t: &Theme) -> El {
    let mut list = col().key("inbox-list").role("list").label("Proposals").w_full().gap(4.0).padding(4.0);
    if s.root.is_none() {
        list = list.child(text("Choose a project folder first.").font(t.body).color(t.muted));
    } else if s.proposals.is_empty() {
        list = list.child(text("No proposals are waiting.").font(t.body).color(t.muted));
    }
    for p in &s.proposals {
        let (here, id) = (s.proposal.as_ref() == Some(&p.id), p.id.clone());
        let short = match p.action {
            Action::NewTask => "task",
            Action::NewBlock => "block",
            Action::EditBlock => "edit",
        };
        list = list.child(row().key(format!("proposal:{}", p.id)).role("button").label(format!("{}: {}", p.action.label(), p.title)).focusable(true)
            .w_full().h(37.0).px(6.0).gap(8.0).items_center()
            .border(2.0, if here { t.focus } else { t.focus.alpha(0.0) })
            .fill(if here { t.selected } else { t.panel }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(tag(t, short, t.muted))
            .child(el().grow(1.0).min_w(0.0).child(text(p.title.clone()).font(t.body).color(t.text).truncate()))
            .on_press(move |s: &mut State| s.select_proposal(&id)));
    }
    let inner = col().w_full().grow(1.0).min_h(0.0).padding(16.0)
        .child(row().w_full().pb(11.0).gap(8.0).items_center().border_sides([0.0, 0.0, 2.0, 0.0], t.line_dim)
            .child(text("PROPOSALS").font(t.body).color(t.title))
            .child(spacer())
            .child(small_button(t, "inbox-refresh".to_string(), "Refresh", "Read the proposals again").on_press(|s: &mut State| s.refresh_inbox())))
        .child(col().key("inbox-scroll").w_full().grow(1.0).min_h(0.0).pt(7.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)));
    col().key("tree-panel").w(s.settings.tree_width as f32).h_full().child(t.frame(t.line, t.panel, inner))
}

/// One proposal: who sent it, what it would do, its text and, for a block edit, the text it
/// would replace. Apply and Reject are the only things that act on it.
fn inbox_panel(s: &State, t: &Theme) -> El {
    let Some(p) = s.open_proposal() else {
        let inner = col().w_full().grow(1.0).center().padding(44.0).gap(11.0)
            .child(text("Nothing is waiting.").font(t.body).color(t.ink_muted))
            .child(text("An AI client connected with `cedarhub --mcp <folder> --allow-proposals` can propose tasks and blocks. They change nothing until you apply them here.")
                .font(t.body).color(t.ink_muted).w_full().wrap_anywhere());
        return col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.muted, t.paper, inner));
    };
    let block = s.proposal_block(p);
    let header = row().mx(22.0).h(72.0).gap(11.0).items_center().border_sides([0.0, 0.0, 2.0, 0.0], t.ink)
        .child(tag(t, p.action.label(), t.ink))
        .child(el().grow(1.0).min_w(0.0).child(text(p.title.clone()).key("proposal-title").font(t.heading).color(t.ink).truncate()))
        .child(el().key("proposal-reject").role("button").label("Reject").help("Drop this proposal; nothing else changes").focusable(true)
            .h(38.0).px(22.0).center().border(2.0, t.ink).focus_ring(2.0, 2.0, t.accent_hi)
            .child(text("Reject").font(t.body).color(t.ink))
            .on_press(|s: &mut State| s.reject_proposal()))
        .child(button(t, "proposal-apply", "Apply", true, true).help("Do what the proposal asks")
            .on_press(|s: &mut State| s.apply_proposal()));

    let effect = match (p.action, block) {
        (Action::NewTask, _) => "Apply adds a task with this title and these notes.".to_string(),
        (Action::NewBlock, _) => "Apply adds a design block with this title and text.".to_string(),
        (Action::EditBlock, Some(b)) => format!("Apply replaces the text of the block \"{}\" as version {}. The earlier versions stay in its history.", b.title, b.version + 1),
        (Action::EditBlock, None) => "The block of this proposal is gone.".to_string(),
    };
    let mut meta = col().mx(22.0).py(11.0).gap(8.0).border_sides([0.0, 0.0, 2.0, 0.0], t.ink_muted)
        .child(text(format!("From: {} (as the client names itself), {}", p.source, p.created_at.replace('T', " ").replace('Z', " UTC"))).key("proposal-source").font(t.body).color(t.ink_muted).w_full().wrap_anywhere())
        .child(text(effect).key("proposal-effect").font(t.body).color(t.ink).w_full().wrap_anywhere());
    if !p.note.is_empty() {
        meta = meta.child(text(format!("Its reason: {}", p.note)).key("proposal-note").font(t.body).color(t.ink).w_full().wrap_anywhere());
    }
    if let (Some(b), Some(base)) = (block, p.base_version)
        && b.version != base
    {
        meta = meta.child(text(format!("The block changed after this was proposed (v{base} then, v{} now). Compare the texts before applying.", b.version))
            .key("proposal-stale").font(t.body).color(t.accent).w_full().wrap_anywhere());
    }
    meta = meta.child(text("The text below was written by an AI client. It is shown as text only; nothing in it is run.").font(t.small).color(t.ink_muted).w_full().wrap_anywhere());

    // Read-only texts: no edit handler.
    let pane = |key: &str, title: String, edit: &TextEdit| {
        let field = text_input(edit, t.body).key(key.to_string()).label(format!("{title} (read-only)")).color(t.ink).w_full().caret(t.accent_hi, t.focus.alpha(0.45));
        col().grow(1.0).w(0.0).min_w(0.0).h_full().gap(8.0)
            .child(text(title.to_uppercase()).font(t.small).color(t.ink_muted))
            .child(col().key(format!("{key}-scroll")).w_full().grow(1.0).min_h(0.0).padding(8.0).fill(t.paper_inset).border(2.0, t.ink_muted)
                .scroll(ScrollSpec { stick_bottom: false }).child(decorated(field, edit, Path::new(""), t, s)).scroll_bar_styled(bars(t, true)))
    };
    let mut texts = row().w_full().grow(1.0).min_h(0.0).px(22.0).py(16.0).gap(16.0);
    if let (Action::EditBlock, Some(b)) = (p.action, block) {
        texts = texts.child(pane("proposal-now", format!("Now (v{})", b.version), &s.proposed_now));
    }
    texts = texts.child(pane("proposal-text", "Proposed".to_string(), &s.proposed));
    let inner = col().w_full().grow(1.0).min_h(0.0).child(header).child(meta).child(texts);
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line, t.paper, inner))
}

/// The pick of a design block to add to the open design document.
fn section_dialog(s: &State, t: &Theme) -> El {
    let mut list = col().w_full().gap(4.0);
    for block in &s.blocks {
        let id = block.id.clone();
        let mut item = row().key(format!("pick:{}", block.id)).role("button").label(format!("Add the block {}", block.title)).focusable(true)
            .w_full().h(33.0).px(8.0).gap(8.0).items_center().fill(t.panel).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(tag(t, &block.status, t.muted))
            .child(el().grow(1.0).min_w(0.0).child(text(block.title.clone()).font(t.body).color(t.text).truncate()))
            .on_press(move |s: &mut State| s.add_section(&id));
        if !block.category.is_empty() {
            item = item.child(text(block.category.clone()).font(t.body).color(t.muted));
        }
        list = list.child(item);
    }
    if s.blocks.is_empty() {
        list = list.child(text("No design blocks yet. Add them in Blocks first.").font(t.body).color(t.muted));
    }
    let inner = col().w_full().padding(22.0).gap(22.0)
        .child(text("Add a section").font(t.heading).color(t.title))
        .child(text("The block is added at its newest version.").font(t.body).color(t.muted).w_full().wrap_anywhere())
        .child(col().key("pick-scroll").w_full().max_h(297.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)))
        .child(row().w_full().child(button(t, "prompt-cancel", "Cancel", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel())));
    let dialog = col().key("prompt").role("dialog").label("Add a section").w(640.0).max_w(t.window.0 - 44.0)
        .modal(true, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

/// The stored versions of the open block: a list, the text of the picked one, and Restore.
fn history_dialog(s: &State, t: &Theme) -> El {
    let mut list = col().w(286.0).gap(4.0).role("listbox").label("Versions").focus_group();
    for (i, v) in s.versions.iter().enumerate() {
        let on = i == s.version_pick;
        // `2026-12-03T10:23:32Z` shown as `2026-12-03 10:23` (UTC).
        let when = v.created_at.get(..16).unwrap_or(&v.created_at).replace('T', " ");
        list = list.child(row().key(format!("version:{}", v.version)).role("option").label(format!("Version {}, {when} UTC", v.version)).checked(on).focusable(true)
            .w_full().h(33.0).px(8.0).gap(8.0).items_center().fill(if on { t.selected } else { t.panel }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(tag(t, &format!("v{}", v.version), if on { t.title } else { t.muted }))
            .child(text(when).font(t.body).color(t.text).truncate())
            .on_press(move |s: &mut State| s.pick_version(i)));
    }
    let picked = s.versions.get(s.version_pick);
    let mut body = col().w_full().gap(0.0);
    match picked {
        Some(v) if !v.body_md.is_empty() => {
            for line in v.body_md.lines() {
                // An empty line still takes a row.
                body = body.child(row().h(22.0).items_center().child(text(line.to_string()).font(t.body).color(t.ink)));
            }
        }
        _ => body = body.child(text("(empty)").font(t.body).color(t.ink_muted)),
    }
    let current = s.block_draft.as_ref().zip(picked).is_some_and(|(d, v)| d.title.text == v.title && d.body.text == v.body_md);
    let preview = col().grow(1.0).min_w(0.0).gap(11.0)
        .child(text(picked.map(|v| v.title.clone()).unwrap_or_default()).key("version-title").font(t.body).color(t.title).truncate())
        .child(col().key("version-body").w_full().h(297.0).padding(11.0).fill(t.paper).border(2.0, t.ink)
            .scroll(ScrollSpec { stick_bottom: false }).child(body).scroll_bar_styled(bars(t, true)));
    let inner = col().w_full().padding(22.0).gap(22.0)
        .child(text("Version history").font(t.heading).color(t.title))
        .child(text("Restore fills the editor. Nothing is saved until Save. Times are UTC.").font(t.body).color(t.muted).w_full().wrap_anywhere())
        .child(row().w_full().gap(22.0).items_start()
            .child(col().key("version-scroll").max_h(330.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)))
            .child(preview))
        .child(row().w_full().gap(11.0)
            .child(button(t, "prompt-cancel", "Close", false, false).autofocus().on_press(|s: &mut State| s.prompt_cancel()))
            .child(spacer())
            .child(button(t, "version-restore", "Restore", true, false).disabled(current).opacity(if current { 0.45 } else { 1.0 }).on_press(|s: &mut State| s.restore_version())));
    let dialog = col().key("prompt").role("dialog").label("Version history").w(924.0).max_w(t.window.0 - 44.0)
        .modal(true, |s: &mut State| s.prompt_cancel())
        .child(t.frame_fit(t.focus, t.panel, inner));
    el().key("prompt-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(t.bar.alpha(0.8)).center().child(dialog)
}

/// The AI chat: a panel beside the work. It only shows text; nothing in a reply is run and
/// nothing in the project changes from here.
fn chat_panel(s: &State, t: &Theme) -> El {
    let provider = s.settings.ai_provider;
    let small = |key: &str, label: &str, help: &str| el().key(key.to_string()).role("button").label(label.to_string()).help(help.to_string()).focusable(true)
        .h(27.0).px(8.0).center().border(2.0, t.line_dim).fill(t.bar).hover_fill(t.selected).focus_ring(2.0, 2.0, t.focus)
        .child(text(label.to_string()).font(t.body).color(t.text));
    let header = row().w_full().gap(8.0).items_center()
        .child(text("AI CHAT").font(t.body).color(t.title))
        .child(spacer())
        .child(small("chat-clear", "Clear", "Forget this chat. It is kept nowhere else.").on_press(|s: &mut State| s.chat_clear()))
        .child(small("chat-hide", "Hide", "Hide the chat; its turns stay until CedarHub closes").on_press(|s: &mut State| s.toggle_chat()));
    let model = s.settings.ai_models[provider.index()].clone();
    let to = match provider {
        Provider::OpenAi => "api.openai.com".to_string(),
        Provider::Claude => "api.anthropic.com".to_string(),
        Provider::ClaudeCode => "the claude command, then Anthropic".to_string(),
        Provider::LmStudio => "LM Studio on this computer".to_string(),
    };
    let goes = text(format!("Send goes to {} ({}{}). Change it in Settings.", provider.label(), to, if model.is_empty() { String::new() } else { format!(", {model}") }))
        .key("chat-destination").font(t.body).color(t.muted).w_full().wrap_anywhere();

    let mut turns = col().w_full().gap(11.0).pr(11.0);
    if s.chat.is_empty() {
        turns = turns.child(text("Ask about the design, a task or the open text. The chat is kept only until CedarHub closes, and it cannot change the project.").font(t.body).color(t.muted).w_full().wrap_anywhere());
    }
    for (i, turn) in s.chat.iter().enumerate() {
        let who = match (turn.user, turn.note.is_empty()) {
            (true, true) => "YOU".to_string(),
            (true, false) => format!("YOU, {}", turn.note),
            (false, _) => format!("AI ({})", turn.note),
        };
        turns = turns.child(col().key(format!("chat-turn:{i}")).w_full().gap(4.0).padding(8.0)
            .border_sides([0.0, 0.0, 0.0, 2.0], if turn.user { t.line } else { t.accent_hi })
            .fill(if turn.user { t.bar } else { t.selected })
            .child(text(who).font(t.small).color(t.muted).w_full().wrap_anywhere())
            .child(text(turn.text.clone()).font(t.body).color(t.text).w_full().wrap_anywhere()));
    }
    if s.chat_waiting {
        turns = turns.child(busy(s, t, "chat-waiting", crate::app::Busy::Chat, "Sent. Waiting for the reply.", "", t.title));
    }
    if let Some(e) = &s.chat_error {
        turns = turns.child(text(e.clone()).key("chat-error").font(t.body).color(t.accent).w_full().wrap_anywhere());
    }

    let attachment = s.chat_attachment();
    let can_attach = attachment.is_some();
    let on = s.chat_attach && can_attach;
    let attach = row().w_full().gap(8.0).items_center()
        .child(el().key("chat-attach").role("checkbox").label("Attach what is open").focusable(can_attach).checked(on)
            .size(26.0, 26.0).center().border(2.0, if on { t.text } else { t.muted }).fill(t.bar).focus_ring(2.0, 2.0, t.focus)
            .opacity(if can_attach { 1.0 } else { 0.45 })
            .child(if on { icon(icons::CHECK, (8.0, 8.0), 2.0, t.accent_hi) } else { el() })
            .on_press(move |s: &mut State| if can_attach { s.chat_attach = !s.chat_attach }))
        .child(el().grow(1.0).min_w(0.0).child(text(match &attachment {
            Some((name, body)) => format!("Attach {name} ({} chars)", body.chars().count()),
            None => "Nothing open to attach".to_string(),
        }).key("chat-attach-label").font(t.body).color(if on { t.text } else { t.muted }).truncate()));
    let field = text_input(&s.chat_edit, t.body).key("chat-input").label("Message").color(t.ink).placeholder("Message (Cmd+Return sends)".to_string(), t.ink_muted)
        .w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(|s: &mut State| &mut s.chat_edit)
        .on_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Enter && ev.mods.cmd {
                s.chat_send();
                return true;
            }
            false
        });
    let mut foot = col().w_full().gap(8.0)
        .child(col().key("chat-input-scroll").w_full().h(99.0).padding(8.0).fill(t.paper_inset).border(2.0, t.ink_muted)
            .scroll(ScrollSpec { stick_bottom: false }).child(field).scroll_bar_styled(bars(t, true)))
        .child(attach);
    let send = if s.chat_waiting {
        button(t, "chat-cancel", "Cancel", false, false).help("Stop waiting; the reply is dropped").on_press(|s: &mut State| s.chat_cancel())
    } else {
        button(t, "chat-send", "Send", true, false).help("Send the message to the AI provider (Cmd+Return)").on_press(|s: &mut State| s.chat_send())
    };
    foot = foot.child(row().w_full().child(spacer()).child(send));

    let inner = col().w_full().grow(1.0).min_h(0.0).padding(16.0).gap(11.0)
        .child(header)
        .child(goes)
        .child(col().key("chat-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: true }).child(turns).scroll_bar_styled(bars(t, false)))
        .child(foot);
    col().key("chat").role("group").label("AI chat").w(418.0).h_full().ml(11.0).child(t.frame(t.line, t.panel, inner))
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let mut t = Theme::of(cx.env().scale, &s.settings.skin, &s.palette_live());
    t.window = cx.window_size();
    cx.focus_ring(2.0, 2.0, t.focus);
    let inset = cx.titlebar_inset();
    let (side, main) = match s.tab.kind() {
        None if s.tab == Tab::Documents => (document_list(s, &t), document_panel(s, &t)),
        None if s.tab == Tab::Inbox => (inbox_list(s, &t), inbox_panel(s, &t)),
        None if s.tab == Tab::Overview => (el(), overview_panel(s, &t, cx.env().scale)),
        None if s.tab == Tab::Stats => (el(), stats_panel(s, &t)),
        None if s.tab == Tab::Log => (el(), log_panel(s, &t)),
        None if s.tab == Tab::Boards => (board_list(s, &t), board_panel(s, &t, cx.env().scale)),
        None if s.tab == Tab::Media => (media_list(s, &t), media_panel(s, &t, cx.env().scale)),
        None if s.tab == Tab::Generate => (generate_list(s, &t, cx.env().scale), generate_panel(s, &t)),
        None => (tree_panel(s, &t), editor_panel(s, &t)),
        Some(Kind::Task) if s.task_draft.is_none() && s.task_view == crate::app::TaskView::Timeline => (record_list(s, &t, Kind::Task), timeline_panel(s, &t)),
        Some(Kind::Task) if s.task_draft.is_none() => (record_list(s, &t, Kind::Task), board(s, &t)),
        Some(kind) => (record_list(s, &t, kind), record_panel(s, &t, kind)),
    };
    let body = row().w_full().grow(1.0).min_h(0.0).pt(4.0).px(26.0).pb(22.0);
    // These have no list beside them.
    let body = if matches!(s.tab, Tab::Overview | Tab::Stats | Tab::Log) { body.child(main) } else { body.child(side).child(tree_handle(&t)).child(main) };
    let body = if s.settings.chat_open { body.child(chat_panel(s, &t)) } else { body };
    // The window itself takes a drag wherever no folder or column does: that is how the ghost
    // learns where the pointer is. A drop here does nothing.
    // Pixel text is sharp only at rest on whole pixels: a screen that fades or springs in is
    // soft for its first frames. So every change lands at once (the screenshots of the game's
    // page opt out); colours keep their motion.
    let mut root = col().w_full().h_full().fill(t.bg).instant_changes()
        .on_payload_hover(|s: &mut State, h: &PayloadHover, _| track(s, h))
        .on_payload_drop(|_: &mut State, _, _, _| {})
        .child(top_bar(s, &t, inset))
        .child(tabs(s, &t))
        .child(page_header(s, &t))
        .child(body)
        .child(status_bar(s, &t));
    // What is dragged follows the pointer as a "ghost", set off so it never sits under it.
    if let (Some(ghost), Some([x, y])) = (&s.ghost, s.drag_at) {
        let picture = match ghost.thumb.as_ref().and_then(|rel| s.thumb(rel, cx.env().scale)) {
            Some(image) => el().size(44.0, 44.0).pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear),
            None if ghost.file => icon(icons::FILE, (11.0, 10.0), 2.0, t.ink),
            None => icon(icons::CHECK, (8.0, 8.0), 2.0, t.ink),
        };
        let mut body = row().gap(8.0).items_center().child(picture)
            .child(el().shrink().min_w(0.0).child(text(ghost.label.clone()).font(t.body).color(t.ink).truncate()));
        if ghost.more > 0 {
            body = body.child(el().px(6.0).h(22.0).center().fill(t.ink).child(text(format!("+{}", ghost.more)).font(t.body).color(t.paper)));
        }
        root = root.child(el().key(if ghost.file { "drag-ghost" } else { "card-ghost" }).a11y_hidden().pin(Some(x + 14.0), Some(y + 14.0), None, None)
            .max_w(330.0).px(8.0).py(6.0).opacity(0.9).fill(t.paper).border(2.0, t.accent_hi).child(body));
    }
    if let Some(prompt) = &s.prompt {
        root = root.child(prompt_dialog(s, &t, prompt));
    } else if s.tree_menu.is_some() {
        root = root.child(tree_menu(s, &t, cx.window_size()));
    } else if s.calendar.is_some() && s.tab == Tab::Tasks && s.task_draft.is_some() {
        root = root.child(calendar_popup(s, &t));
    } else if s.settings_open {
        root = root.child(settings_dialog(s, &t));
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
    if s.prompt.is_some() || ev.mods.alt {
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
    // On a board too, unless a text is being typed: a field undoes its own typing.
    if ev.is_command('z') && s.tab == Tab::Boards && !s.settings_open && !tx.focused().is_some_and(|key| ["board-typing", "board-note", "board-new", "board-place", "board-rename-field"].iter().any(|k| key.ends_with(k))) {
        s.board_undo(ev.mods.shift);
        return true;
    }
    if ev.mods.shift {
        if ev.is_command('f') && s.can_format() && !s.settings_open {
            s.beautify();
            return true;
        }
        return false;
    }
    if ev.is_command('s') {
        s.save();
        true
    } else if ev.is_command('n') && !s.settings_open {
        // New file in Files; elsewhere the caret goes to the "new task / block" field.
        if s.tab == Tab::Files { s.ask_new_file() } else if !matches!(s.tab, Tab::Overview | Tab::Inbox | Tab::Stats | Tab::Media | Tab::Generate | Tab::Log | Tab::Boards) { tx.focus(if s.tab == Tab::Documents { "document-new" } else { "record-new" }, true) }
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
