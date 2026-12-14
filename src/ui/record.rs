//! An open task or design block: the list beside it, its text, and what is known about it.

use std::path::Path;

use rune::{Align, El, PayloadHover, ScrollSpec, Side, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;

use super::editor::{self, saved};
use super::icons::{self, icon};
use super::kit::{Item, boxed_input, button, caption, choice, empty, icon_button, in_box, menu, menu_button, more_button, new_button, on_accent, small_button, tag_chip};
use super::overview::status_colors;
use super::shell;
use super::sprites::sprite;
use super::tasks::{check, priority};
use super::theme::{Cut, Theme};
use super::view::{bars, decorated, draft_field, status_tag, track, unwrapped, wiki_row};
use crate::app::{CATEGORY_PAGE, Draft, Intent, State};
use crate::store::{self, BlockSort, Kind};

/// What a block of the list carries while it is dragged: its id.
struct BlockDrag(String);

/// The same for the head of a category: its name in lower case.
struct CategoryDrag(String);

/// Whether the list stands beside the open record: it gives way to the text in a narrow
/// window (a task has Back to its board) and when only the text is wanted.
pub fn list_shown(s: &State, t: &Theme, kind: Kind) -> bool {
    !s.wide_text && (kind != Kind::Task || shell::content_width(s, t) >= 1060.0)
}

/// The list of the tasks, or of the blocks with the field that finds one.
pub fn list(s: &State, t: &Theme, kind: Kind) -> El {
    let (name, body) = if kind == Kind::Task { ("Tasks", tasks(s, t)) } else { ("Design blocks", blocks(s, t)) };
    let mut inner = col().w_full().grow(1.0).min_h(0.0);
    if kind == Kind::Block {
        inner = inner.child(block_head(s, t));
    }
    inner = inner.child(col().key("record-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
        .child(body.key("record-list").role("list").label(name).w_full().gap(2.0).px(8.0).py(8.0)).scroll_bar_styled(bars(t, false)));
    col().key("record-panel").w(s.settings.tree_width as f32).h_full().child(t.frame(t.line_dim, t.panel, inner))
}

/// One line of the list: filled, with a bar at its left, when it is the open one.
pub fn line(t: &Theme, here: bool, inner: El) -> El {
    row().w_full().items_center().fill(if here { t.selected } else { t.panel }).hover_fill(t.selected)
        .border_sides([0.0, 0.0, 0.0, 3.0], if here { t.accent } else { t.accent.alpha(0.0) }).child(inner)
}

fn name(t: &Theme, kind: Kind, id: &str, title: &str, dim: bool) -> El {
    let id = id.to_string();
    row().key(format!("record:{id}")).role("button").label(title.to_string()).focusable(true)
        .grow(1.0).min_w(0.0).h(34.0).px(8.0).gap(8.0).items_center().focus_ring(2.0, -2.0, t.focus)
        .child(el().grow(1.0).min_w(0.0).child(text(title.to_string()).font(t.body).color(if dim { t.muted } else { t.text }).truncate()))
        .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(kind, id.clone()), tx))
}

fn tasks(s: &State, t: &Theme) -> El {
    let open = s.draft(Kind::Task).map(|d| d.id.as_str());
    let mut list = col();
    // A task is followed by the tasks that stand under it, set in.
    for task in s.board_tasks().flat_map(|task| std::iter::once(task).chain(s.subtasks(&task.id))) {
        let done = task.status == "done";
        let (id, next) = (task.id.clone(), if done { "todo" } else { "done" });
        let mark = check(t, format!("task-check:{}", task.id), &task.title, done, false).on_press(move |s: &mut State| s.set_status(Kind::Task, &id, next));
        list = list.child(line(t, open == Some(task.id.as_str()), row().w_full().pl(if task.parent.is_some() { 30.0 } else { 8.0 }).pr(6.0).items_center()
            .child(mark).child(name(t, Kind::Task, &task.id, &task.title, done)).children(priority(t, task.priority, false).filter(|_| task.priority > 2))));
    }
    list
}

/// The head of the list of blocks: the field that makes one, the field that finds one, the
/// order and the presets.
fn block_head(s: &State, t: &Theme) -> El {
    let find = text_input(&s.block_find, t.body).key("block-find").label("Find a block").color(t.ink).placeholder("Find block...", t.ink_muted)
        .single_line().w_full().caret(t.accent_hi, t.focus.alpha(0.45)).on_edit(|s: &mut State| &mut s.block_find);
    let find = in_box(t, row().w_full().gap(8.0).items_center().child(icon(icons::SEARCH, (8.0, 8.0), 1.5, t.muted)).child(el().grow(1.0).min_w(0.0).child(find)));
    row().w_full().px(10.0).pt(10.0).pb(8.0).gap(6.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.line_dim)
        .child(find.grow(1.0))
        .child(more_button(s, t, "block-sort", "Order of the list, presets, cards", false))
}

/// The field and the button that make a block, at the right of the page's name.
pub fn new_block(s: &State, t: &Theme) -> Vec<El> {
    let field = boxed_input(t, &s.new_title, "record-new", "New block", "New block")
        .on_edit(|s: &mut State| &mut s.new_title)
        .on_submit(|s: &mut State, tx| s.add_record(tx));
    let add = new_button(t, "record-add", "New block")
        .on_press_tx(|s: &mut State, tx| if s.new_title.text.trim().is_empty() { tx.focus("record-new", true) } else { s.add_record(tx) });
    vec![in_box(t, field).w(if t.window.0 < 1100.0 { 180.0 } else { 260.0 }), add]
}

pub fn sort_menu(s: &State, t: &Theme) -> El {
    let (by, descending) = s.block_sort();
    let mut items = Vec::new();
    if s.blocks.len() > 1 {
        items.push(Item::head("Order of the list"));
        for sort in BlockSort::ALL {
            let on = by == sort;
            items.push(Item::new(format!("block-sort:{}", sort.label()), sort.label(), move |s, _| s.set_block_sort(sort)).mark(on)
                .note(if !on { "" } else if descending { "turned around" } else { "press to turn around" }));
        }
    }
    items.push(Item::head("Add"));
    items.push(Item::new("block-presets", "A preset of empty blocks...", |s, _| s.open_presets()));
    items.push(Item::new("block-card", "A card: character, object, place", |s, _| s.new_card()));
    if !s.blocks.is_empty() {
        items.push(Item::head("Repository"));
        items.push(Item::new("block-mirror", "Blocks as Markdown files...", |s, _| s.ask_mirror()));
    }
    menu(t, "block-sort", "Blocks", Align::End, items)
}

fn blocks(s: &State, t: &Theme) -> El {
    let open = s.draft(Kind::Block).map(|d| d.id.as_str());
    let mut list = col();
    if s.root.is_none() {
        return list.child(text("Choose a project folder first.").font(t.body).color(t.muted));
    }
    if s.blocks.is_empty() {
        return list.child(empty(t, "blocks-none", "No blocks yet", "A block describes one part of the game. Type a title above, or take a preset from the menu.", false));
    }
    let words = crate::find::words(&s.block_find.text);
    let finding = !words.is_empty();
    // Ordered by category (or by hand, which keeps the categories), the list is in groups, each
    // under its category's name: the chevron folds a group, the name opens the category's page.
    let by = s.block_sort().0;
    let grouped = matches!(by, BlockSort::Category | BlockSort::Custom);
    let custom = by == BlockSort::Custom && !finding;
    let mut group: Option<String> = None;
    let mut shown = 0;
    for block in &s.blocks {
        if finding && !crate::find::in_title(&words, &format!("{} {}", block.title, block.category)) {
            continue;
        }
        shown += 1;
        let category = block.category.trim();
        let key = category.to_lowercase();
        if grouped && group.as_deref() != Some(key.as_str()) {
            let first = group.is_none();
            group = Some(key.clone());
            let name = if category.is_empty() { "No category" } else { category };
            let count = s.blocks.iter().filter(|b| b.category.trim().to_lowercase() == key).count();
            let here = open == Some(format!("{CATEGORY_PAGE}{key}").as_str());
            list = list.child(group_head(s, t, &key, name, count, here, !finding).mt(if first { 0.0 } else { 6.0 }));
        }
        if grouped && s.block_group_folded(&key) && !finding {
            continue;
        }
        let mut body = name(t, Kind::Block, &block.id, &block.title, false).children(status_tag(t, &block.status));
        if custom {
            let (id, lift) = (block.id.clone(), block.title.clone());
            body = body.drag_payload(BlockDrag(id)).drag_preview_label(block.title.clone())
                .on_payload_drag_start(move |s: &mut State, _, _| s.lift(&lift, None))
                .on_payload_drag_end(|s: &mut State, _, _| s.drop_ghost());
        }
        let mut item = row().w_full().pl(if grouped { 22.0 } else { 0.0 }).items_center().child(body);
        if custom && open == Some(block.id.as_str()) {
            item = item.child(small_button(t, "block-up".to_string(), "^", "Move this block up in its category").h(26.0).min_w(26.0).on_press(|s: &mut State| s.step_block(-1)))
                .child(small_button(t, "block-down".to_string(), "v", "Move this block down in its category").h(26.0).min_w(26.0).on_press(|s: &mut State| s.step_block(1)));
        }
        let mut item = line(t, open == Some(block.id.as_str()), item);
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
        }
        list = list.child(item);
    }
    if shown == 0 {
        list = list.child(text("No block goes by that.").key("block-find-none").font(t.body).color(t.muted));
    }
    list
}

/// The head of a category in the list: the chevron folds it, the name opens its page, the dots
/// open its menu, and it is dragged above or below another one. A key category stands out with
/// a filled strip and a title in the pixel face, a minor one steps back.
fn group_head(s: &State, t: &Theme, key: &str, name: &str, count: usize, here: bool, movable: bool) -> El {
    let folded = s.block_group_folded(key) && movable;
    let look = s.category_look(key);
    let color = (look.color > 0).then(|| t.tags[(look.color - 1).rem_euclid(t.tags.len() as i64) as usize]);
    let (font, ink, h) = match look.level {
        1 => (t.card, t.title, 40.0),
        -1 => (t.body, t.muted, 28.0),
        _ => (t.strong, t.text, 32.0),
    };
    let said = match look.level { 1 => ", key category", -1 => ", minor category", _ => "" };
    let menu_open = s.menu.as_deref() == Some("block-group") && s.group_menu.as_deref() == Some(key);
    let (fold, dots, page) = (key.to_string(), key.to_string(), format!("{CATEGORY_PAGE}{key}"));
    let mut open_page = row().key(format!("block-page:{name}")).role("link").label(format!("Open the page of {name}")).help("The page of this category: an overview in text and pictures").focusable(true)
        .grow(1.0).min_w(0.0).h(h).px(4.0).gap(8.0).items_center().focus_ring(2.0, -2.0, t.focus)
        .children(color.filter(|_| look.level < 1).map(|c| el().size(10.0, 10.0).fill(c)))
        .child(el().grow(1.0).min_w(0.0).child(text(name.to_string()).font(font).color(ink).truncate()))
        .child(text(count.to_string()).font(t.mono_small).color(t.muted))
        .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Block, page.clone()), tx));
    if movable {
        let lift = name.to_string();
        open_page = open_page.drag_payload(CategoryDrag(key.to_string())).drag_preview_label(name.to_string())
            .on_payload_drag_start(move |s: &mut State, _, _| s.lift(&lift, None))
            .on_payload_drag_end(|s: &mut State, _, _| s.drop_ghost());
    }
    let mut head = row().key(format!("block-group:{name}")).role("heading").label(format!("{name}, {count} blocks{said}")).w_full().items_center()
        .child(el().key(format!("block-fold:{name}")).role("button").label(format!("{} {name}", if folded { "Unfold" } else { "Fold" })).checked(!folded).focusable(true)
            .size(26.0, h).center().focus_ring(2.0, -2.0, t.focus)
            .child(if folded { icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 2.0, t.muted) } else { icon(icons::CHEVRON_DOWN, (5.0, 3.0), 2.0, t.muted) })
            .on_press(move |s: &mut State| s.toggle_block_group(&fold)))
        .child(open_page)
        .child(el().key(if menu_open { "menu:block-group".to_string() } else { format!("block-group-menu:{name}") }).role("button").label(format!("Menu of {name}")).help("Place, importance and colour of this category").expanded(menu_open).focusable(true)
            .size(26.0, h).center().hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(row().gap(2.0).children((0..3).map(|_| el().size(2.0, 2.0).fill(t.muted))))
            .on_press(move |s: &mut State| s.toggle_group_menu(&dots)));
    if movable {
        let target = key.to_string();
        head = head.on_payload_hover(|s: &mut State, hover: &PayloadHover, _| track(s, hover))
            .on_payload_drop_as(move |s: &mut State, moved: &CategoryDrag, at, _| {
                s.move_category(&moved.0, &target, at.y > at.h / 2.0);
                s.drop_ghost();
            });
    }
    if look.level == 1 {
        // The strip of a key category, in its colour or the accent.
        let c = color.unwrap_or(t.accent);
        head = row().w_full().items_stretch().fill(c.alpha(if here { 0.15 } else { 0.35 })).child(el().w(4.0).fill(c)).child(head.w(0.0).grow(1.0));
    }
    line(t, here, head)
}

/// The menu of a category of the list.
pub fn group_menu(s: &State, t: &Theme) -> El {
    let key = s.group_menu.clone().unwrap_or_default();
    let look = s.category_look(&key);
    let keys = s.category_keys();
    let (at, last) = (keys.iter().position(|k| *k == key).unwrap_or(0), keys.len().saturating_sub(1));
    let free = s.block_find.text.trim().is_empty();
    let place = |id: &str, name: &str, by: i32, on: bool| {
        let key = key.clone();
        Item::new(format!("group-place:{id}"), name, move |s, _| s.step_category(&key, by)).on(on && free)
    };
    let mut items = vec![Item::head("Place"), place("top", "To the top", i32::MIN / 2, at > 0), place("up", "Up", -1, at > 0), place("down", "Down", 1, at < last), place("bottom", "To the bottom", i32::MAX / 2, at < last)];
    items.push(Item::head("Importance"));
    for (level, name) in store::LEVELS {
        let key = key.clone();
        items.push(Item::new(format!("group-level:{name}"), name, move |s, _| s.set_category_look(&key, level, look.color)).mark(look.level == level)
            .note(match level { 1 => "stands out", -1 => "steps back", _ => "" }));
    }
    items.push(Item::head("Colour"));
    let mut colors = row().key("group-colors").role("radiogroup").label("Colour of the category").px(10.0).pb(6.0).gap(4.0).items_center();
    for n in 0..=t.tags.len() {
        let (key, on) = (key.clone(), look.color == n as i64);
        let fill = if n == 0 { t.bar } else { t.tags[n - 1] };
        colors = colors.child(el().key(format!("group-color:{n}")).role("radio").label(if n == 0 { "No colour".to_string() } else { format!("Colour {n}") }).checked(on).focusable(true)
            .size(24.0, 24.0).center().cut(fill, if on { t.text } else if n == 0 { t.line_dim } else { fill }).focus_ring(2.0, 1.0, t.focus)
            .children(if on { Some(icon(icons::TICK, (7.0, 5.0), 1.5, if n == 0 { t.text } else { t.on_tag })) } else if n == 0 { Some(icons::art(icons::CROSS, 1.5, t.muted)) } else { None })
            .on_press(move |s: &mut State| { s.menu = None; s.set_category_look(&key, look.level, n as i64); }));
    }
    items.push(Item::whole(colors));
    menu(t, "block-group", "Category", Align::End, items)
}

pub fn status_menu(s: &State, t: &Theme) -> El {
    let Some(d) = &s.block_draft else { return el() };
    let now = s.blocks.iter().find(|x| x.id == d.id).map(|x| x.status.clone());
    menu(t, "block-status", "Status", Align::End, store::BLOCK_STATUSES.iter().map(|&(value, name)| {
        let id = d.id.clone();
        Item::new(format!("status:{value}"), name, move |s, _| s.set_status(Kind::Block, &id, value)).mark(now.as_deref() == Some(value))
            .glyph(el().size(10.0, 10.0).fill(super::view::status_color(t, value)))
    }).collect())
}

/// The head of an open record: where it stands, whether it is saved, what can be done.
fn head(s: &State, t: &Theme, kind: Kind, place: El, extra: Option<El>, dirty: bool) -> El {
    row().key("record-head").w_full().min_h(50.0).px(16.0).gap(10.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
        .child(place).child(saved(t, dirty, tight(s, t, kind))).child(spacer())
        .children(extra)
        .child(editor::mode_switch(s, t))
        .child(editor::wide_button(s, t))
        .child(editor::save_button(t, "record-save", dirty).on_press(move |s: &mut State| { s.save_record(kind); }))
        .child(more_button(s, t, "text-more", "More: wrap, beautify, delete", true))
}

/// Whether the open record has so little room that its head keeps only what is pressed.
fn tight(s: &State, t: &Theme, kind: Kind) -> bool {
    shell::content_width(s, t) - if list_shown(s, t, kind) { s.settings.tree_width as f32 + 14.0 } else { 0.0 } < 620.0
}

/// The text of a record, typed or read, with its toolbar.
fn body(s: &State, t: &Theme, kind: Kind, d: &Draft, label: &str, hint: &str) -> (Option<El>, El) {
    if s.preview {
        return (None, editor::sheet(s, t, format!("record-reader:{}", d.id), true, editor::preview(s, t, &d.body.text, Path::new("_"))));
    }
    let field = unwrapped(s, text_input(&d.body, t.read).key("record-body").label(label.to_string()).color(t.ink))
        .placeholder(hint.to_string(), t.ink_muted)
        .w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(move |s: &mut State| draft_field(s, kind, 1))
        .on_submit(move |s: &mut State, _| draft_field(s, kind, 1).insert("\n"))
        .on_input_paste(|s: &mut State, content, _| s.paste_picture(content));
    // Pictures are looked up from the project folder.
    let field = if d.body.text.len() <= 256 * 1024 { decorated(field, &d.body, Path::new("_"), t, s) } else { field };
    let tools = el().w_full().px(12.0).border_sides([1.0, 0.0, 1.0, 0.0], t.edge).child(editor::toolbar(s, t, true));
    (Some(tools), editor::sheet(s, t, format!("record-scroll:{}", d.id), false, field))
}

fn title(t: &Theme, kind: Kind, d: &Draft) -> El {
    text_input(&d.title, t.heading).key("record-title").single_line().label("Title").color(if t.dark_paper { t.title } else { t.ink })
        .w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(move |s: &mut State| draft_field(s, kind, 0))
        .on_submit(move |s: &mut State, _| { s.save_record(kind); })
}

/// The editor of the open task or block.
pub fn panel(s: &State, t: &Theme, kind: Kind) -> El {
    let Some(d) = s.draft(kind) else {
        let (name, about) = if kind == Kind::Task { ("No task is open", "") } else { ("No block is open", "Pick a block in the list, or make a new one.") };
        return col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.paper, col().w_full().grow(1.0).center().child(empty(t, "record-none", name, about, true))));
    };
    let inner = if kind == Kind::Task { task(s, t, d) } else if d.id.starts_with(CATEGORY_PAGE) { category(s, t, d) } else { block(s, t, d) };
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.paper, inner))
}

/// The links of a record to other records and files, and the buttons that add one.
fn links(s: &State, t: &Theme, d: &Draft) -> El {
    let _ = s;
    let mut out = row().key("links").w_full().gap(8.0).items_center().flex_wrap();
    for link in &d.links {
        let (go, cut) = (link.clone(), link.id.clone());
        let (word, art) = match link.kind {
            Kind::Task => ("task", "tasks"),
            Kind::Block => ("block", "block"),
            Kind::File => ("file", "doc"),
            Kind::Document => ("document", "gdd"),
        };
        out = out.child(row().h(32.0).max_w(300.0).items_center().cut(t.paper_inset, t.edge)
            .child(row().key(format!("link:{}", link.id)).role("link").label(format!("Open {word} {}", link.title)).help(format!("Open this {word}")).focusable(true)
                .h_full().pl(8.0).pr(4.0).gap(8.0).items_center().shrink().min_w(0.0).focus_ring(2.0, 0.0, t.focus)
                .child(sprite(art, 16.0, t.scale))
                .child(text(link.title.clone()).font(t.body).color(t.ink).truncate())
                .on_press_tx(move |s: &mut State, tx| s.follow(&go, tx)))
            .child(el().key(format!("unlink:{}", link.id)).role("button").label(format!("Remove the link to {}", link.title)).help("Remove the link").focusable(true)
                .h_full().px(8.0).center().focus_ring(2.0, 0.0, t.focus)
                .child(icons::art(icons::CROSS, 1.5, t.ink_muted))
                .on_press(move |s: &mut State| s.unlink(&cut))));
    }
    let add = |key: &str, label: &str| button(t, key, label, false, true).h(32.0).px(12.0);
    out.child(add("link-add", "+ Link").help("Link a task, a block or the file open in Files").on_press(|s: &mut State| s.ask_link()))
        .child(add("link-file", "+ File").help("Attach a file: one in the project is linked, any other is copied into attachments/")
            .on_press_tx(|s: &mut State, tx| s.ask_attach(tx)))
}

fn block(s: &State, t: &Theme, d: &Draft) -> El {
    let kind = Kind::Block;
    let saved_block = s.blocks.iter().find(|x| x.id == d.id);
    let version = saved_block.map_or(1, |x| x.version);
    let home = saved_block.map(|x| x.category.trim().to_string()).unwrap_or_default();
    let page = format!("{CATEGORY_PAGE}{}", home.to_lowercase());
    let place = row().shrink().min_w(0.0).gap(8.0).items_center()
        .child(el().key("block-crumb").role("link").label("Open the page of the category").focusable(true).shrink().min_w(0.0).focus_ring(2.0, 2.0, t.focus)
            .child(text(if home.is_empty() { "No category".to_string() } else { home }).font(t.body).color(t.ink_muted).truncate())
            .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Block, page.clone()), tx)))
        .children((!tight(s, t, kind)).then(|| row().shrink().min_w(0.0).gap(8.0).items_center().child(text("/").font(t.body).color(t.ink_muted))
            .child(el().shrink().min_w(0.0).child(text(d.title.text.clone()).font(t.strong).color(t.ink).truncate()))));
    let history = icon_button(t, "record-history", "Version history", icons::art(icons::HISTORY, 2.0, t.ink), true).on_press(|s: &mut State| s.ask_history());
    let status = saved_block.map(|x| x.status.as_str()).unwrap_or("none");
    let word = store::block_status(status);
    let color = match status {
        "in_progress" => if t.dark_paper { t.info } else { t.tags[4] },
        "draft" => t.paper_violet,
        "review" => t.paper_warn,
        "finished" => t.paper_good,
        _ => t.edge,
    };
    let names = row().w_full().px(22.0).pt(14.0).gap(12.0).items_center()
        .child(el().grow(1.0).min_w(0.0).child(title(t, kind, d)))
        .child(el().size(10.0, 10.0).fill(color))
        .child(menu_button(s, t, "block-status", word, "Status of the block", true))
        .child(text(format!("v{version}")).key("record-version").label(format!("Version {version}")).font(t.mono).color(t.ink_muted));
    let field = boxed_input(t, &d.extra, "record-extra", "Category", "e.g. mechanic")
        .on_edit(move |s: &mut State| draft_field(s, kind, 2))
        .on_submit(move |s: &mut State, _| { s.save_record(kind); });
    // Typed, or picked from the categories other blocks have: they show while the field (or
    // one of them) has the focus.
    let mut picker = row().key("category-picker").w_full().px(22.0).pt(8.0).pb(12.0).gap(8.0).items_center().flex_wrap()
        .on_focus_within_change(|s: &mut State, within, _| s.category_picking = within)
        .child(text("Category").font(t.small).color(t.ink_muted))
        .child(in_box(t, field).w(220.0));
    if s.category_picking {
        let mut offers = row().key("category-offers").role("listbox").label("Categories of other blocks").gap(5.0).items_center().flex_wrap().preserve_focus_on_press(true);
        for name in s.category_choices() {
            let pick = name.clone();
            offers = offers.child(choice(t, format!("category-pick:{name}"), &name, false).role("option").keyboard_focus_only().on_press(move |s: &mut State| s.pick_category(&pick)));
        }
        picker = picker.child(offers);
    }
    let (tools, text_area) = body(s, t, kind, d, "Body", "Describe this part of the game (Markdown)");
    let linked = row().w_full().px(22.0).py(10.0).gap(14.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], t.edge)
        .child(row().gap(8.0).items_center().child(icons::art(icons::LINK, 2.0, t.paper_violet)).child(text("Linked items").font(t.card).color(if t.dark_paper { t.title } else { t.ink })))
        .child(el().grow(1.0).min_w(0.0).child(links(s, t, d)));
    col().w_full().grow(1.0).min_h(0.0)
        .child(head(s, t, kind, place, Some(history), d.dirty()))
        .child(names).child(picker).children(tools).child(text_area).child(linked).children(wiki_row(s, t))
}

/// The page of a category of blocks: an overview in Markdown with pictures, saved by Save, and
/// the blocks of the category.
fn category(s: &State, t: &Theme, d: &Draft) -> El {
    let key = d.id[CATEGORY_PAGE.len()..].to_string();
    let place = row().gap(8.0).items_center().child(sprite("blocks", 16.0, t.scale)).child(text("Category").font(t.body).color(t.ink_muted));
    let mut members = row().key("category-blocks").role("list").label("Blocks of this category").w_full().gap(6.0).items_center().flex_wrap();
    for block in s.blocks.iter().filter(|b| b.category.trim().to_lowercase() == key) {
        let id = block.id.clone();
        members = members.child(choice(t, format!("category-block:{}", block.id), &block.title, false).role("link").label(format!("Open the block {}", block.title)).max_w(330.0)
            .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Block, id.clone()), tx)));
    }
    let top = col().w_full().px(22.0).pt(14.0).pb(12.0).gap(8.0)
        .child(text(d.title.text.clone()).key("category-title").font(t.heading).color(if t.dark_paper { t.title } else { t.ink }).truncate())
        .child(text("The page of this category: what it is about and how its parts fit. It is not part of any design document.").font(t.small).color(t.ink_muted).w_full().wrap_anywhere())
        .child(members);
    let (tools, text_area) = body(s, t, Kind::Block, d, "Page of the category", "An overview of this category (Markdown). A pasted screenshot becomes a picture in it.");
    col().w_full().grow(1.0).min_h(0.0).child(head(s, t, Kind::Block, place, None, d.dirty())).child(top).children(tools).child(text_area)
}

fn task(s: &State, t: &Theme, d: &Draft) -> El {
    let kind = Kind::Task;
    let number = s.tasks.iter().find(|x| x.id == d.id).map_or(0, |x| x.number);
    let place = row().gap(10.0).items_center()
        .child(row().key("task-board").role("button").label("Back to the tasks").help("Back to the tasks").focusable(true)
            .h(34.0).pl(10.0).pr(14.0).gap(8.0).items_center().cut(t.paper_inset, t.edge).hot(t).focus_ring(2.0, 2.0, t.focus)
            .child(icon(icons::CHEVRON_LEFT, (3.0, 5.0), 2.0, t.ink)).child(text("Back").font(t.strong).color(t.ink))
            .on_press_tx(|s: &mut State, tx| s.request(Intent::Board, tx)))
        .child(text(format!("#{number}")).key("task-number").font(t.mono).color(t.ink_muted));
    let details = icon_button(t, "record-details", if s.details { "Hide the details" } else { "Show the details" }, icons::art(icons::PANEL, 2.0, if s.details { t.accent } else { t.ink }), true)
        .checked(s.details).on_press(|s: &mut State| s.details = !s.details);
    let (tools, text_area) = body(s, t, kind, d, "Notes", "Notes (Markdown)");
    let main = col().grow(1.0).w(0.0).min_w(0.0).h_full()
        .child(el().w_full().px(22.0).pt(16.0).pb(10.0).child(title(t, kind, d)))
        .child(el().w_full().px(22.0).pb(12.0).child(subtasks(s, t, d)))
        .children(tools).child(text_area).children(wiki_row(s, t));
    let width = shell::content_width(s, t) - if list_shown(s, t, kind) { s.settings.tree_width as f32 + 14.0 } else { 0.0 };
    let narrow = width < 620.0;
    let body = row().w_full().grow(1.0).min_h(0.0)
        .children((!(narrow && s.details)).then_some(main))
        .children(s.details.then(|| inspector(s, t, d, if narrow { width - 4.0 } else { 290.0 })));
    col().w_full().grow(1.0).min_h(0.0).child(head(s, t, kind, place, Some(details), d.dirty())).child(body)
}

/// Subtasks: one level. A task that stands under another names it and takes none itself.
fn subtasks(s: &State, t: &Theme, d: &Draft) -> El {
    let above = s.tasks.iter().find(|x| x.id == d.id).and_then(|x| x.parent.clone());
    if let Some(parent) = above.and_then(|p| s.tasks.iter().find(|x| x.id == p)) {
        let go = parent.id.clone();
        return row().key("subtasks").w_full().gap(8.0).items_center().child(text("Subtask of").font(t.small).color(t.ink_muted))
            .child(choice(t, "task-parent".to_string(), &parent.title, false).role("link").label(format!("Open the task {}", parent.title)).max_w(440.0)
                .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, go.clone()), tx)));
    }
    let subs: Vec<_> = s.subtasks(&d.id).collect();
    let done = subs.iter().filter(|x| x.status == "done").count();
    let mut top = row().w_full().gap(10.0).items_center().child(caption(t, "Subtasks", t.ink_muted));
    if !subs.is_empty() {
        let full = done as f32 / subs.len() as f32;
        top = top.child(text(format!("{done}/{}", subs.len())).font(t.mono_small).color(t.ink_muted))
            .child(row().w(140.0).h(6.0).fill(t.paper_line).child(el().w(140.0 * full).h_full().fill(t.accent)));
    }
    let mut list = col().key("subtasks").role("list").label("Subtasks").w_full().gap(2.0);
    for sub in subs {
        let done = sub.status == "done";
        let (check_id, open_id, next) = (sub.id.clone(), sub.id.clone(), if done { "todo" } else { "done" });
        list = list.child(row().w_full().gap(8.0).items_center().hover_fill(t.paper_inset)
            .child(check(t, format!("subtask-check:{}", sub.id), &sub.title, done, true).on_press(move |s: &mut State| s.set_status(Kind::Task, &check_id, next)))
            .child(row().key(format!("subtask:{}", sub.id)).role("link").label(format!("Open the subtask {}", sub.title)).focusable(true)
                .grow(1.0).min_w(0.0).h(28.0).px(4.0).items_center().focus_ring(2.0, 0.0, t.focus)
                .child(text(sub.title.clone()).font(t.body).color(if done { t.ink_muted } else { t.ink }).truncate())
                .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, open_id.clone()), tx)))
            .child(text(store::TASK_STATUSES.iter().find(|(v, _)| *v == sub.status).map_or("", |(_, n)| n)).font(t.small).color(t.ink_muted)));
    }
    let new_sub = boxed_input(t, &s.subtask_edit, "subtask-new", "New subtask", "+ Subtask, then Return")
        .on_edit(|s: &mut State| &mut s.subtask_edit)
        .on_submit(|s: &mut State, _| s.add_subtask());
    col().w_full().gap(6.0).child(top).child(list).child(in_box(t, new_sub).w_full().max_w(380.0))
}

/// What is known about the open task. All of it but the due date is written when picked.
fn inspector(s: &State, t: &Theme, d: &Draft, width: f32) -> El {
    let Some(task) = s.tasks.iter().find(|x| x.id == d.id) else { return el() };
    let id = task.id.clone();
    let part = |name: &str, inner: El| col().w_full().gap(8.0).child(caption(t, name, t.ink_muted)).child(inner);
    let colors = status_colors(t);
    let mut status = row().role("radiogroup").label("Status").focus_group().gap(5.0).items_center().flex_wrap();
    for (i, (value, name)) in store::TASK_STATUSES.into_iter().enumerate() {
        let id = id.clone();
        let on = task.status == value;
        status = status.child(choice(t, format!("status:{value}"), name, on).gap(6.0).children(on.then(|| el().size(8.0, 8.0).fill(colors[i % colors.len()])))
            .on_press(move |s: &mut State| s.set_status(Kind::Task, &id, value)));
    }
    let mut level = row().role("radiogroup").label("Priority").focus_group().gap(5.0).items_center().flex_wrap();
    for (value, name) in store::PRIORITIES {
        let id = id.clone();
        level = level.child(choice(t, format!("priority:{value}"), name, task.priority == value).on_press(move |s: &mut State| s.set_priority(&id, value)));
    }
    let due = boxed_input(t, &d.extra, "record-extra", "Due date", "YYYY-MM-DD")
        .on_edit(move |s: &mut State| draft_field(s, Kind::Task, 2))
        .on_submit(move |s: &mut State, _| { s.save_record(Kind::Task); });
    let due = row().key("due-box").w_full().gap(6.0).items_center()
        .child(in_box(t, due).grow(1.0)
            // A press on the field opens the calendar too; the date can still be typed.
            .on_any_press(|s: &mut State, _, p: rune::PointerEvent, _| if p.x >= 0.0 && p.y >= 0.0 && p.x <= p.w && p.y <= p.h && s.calendar.is_none() { s.open_calendar() }))
        .child(icon_button(t, "due-calendar", "Calendar: pick the due date", icon(icons::CLOCK, (7.0, 7.0), 2.0, t.ink), true).on_press(|s: &mut State| s.open_calendar()));
    let milestone = row().key("task-milestone").role("switch").label("Milestone").checked(task.milestone).focusable(true)
        .help("A milestone stands on the timeline as a filled mark on its due date")
        .w_full().h(34.0).px(10.0).gap(10.0).items_center().cut(if task.milestone { t.selected } else { t.paper_inset }, if task.milestone { t.accent } else { t.edge }).hot(t).focus_ring(2.0, 2.0, t.focus)
        .child(sprite("flag", 16.0, t.scale)).child(text("Milestone").font(t.body).color(t.ink)).child(spacer())
        .child(text(if task.milestone { "On" } else { "Off" }).font(t.small).color(t.ink_muted))
        .on_press(|s: &mut State| s.toggle_milestone());
    // A milestone is under none; a subtask goes with the task above it.
    let goal = task.goal.as_ref().and_then(|id| s.tasks.iter().find(|x| x.id == *id)).map_or("None".to_string(), |x| x.title.clone());
    let goal = (!task.milestone && task.parent.is_none()).then(|| part("Milestone of the task", row().w_full().child(menu_button(s, t, "task-goal", &goal, "Pick the milestone this task belongs to", true).max_w(258.0))));
    let blocked = boxed_input(t, &d.blocked, "record-blocked", "Blocked by", "What it waits for, if anything")
        .on_edit(move |s: &mut State| draft_field(s, Kind::Task, 3))
        .on_submit(move |s: &mut State, _| { s.save_record(Kind::Task); });
    let found = s.task_commits(task.number);
    let mut commits = col().key("task-commits").role("list").label("Commits").w_full().gap(6.0);
    for c in found.iter().take(8) {
        commits = commits.child(col().key(format!("task-commit:{}", c.hash)).w_full().gap(1.0)
            .child(text(c.subject.clone()).font(t.body).color(t.ink).truncate())
            .child(text(format!("{}  {} {}", c.hash, c.day, c.time)).font(t.mono_small).color(t.ink_muted)));
    }
    if found.is_empty() {
        commits = commits.child(text(if s.repo.is_some() { format!("None yet. A commit whose message has #{} shows here.", task.number) } else { "No git repository in the project folder.".to_string() }).font(t.small).color(t.ink_muted).w_full().wrap_anywhere());
    } else if found.len() > 8 {
        commits = commits.child(text(format!("+{} older", found.len() - 8)).font(t.small).color(t.ink_muted));
    }
    let inner = col().w_full().px(16.0).py(16.0).gap(18.0)
        .child(part("Status", status)).child(part("Priority", level)).child(part("Due", due)).child(part("Tags", tags(s, t, task)))
        .child(part("Blocked by", in_box(t, blocked).w_full())).children(goal).child(milestone).child(part("Links", links(s, t, d))).child(part("Commits", commits));
    col().key("task-details").w(width).h_full().border_sides([0.0, 0.0, 0.0, 1.0], t.edge)
        .child(col().key("task-details-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(inner).scroll_bar_styled(bars(t, true)))
}

/// Tags are written at once: press a tag to change its colour, the cross to take it off.
fn tags(s: &State, t: &Theme, task: &store::Task) -> El {
    let mut on = row().key("task-tags").w_full().gap(6.0).items_center().flex_wrap();
    for name in &task.tags {
        let (paint, cut) = (name.clone(), name.clone());
        on = on.child(row().items_center()
            .child(tag_chip(t, name, s.tag_color(name)).key(format!("tag:{name}")).role("button").label(format!("Change the colour of {name}")).help("Press to change the colour").focusable(true)
                .focus_ring(2.0, 2.0, t.focus).on_press(move |s: &mut State| s.cycle_tag_color(&paint)))
            .child(el().key(format!("untag:{name}")).role("button").label(format!("Remove the tag {name}")).help("Remove the tag").focusable(true)
                .size(20.0, 20.0).center().focus_ring(2.0, 0.0, t.focus).child(icons::art(icons::CROSS, 1.5, t.ink_muted))
                .on_press(move |s: &mut State| s.remove_tag(&cut))));
    }
    let new_tag = boxed_input(t, &s.tag_edit, "tag-new", "Tag: pick one, or type a new one and press Return", "+ Tag")
        .on_edit(|s: &mut State| &mut s.tag_edit)
        .on_submit(|s: &mut State, tx| { s.add_tag(); tx.focus("tag-new", false); });
    // A press on the field opens the picker of the tags other tasks have; a new one is typed
    // and made by Return.
    let mut picker = col().key("tag-picker").w_full().gap(6.0)
        .on_focus_within_change(|s: &mut State, within, _| s.tag_picking = within)
        .child(in_box(t, new_tag).w_full());
    if s.tag_picking {
        let (known, fresh) = s.task_tag_choices();
        let mut offers = row().key("tag-offers").role("listbox").label("Tags of other tasks").gap(6.0).items_center().flex_wrap().preserve_focus_on_press(true);
        if known.is_empty() && fresh.is_none() {
            offers = offers.child(text(if s.tag_edit.text.trim().is_empty() { "No other tags yet: type one, Return" } else { "This task has that tag" }).font(t.small).color(t.ink_muted));
        }
        for name in known {
            let pick = name.clone();
            offers = offers.child(tag_chip(t, &name, s.tag_color(&name)).key(format!("tag-pick:{name}")).role("option").label(format!("Add the tag {name}")).focusable(true).keyboard_focus_only()
                .hot(t).focus_ring(2.0, 2.0, t.focus).on_press(move |s: &mut State| s.pick_tag(&pick)));
        }
        if let Some(name) = fresh {
            let pick = name.clone();
            offers = offers.child(choice(t, "tag-create".to_string(), &format!("+ new: {name}"), true).role("option").label(format!("Create the tag {name} and add it")).keyboard_focus_only()
                .on_press(move |s: &mut State| s.pick_tag(&pick)));
        }
        picker = picker.child(offers);
    }
    col().w_full().gap(8.0).children((!task.tags.is_empty()).then_some(on)).child(picker)
}

/// The calendar of the due date of the open task, or of a new one: one month, Monday first. A press on a day puts
/// the date into the Due field.
pub fn calendar(s: &State, t: &Theme) -> El {
    let Some((year, month)) = s.calendar else { return el() };
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (days, first) = store::month_shape(year, month);
    let fresh = s.prompt == Some(crate::app::Prompt::NewTask);
    let picked = if fresh { s.new_task.due.text.trim().to_string() } else { s.task_draft.as_ref().map(|d| d.extra.text.trim().to_string()).unwrap_or_default() };
    let cell = 38.0;
    let step = |key: &str, path: &'static str, name: &str, by: i32| el().key(key.to_string()).role("button").label(name.to_string()).help(name.to_string()).focusable(true)
        .size(32.0, 32.0).center().cut(t.paper_inset, t.edge).hot(t).focus_ring(2.0, 2.0, t.focus)
        .child(icon(path, (3.0, 5.0), 2.0, t.ink))
        .on_press(move |s: &mut State| s.calendar_step(by));
    let head = row().w_full().gap(8.0).items_center()
        .child(step("calendar-prev", icons::CHEVRON_LEFT, "The month before", -1))
        .child(el().grow(1.0).center().child(text(format!("{} {year}", MONTHS[(month - 1) as usize])).key("calendar-month").font(t.card).color(t.ink)))
        .child(step("calendar-next", icons::CHEVRON_RIGHT, "The month after", 1));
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
                .size(cell, 33.0).center().cut(if here { t.accent } else { t.paper }, if here || today { t.accent } else { t.paper }).hover_fill(if here { t.accent } else { t.paper_line }).focus_ring(2.0, 0.0, t.focus)
                .child(text(day.to_string()).font(if here || today { t.strong } else { t.body }).color(if here { on_accent(t) } else { t.ink }))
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
    let foot = row().w_full().gap(6.0).items_center()
        .child(button(t, "calendar-today", "Today", false, true).h(30.0).px(10.0).disabled(today.is_empty()).on_press(move |s: &mut State| s.pick_due(&today)))
        .child(button(t, "calendar-clear", "No date", false, true).h(30.0).px(10.0).on_press(|s: &mut State| s.pick_due("")))
        .child(spacer())
        .child(button(t, "calendar-close", "Close", false, true).h(30.0).px(10.0).on_press(|s: &mut State| s.calendar = None));
    let panel = col().padding(12.0).gap(8.0).child(head).child(grid).child(foot);
    col().key("calendar").role("dialog").label("Due date").w(306.0).focus_group().modal(true, |s: &mut State| s.calendar = None)
        .anchored("due-box".to_string(), Side::Bottom, Align::End, 4.0).child(t.frame_fit(t.line, t.paper, panel))
}
