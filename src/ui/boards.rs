//! The sections Boards (moodboards) and World Maps. One board fills the page; its tools float over
//! the canvas, and what can be done with the picked things stands at its foot.

use rune::{Align, Color, Cursor, Drag, El, ImageFilter, Key, KeyEvent, LineCap, Phase, PointerButton, Shape, SurfaceFit, Tx, WheelEvent, col, el, row, text, text_input};
use rune_kit::ScrollBar;

use super::icons::{self, icon};
use super::kit::{Item, boxed_input, button, caption, danger_button, divider, in_box, menu, menu_button, more_button, on_accent, segment, segments, small_button};
use super::shell;
use super::sprites;
use super::theme::{Cut, Theme};
use super::view::bars;
use crate::app::{BOARD_SIZE, State};
use crate::board::{self, Grip, Hand, MARGIN, Tool};
use crate::relief::{self, MarkKind, Ready, Relief};
use crate::store::BoardItem;

/// A note is a slip of yellow paper with dark ink in every skin.
const NOTE: (&str, &str) = ("#F3E3B0", "#2B2440");

fn fixed(hex: &str) -> Color {
    rune::color::hex(hex).expect("a colour of the code")
}

/// The colour `n` of a board: the ink, then the first colours of tags.
fn color_of(t: &Theme, n: i64) -> Color {
    if n <= 0 { t.ink } else { t.tags[(n - 1).rem_euclid(t.tags.len() as i64) as usize] }
}

/// The same for lines and words, which stand on the canvas itself: lighter on a dark one.
fn line_of(t: &Theme, n: i64) -> Color {
    if n > 0 && t.dark_paper { color_of(t, n).mix(Color::WHITE, 0.14) } else { color_of(t, n) }
}

fn map(s: &State) -> bool {
    s.board_kind == "map"
}

/// What stands at the right of the page's head: the open board, what can be put on it, and the
/// rest.
pub fn head(s: &State, t: &Theme) -> Vec<El> {
    let mut out = Vec::new();
    let Some(open) = s.board.as_ref().and_then(|id| s.boards.iter().find(|b| &b.id == id)) else { return out };
    if let Some(edit) = &s.desk.title {
        out.push(in_box(t, boxed_input(t, edit, "board-rename-field", "The new name of the board", "Name")
            .on_edit(|s: &mut State| match &mut s.desk.title {
                Some(edit) => edit,
                None => &mut s.board_new,
            })
            .on_submit(|s: &mut State, _| s.board_rename_done())
            .on_escape(|s: &mut State, _| s.desk.title = None)).w(220.0));
        out.push(button(t, "board-rename-save", "Save", true, false).help("Give the board this name (Return; Esc leaves the old one)").on_press(|s: &mut State| s.board_rename_done()));
        return out;
    }
    if s.desk.making {
        out.push(in_box(t, new_field(s, t)).w(220.0));
        out.push(button(t, "board-add", "Create", true, false).on_press(|s: &mut State| s.add_board()));
        return out;
    }
    let short: String = if open.title.chars().count() > 22 { open.title.chars().take(21).chain(['…']).collect() } else { open.title.clone() };
    out.push(menu_button(s, t, "boards", &short, if map(s) { "The open map; press to open another or to make one" } else { "The open board; press to open another or to make one" }, false));
    // What is put on the map is put there from above.
    if !s.tilted() {
        out.push(menu_button(s, t, "board-put", "+ Add", if map(s) { "Put something on the map" } else { "Put something on the board" }, false).cut(t.accent.alpha(0.12), t.accent));
    }
    out.push(more_button(s, t, "board-more", "More for this board", false));
    out
}

fn new_field(s: &State, t: &Theme) -> El {
    boxed_input(t, &s.board_new, "board-new", if map(s) { "The name of the new map" } else { "The name of the new board" }, if map(s) { "Name of the map" } else { "Name of the board" })
        .on_edit(|s: &mut State| &mut s.board_new)
        .on_submit(|s: &mut State, _| s.add_board())
        .on_escape(|s: &mut State, _| s.desk.making = false)
}

/// The boards of this kind, and a new one.
pub fn list_menu(s: &State, t: &Theme) -> El {
    let mut items: Vec<Item> = s.boards.iter().map(|b| {
        let id = b.id.clone();
        Item::new(format!("board:{}", b.id), b.title.clone(), move |s, _| s.open_board(&id)).mark(s.board.as_deref() == Some(b.id.as_str())).note(match b.items {
            1 => "1 thing".to_string(),
            n => format!("{n} things"),
        })
    }).collect();
    items.push(Item::head("New"));
    items.push(Item::new("board-make", if map(s) { "New world map..." } else { "New moodboard..." }, |s, tx| {
        s.desk.making = true;
        tx.focus("board-new", true);
    }).glyph(icons::icon(icons::PLUS, (5.0, 5.0), 2.0, t.text)));
    menu(t, "boards", if map(s) { "World maps" } else { "Boards" }, Align::End, items)
}

/// Shows the thing that was just put on the board.
fn show_new(s: &mut State, tx: &mut Tx) {
    if let Some(id) = s.board_pick {
        tx.scroll_into_view_in("board-scroll", format!("board-item:{id}"));
    }
}

fn write_new(s: &mut State, tx: &mut Tx, note: bool) {
    if note { s.board_add_note() } else { s.board_add_text() }
    show_new(s, tx);
    tx.focus("board-typing", true);
}

pub fn add_menu(s: &State, t: &Theme) -> El {
    let glyph = |art: &'static [&'static str]| el().size(20.0, 20.0).center().child(icons::art(art, 1.5, t.muted));
    let mut items = vec![
        Item::new("board-add-picture", "Picture of the project...", |s, _| s.ask_board_picture()).glyph(glyph(icons::PICTURE)),
        Item::new("board-add-text", "Text", |s, tx| write_new(s, tx, false)).glyph(glyph(icons::LETTER)),
        Item::new("board-add-note", "Note", |s, tx| write_new(s, tx, true)).glyph(glyph(icons::NOTE)),
        Item::new("board-add-container", if map(s) { "Region" } else { "Container" }, |s, tx| { s.board_add_container(); show_new(s, tx) }).glyph(glyph(icons::CONTAINER)),
    ];
    if map(s) {
        items.insert(0, Item::new("board-add-place", "Place...", |_, tx| tx.focus("board-place", true)).glyph(glyph(icons::PATH)));
        items.insert(1, Item::new("board-add-ground", "Ground: a picture under the map...", |s, _| s.ask_board_ground()).glyph(glyph(icons::PICTURE)));
    }
    items.push(Item::head("Shapes"));
    items.extend(shapes(s, t, "board-add-shape"));
    menu(t, "board-put", "Put on the board", Align::End, items)
}

fn shapes<'a>(s: &'a State, t: &'a Theme, key: &'a str) -> impl Iterator<Item = Item> + 'a {
    Tool::ALL.into_iter().filter_map(move |tool| tool.shape().map(|shape| {
        let glyph = el().size(20.0, 20.0).center().child(el().size(16.0, 16.0).shape(Shape::new().stroke_with(board::outline(shape, [1.0, 1.0, 14.0, 14.0]), true, 2.0, LineCap::Butt, if s.desk.tool == tool { t.accent } else { t.muted })));
        Item::new(format!("{key}:{}", tool.name()), tool.name(), move |s, _| s.set_board_tool(tool)).glyph(glyph)
    }))
}

/// What a world map is made of: ways drawn by hand, land, and marks.
pub fn elements_menu(s: &State, t: &Theme) -> El {
    let glyph = |art: &str| el().size(20.0, 20.0).center().child(sprites::sprite(art, 16.0, t.scale));
    let tool = |key: &str, tool: Tool, art: &str| Item::new(format!("board-element:{key}"), tool.name(), move |s, _| s.set_board_tool(tool)).mark(s.desk.tool == tool).glyph(glyph(art));
    let mark = |key: &'static str, name: &str, art: &str| Item::new(format!("board-element:{key}"), name, move |s, tx| {
        s.board_add_mark(key);
        show_new(s, tx);
        tx.focus("board-typing", true);
    }).glyph(glyph(art));
    menu(t, "board-elements", "Elements of the map", Align::Start, vec![
        Item::head("Ways, by hand or by points"),
        tool("road", Tool::Road, "road"), tool("sidewalk", Tool::Sidewalk, "sidewalk"), tool("trail", Tool::Trail, "trail"), tool("bridge", Tool::Bridge, "bridge"),
        Item::head("Water"),
        tool("river", Tool::River, "river"), tool("stream", Tool::Stream, "stream"), tool("lake", Tool::Lake, "lake"), tool("waterfall", Tool::Waterfall, "waterfall"),
        Item::head("Land"),
        tool("forest", Tool::Forest, "woods"), tool("hills", Tool::Hills, "hills"), tool("mountains", Tool::Mountains, "mountains"), tool("cliff", Tool::Cliff, "cliff"),
        Item::head("Marks with a name"),
        mark("save", "Save point", "save"), mark("resource", "Resource", "resource"), mark("npc", "NPC", "npc"),
    ])
}

/// The heights of the map: how they are shaped, a landscape to begin with, and what is shown.
pub fn relief_menu(s: &State, t: &Theme) -> El {
    let glyph = |art: &'static [&'static str]| el().size(20.0, 20.0).center().child(icons::art(art, 1.5, t.muted));
    let tool = |tool: Tool, art: &'static [&'static str]| Item::new(format!("board-relief:{}", tool.name()), tool.name(), move |s, _| s.set_board_tool(tool)).mark(s.desk.tool == tool).glyph(glyph(art));
    let ready = |name: &str, ready: Ready| Item::new(format!("board-relief:{name}"), name, move |s, tx| {
        s.relief_start(ready);
        // It is as large as the map, so all of it is shown.
        s.board_fit(tx);
    });
    let mut items = vec![
        Item::head("Shape the land"),
        tool(Tool::Raise, icons::RAISE), tool(Tool::Lower, icons::LOWER), tool(Tool::Smooth, icons::SMOOTH), tool(Tool::Level, icons::LEVEL),
        Item::head("Lay a whole landscape"),
        ready("Island", Ready::Island).note("again: another"), ready("Valley", Ready::Valley), ready("Mountain land", Ready::Mountains), ready("Plain", Ready::Plain),
    ];
    items.extend([Item::head("Unity and files"), Item::new("board-relief:file", "Take heights from a file...", |s, tx| s.ask_heightmap(tx))]);
    if s.desk.relief.is_some() {
        items.push(Item::new("board-relief:unity", "Heights for Unity...", |s, _| s.ask_terrain()));
    }
    if let Some(relief) = &s.desk.relief {
        let part = |name: &str, part: i64| Item::new(format!("board-relief:{name}"), name, move |s, _| s.relief_show(part)).mark(relief.show & part != 0);
        items.extend([
            Item::head("Show"),
            part("Colours by height", relief::COLOURS), part("Contour lines", relief::LINES), part("Shaded slopes", relief::SHADE), part("Heights in numbers", relief::NUMBERS), part("Scale of heights", relief::SCALE),
            Item::new("board-relief:remove", "Remove the relief", |s, _| s.relief_remove()).danger(),
        ]);
    }
    menu(t, "board-relief", "Relief of the map", Align::Start, items)
}

/// The picture of the heights, and what is written on it.
fn land(s: &State, t: &Theme, relief: &Relief) -> El {
    let (z, dark) = (s.desk.zoom.0, t.dark_paper);
    let px = if z > 0.7 { 2 } else if z > 0.4 { 4 } else { 8 };
    let mut out = el().key("board-relief-land").role("img").label("The relief of the map").pin(Some(0.0), Some(0.0), None, None).size(BOARD_SIZE.0, BOARD_SIZE.1);
    for row in 0..(BOARD_SIZE.1 / relief::TILE) as usize {
        for col in 0..(BOARD_SIZE.0 / relief::TILE) as usize {
            out = out.child(el().pin(Some(col as f32 * relief::TILE), Some(row as f32 * relief::TILE), None, None).size(relief::TILE, relief::TILE).a11y_hidden()
                .pixels_fit(&s.relief_tile(relief, col, row, px, dark), SurfaceFit::Fill).image_filter(ImageFilter::Nearest));
        }
    }
    // Too small to read from far away.
    if relief.show & relief::NUMBERS == 0 || z < 0.4 {
        return out;
    }
    let colours = relief.show & relief::COLOURS != 0;
    let (line, word) = if colours || !dark { (fixed("#6E3D22"), fixed("#2B2440")) } else { (fixed("#E0A068"), t.ink) };
    let mut strokes = Shape::new();
    for m in s.relief_marks(relief).iter() {
        let [x, y] = m.at;
        let height = relief.metres_at(m.height).to_string();
        let sea = m.height < 0.0;
        let place = |inner: El, w: f32, h: f32| row().pin(Some(x - w / 2.0), Some(y - h / 2.0), None, None).size(w, h).center().a11y_hidden().child(inner);
        match m.kind {
            MarkKind::Stroke => strokes = strokes.stroke_with(vec![m.at, [x + m.down[0] * 9.0, y + m.down[1] * 9.0]], false, 2.0, LineCap::Butt, if sea { fixed("#2B63A6") } else { line }),
            // The line gives way to its number, whose top faces up the slope.
            MarkKind::Line if relief.show & relief::LINES != 0 => {
                let plate = if colours { let [r, g, b] = relief::tint(m.height).map(|c| c as u8); fixed(&format!("#{r:02X}{g:02X}{b:02X}")) } else { t.paper };
                let turn = m.down[1].atan2(m.down[0]) - std::f32::consts::FRAC_PI_2;
                out = out.child(place(el().px(3.0).h(13.0).center().fill(plate).rotate(turn).child(text(height).font(t.mono_small).color(if sea { fixed("#1F4F8C") } else if colours { word } else { line })), 60.0, 16.0));
            }
            MarkKind::Line => {}
            MarkKind::Summit | MarkKind::Hollow => {
                let up = if m.kind == MarkKind::Summit { 1.0 } else { -1.0 };
                let mut peak = Shape::new();
                for n in 0..5 {
                    peak = peak.rect([x - 1.0 - n as f32, y + (n as f32 * 2.0 - 5.0) * up - 1.0, 2.0 + 2.0 * n as f32, 2.0], word);
                }
                out = out.child(el().pin(Some(0.0), Some(0.0), None, None).size(BOARD_SIZE.0, BOARD_SIZE.1).shape(peak).a11y_hidden())
                    .child(el().pin(Some(x + 8.0), Some(y - 9.0), None, None).child(text(height).font(t.mono_small).color(word)));
            }
        }
    }
    out.child(el().pin(Some(0.0), Some(0.0), None, None).size(BOARD_SIZE.0, BOARD_SIZE.1).shape(strokes).a11y_hidden())
}

/// The scale of heights, as it stands beside a physical map.
fn scale_of_heights(t: &Theme, relief: &Relief) -> El {
    let mut list = col().key("board-relief-scale").role("group").label(format!("Scale of heights: a contour line every {} metres", relief.metres)).padding(8.0).gap(0.0).cut(t.bar, t.line_dim)
        .child(el().pb(4.0).child(text("Height, m").font(t.small).color(t.muted)));
    for (n, (from, hex)) in relief::BANDS.iter().enumerate().rev() {
        let words = if n == 0 { "deeper".to_string() } else { relief.metres_at(*from as f32).to_string() };
        list = list.child(row().h(16.0).gap(7.0).items_center().child(el().size(20.0, 16.0).fill(fixed(&format!("#{hex:06X}")))).child(text(words).font(t.mono_small).color(t.text)));
    }
    list.child(el().pt(5.0).child(text(format!("Line: {} m", relief.metres)).font(t.small).color(t.muted)))
}

pub fn shapes_menu(s: &State, t: &Theme) -> El {
    menu(t, "board-shapes", "Shapes", Align::Start, shapes(s, t, "board-tool").collect())
}

pub fn more_menu(s: &State, t: &Theme) -> El {
    menu(t, "board-more", "More for this board", Align::End, vec![
        Item::new("board-rename", "Rename...", |s, tx| {
            s.board_rename();
            tx.focus("board-rename-field", true);
        }),
        Item::head("Show"),
        Item::new("board-names", "Names of pictures", |s, _| s.toggle_board_names()).mark(s.settings.board_names),
        Item::new("board-grid", "Grid", |s, _| s.toggle_board_grid()).mark(s.settings.board_grid),
        Item::head("Board"),
        Item::new("board-delete", "Delete board...", |s, _| s.delete_board()).danger(),
    ])
}

/// What can be done with the place and size of the picked things.
pub fn arrange_menu(s: &State, t: &Theme) -> El {
    let count = s.board_free().len();
    let mut items = vec![
        Item::new("board-size:more", "Larger", |s, _| s.board_grow(1.0)),
        Item::new("board-size:less", "Smaller", |s, _| s.board_grow(-1.0)),
        Item::new("board-front", "Bring to front", |s, _| s.board_raise(true)),
        Item::new("board-back", "Send to back", |s, _| s.board_raise(false)),
        Item::head("Several things"),
        Item::new("board-row", "Dock in a row", |s, _| s.board_line_up(true)).on(count > 1),
        Item::new("board-column", "Dock in a column", |s, _| s.board_line_up(false)).on(count > 1),
        Item::new("board-join", "Join by an arrow", |s, _| s.board_join()).on(count == 2).note("again: remove"),
        Item::head("Move a step"),
    ];
    for (key, name, dx, dy) in [("left", "Left", -1.0, 0.0), ("up", "Up", 0.0, -1.0), ("down", "Down", 0.0, 1.0), ("right", "Right", 1.0, 0.0)] {
        items.push(Item::new(format!("board-move:{key}"), name, move |s, _| s.board_nudge(dx, dy)).note(format!("{name} arrow")));
    }
    menu(t, "board-arrange", "Arrange", Align::Start, items)
}

/// A tool of the floating bar: a picture, with its name as the tooltip.
pub(super) fn tool_button(t: &Theme, key: &str, name: &str, art: &[&str], on: bool) -> El {
    let clear = t.bar.alpha(0.0);
    el().key(key.to_string()).label(name.to_string()).help(name.to_string()).focusable(true)
        .size(34.0, 34.0).center().cut(if on { t.accent.alpha(0.18) } else { clear }, if on { t.accent } else { clear }).hot(t).focus_ring(2.0, 0.0, t.focus)
        .child(icons::art(art, 2.0, if on { t.accent } else { t.text }))
}

/// A bar that floats over the canvas.
pub(super) fn floating(t: &Theme) -> El {
    row().padding(4.0).gap(2.0).items_center().cut(t.bar, t.line_dim)
}

fn tools(s: &State, t: &Theme) -> El {
    let tool = |tool: Tool, art: &'static [&'static str]| tool_button(t, &format!("board-tool:{}", tool.name()), tool.about(), art, s.desk.tool == tool).role("radio").checked(s.desk.tool == tool)
        .on_press(move |s: &mut State| s.set_board_tool(tool));
    let shape = s.desk.tool.shape().is_some();
    let mut bar = floating(t).key("board-tools").role("toolbar").label("Tools of the board")
        .child(tool(Tool::Move, icons::CURSOR))
        .child(tool(Tool::Pan, icons::HAND))
        .child(divider(t.line_dim, 22.0).mx(4.0))
        .child(tool_button(t, "board-text", "Text: put one on the board and type in place", icons::LETTER, false).role("button").on_press_tx(|s: &mut State, tx| write_new(s, tx, false)))
        .child(tool_button(t, "board-picture", "Picture of the project", icons::PICTURE, false).role("button").on_press(|s: &mut State| s.ask_board_picture()))
        .child(tool_button(t, "board-note", "Note: put one on the board and type in place", icons::NOTE, false).role("button").on_press_tx(|s: &mut State, tx| write_new(s, tx, true)))
        .child(tool_button(t, "board-container", "Container: an area under the things that groups them. With things picked, it is put around them.", icons::CONTAINER, false).role("button")
            .on_press_tx(|s: &mut State, tx| { s.board_add_container(); show_new(s, tx) }))
        .child(tool_button(t, "menu:board-shapes", "Shapes", icons::SHAPES, shape).role("button").expanded(s.menu.as_deref() == Some("board-shapes")).on_press(|s: &mut State| s.toggle_menu("board-shapes")))
        .child(divider(t.line_dim, 22.0).mx(4.0))
        .child(tool(Tool::Arrow, icons::ARROW))
        .child(tool(Tool::Line, icons::STROKE))
        .child(tool(Tool::Brush, icons::BRUSH))
        .child(tool(Tool::Eraser, icons::ERASER));
    if map(s) {
        let on = s.board_pick.is_some();
        let (open, used) = (s.menu.as_deref() == Some("board-elements"), s.desk.tool.way().or(s.desk.tool.land()).is_some());
        bar = bar.child(divider(t.line_dim, 22.0).mx(4.0))
            .child(row().key("menu:board-elements").role("button").label("Elements of the map").help("Road, sidewalk, forest trail, bridge, river, stream, lake, waterfall, woodland, hills, mountains, cliff, save point, resource, NPC").focusable(true).expanded(open)
                .h(34.0).px(8.0).gap(7.0).items_center().cut(if used || open { t.accent.alpha(0.18) } else { t.bar.alpha(0.0) }, if used || open { t.accent } else { t.bar.alpha(0.0) }).hot(t).focus_ring(2.0, 0.0, t.focus)
                .child(sprites::sprite("woods", 16.0, t.scale)).child(text("Elements").font(t.body).color(t.text))
                .on_press(|s: &mut State| s.toggle_menu("board-elements")))
            .child(tool_button(t, "menu:board-relief", "Relief: heights shown by colours, contour lines and shade, as on a physical map", icons::CONTOURS, s.desk.tool.relief()).role("button").expanded(s.menu.as_deref() == Some("board-relief")).on_press(|s: &mut State| s.toggle_menu("board-relief")))
            .child(tool_button(t, "board-path", "Path: joins the picked thing to another. Press Path, then the other thing; the same again removes the path.", icons::PATH, s.board_link.is_some()).role("button")
                .focusable(on).disabled(!on).opacity(if on { 1.0 } else { 0.4 }).on_press(|s: &mut State| s.board_path()));
    }
    bar
}

fn steps(s: &State, t: &Theme) -> El {
    let step = |key: &str, name: &str, art: &[&str], on: bool| tool_button(t, key, name, art, false).role("button").focusable(on).disabled(!on).opacity(if on { 1.0 } else { 0.4 });
    floating(t)
        .child(step("board-undo", "Undo the last change of this board (Cmd+Z)", icons::UNDO, s.board_can_undo()).on_press(|s: &mut State| s.board_undo(false)))
        .child(step("board-redo", "Redo (Cmd+Shift+Z)", icons::REDO, s.board_can_redo()).on_press(|s: &mut State| s.board_undo(true)))
}

fn zoom(s: &State, t: &Theme) -> El {
    let now = s.desk.zoom.0;
    floating(t).key("board-zoom").role("group").label("Scale of the board")
        .child(tool_button(t, "board-zoom:less", "Smaller (pinch, or Cmd with the wheel)", icons::MINUS, false).role("button").on_press_tx(|s: &mut State, tx| s.board_zoom_step(false, tx)))
        .child(el().key("board-zoom:one").role("button").label(format!("Scale {} percent; press for 100", (now * 100.0).round())).help("Show the board at its own size").focusable(true).w(50.0).h(34.0).center().focus_ring(2.0, 0.0, t.focus)
            .child(text(format!("{}%", (now * 100.0).round())).key("board-zoom-value").font(t.mono_small).color(t.text))
            .on_press_tx(|s: &mut State, tx| s.board_zoom(1.0, None, tx)))
        .child(tool_button(t, "board-zoom:more", "Larger (pinch, or Cmd with the wheel)", icons::PLUS_ART, false).role("button").on_press_tx(|s: &mut State, tx| s.board_zoom_step(true, tx)))
        .child(divider(t.line_dim, 22.0).mx(4.0))
        .child(el().key("board-fit").role("button").label("Fit: show everything on the board").help("Show everything on the board").focusable(true).h(34.0).px(10.0).center().focus_ring(2.0, 0.0, t.focus)
            .child(text("Fit").font(t.body).color(t.text))
            .on_press_tx(|s: &mut State, tx| s.board_fit(tx)))
        .children(map(s).then(|| divider(t.line_dim, 22.0).mx(4.0)))
        .children(map(s).then(|| super::tilt::switch(t, false)))
}

/// A square of colour to pick.
fn swatch(t: &Theme, key: String, name: String, face: El, on: bool) -> El {
    el().key(key).role("radio").label(name.clone()).help(name).checked(on).focusable(true)
        .size(28.0, 28.0).center().cut(t.bar.alpha(0.0), if on { t.accent } else { t.accent.alpha(0.0) }).hot(t).focus_ring(2.0, 0.0, t.focus).child(face)
}

/// What can be done with the picked things, or how the tool in hand draws. Nothing is shown
/// when there is nothing to say.
fn context(s: &State, t: &Theme, room: f32) -> Option<El> {
    let picks = s.board_picks();
    let drawing = !matches!(s.desk.tool, Tool::Move | Tool::Pan | Tool::Eraser);
    if let (Some((_, name)), Some(path)) = (&s.desk.path, s.board_picked_path()) {
        return Some(path_bar(s, t, name, path, room));
    }
    if picks.is_empty() && !drawing {
        return None;
    }
    let (texts, places, free) = (s.board_texts(), s.board_marked(), s.board_free());
    let line = || row().gap(4.0).items_center().flex_wrap();
    let seg = |key: String, name: &str, help: &str, on: bool| segment(t, &key, name, on).px(9.0).help(help.to_string());
    let mut first = line();
    // A way and a piece of land have colours of their own.
    let plain = s.desk.tool.way().is_none() && s.desk.tool.land().is_none() && !s.desk.tool.relief();
    if (drawing && plain) || !texts.is_empty() || !places.is_empty() {
        let mut colors = row().key("board-colors").role("radiogroup").label("Colour").items_center();
        for n in 0..board::COLORS {
            let name = if n == 0 { "The ink colour".to_string() } else { format!("Colour {n}") };
            colors = colors.child(swatch(t, format!("board-color:{n}"), name, el().size(18.0, 18.0).cut(color_of(t, n), t.line_dim), s.desk.color == n).on_press(move |s: &mut State| s.set_board_color(n)));
        }
        first = first.child(colors);
    }
    if drawing && s.desk.tool.shape().is_none() && s.desk.tool.land().is_none() {
        let mut widths = segments(t, "Width of the line").key("board-widths");
        for (n, (name, _)) in board::WIDTHS.iter().enumerate() {
            widths = widths.child(seg(format!("board-width:{name}"), name, if s.desk.tool.relief() { "The size of the brush" } else { "The width of what is drawn next" }, s.desk.width.0 == n).on_press(move |s: &mut State| s.desk.width = board::Width(n)));
        }
        first = first.child(widths);
    }
    if s.desk.tool.way().is_some() {
        let line = s.settings.board_line;
        let by_hand = if s.desk.tool == Tool::Bridge { "Drag" } else { "Brush" };
        first = first.child(segments(t, "How the way is drawn").key("board-ways-by")
            .child(seg("board-by:hand".to_string(), by_hand, "Draw it in one go, with the button held", !line).on_press(|s: &mut State| s.set_board_line(false)))
            .child(seg("board-by:points".to_string(), "Line", "Press from point to point; the way runs straight between them", line).on_press(|s: &mut State| s.set_board_line(true))));
    }
    if s.desk.tool.relief() {
        let strong = s.desk.strong;
        first = first.child(segments(t, "How hard the brush presses").key("board-press")
            .child(seg("board-press:soft".to_string(), "Soft", "A little at every pass", !strong).on_press(|s: &mut State| s.desk.strong = false))
            .child(seg("board-press:strong".to_string(), "Strong", "Much at every pass", strong).on_press(|s: &mut State| s.desk.strong = true)));
        let now = s.desk.relief.as_ref().map_or(10, |r| r.metres);
        let mut steps = segments(t, "Metres between two contour lines").key("board-metres");
        for metres in relief::METRES {
            steps = steps.child(seg(format!("board-metres:{metres}"), &metres.to_string(), "Metres between two contour lines; the land stays as it is drawn", now == metres).on_press(move |s: &mut State| s.relief_metres(metres)));
        }
        if s.desk.relief.is_some() {
            first = first.child(el().px(4.0).child(caption(t, "Line every, m", t.muted))).child(steps);
        }
    }
    if drawing && !plain {
        let about = match &s.desk.run {
            Some(run) => format!("{}: {}. Return or the last point ends it, Backspace takes one back, Esc drops it", s.desk.tool.name(), if run.points.len() == 1 { "1 point".to_string() } else { format!("{} points", run.points.len()) }),
            None if s.board_by_points() => format!("{}: press from point to point; Shift keeps it straight", s.desk.tool.name()),
            None => s.desk.tool.about().to_string(),
        };
        if s.desk.run.is_some() {
            first = first.child(button(t, "board-run-done", "Done", true, false).h(28.0).help("End the way here and keep it (Return)").on_press(|s: &mut State| s.board_run_done()));
        }
        first = first.child(el().px(6.0).child(text(about).key("board-about").font(t.small).color(t.muted)));
    }
    if !picks.is_empty() {
        if picks.len() > 1 {
            first = first.child(el().px(8.0).child(text(format!("{} picked", picks.len())).font(t.strong).color(t.text)));
        }
        let target = s.board_pick.and_then(|id| s.board_item(id)).and_then(|i| match i.kind.as_str() {
            "image" => Some(crate::find::Ref::File(std::path::PathBuf::from(&i.target))),
            "block" | "resource" | "npc" => s.blocks.iter().any(|b| b.id == i.target).then(|| crate::find::Ref::Record(crate::store::Kind::Block, i.target.clone())),
            _ => None,
        });
        if let Some(to) = target {
            first = first.child(small_button(t, "board-open".to_string(), "Open", "Open the picked picture or block").on_press_tx(move |s: &mut State, tx| s.go(&to, tx)));
        }
        if !free.is_empty() {
            first = first.child(menu_button(s, t, "board-arrange", "Arrange", "Size, order and place of the picked things", false).h(32.0));
        }
        first = first.child(if free.is_empty() {
            small_button(t, "board-lock".to_string(), "Unlock", "Let it be moved and changed again (Cmd+L)")
        } else {
            small_button(t, "board-lock".to_string(), "Lock", "Keep it as it is: it cannot be moved, resized, changed or removed until it is unlocked (Cmd+L)")
        }.on_press(|s: &mut State| s.board_lock()));
        if !free.is_empty() {
            first = first.child(small_button(t, "board-remove".to_string(), "Remove", "Take the picked things off the board; the files of pictures stay (Delete)").on_press(|s: &mut State| s.board_remove()));
        }
    }
    // How high the picked things stand when the map is seen aslant.
    if let Some((tall, own)) = s.board_tall().filter(|_| map(s)) {
        let metres = tall * s.desk.relief.as_ref().map_or(10, |r| r.metres) as f64;
        let shown = if metres < 10.0 { format!("{}", (metres * 10.0).round() / 10.0) } else { format!("{metres:.0}") };
        first = first.child(row().key("board-tall").role("group").label(format!("Height in 3D: {shown} metres")).items_center().gap(2.0)
            .child(el().px(4.0).child(caption(t, "Height, m", t.muted)))
            .child(tool_button(t, "board-tall:less", "Lower in the 3D view", icons::MINUS, false).role("button").on_press(|s: &mut State| s.board_set_tall(-1)))
            .child(el().key("board-tall:usual").role("button").label("The usual height").help(if own { "Press for the usual height of its kind" } else { "The usual height of its kind" }).focusable(true).min_w(40.0).h(34.0).center().focus_ring(2.0, 0.0, t.focus)
                .child(text(shown).key("board-tall-value").font(t.mono_small).color(if own { t.text } else { t.muted })).on_press(|s: &mut State| s.board_set_tall(0)))
            .child(tool_button(t, "board-tall:more", "Higher in the 3D view", icons::PLUS_ART, false).role("button").on_press(|s: &mut State| s.board_set_tall(1))));
    }
    let marks = places.first().filter(|_| map(s)).map(|item| {
        let mut marks = segments(t, "What the place is").key("board-marks");
        for (n, name) in std::iter::once("Place").chain(board::MARKS.iter().map(|m| m.0)).enumerate() {
            marks = marks.child(seg(format!("board-mark:{name}"), name, if n == 0 { "A place like any other" } else { "Mark the place on the map" }, item.mark == n as i64).on_press(move |s: &mut State| s.board_mark(n as i64)));
        }
        line().child(marks)
    });
    let second = texts.first().map(|item| {
        let mut sizes = segments(t, "Size of the text");
        for (n, (name, help)) in [("S", "Small text"), ("M", "Middle text"), ("L", "Large text"), ("XL", "The largest text")].into_iter().enumerate() {
            sizes = sizes.child(seg(format!("board-text-size:{name}"), name, help, item.text_size == n as i64).on_press(move |s: &mut State| s.board_set_text(|i| i.text_size = n as i64)));
        }
        let mut sides = segments(t, "Side of the text");
        for (n, (name, help)) in [("Left", "Text at the left"), ("Mid", "Text in the middle"), ("Right", "Text at the right")].into_iter().enumerate() {
            sides = sides.child(seg(format!("board-text-align:{name}"), name, help, item.align == n as i64).on_press(move |s: &mut State| s.board_set_text(|i| i.align = n as i64)));
        }
        let mut looks = segments(t, "Fill and frame");
        for (n, (name, help)) in [("Fill", "Filled with its colour"), ("Frame", "Only a frame in its colour"), ("None", "Neither fill nor frame, the text alone; a shape keeps its frame")].into_iter().enumerate() {
            looks = looks.child(seg(format!("board-text-look:{name}"), name, help, item.look == n as i64).on_press(move |s: &mut State| s.board_set_text(|i| i.look = if i.kind == "shape" { n.min(1) } else { n } as i64)));
        }
        let mut inks = row().role("radiogroup").label("Colour of the text").items_center().child(el().px(4.0).child(caption(t, "Text", t.muted)));
        for n in 0..=board::COLORS + 1 {
            let (name, face) = match n {
                0 => ("The colour that reads on the fill".to_string(), text("A").font(t.strong).color(t.text)),
                n if n > board::COLORS => ("Text in the colour of paper".to_string(), el().size(18.0, 18.0).cut(t.paper, t.line)),
                n => (format!("Text in {}", if n == 1 { "the ink colour".to_string() } else { format!("colour {}", n - 1) }), el().size(18.0, 18.0).cut(color_of(t, n - 1), t.line_dim)),
            };
            inks = inks.child(swatch(t, format!("board-text-ink:{n}"), name, face, item.ink == n).on_press(move |s: &mut State| s.board_set_text(|i| i.ink = n)));
        }
        line().key("board-text-bar").role("toolbar").label("How the picked texts look").child(sizes).child(sides).child(looks).child(inks)
    });
    // What a mark can stand for: the resources of the game, or its characters.
    let offers = s.board_offers();
    let offers = (!offers.is_empty()).then(|| {
        let more = offers.len().saturating_sub(10);
        let what = if s.board_pick.and_then(|id| s.board_item(id)).is_some_and(|i| i.kind == "npc") { "Character" } else { "Resource" };
        line().key("board-offers").role("group").label(format!("{what}: pick what this mark stands for")).child(el().px(4.0).child(caption(t, what, t.muted)))
            .children(offers.into_iter().take(10).map(|(id, name)| {
                let pick = id.clone();
                el().key(format!("board-offer:{id}")).role("button").label(format!("This is {name}")).focusable(true).h(28.0).px(9.0).max_w(200.0).center().cut(t.panel, t.line_dim).hot(t).focus_ring(2.0, 0.0, t.focus)
                    .child(text(name).font(t.small).color(t.text).truncate())
                    .on_press(move |s: &mut State| s.board_stand_for(&pick))
            }))
            .children((more > 0).then(|| text(format!("+{more}: type to narrow")).font(t.small).color(t.muted)))
    });
    Some(col().key("board-context").role("toolbar").label("What is picked").padding(6.0).gap(6.0).max_w(room).cut(t.bar, t.line_dim).child(first).children(marks).children(offers).children(second))
}

/// The picked path of a map: its name, where it leads and what it is.
fn path_bar(s: &State, t: &Theme, name: &rune::TextEdit, path: &crate::store::BoardEdge, room: f32) -> El {
    let title = |id: i64| {
        let name = s.board_item(id).map(|i| s.board_name(i)).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "the other end".to_string());
        if name.chars().count() > 18 { name.chars().take(17).chain(['…']).collect() } else { name }
    };
    let seg = |key: String, name: &str, help: &str, on: bool| segment(t, &key, name, on).px(9.0).help(help.to_string());
    let mut ways = segments(t, "Where the path leads");
    for (way, name, help) in [(0, "Both ways".to_string(), "It can be walked there and back"), (1, format!("To {}", title(path.b)), "It leads only there"), (2, format!("To {}", title(path.a)), "It leads only there")] {
        ways = ways.child(seg(format!("board-path-way:{way}"), &name, help, path.way == way).on_press(move |s: &mut State| s.board_set_path(|e| e.way = way)));
    }
    let mut looks = segments(t, "What the path is");
    for (look, name, help) in [(0, "Open", "Anyone can walk it"), (1, "Locked", "It needs a key, an ability or an event"), (2, "Secret", "The player has to find it")] {
        looks = looks.child(seg(format!("board-path-look:{look}"), name, help, path.look == look).on_press(move |s: &mut State| s.board_set_path(|e| e.look = look)));
    }
    let field = boxed_input(t, name, "board-path-name", "The name of the path", "Name of the path")
        .on_edit(|s: &mut State| match &mut s.desk.path {
            Some((_, edit)) => edit,
            None => &mut s.board_new,
        })
        .on_submit(|s: &mut State, _| s.board_set_path(|_| {}))
        .on_escape(|s: &mut State, _| s.desk.path = None);
    row().key("board-context").role("toolbar").label("The picked path").padding(6.0).gap(6.0).max_w(room).items_center().flex_wrap().cut(t.bar, t.line_dim)
        .child(in_box(t, field).w(200.0)).child(ways).child(looks)
        .child(small_button(t, "board-path-remove".to_string(), "Remove", "Take the path off the map").on_press(|s: &mut State| s.board_cut_path()))
}

/// A world map: the field for a place, and the places that are not on the map yet.
fn places(s: &State, t: &Theme, room: f32) -> El {
    let field = boxed_input(t, &s.board_place, "board-place", "A place for the map", "Place (Return)")
        .on_edit(|s: &mut State| &mut s.board_place)
        .on_submit(|s: &mut State, _| s.board_add_place());
    let mut line = row().key("board-places").role("list").label("Places not on the map").max_w(room).padding(6.0).gap(6.0).items_center().flex_wrap().cut(t.bar, t.line_dim)
        .child(in_box(t, field).w(160.0));
    for block in s.board_places().into_iter().take(10) {
        let id = block.id.clone();
        line = line.child(el().key(format!("board-place:{}", block.id)).role("button").label(format!("Put {} on the map", block.title)).help("Put this place on the map").focusable(true)
            .h(28.0).px(9.0).center().cut(t.panel, t.line_dim).hot(t).focus_ring(2.0, 0.0, t.focus)
            .child(text(format!("+ {}", block.title)).font(t.small).color(t.text))
            .on_press(move |s: &mut State| s.board_add_block(&id)));
    }
    let lost: Vec<String> = s.board_lost().into_iter().filter_map(|id| s.board_item(id)).filter_map(|i| s.blocks.iter().find(|b| b.id == i.target)).map(|b| b.title.clone()).collect();
    if !lost.is_empty() {
        let more = lost.len().saturating_sub(4);
        let names = lost[..lost.len() - more].join(", ");
        line = line.child(text(if more > 0 { format!("No way from Start: {names} and {more} more") } else { format!("No way from Start: {names}") }).key("board-lost").font(t.small).color(t.warn).wrap_anywhere());
    }
    line
}

/// The open board, filling the page.
pub fn panel(s: &State, t: &Theme, scale: f32) -> El {
    let frame = |inner: El| col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.paper, inner));
    let Some(open) = s.board.as_ref().and_then(|id| s.boards.iter().find(|b| &b.id == id)) else {
        let (title, about) = if map(s) {
            ("No world map yet", "A world map lays the places of the game out by hand and joins them by paths. A place is a design block, so its text lives in Design Library.")
        } else {
            ("No moodboard yet", "A moodboard is a free canvas: pictures of the project, notes, shapes and arrows, laid out by hand.")
        };
        let make = s.root.is_some().then(|| row().gap(8.0).items_center()
            .child(in_box(t, new_field(s, t)).w(260.0))
            .child(button(t, "board-add", if map(s) { "Create map" } else { "Create board" }, true, true).on_press(|s: &mut State| s.add_board())));
        return frame(col().w_full().grow(1.0).center().padding(24.0).gap(4.0)
            .child(super::kit::empty(t, "board-empty", title, if s.root.is_some() { about } else { "Choose a project folder first." }, true)).children(make));
    };
    if s.tilted() {
        return frame(super::tilt::panel(s, t));
    }
    let room = shell::content_width(s, t) - 2.0 * 12.0;
    let z = s.desk.zoom.0;
    let seen = s.desk.seen.clone();
    let scroll = col().key("board-scroll").w_full().grow(1.0).min_h(0.0).scroll_xy()
        .on_scroll_offset(move |p| seen.set((p.offset, p.viewport)))
        .on_wheel(|s: &mut State, e: WheelEvent, tx| {
            let zooms = e.mods.cmd || e.mods.ctrl;
            if zooms {
                s.board_zoom(s.desk.zoom.0 * (e.dy / 200.0).exp(), Some([e.x, e.y]), tx);
            }
            zooms
        })
        .on_magnify(|s: &mut State, e: rune::MagnifyEvent, tx| {
            s.board_zoom(s.desk.zoom.0 * (1.0 + e.delta), Some([e.x, e.y]), tx);
            true
        })
        .child(el().size(BOARD_SIZE.0 * z + 2.0 * MARGIN.0, BOARD_SIZE.1 * z + MARGIN.1 + MARGIN.2)
            .child(canvas(s, t, scale, &open.title).pin(Some(MARGIN.0), Some(MARGIN.1), None, None).origin(0.0, 0.0).scale(z)))
        .scroll_bars_xy_styled(bars(t, true), bars(t, true).horizontal())
        // The wheel held down moves the board, whatever tool is in hand and whatever lies there.
        .pointer_buttons([PointerButton::Middle])
        .on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| if tx.button() == PointerButton::Middle { pan(s, d, tx) });
    // The hand takes the whole window of the canvas, whatever lies under it.
    let hold = (s.desk.tool == Tool::Pan || s.desk.panning).then(|| el().key("board-pan").label(Tool::Pan.about()).pin(Some(0.0), Some(0.0), Some(12.0), Some(12.0)).cursor(if s.desk.dragged { Cursor::Grabbing } else { Cursor::Grab })
        .on_wheel(|s: &mut State, e: WheelEvent, tx| {
            if e.mods.cmd || e.mods.ctrl {
                s.board_zoom(s.desk.zoom.0 * (e.dy / 200.0).exp(), Some([e.x, e.y]), tx);
            } else {
                let ([x, y], _) = s.desk.seen.get();
                tx.scroll_to_instant("board-scroll", x - e.dx, y - e.dy);
            }
            true
        })
        .pointer_buttons([PointerButton::Middle])
        .on_drag(pan));
    // A narrow window gives the bar of the picked things a row of its own, over the scale.
    let narrow = room < 900.0;
    let bar = context(s, t, if narrow { room } else { room - 240.0 });
    let places = map(s).then(|| places(s, t, room - 240.0));
    let foot = if narrow {
        col().gap(8.0).child(row().w_full().justify_between().items_end().child(el().children(places)).child(zoom(s, t))).child(row().children(bar))
    } else {
        row().justify_between().items_end().child(col().gap(8.0).items_start().min_w(0.0).children(places).children(bar)).child(zoom(s, t))
    };
    let legend = s.desk.relief.as_ref().filter(|r| map(s) && r.show & relief::SCALE != 0 && r.show & relief::COLOURS != 0).map(|r| scale_of_heights(t, r).pin(None, Some(62.0), Some(20.0), None));
    let armed = s.board_armed.then(|| row().key("board-delete-sure").role("alertdialog").label("Delete this board?").padding(8.0).pl(14.0).gap(10.0).items_center().cut(t.bar, t.danger)
        .child(text("Delete this board with everything on it? Pictures stay in the project.").font(t.body).color(t.text))
        .child(danger_button(t, "board-delete", "Delete", false).on_press(|s: &mut State| s.delete_board()))
        .child(button(t, "board-delete-not", "Keep", false, false).on_press(|s: &mut State| s.board_armed = false)));
    frame(col().w_full().grow(1.0).min_h(0.0).child(scroll).children(hold).children(legend)
        .child(row().pin(Some(10.0), Some(10.0), Some(20.0), None).justify_between().items_start().child(tools(s, t)).child(steps(s, t)))
        .children(armed.map(|bar| row().pin(Some(10.0), Some(62.0), Some(20.0), None).justify_center().child(bar)))
        .child(foot.pin(Some(10.0), None, Some(20.0), Some(20.0))))
}

/// A drag of the board itself under the window.
fn pan(s: &mut State, d: &mut Drag, tx: &mut Tx) {
    match d.phase {
        Phase::Down => {
            s.desk.pan_from = s.desk.seen.get().0;
            (s.desk.dragged, s.desk.panning) = (true, tx.button() == PointerButton::Middle);
        }
        Phase::Move => tx.scroll_to_instant("board-scroll", s.desk.pan_from[0] - d.dx, s.desk.pan_from[1] - d.dy),
        Phase::Up => (s.desk.dragged, s.desk.panning) = (false, false),
    }
}

/// The grid of the canvas: a dot at every fourth step of the docking grid.
fn dots(t: &Theme) -> Shape {
    let mut grid = Shape::new();
    for x in 1..(BOARD_SIZE.0 / 44.0) as usize {
        for y in 1..(BOARD_SIZE.1 / 44.0) as usize {
            grid = grid.rect([x as f32 * 44.0 - 1.0, y as f32 * 44.0 - 1.0, 2.0, 2.0], t.ink_muted.alpha(0.45));
        }
    }
    grid
}

/// The field a text of the board is typed into, in its own place.
fn typing(t: &Theme, edit: &rune::TextEdit, font: rune::TextStyle, ink: Color, align: Align, hint: &str) -> El {
    text_input(edit, font).key("board-typing").label("The text on the board").color(ink).align(align)
        .placeholder(hint.to_string(), ink.alpha(0.7)).w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(|s: &mut State| match &mut s.desk.text {
            Some((_, edit)) => edit,
            None => &mut s.board_new,
        })
        .on_input_change(|s: &mut State, _| s.board_typed())
        .on_escape(|s: &mut State, _| s.board_text_done())
}

/// What one thing of the board shows: its name for a screen reader, and its face.
fn face(s: &State, t: &Theme, item: &BoardItem, scale: f32, ink: Color, filled: bool) -> (String, El) {
    let (id, [_, _, w, h]) = (item.id, s.board_rect(item));
    let gone = |words: &str| text(words.to_string()).font(t.small).color(t.ink_muted);
    match item.kind.as_str() {
        "image" => {
            let rel = std::path::PathBuf::from(&item.target);
            let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let face = match s.board_image(&rel, w.max(h) * s.desk.zoom.0, scale) {
                Some(image) => el().w_full().h_full().pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear),
                None => el().w_full().h_full().center().child(gone("picture gone")),
            };
            let caption = s.settings.board_names.then(|| el().key(format!("board-name:{id}")).pin(Some(0.0), None, Some(0.0), Some(0.0)).h(20.0).px(6.0).justify_center().fill(t.bar.alpha(0.82))
                .child(text(name.clone()).font(t.small).color(t.text).w_full().truncate()));
            // Over the caption, so that both can be read.
            let stars = super::kit::stars(t, s.stars(&rel)).map(|row| if caption.is_some() { row.pin(None, None, Some(2.0), Some(22.0)) } else { row });
            (name, el().w_full().h_full().child(face).children(caption).children(stars))
        }
        "block" => match s.blocks.iter().find(|b| b.id == item.target) {
            Some(block) => {
                let about = crate::resources::about(&block.body_md);
                let mark = usize::try_from(item.mark - 1).ok().and_then(|n| board::MARKS.get(n)).map(|(name, color)| el().key(format!("board-marked:{id}")).h(18.0).px(6.0).center().cut(t.tags[color % t.tags.len()], t.tags[color % t.tags.len()])
                    .child(text(name.to_string()).font(t.small).color(t.on_tag)));
                (block.title.clone(), col().w_full().gap(3.0)
                    .child(row().w_full().h(18.0).items_center().justify_between().child(caption(t, if block.category.is_empty() { "Block" } else { &block.category }, t.paper_violet)).children(mark))
                    .child(text(block.title.clone()).font(t.strong).color(t.ink).w_full().wrap_anywhere().max_lines(2))
                    .children((!about.is_empty()).then(|| text(about).font(t.small).color(t.ink_muted).w_full().wrap_anywhere().max_lines(3)))
                    .children(s.cue_words(&format!("place:{}", block.id)).map(|words| text(format!("Plays {words}")).key(format!("board-plays:{id}")).font(t.small).color(t.paper_violet).w_full().wrap_anywhere().max_lines(2))))
            }
            None => ("block gone".to_string(), col().w_full().child(gone("block gone"))),
        },
        kind if board::is_mark(kind) => {
            let name = s.board_name(item);
            let lost = !item.target.is_empty() && !s.blocks.iter().any(|b| b.id == item.target);
            let shown = if lost { format!("{name} (gone)") } else if name.is_empty() { match kind { "save" => "Save point", "npc" => "NPC", _ => "Resource" }.to_string() } else { name.clone() };
            let picture = s.block_picture(&item.target).and_then(|rel| s.board_image(rel, 60.0 * s.desk.zoom.0, scale));
            let picture = match picture {
                Some(image) => el().size(60.0, 60.0).padding(2.0).cut(t.bar, t.line).child(el().size(56.0, 56.0).pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear))
                    .child(el().pin(None, None, Some(-6.0), Some(-6.0)).child(sprites::sprite(kind, 16.0, scale))),
                None => sprites::sprite(kind, 48.0, scale),
            };
            let plate = |inner: El| el().max_w(w).min_h(20.0).px(6.0).center().fill(t.bar.alpha(0.86)).child(inner);
            let label = match &s.desk.text {
                Some((open, edit)) if *open == id => plate(typing(t, edit, t.small, t.text, Align::Center, if kind == "resource" { "Which resource?" } else { "Name" })).w_full().border(1.0, t.accent),
                _ => plate(text(shown.clone()).font(t.small).color(if lost { t.danger } else { t.text }).align(Align::Center).wrap_anywhere().max_lines(2)),
            };
            (shown, col().w_full().gap(3.0).items_center().child(picture).child(label))
        }
        kind if board::is_land(kind) => {
            let plate = |inner: El| el().px(8.0).py(3.0).fill(t.bar.alpha(0.86)).child(inner);
            let label = match &s.desk.text {
                Some((open, edit)) if *open == id => Some(plate(typing(t, edit, t.body, t.text, Align::Center, "Name")).w((w - 12.0).min(220.0))),
                _ => (!item.body.trim().is_empty()).then(|| plate(text(item.body.clone()).font(t.body).color(t.text).align(Align::Center).wrap_anywhere()).max_w(w - 12.0)),
            };
            (item.body.clone(), el().w_full().h_full().child(sprites::land(kind, w, h))
                .children(label.map(|l| row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).items_center().justify_center().child(l))))
        }
        kind => {
            let font = [t.small, t.body, t.heading, t.display][item.text_size.clamp(0, 3) as usize];
            let align = [Align::Start, Align::Center, Align::End][item.align.clamp(0, 2) as usize];
            let area = kind == "container";
            (item.body.clone(), match &s.desk.text {
                Some((open, edit)) if *open == id => col().w_full().child(typing(t, edit, font, ink, align, if area { "Subtitle" } else { "Type here" }).caret(if filled { ink } else { t.accent_hi }, t.focus.alpha(0.45))),
                _ if area && item.body.trim().is_empty() => el(),
                _ => col().w_full().child(text(item.body.clone()).font(font).color(ink).align(align).w_full().wrap_anywhere()),
            })
        }
    }
}

/// One thing of the board in its place.
fn thing(s: &State, t: &Theme, item: &BoardItem, scale: f32, on: bool) -> El {
    let (id, [x, y, w, h]) = (item.id, s.board_rect(item));
    let (writes, shape, area, slip) = (board::holds_text(&item.kind), item.kind == "shape", item.kind == "container", item.kind == "note");
    let yellow = slip && item.color == 0 && item.look == 0;
    let filled = writes && !area && item.look == 0 && (shape || slip || item.color > 0);
    let own = if filled { color_of(t, item.color) } else if item.color == 0 && s.relief_light() { fixed(NOTE.1) } else { line_of(t, item.color) };
    let ink = match item.ink {
        n if n > board::COLORS => t.paper,
        n if n > 0 => if filled { color_of(t, n - 1) } else { line_of(t, n - 1) },
        _ if yellow => fixed(NOTE.1),
        // The fills of tags hold one ink in every skin; the ink colour holds the paper.
        _ if filled => if item.color > 0 { t.on_tag } else { t.paper },
        _ if item.look == 2 || area => own,
        _ => t.ink,
    };
    let (name, body) = face(s, t, item, scale, ink, filled);
    let clear = t.paper.alpha(0.0);
    let (mark, land) = (board::is_mark(&item.kind), board::is_land(&item.kind));
    let line = match item.kind.as_str() {
        _ if mark || land => clear,
        "shape" => clear,
        _ if writes && item.look == 2 => clear,
        _ if area && item.color == 0 => t.ink_muted,
        _ if area || writes && item.look == 1 => own,
        "note" => clear,
        "block" if item.color > 0 => own,
        _ => t.edge,
    };
    let fill = match item.kind.as_str() {
        "image" => t.paper_inset,
        _ if mark || land => clear,
        "shape" => clear,
        _ if yellow => fixed(NOTE.0),
        _ if filled => own,
        "container" if item.look == 0 => if item.color > 0 { own.alpha(0.16) } else { t.paper_inset },
        "container" => clear,
        _ if writes && item.look == 2 => clear,
        "block" if item.color > 0 => t.paper_inset.mix(own, 0.18),
        _ => t.paper_inset,
    };
    let locked = item.locked;
    let mut thing = col().key(format!("board-item:{id}")).role("button").label(format!("{}: {name}", item.kind)).checked(on).focusable(true)
        .pin(Some(x), Some(y), None, None).w(w).focus_ring(2.0, 3.0, t.focus)
        .on_press_tx(move |s: &mut State, tx| {
            // The release of a drag is not a press; a key always is.
            if std::mem::take(&mut s.desk.dragged) && tx.press_point().is_some() {
                return;
            }
            let mods = tx.mods();
            s.board_press(id, mods.shift || mods.cmd || mods.ctrl);
        })
        .on_key(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if s.desk.text.is_some() || !s.board_picks().contains(&id) {
                return false;
            }
            match ev.key {
                Key::Left => s.board_nudge(-1.0, 0.0),
                Key::Right => s.board_nudge(1.0, 0.0),
                Key::Up => s.board_nudge(0.0, -1.0),
                Key::Down => s.board_nudge(0.0, 1.0),
                Key::Backspace | Key::Delete => s.board_remove(),
                _ => return false,
            }
            true
        })
        .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
            let more = tx.mods().shift || tx.mods().cmd || tx.mods().ctrl;
            match d.phase {
                Phase::Down => s.board_grip(Grip::Thing(id, more), [x + d.x, y + d.y]),
                // A locked thing is ground for the hand: a drag on it picks what lies over it.
                Phase::Move if locked => {
                    let (z, at) = (s.desk.zoom.0, [x + d.x, y + d.y]);
                    if s.desk.hand.is_none() && d.dx.hypot(d.dy) > 4.0 {
                        s.board_hand_down([at[0] - d.dx / z, at[1] - d.dy / z], more);
                        s.desk.dragged = true;
                    }
                    s.board_hand_move(at);
                }
                Phase::Move => s.board_held_move([d.dx, d.dy], tx),
                Phase::Up => s.board_drop(d.cancelled()),
            }
        })
        .child(body)
        .children(locked.then(|| el().key(format!("board-locked:{id}")).label("Locked").pin(None, Some(4.0), Some(4.0), None).size(16.0, 16.0).center().fill(t.bar.alpha(0.82)).child(icon(icons::LOCK, (7.0, 8.0), 1.0, t.text))));
    thing = if item.kind == "image" || land {
        // Nothing stands between two docked pictures.
        thing.h(h).fill(fill).clip_rounded(0.0)
    } else if mark {
        thing.min_h(44.0).on_layout(move |s: &mut State, r| { s.desk.heights.insert(id, r[3]); })
    } else {
        thing.min_h((item.h as f32).max(44.0)).padding(if writes && !slip { 6.0 } else { 10.0 }).cut(fill, line)
            .on_layout(move |s: &mut State, r| { s.desk.heights.insert(id, r[3]); })
    };
    if shape {
        let which = item.target.clone();
        // The text stands where the shape is wide: in the middle, in a triangle near its foot.
        thing = if which == "triangle" { thing.justify_end().px(w / 5.0) } else { thing.justify_center().px(if which == "rectangle" { 8.0 } else { w / 6.0 }) };
        thing = thing.shape_with(move |[w, h], _| if filled {
            Shape::new().fill(board::outline(&which, [0.0, 0.0, w, h]), own)
        } else {
            Shape::new().stroke_with(board::outline(&which, [2.0, 2.0, w - 4.0, h - 4.0]), true, 4.0, LineCap::Butt, own)
        });
    }
    if (writes || mark || land) && !locked {
        thing = thing.help(if item.kind == "resource" {
            "Double-click to name another resource. A name that is not there yet makes a new one."
        } else if item.kind == "npc" {
            "Double-click to name it. The name of a Character block joins it to that block."
        } else if mark || land {
            "Double-click to name it"
        } else if area { "Double-click to give it a subtitle. What lies on it moves with it." } else { "Double-click to type in it" }).on_double_press_tx(move |s: &mut State, tx| {
            s.board_edit(id);
            tx.focus("board-typing", true);
        });
    }
    thing
}

/// The ways of a world map, from the lowest to the topmost.
const WAYS: [&str; 7] = ["stream", "river", "cliff", "sidewalk", "trail", "road", "bridge"];

/// Draws the ways. Those of one kind are laid together, edges first, so that they join where
/// they meet. Their colours are the same in every skin, like those of the land.
fn ways(all: Vec<(&str, f32, Vec<[f32; 2]>)>) -> Shape {
    let mut out = Shape::new();
    for kind in WAYS {
        let these: Vec<(f32, Vec<[f32; 2]>)> = all.iter().filter(|w| w.0 == kind).map(|(_, wide, points)| (*wide, board::smooth(points))).collect();
        let mut lay = |more: f32, hex: &str, cap: LineCap| {
            for (wide, points) in &these {
                out = std::mem::take(&mut out).stroke_with(points.clone(), false, (wide + more).max(2.0), cap, fixed(hex));
            }
        };
        match kind {
            // The banks lie under the land (see `banks`).
            "stream" | "river" => lay(0.0, "#3E6FB8", LineCap::Round),
            "cliff" => lay(0.0, "#5E5A7C", LineCap::Butt),
            "sidewalk" => {
                lay(4.0, "#77738F", LineCap::Round);
                lay(0.0, "#CFCBDD", LineCap::Round);
            }
            "trail" => lay(0.0, "#8A5236", LineCap::Round),
            "road" => {
                lay(6.0, "#9A93B8", LineCap::Round);
                lay(0.0, "#4A4663", LineCap::Round);
            }
            _ => {
                lay(8.0, "#3A2026", LineCap::Butt);
                lay(0.0, "#A06A45", LineCap::Butt);
            }
        }
        for (wide, points) in &these {
            let across = |out: Shape, step: f32, half: f32, thick: f32, hex: &str| board::along(points, step).into_iter().fold(out, |out, (p, d)| {
                out.stroke_with(vec![[p[0] - d[1] * half, p[1] + d[0] * half], [p[0] + d[1] * half, p[1] - d[0] * half]], false, thick, LineCap::Butt, fixed(hex))
            });
            out = match kind {
                // Light on the water, in strips that go with it.
                "stream" | "river" => {
                    let (step, half) = if kind == "river" { (15.0, 7.0) } else { (17.0, 4.0) };
                    board::along(points, step).into_iter().enumerate().fold(out, |out, (n, (p, d))| {
                        let side = [0.30, -0.18, 0.06, -0.34, 0.20, -0.05][n % 6] * wide;
                        let p = [p[0] - d[1] * side, p[1] + d[0] * side];
                        out.stroke_with(vec![[p[0] - d[0] * half, p[1] - d[1] * half], [p[0] + d[0] * half, p[1] + d[1] * half]], false, 2.0, LineCap::Butt, fixed(if n % 3 == 0 { "#A8D8FA" } else { "#6FB6F0" }))
                    })
                }
                // Rock that breaks off under an edge of grass. It falls to the right.
                "cliff" => {
                    let out = board::along(points, 7.0).into_iter().enumerate().fold(out, |out, (n, (p, d))| {
                        let (from, to) = ([-0.3, 0.0, -0.2, 0.15][n % 4] * wide, [0.5, 0.35, 0.62, 0.5][n % 4] * wide);
                        out.stroke_with(vec![[p[0] - d[1] * from, p[1] + d[0] * from], [p[0] - d[1] * to, p[1] + d[0] * to]], false, 2.0, LineCap::Butt, fixed(if n % 3 == 0 { "#9A93B8" } else { "#3B3954" }))
                    });
                    let out = out.stroke_with(board::beside(points, wide * -0.5), false, 6.0, LineCap::Round, fixed("#27503F"));
                    out.stroke_with(board::beside(points, wide * -0.5 - 1.0), false, 3.0, LineCap::Round, fixed("#6FBF8A"))
                }
                // Slabs.
                "sidewalk" => across(out, 22.0, wide / 2.0, 2.0, "#9A93B8"),
                // Trodden earth: light spots to and fro.
                "trail" => board::along(points, 9.0).into_iter().enumerate().fold(out, |out, (n, (p, d))| {
                    let side = [0.22, -0.28, 0.05, -0.12][n % 4] * wide;
                    out.rect([(p[0] - d[1] * side).round() - 1.5, (p[1] + d[0] * side).round() - 1.5, 3.0, 3.0], fixed(if n % 3 == 0 { "#D9A066" } else { "#B57B4E" }))
                }),
                // The broken line in the middle.
                "road" => board::along(points, 34.0).into_iter().fold(out, |out, (p, d)| {
                    out.stroke_with(vec![[p[0] - d[0] * 8.0, p[1] - d[1] * 8.0], [p[0] + d[0] * 8.0, p[1] + d[1] * 8.0]], false, (wide / 14.0).max(2.0), LineCap::Butt, fixed("#FFD070"))
                }),
                // Planks, and a rail at each side.
                _ => {
                    let out = across(out, 9.0, wide / 2.0, 2.0, "#6E4230");
                    [-1.0, 1.0].into_iter().fold(out, |out, side| {
                        let off = (wide / 2.0 + 1.0) * side;
                        out.stroke_with(board::beside(points, off), false, 4.0, LineCap::Round, fixed("#D99A3C"))
                    })
                }
            };
        }
    }
    out
}

/// The banks of rivers and streams. They lie under the land, so that a river that ends on a lake
/// flows into it.
fn banks(all: &[(&str, f32, Vec<[f32; 2]>)]) -> Shape {
    let mut out = Shape::new();
    for (more, hex) in [(12.0, "#7A5A3C"), (8.0, "#C99A5C")] {
        for (kind, wide, points) in all.iter().filter(|w| matches!(w.0, "river" | "stream")) {
            out = out.stroke_with(board::smooth(points), false, wide + if *kind == "river" { more } else { more / 2.0 }, LineCap::Round, fixed(hex));
        }
    }
    out
}

fn canvas(s: &State, t: &Theme, scale: f32, title: &str) -> El {
    let (desk, picks, z) = (&s.desk, s.board_picks(), s.desk.zoom.0);
    // What the hand does on the canvas itself, or on the sheet over it while a tool draws.
    let hand = |s: &mut State, d: &mut Drag, tx: &mut Tx| match d.phase {
        Phase::Down => s.board_hand_down([d.x, d.y], tx.mods().shift || tx.mods().cmd || tx.mods().ctrl),
        Phase::Move if s.desk.run.is_some() => s.board_run_aim([d.x, d.y], tx.mods().shift),
        Phase::Move => s.board_hand_move([d.x, d.y]),
        Phase::Up => s.board_drop(d.cancelled()),
    };
    let mut canvas = el().key("board-canvas").role("group").label(format!("Board {title}, {} things, {} lines", s.board_items.len(), desk.lines.len())).size(BOARD_SIZE.0, BOARD_SIZE.1).fill(t.paper)
        .on_drag(hand);
    if s.settings.board_grid {
        canvas = canvas.shape(dots(t));
    }
    // From the lowest to the topmost. The paths lie over the containers and over what was sent to
    // the back, and under the rest.
    let order = s.board_order();
    let ground = order.iter().take_while(|i| i.level < 0 || board::is_area(&i.kind)).count();
    let back = order.iter().take_while(|i| i.level < 0).count();
    let drawing = desk.tool.way().and_then(|way| {
        let wide = board::way_width(way, desk.width);
        let points = match (&desk.hand, &desk.run) {
            (Some(Hand::Draw(points)), _) => points.clone(),
            (_, Some(run)) => board::cornered(&run.points.iter().copied().chain(run.aim).collect::<Vec<_>>(), board::reach(wide)),
            _ => return None,
        };
        (points.len() > 1).then_some((way, wide, points))
    });
    let laid = desk.lines.iter().filter(|l| WAYS.contains(&l.kind.as_str())).map(|l| (l.kind.as_str(), l.width as f32, l.points.clone())).chain(drawing).collect::<Vec<_>>();
    let sheet = |key: &str, shape: Shape| el().key(key.to_string()).pin(Some(0.0), Some(0.0), None, None).size(BOARD_SIZE.0, BOARD_SIZE.1).shape(shape).a11y_hidden();
    // The colours of the heights lie under everything. Without them the lines go over the
    // picture that is the ground of the map.
    let (under, over) = match &desk.relief {
        Some(r) if map(s) && s.relief_light() => (Some(land(s, t, r)), None),
        Some(r) if map(s) => (None, Some(land(s, t, r))),
        _ => (None, None),
    };
    let grid = (under.is_some() && s.settings.board_grid).then(|| sheet("board-dots", dots(t)).opacity(0.5));
    canvas = canvas.children(under).children(grid);
    canvas = canvas.children(order[..back].iter().map(|i| thing(s, t, i, scale, picks.contains(&i.id))))
        .children(over)
        .child(sheet("board-banks", banks(&laid)))
        .children(order[back..ground].iter().map(|i| thing(s, t, i, scale, picks.contains(&i.id))));
    canvas = canvas.child(el().key("board-ways").pin(Some(0.0), Some(0.0), None, None).size(BOARD_SIZE.0, BOARD_SIZE.1).shape(ways(laid)).a11y_hidden());
    for (n, edge) in s.board_edges.iter().enumerate() {
        let Some((from, to)) = s.board_way(edge) else { continue };
        let on = s.desk.path.as_ref().is_some_and(|(ends, _)| *ends == (edge.a, edge.b));
        let color = if on { t.accent_hi } else { match edge.look { 1 => t.paper_danger, 2 => t.ink_muted, _ => t.accent } };
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let long = dx.hypot(dy);
        let steps = (long / if edge.look == 2 { 22.0 } else { 11.0 }).floor().max(1.0) as usize;
        let mut dots = Shape::new();
        for k in 0..=steps {
            let f = k as f32 / steps as f32;
            dots = dots.rect([(from[0] + dx * f).round() - 2.0, (from[1] + dy * f).round() - 2.0, 4.0, 4.0], color);
        }
        // A path that leads one way has a head at its end.
        if edge.way != 0 {
            let (tail, tip) = if edge.way == 1 { (from, to) } else { (to, from) };
            dots = dots.stroke_with(board::head(tail, tip, 3.0).to_vec(), false, 4.0, LineCap::Round, color);
        }
        canvas = canvas.child(el().key(format!("board-edge:{n}")).role("img").label("A path").pin(Some(0.0), Some(0.0), None, None).size(BOARD_SIZE.0, BOARD_SIZE.1).shape(dots));
        // The middle of the path is what picks it: its name, or a knob.
        let (ends, locked) = ((edge.a, edge.b), edge.look == 1);
        let knob = row().key(format!("board-path-knob:{}-{}", edge.a, edge.b)).role("button").label(if edge.name.is_empty() { "Path without a name".to_string() } else { format!("Path {}", edge.name) }).checked(on)
            .help("Name this path, lead it one way, lock it or hide it").focusable(true).min_w(16.0).h(20.0).px(if edge.name.is_empty() { 2.0 } else { 8.0 }).gap(5.0).items_center().justify_center().cut(t.paper, color).hot(t).focus_ring(2.0, 2.0, t.focus)
            .children(locked.then(|| icon(icons::LOCK, (7.0, 8.0), 1.0, color)))
            .children((edge.name.is_empty() && !locked).then(|| el().size(6.0, 6.0).fill(color)))
            .children((!edge.name.is_empty()).then(|| text(edge.name.clone()).font(t.small).color(t.ink)))
            .on_press_tx(move |s: &mut State, tx| {
                s.board_pick_path(ends);
                if s.desk.path.is_some() {
                    tx.focus("board-path-name", true);
                }
            });
        canvas = canvas.child(row().pin(Some((from[0] + dx / 2.0 - 200.0).round()), Some((from[1] + dy / 2.0 - 10.0).round()), None, None).size(400.0, 20.0).justify_center().child(knob));
    }
    canvas = canvas.children(order[ground..].iter().map(|i| thing(s, t, i, scale, picks.contains(&i.id))));
    // Strokes, lines and arrows stand over the things.
    let mut drawn = Shape::new();
    let mut draw = |kind: &str, points: &[[f32; 2]], width: f32, color: Color| {
        let mut shape = std::mem::take(&mut drawn).stroke_with(points.to_vec(), false, width, LineCap::Round, color);
        if let ("arrow", [from, to]) = (kind, points) {
            shape = shape.stroke_with(board::head(*from, *to, width).to_vec(), false, width, LineCap::Round, color);
        }
        drawn = shape;
    };
    for line in desk.lines.iter().filter(|l| !WAYS.contains(&l.kind.as_str())) {
        draw(&line.kind, &s.board_route(line), line.width as f32, if line.color == 0 && s.relief_light() { fixed(NOTE.1) } else { line_of(t, line.color) });
    }
    if let Some(Hand::Draw(points)) = &desk.hand
        && points.len() > 1 && desk.tool.way().is_none()
    {
        let shape = desk.tool.shape().or(desk.tool.land().map(|_| "rectangle")).map(|shape| {
            let mut round = board::outline(shape, board::spanned(points[0], points[1]));
            round.push(round[0]);
            round
        });
        draw(if desk.tool == Tool::Arrow { "arrow" } else { "pen" }, shape.as_ref().unwrap_or(points), board::WIDTHS[desk.width.0].1, line_of(t, desk.color));
    }
    let mut guides = Shape::new();
    if let Some(x) = desk.guides.0 {
        guides = guides.rect([x - 1.0, 0.0, 2.0, BOARD_SIZE.1], t.accent_hi);
    }
    if let Some(y) = desk.guides.1 {
        guides = guides.rect([0.0, y - 1.0, BOARD_SIZE.0, 2.0], t.accent_hi);
    }
    // The frame of what is picked is as thick at every scale.
    let thick = 2.0 / z;
    let mut marks = Shape::new();
    // The points of the way in work; the last one is where a press ends it.
    if let Some(run) = &desk.run {
        for (n, p) in run.points.iter().enumerate() {
            let half = if n + 1 == run.points.len() { 5.0 } else { 3.0 } / z;
            marks = marks.rect([p[0] - half - thick / 2.0, p[1] - half - thick / 2.0, half * 2.0 + thick, half * 2.0 + thick], on_accent(t)).rect([p[0] - half, p[1] - half, half * 2.0, half * 2.0], t.accent_hi);
        }
    }
    // What a brush of the relief reaches.
    if let (true, Some([x, y])) = (desk.tool.relief(), desk.brush_at) {
        let r = relief::RADIUS[desk.width.0];
        let ring = board::outline("ellipse", [x - r, y - r, 2.0 * r, 2.0 * r]);
        marks = marks.stroke_with(ring.clone(), true, thick * 2.0, LineCap::Butt, fixed("#2B2440")).stroke_with(ring, true, thick, LineCap::Butt, t.accent_hi);
    }
    for [x, y, w, h] in picks.iter().filter_map(|id| s.board_item(*id)).map(|i| s.board_rect(i)) {
        let (x, y, w, h) = (x - thick, y - thick, w + 2.0 * thick, h + 2.0 * thick);
        marks = marks.rect([x, y, w, thick], t.accent).rect([x, y + h - thick, w, thick], t.accent).rect([x, y, thick, h], t.accent).rect([x + w - thick, y, thick, h], t.accent);
    }
    let layer = |key: &str, shape: Shape| el().key(key.to_string()).pin(Some(0.0), Some(0.0), None, None).size(BOARD_SIZE.0, BOARD_SIZE.1).shape(shape).a11y_hidden();
    canvas = canvas.child(layer("board-lines", drawn)).child(layer("board-marks", marks)).child(layer("board-guides", guides));
    if let Some(Hand::Pick(from, to, _)) = &desk.hand {
        canvas = canvas.child(el().key("board-marquee").pin(Some(from[0].min(to[0])), Some(from[1].min(to[1])), None, None).size((to[0] - from[0]).abs(), (to[1] - from[1]).abs())
            .fill(t.accent_hi.alpha(0.15)).border(1.0, t.accent_hi).border_dash(4.0, 4.0));
    }
    if !matches!(desk.tool, Tool::Move | Tool::Pan) {
        return canvas.child(el().key("board-sheet").label(desk.tool.about()).pin(Some(0.0), Some(0.0), None, None).size(BOARD_SIZE.0, BOARD_SIZE.1).cursor(Cursor::Crosshair).on_drag(hand)
            .on_pointer_move_local(|s: &mut State, p, tx| if s.desk.tool.relief() { s.desk.brush_at = Some([p.x, p.y]) } else { s.board_run_aim([p.x, p.y], tx.mods().shift) }));
    }
    let ([id], Some(item)) = (&picks[..], s.board_pick.and_then(|id| s.board_item(id)).filter(|i| !i.locked && !board::is_mark(&i.kind))) else { return canvas };
    // The sides and corners that resize the one picked thing. A picture keeps its shape, so it
    // has only corners. What is as high as its text has no upper ones: that edge would not hold
    // still.
    let (id, [x, y, w, h], knob) = (*id, s.board_rect(item), 12.0 / z);
    let (picture, all) = (item.kind == "image", matches!(item.kind.as_str(), "image" | "shape") || board::is_area(&item.kind));
    let sides: [(&str, i8, i8); 8] = [
        ("board-side:left", -1, 0), ("board-side:right", 1, 0), ("board-side:up", 0, -1), ("board-side:down", 0, 1),
        ("board-corner", 1, 1), ("board-corner:left", -1, 1), ("board-corner:up", 1, -1), ("board-corner:up-left", -1, -1),
    ];
    for (key, across, down) in sides {
        let edge = across == 0 || down == 0;
        if (down < 0 && !all) || (edge && picture) {
            continue;
        }
        // A side is taken hold of anywhere along it; the bar in its middle shows that.
        let place = |side: i8, from: f32, long: f32| match side {
            0 => (from + knob / 2.0, (long - knob).max(knob)),
            side => (from + if side > 0 { long } else { 0.0 } - knob / 2.0, knob),
        };
        let ((left, wide), (top, high)) = (place(across, x, w), place(down, y, h));
        let grip = el().key(key).label("Drag to resize").help(if edge { "Drag to change only this side" } else { "Drag to resize; a picture keeps its shape" }).pin(Some(left), Some(top), None, None).size(wide, high)
            .cursor(match (across, down) { (_, 0) => Cursor::ResizeEw, (0, _) => Cursor::ResizeNs, (a, b) if a == b => Cursor::ResizeNwse, _ => Cursor::ResizeNesw })
            .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| match d.phase {
                Phase::Down => s.board_grip(Grip::Side(id, (across, down)), [left + d.x, top + d.y]),
                Phase::Move => s.board_held_move([d.dx, d.dy], tx),
                Phase::Up => s.board_drop(d.cancelled()),
            });
        canvas = canvas.child(if edge {
            let bar = (22.0 / z).min(wide.max(high) / 3.0);
            grip.center().child(el().size(if down == 0 { 6.0 / z } else { bar }, if down == 0 { bar } else { 6.0 / z }).fill(t.accent))
        } else {
            grip.fill(t.accent).border(2.0 / z, on_accent(t))
        });
    }
    canvas
}
