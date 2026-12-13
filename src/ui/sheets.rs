//! The Data Tables section: the list of tables, the grid of the open one, the dialog of a column.

use rune::{Align, El, ScrollSpec, Tx, col, el, row, spacer, text};
use rune_kit::ScrollBar;

use super::dialog::{Dialog, close, gap, when};
use super::icons::{self, icon};
use super::kit::{Item, boxed_input, button, caption, choice, danger_button, empty, icon_button, in_box, menu, menu_button, more_button, on_accent};
use super::record::line;
use super::shell;
use super::theme::{Cut, Theme};
use super::view::bars;
use crate::app::State;
use crate::sheets::{Column, ID, PAGE, PRESETS, Type};

/// The height of a row.
const ROW: f32 = 34.0;
/// The width of the column of the ids.
const IDS: f32 = 170.0;

pub fn head(s: &State, t: &Theme) -> Vec<El> {
    let field = boxed_input(t, &s.sheets.name, "sheet-name", "New table", "New table")
        .on_edit(|s: &mut State| &mut s.sheets.name).on_submit(|s: &mut State, _| s.add_sheet(None));
    let export = button(t, "sheets-export", "Export...", false, false).help("ScriptableObject classes and the rows of every table. Shows the files first.").on_press(|s: &mut State| s.export_sheets());
    let mut out = vec![in_box(t, field).w(if t.window.0 < 1100.0 { 150.0 } else { 220.0 }), menu_button(s, t, "sheet-new", "Add", "Make a table: empty, or with columns to start from", false)];
    if !s.sheets.list.is_empty() {
        out.insert(0, export);
    }
    out
}

pub fn new_menu(s: &State, t: &Theme) -> El {
    let mut items = vec![Item::new("sheet-add", "Empty table, named in the field", |s, tx| if s.sheets.name.text.trim().is_empty() { tx.focus("sheet-name", true) } else { s.add_sheet(None) }), Item::head("With columns")];
    for (i, (id, name, _, columns)) in PRESETS.iter().enumerate() {
        items.push(Item::new(format!("sheet-preset:{id}"), *name, move |s, _| s.add_sheet(Some(i))).note(format!("{} columns", columns.len())));
    }
    let _ = s;
    menu(t, "sheet-new", "New table", Align::End, items)
}

pub fn more_menu(s: &State, t: &Theme) -> El {
    let armed = s.armed == "sheet";
    menu(t, "sheet-more", "The table", Align::End, vec![
        Item::new("sheet-rename", "Name and class...", |s, tx| { s.sheet_rename(); tx.focus("sheet-rename-name", true); }),
        Item::new("sheet-delete", if armed { "Delete it with every row" } else { "Delete the table..." }, |s, _| if s.second_press("sheet") { s.delete_sheet() } else {
            s.menu = Some("sheet-more".to_string());
            s.say_again("the table");
        }).danger(),
    ])
}

/// Whether the list of tables gives its room to the grid.
pub fn narrow(s: &State, t: &Theme) -> bool {
    shell::content_width(s, t) < 900.0
}

pub fn list(s: &State, t: &Theme) -> El {
    let mut list = col().key("sheet-list").role("list").label("Data tables").w_full().gap(2.0).padding(8.0);
    for sheet in &s.sheets.list {
        let (id, here) = (sheet.id, Some(sheet.id) == s.sheets.open);
        let rows = s.sheets.others.get(&id).map_or(0, Vec::len);
        list = list.child(line(t, here, row().key(format!("sheet:{id}")).role("button").label(sheet.name.clone()).focusable(true).w_full().h(38.0).px(8.0).gap(8.0).items_center().focus_ring(2.0, -2.0, t.focus)
            .child(el().grow(1.0).min_w(0.0).child(text(sheet.name.clone()).font(if here { t.strong } else { t.body }).color(t.text).truncate()))
            .child(text(rows.to_string()).font(t.mono_small).color(t.muted))
            .on_press(move |s: &mut State| s.open_sheet(id))));
    }
    let inner = col().key("sheets-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false));
    col().key("tree-panel").w(s.settings.tree_width as f32).h_full().child(t.frame(t.line_dim, t.panel, inner))
}

fn width(column: &Column) -> f32 {
    match column.kind {
        Type::Text | Type::Local => 230.0,
        Type::Int | Type::Float => 110.0,
        Type::Bool => 100.0,
        Type::Choice | Type::Ref => 150.0,
        Type::File => 170.0,
    }
}

pub fn panel(s: &State, t: &Theme) -> El {
    let Some(sheet) = s.sheets.sheet() else {
        let words = if s.root.is_none() { "Choose a project folder first." } else { "Items, enemies, quests, balance: one row for each, with the columns you need. Type a name above, or take one of the prepared tables from Add." };
        let inner = col().w_full().grow(1.0).center().child(empty(t, "sheets-none", "No data tables yet", words, false));
        return col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.panel, inner));
    };
    let title = match &s.sheets.rename {
        Some((name, class)) => {
            let part = |edit: &rune::TextEdit, key: &str, label: &str, first: bool| in_box(t, boxed_input(t, edit, key, label, label)
                .on_edit(move |s: &mut State| match &mut s.sheets.rename { Some((a, b)) => if first { a } else { b }, None => &mut s.scratch })
                .on_submit(|s: &mut State, _| s.sheet_rename_done())).w(170.0);
            row().gap(8.0).items_center().flex_wrap().child(part(name, "sheet-rename-name", "Name", true)).child(part(class, "sheet-rename-class", "C# class", false))
                .child(button(t, "sheet-rename-ok", "Save", true, false).on_press(|s: &mut State| s.sheet_rename_done()))
                .child(button(t, "sheet-rename-no", "Cancel", false, false).on_press(|s: &mut State| s.sheets.rename = None))
        }
        None => row().gap(12.0).items_center().min_w(0.0).child(text(sheet.name.clone()).key("sheet-title").font(t.heading).color(t.title).truncate())
            .child(text(sheet.class.clone()).key("sheet-class").help("The class of a row in Unity").font(t.mono_small).color(t.muted)),
    };
    let find = boxed_input(t, &s.sheets.query, "sheet-find", "Find a row", "Find row").on_edit(|s: &mut State| &mut s.sheets.query);
    let top = row().w_full().px(14.0).py(10.0).gap(10.0).items_center().flex_wrap()
        .child(title).child(spacer())
        .child(in_box(t, find).w(150.0))
        .child(button(t, "row-add", "+ Row", true, false).on_press_tx(|s: &mut State, tx: &mut Tx| { s.add_row(None); tx.focus("cell-edit", true); }))
        .child(button(t, "column-add", "+ Column", false, false).on_press(|s: &mut State| s.ask_column(None)))
        .child(more_button(s, t, "sheet-more", "Rename or delete the table", false));
    // In a narrow window the tables stand as chips over the grid.
    let picks = narrow(s, t).then(|| row().w_full().px(14.0).pb(8.0).gap(6.0).flex_wrap().children(s.sheets.list.iter().map(|x| {
        let id = x.id;
        choice(t, format!("sheet:{id}"), &x.name, Some(id) == s.sheets.open).on_press(move |s: &mut State| s.open_sheet(id))
    })));

    let total = IDS + s.sheets.columns.iter().map(width).sum::<f32>();
    let mut header = row().w(total).h(ROW).fill(t.bar).border_sides([0.0, 0.0, 1.0, 0.0], t.line)
        .child(row().w(IDS).h_full().px(10.0).items_center().child(caption(t, "Id", t.muted)));
    for column in &s.sheets.columns {
        let id = column.id;
        header = header.child(row().key(format!("column:{}", column.name)).role("button").label(format!("Column {}: {}", column.name, column.kind.name())).help(format!("{}. Press to change the column.", column.kind.name())).focusable(true)
            .w(width(column)).h_full().px(10.0).gap(6.0).items_center().border_sides([0.0, 0.0, 0.0, 1.0], t.line_dim).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(el().grow(1.0).min_w(0.0).child(text(column.name.clone()).font(t.strong).color(t.text).truncate()))
            .children((column.kind == Type::Local).then(|| super::sprites::sprite("texts", 16.0, t.scale)))
            .on_press(move |s: &mut State| s.ask_column(Some(id))));
    }
    let shown = s.sheets.shown();
    let limit = s.sheets.page.max(PAGE);
    let mut grid = col().key("grid").role("grid").label(format!("Table {}", sheet.name)).w(total).child(header);
    for r in shown.iter().take(limit) {
        let here = s.sheets.cell.is_some_and(|(row, _)| row == r.id);
        let mut cells = row().w(total).h(ROW).fill(if here { t.selected.alpha(0.5) } else { t.panel }).border_sides([0.0, 0.0, 1.0, 0.0], t.line_dim.alpha(0.6)).child(cell(s, t, r.id, None, r.cell(ID), &r.name));
        for column in &s.sheets.columns {
            cells = cells.child(cell(s, t, r.id, Some(column), r.cell(column.id), &r.name));
        }
        grid = grid.child(cells);
    }
    let mut body = col().w_full().child(grid);
    if shown.is_empty() {
        let (title, about) = if s.sheets.rows.is_empty() { ("No rows yet", "+ Row makes one. Return goes down, Tab to the right.") } else { ("Nothing found", "No row holds these words.") };
        body = body.child(empty(t, "rows-none", title, about, false));
    } else if shown.len() > limit {
        body = body.child(row().padding(10.0).child(button(t, "rows-more", &format!("{} more rows", shown.len() - limit), false, false).on_press(|s: &mut State| s.sheets.page = s.sheets.page.max(PAGE) + PAGE)));
    }
    let inner = col().w_full().grow(1.0).min_h(0.0).child(top).children(picks)
        .child(col().key("grid-scroll").w_full().grow(1.0).min_h(0.0).scroll_xy().child(body).scroll_bars_xy_styled(bars(t, false), bars(t, false).horizontal()))
        .child(foot(s, t));
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.panel, inner))
}

/// One cell. The one in hand is framed; a text or a number is typed in it.
fn cell(s: &State, t: &Theme, row_id: i64, column: Option<&Column>, value: &str, name: &str) -> El {
    let id = column.map_or(ID, |c| c.id);
    let here = s.sheets.cell == Some((row_id, id));
    let wide = column.map_or(IDS, width);
    let found = s.sheets.issues.iter().any(|i| i.row == row_id && i.column == id);
    // A text that is missing is said in its place; what is wrong is framed.
    let missing = found && value.is_empty() && column.is_some_and(|c| c.kind == Type::Local);
    let bad = found && !missing;
    let line = if bad { t.danger } else { t.line_dim.alpha(0.6) };
    let outer = el().w(wide).h_full().border_sides([0.0, 0.0, 0.0, if id == ID { 0.0 } else { 1.0 }], t.line_dim.alpha(0.6));
    if here && s.sheets.typing {
        let field = boxed_input(t, &s.sheets.edit, "cell-edit", &format!("{} of {name}", column.map_or("Id", |c| c.name.as_str())), "")
            .on_edit(|s: &mut State| &mut s.sheets.edit)
            .on_submit(|s: &mut State, tx| s.cell_next(1, 0, tx));
        return outer.child(row().w_full().h_full().px(8.0).items_center().fill(t.paper_inset).border(2.0, t.accent).child(field));
    }
    let value_el = match column.map(|c| c.kind) {
        Some(Type::Bool) => {
            let on = value == "true";
            el().size(18.0, 18.0).center().cut(if on { t.accent } else { t.bg }, if on { t.accent } else { t.line }).children(on.then(|| icon(icons::TICK, (7.0, 5.0), 1.5, on_accent(t))))
        }
        kind => {
            let words = if missing { "no text".to_string() } else { column.map_or(value.to_string(), |c| s.sheets.shown_value(c, value)).replace('\n', " ") };
            let color = if missing { t.muted } else if bad { t.danger } else if kind.is_none() { t.title } else { t.text };
            el().grow(1.0).min_w(0.0).child(text(words).font(if matches!(kind, Some(Type::Int | Type::Float)) { t.mono } else if kind.is_none() { t.strong } else { t.body }).color(color).truncate())
        }
    };
    let pick = matches!(column.map(|c| c.kind), Some(Type::Choice | Type::Ref));
    let label = column.map_or("Id".to_string(), |c| c.name.clone());
    let press = row().key(if here && pick { "menu:cell".to_string() } else { "value".to_string() }).role("gridcell").label(format!("{label} of {name}: {}", if value.is_empty() { "empty" } else { value })).focusable(true)
        .w_full().h_full().px(10.0).gap(6.0).items_center().border(if here { 2.0 } else if bad { 1.0 } else { 0.0 }, if here { t.accent } else { line }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
        .child(value_el)
        .children(pick.then(|| icon(icons::CHEVRON_DOWN, (5.0, 3.0), 1.5, t.line)))
        .on_press_tx(move |s: &mut State, tx| s.cell_press(row_id, id, tx));
    outer.key(format!("cell:{name}:{}", column.map_or("id", |c| c.name.as_str()))).child(press)
}

/// What a choice or a reference can be.
pub fn cell_menu(s: &State, t: &Theme) -> El {
    let Some(column) = s.sheets.cell.and_then(|(_, id)| s.sheets.columns.iter().find(|c| c.id == id)) else { return el() };
    let now = s.sheets.cell.and_then(|(row, _)| s.sheets.rows.iter().find(|r| r.id == row)).map(|r| r.cell(column.id).to_string()).unwrap_or_default();
    let options: Vec<(String, String)> = match column.kind {
        Type::Ref => column.options.parse().ok().and_then(|id: i64| s.sheets.others.get(&id)).map(|rows| rows.iter().map(|(id, name)| (id.to_string(), name.clone())).collect()).unwrap_or_default(),
        _ => column.values().into_iter().map(|v| (v.to_string(), v.to_string())).collect(),
    };
    let mut items = vec![Item::new("cell-pick:none", "None", |s, _| s.cell_set("")).mark(now.is_empty())];
    // A long table is picked from by typing its id into the search of that table; the menu
    // shows its start.
    for (value, name) in options.into_iter().take(60) {
        let on = now == value;
        items.push(Item::new(format!("cell-pick:{name}"), name, move |s, _| s.cell_set(&value)).mark(on));
    }
    menu(t, "cell", &column.name, Align::Start, items)
}

/// The line under the grid: the row in hand and what can be done with it, else what is wrong.
fn foot(s: &State, t: &Theme) -> El {
    let bar = row().key("sheet-foot").w_full().min_h(46.0).px(14.0).py(6.0).gap(10.0).items_center().flex_wrap().border_sides([1.0, 0.0, 0.0, 0.0], t.line_dim);
    let issue = |words: &str| row().gap(8.0).items_center().child(el().size(7.0, 7.0).fill(t.danger)).child(text(words.to_string()).key("sheet-issue").font(t.small).color(t.danger));
    let Some((id, column)) = s.sheets.cell else {
        let rows = s.sheets.rows.len();
        let bar = bar.child(text(format!("{rows} row{}", if rows == 1 { "" } else { "s" })).font(t.small).color(t.muted));
        let Some(first) = s.sheets.issues.first() else { return bar };
        let more = s.sheets.issues.len() - 1;
        let at = (first.row, first.column);
        return bar.child(issue(&format!("{}{}", first.words, if more > 0 { format!("; {more} more") } else { String::new() })))
            .child(button(t, "sheet-issue-show", "Show", false, false).h(28.0).px(10.0).on_press(move |s: &mut State| (s.sheets.cell, s.sheets.typing) = (Some(at), false)));
    };
    let Some(r) = s.sheets.rows.iter().find(|r| r.id == id) else { return bar };
    let found = s.sheets.issues.iter().find(|i| (i.row, i.column) == (id, column));
    let armed = s.armed == format!("row:{id}");
    let name = r.name.clone();
    let file = s.sheets.columns.iter().any(|c| c.id == column && c.kind == Type::File);
    bar.child(text(r.name.clone()).key("row-name").font(t.strong).color(t.text))
        .children(found.map(|i| issue(i.words.split(": ").nth(1).unwrap_or(&i.words))))
        .child(spacer())
        .children(file.then(|| button(t, "cell-picture", "Picture of the project...", false, false).on_press(|s: &mut State| s.cell_picture())))
        .child(icon_button(t, "row-up", "Move the row up", icon(icons::CHEVRON_UP, (5.0, 3.0), 2.0, t.text), false).on_press(move |s: &mut State| s.move_row(id, -1)))
        .child(icon_button(t, "row-down", "Move the row down", icon(icons::CHEVRON_DOWN, (5.0, 3.0), 2.0, t.text), false).on_press(move |s: &mut State| s.move_row(id, 1)))
        .child(button(t, "row-copy", "Duplicate", false, false).on_press_tx(move |s: &mut State, tx| { s.add_row(Some(id)); tx.focus("cell-edit", true); }))
        .child(danger_button(t, "row-delete", if armed { "Delete it" } else { "Delete row" }, false).on_press(move |s: &mut State| if s.second_press(&format!("row:{id}")) { s.delete_row(id) } else { s.say_again(&format!("the row {name}")) }))
}

/// The dialog of a column: its name, what it holds, and what goes with that.
pub fn column(s: &State, t: &Theme) -> El {
    let Some(draft) = &s.sheets.column else { return el() };
    let name = boxed_input(t, &draft.name, "column-name", "Name of the column", "e.g. Price").autofocus()
        .on_edit(|s: &mut State| match &mut s.sheets.column { Some(c) => &mut c.name, None => &mut s.scratch })
        .on_submit(|s: &mut State, _| s.save_column());
    let mut kinds = row().key("column-kinds").role("radiogroup").label("What it holds").focus_group().w_full().gap(6.0).flex_wrap();
    for (kind, id, label) in Type::ALL {
        kinds = kinds.child(choice(t, format!("column-kind:{id}"), label, draft.kind == kind).on_press(move |s: &mut State| if let Some(c) = &mut s.sheets.column { c.kind = kind }));
    }
    let part = |name: &str, inner: El| col().w_full().gap(8.0).child(caption(t, name, t.muted)).child(inner);
    let mut body = col().w_full().gap(16.0).child(part("Name", in_box(t, name).w_full())).child(part("Holds", kinds));
    match draft.kind {
        Type::Choice => {
            let field = boxed_input(t, &draft.options, "column-options", "The choices, with commas between them", "Tool, Key, Food")
                .on_edit(|s: &mut State| match &mut s.sheets.column { Some(c) => &mut c.options, None => &mut s.scratch })
                .on_submit(|s: &mut State, _| s.save_column());
            body = body.child(part("Choices, with commas", in_box(t, field).w_full()));
        }
        Type::Ref => {
            let mut tables = row().role("radiogroup").label("Table").focus_group().w_full().gap(6.0).flex_wrap();
            for sheet in &s.sheets.list {
                let id = sheet.id;
                tables = tables.child(choice(t, format!("column-table:{}", sheet.name), &sheet.name, draft.other == Some(id)).on_press(move |s: &mut State| if let Some(c) = &mut s.sheets.column { c.other = Some(id) }));
            }
            body = body.child(part("Rows of", tables));
        }
        _ => {}
    }
    let about = match draft.kind {
        Type::Text => "Plain text, the same in every language: a note, an internal name.",
        Type::Local => "A text players read. It can be taken into Localization, and the game gets its key.",
        Type::Int => "1, 20, -5",
        Type::Float => "0.5, 12.75",
        Type::Bool => "A press on the cell changes it.",
        Type::Choice => "Becomes an enum in C#.",
        Type::Ref => "A link to a row of a table. It stays when that row gets another id.",
        Type::File => "A file of the project. Unity gets it when it stands in its Assets folder.",
    };
    body = body.child(text(about).font(t.small).color(t.muted).w_full().wrap_anywhere());
    let was = draft.id.and_then(|id| s.sheets.columns.iter().find(|c| c.id == id));
    if was.is_some_and(|c| c.kind != draft.kind) {
        body = body.child(text("Cells whose value does not fit the new kind become empty.").key("column-loss").font(t.body).color(t.warn).w_full().wrap_anywhere());
    }
    let mut foot = vec![close(t, "Cancel")];
    if draft.id.is_some() {
        let armed = s.armed == "column";
        let at = s.sheets.columns.iter().position(|c| Some(c.id) == draft.id).unwrap_or(0);
        foot.push(danger_button(t, "column-delete", if armed { "Delete it with its cells" } else { "Delete" }, false).on_press(|s: &mut State| if s.second_press("column") { s.delete_column() }));
        foot.push(when(at > 0, icon_button(t, "column-left", "Move to the left", icon(icons::CHEVRON_LEFT, (3.0, 5.0), 2.0, t.text), false)).on_press(|s: &mut State| s.move_column(-1)));
        foot.push(when(at + 1 < s.sheets.columns.len(), icon_button(t, "column-right", "Move to the right", icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 2.0, t.text), false)).on_press(|s: &mut State| s.move_column(1)));
    }
    foot.push(gap());
    foot.push(button(t, "column-save", if draft.id.is_some() { "Save" } else { "Add column" }, true, false).on_press(|s: &mut State| s.save_column()));
    Dialog::new(if draft.id.is_some() { "Column" } else { "New column" }, "data", 620.0).held().open(t, |s: &mut State| s.prompt_cancel(), body, foot)
}
