//! Data tables of the game: items, enemies, quests, balance. Typed columns, rows with an id,
//! checks, and an export that Unity turns into ScriptableObject assets.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use rune::{TextEdit, Tx};
use rusqlite::params;
use serde_json::json;

use crate::app::{Notice, PictureUse, Prompt, State};
use crate::store::{Store, StoreError};

type Result<T> = std::result::Result<T, StoreError>;

/// The most rows and columns of one table.
pub const MAX_ROWS: usize = 2000;
pub const MAX_COLUMNS: usize = 40;
/// How many rows are drawn at first, and added by More.
pub const PAGE: usize = 100;
/// The column of the ids: it has no row of its own in the database.
pub const ID: i64 = 0;

/// What the cells of a column hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Text,
    /// A text of the game in two languages: it goes to Localization, and the game gets its key.
    Local,
    Int,
    Float,
    Bool,
    Choice,
    /// A row of another table.
    Ref,
    File,
}

impl Type {
    pub const ALL: [(Type, &'static str, &'static str); 8] = [
        (Type::Text, "text", "Text"), (Type::Local, "local", "Text to translate"), (Type::Int, "int", "Whole number"), (Type::Float, "float", "Number"),
        (Type::Bool, "bool", "Yes / no"), (Type::Choice, "choice", "Choice"), (Type::Ref, "ref", "Row of a table"), (Type::File, "file", "File"),
    ];
    pub fn id(self) -> &'static str {
        Type::ALL.iter().find(|(t, ..)| *t == self).map_or("text", |(_, id, _)| id)
    }
    pub fn name(self) -> &'static str {
        Type::ALL.iter().find(|(t, ..)| *t == self).map_or("", |(_, _, n)| n)
    }
    fn parse(id: &str) -> Type {
        Type::ALL.iter().find(|(_, i, _)| *i == id).map_or(Type::Text, |(t, ..)| *t)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    pub id: i64,
    pub name: String,
    /// The name of the C# class one row becomes.
    pub class: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub id: i64,
    pub name: String,
    pub kind: Type,
    /// Choice: the values, by commas. Ref: the id of the other table.
    pub options: String,
}

impl Column {
    pub fn values(&self) -> Vec<&str> {
        self.options.split(',').map(str::trim).filter(|v| !v.is_empty()).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: i64,
    pub name: String,
    pub cells: HashMap<i64, String>,
}

impl Row {
    pub fn cell(&self, column: i64) -> &str {
        if column == ID { &self.name } else { self.cells.get(&column).map_or("", String::as_str) }
    }
}

/// A column being made or changed.
pub struct ColumnDraft {
    pub id: Option<i64>,
    pub name: TextEdit,
    pub kind: Type,
    pub options: TextEdit,
    /// The other table of a Ref column.
    pub other: Option<i64>,
}

/// Something wrong in a table, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub row: i64,
    pub column: i64,
    pub words: String,
}

/// The section: its tables, the open one, the cell being typed in.
#[derive(Default)]
pub struct Desk {
    pub list: Vec<Sheet>,
    pub open: Option<i64>,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    /// The rows of every table, for cells that point at one: table, row id, row name.
    pub others: HashMap<i64, Vec<(i64, String)>>,
    pub issues: Vec<Issue>,
    /// The cell in hand: row, column.
    pub cell: Option<(i64, i64)>,
    /// Whether it is typed in.
    pub typing: bool,
    pub edit: TextEdit,
    pub name: TextEdit,
    pub query: TextEdit,
    /// How many rows are drawn.
    pub page: usize,
    pub column: Option<ColumnDraft>,
    /// The table's name or class being typed.
    pub rename: Option<(TextEdit, TextEdit)>,
}

impl Desk {
    pub fn sheet(&self) -> Option<&Sheet> {
        self.list.iter().find(|s| Some(s.id) == self.open)
    }
    /// The rows that hold what is typed into the search.
    pub fn shown(&self) -> Vec<&Row> {
        let words = crate::find::words(&self.query.text);
        self.rows.iter().filter(|r| words.is_empty() || {
            let all = std::iter::once(r.name.clone()).chain(self.columns.iter().map(|c| self.shown_value(c, r.cell(c.id)))).collect::<Vec<_>>().join(" ").to_lowercase();
            words.iter().all(|w| all.contains(w.as_str()))
        }).collect()
    }
    /// A value as it reads: a row of another table by its id.
    pub fn shown_value(&self, column: &Column, value: &str) -> String {
        match column.kind {
            Type::Ref if !value.is_empty() => self.row_name(column, value).unwrap_or("gone").to_string(),
            Type::Bool => if value == "true" { "yes".to_string() } else { "no".to_string() },
            Type::File => value.rsplit('/').next().unwrap_or_default().to_string(),
            _ => value.to_string(),
        }
    }
    fn row_name(&self, column: &Column, value: &str) -> Option<&str> {
        let (sheet, row) = (column.options.parse::<i64>().ok()?, value.parse::<i64>().ok()?);
        self.others.get(&sheet)?.iter().find(|(id, _)| *id == row).map(|(_, name)| name.as_str())
    }
}

/// The tables offered to start with: name, class, columns (name, type, options).
type Preset = (&'static str, &'static str, &'static str, &'static [(&'static str, Type, &'static str)]);
pub const PRESETS: [Preset; 4] = [
    ("items", "Items", "Item", &[("Title", Type::Local, ""), ("Description", Type::Local, ""), ("Kind", Type::Choice, "Tool, Key, Food, Part"), ("Price", Type::Int, ""), ("Weight", Type::Float, ""), ("Stack", Type::Int, ""), ("Icon", Type::File, "")]),
    ("enemies", "Enemies", "Enemy", &[("Title", Type::Local, ""), ("Health", Type::Int, ""), ("Damage", Type::Int, ""), ("Speed", Type::Float, ""), ("Behaviour", Type::Choice, "Patrol, Ambush, Chase, Still"), ("Boss", Type::Bool, "")]),
    ("quests", "Quests", "Quest", &[("Title", Type::Local, ""), ("Goal", Type::Local, ""), ("Giver", Type::Text, ""), ("Reward", Type::Int, ""), ("Main story", Type::Bool, "")]),
    ("balance", "Balance", "BalanceValue", &[("Value", Type::Float, ""), ("Unit", Type::Text, ""), ("Least", Type::Float, ""), ("Most", Type::Float, ""), ("Note", Type::Text, "")]),
];

/// An id of a row: letters, digits, `_` and `-`; anything else becomes `_`.
pub fn row_name(typed: &str) -> String {
    let name: String = typed.trim().chars().take(60).map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    name.trim_matches('_').to_string()
}

/// `words` as a C# name: `Main story` is `MainStory`, or `mainStory` for a field.
pub fn identifier(words: &str, field: bool) -> String {
    let mut out = String::new();
    for word in words.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        let mut chars = word.chars();
        let first = chars.next().unwrap_or_default();
        if field && out.is_empty() {
            out.extend(first.to_lowercase());
        } else {
            out.extend(first.to_uppercase());
        }
        out.extend(chars);
    }
    if out.is_empty() || out.starts_with(|c: char| c.is_numeric()) {
        out.insert(0, '_');
    }
    // Words of the language, and names a ScriptableObject or this class has already.
    const TAKEN: [&str; 77] = ["catch", "char", "checked", "continue", "decimal", "explicit", "extern", "finally", "foreach", "goto", "implicit", "internal", "protected", "readonly", "sbyte", "sealed", "short", "sizeof", "stackalloc", "struct", "throw", "try", "typeof", "uint", "ulong", "unsafe", "ushort", "using", "virtual", "void", "while", "abstract", "as", "base", "bool", "break", "byte", "case", "class", "const", "default", "delegate", "do", "double", "else", "enum", "event", "false", "fixed", "float", "for", "if", "in", "int", "interface", "is", "lock", "long", "namespace", "new", "null", "object", "operator", "out", "override", "params", "private", "public", "ref", "return", "static", "string", "switch", "this", "true", "name", "id"];
    if field && TAKEN.contains(&out.as_str()) {
        out.push_str("Value");
    }
    out
}

/// The class of a row, from the name of the table: `Enemies` makes `Enemy`.
pub fn class_of(name: &str) -> String {
    let id = identifier(name, false);
    if let Some(stem) = id.strip_suffix("ies").filter(|s| s.len() > 1) {
        format!("{stem}y")
    } else if let Some(stem) = id.strip_suffix('s').filter(|s| s.len() > 1 && !s.ends_with('s')) {
        stem.to_string()
    } else {
        format!("{id}Row")
    }
}

/// What a cell keeps of what was typed, or why it cannot be.
pub fn accept(kind: Type, typed: &str) -> std::result::Result<String, String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(String::new());
    }
    let number = typed.replace(',', ".").replace([' ', '\u{a0}'], "");
    match kind {
        Type::Int => number.parse::<i64>().map(|n| n.to_string()).map_err(|_| format!("\"{typed}\" is not a whole number")),
        Type::Float => number.parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| n.to_string()).ok_or_else(|| format!("\"{typed}\" is not a number")),
        _ => Ok(typed.to_string()),
    }
}

/// The key of a text that stands in a table.
pub fn text_key(sheet: &str, row: &str, column: &str) -> String {
    format!("{}.{}.{}", identifier(sheet, true), row, identifier(column, true))
}

impl Store {
    pub fn sheets(&self) -> Result<Vec<Sheet>> {
        let mut q = self.conn.prepare("SELECT id, name, class FROM sheet ORDER BY id")?;
        let rows = q.query_map([], |r| Ok(Sheet { id: r.get(0)?, name: r.get(1)?, class: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn add_sheet(&self, name: &str, class: &str, columns: &[(&str, Type, &str)]) -> Result<i64> {
        let name = sheet_name(name)?;
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute("INSERT INTO sheet (name, class) VALUES (?1, ?2)", params![name, class]).map_err(|e| taken(e, "A table with this name exists already"))?;
        let id = self.conn.last_insert_rowid();
        for (at, (column, kind, options)) in columns.iter().enumerate() {
            self.conn.execute("INSERT INTO sheet_column (sheet_id, name, kind, options, position) VALUES (?1, ?2, ?3, ?4, ?5)", params![id, column, kind.id(), options, at as i64])?;
        }
        tx.commit()?;
        Ok(id)
    }
    pub fn rename_sheet(&self, id: i64, name: &str, class: &str) -> Result<()> {
        let name = sheet_name(name)?;
        self.conn.execute("UPDATE sheet SET name = ?2, class = ?3 WHERE id = ?1", params![id, name, identifier(class, false)]).map_err(|e| taken(e, "A table with this name exists already"))?;
        Ok(())
    }
    pub fn delete_sheet(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM sheet WHERE id = ?1", params![id])?;
        Ok(())
    }
    pub fn sheet_columns(&self, sheet: i64) -> Result<Vec<Column>> {
        let mut q = self.conn.prepare("SELECT id, name, kind, options FROM sheet_column WHERE sheet_id = ?1 ORDER BY position, id")?;
        let rows = q.query_map([sheet], |r| Ok(Column { id: r.get(0)?, name: r.get(1)?, kind: Type::parse(&r.get::<_, String>(2)?), options: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn sheet_rows(&self, sheet: i64) -> Result<Vec<Row>> {
        let mut q = self.conn.prepare("SELECT id, name FROM sheet_row WHERE sheet_id = ?1 ORDER BY position, id")?;
        let mut rows: Vec<Row> = q.query_map([sheet], |r| Ok(Row { id: r.get(0)?, name: r.get(1)?, cells: HashMap::new() }))?.collect::<rusqlite::Result<_>>()?;
        let at: HashMap<i64, usize> = rows.iter().enumerate().map(|(i, r)| (r.id, i)).collect();
        let mut q = self.conn.prepare("SELECT c.row_id, c.column_id, c.value FROM sheet_cell c JOIN sheet_row r ON r.id = c.row_id WHERE r.sheet_id = ?1")?;
        for cell in q.query_map([sheet], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)))? {
            let (row, column, value) = cell?;
            if let Some(i) = at.get(&row) {
                rows[*i].cells.insert(column, value);
            }
        }
        Ok(rows)
    }
    /// Adds a column, or changes one. A change of the type keeps the values that fit it.
    pub fn save_column(&self, sheet: i64, id: Option<i64>, name: &str, kind: Type, options: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            return Err(StoreError::Invalid("A column needs a name of 1 to 40 characters".to_string()));
        }
        let columns = self.sheet_columns(sheet)?;
        if identifier(name, true) == "idValue" || columns.iter().any(|c| Some(c.id) != id && identifier(&c.name, true) == identifier(name, true)) {
            return Err(StoreError::Invalid(format!("The table has a column {name} already")));
        }
        if id.is_none() && columns.len() >= MAX_COLUMNS {
            return Err(StoreError::Invalid(format!("A table holds {MAX_COLUMNS} columns at most")));
        }
        let tx = self.conn.unchecked_transaction()?;
        match id {
            None => { self.conn.execute("INSERT INTO sheet_column (sheet_id, name, kind, options, position) VALUES (?1, ?2, ?3, ?4, ?5)", params![sheet, name, kind.id(), options, columns.len() as i64])?; }
            Some(id) => {
                self.conn.execute("UPDATE sheet_column SET name = ?2, kind = ?3, options = ?4 WHERE id = ?1", params![id, name, kind.id(), options])?;
                let was = columns.iter().find(|c| c.id == id);
                if was.is_some_and(|c| c.kind != kind || (kind == Type::Ref && c.options != options)) {
                    for row in self.sheet_rows(sheet)? {
                        let value = row.cell(id);
                        let keeps = match kind {
                            Type::Ref => false,
                            Type::Bool => value == "true",
                            Type::Choice => options.split(',').any(|o| o.trim() == value),
                            _ => was.is_some_and(|c| c.kind != Type::Ref) && accept(kind, value).is_ok(),
                        };
                        if !keeps {
                            self.conn.execute("DELETE FROM sheet_cell WHERE row_id = ?1 AND column_id = ?2", params![row.id, id])?;
                        }
                    }
                }
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub fn delete_column(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM sheet_column WHERE id = ?1", params![id])?;
        Ok(())
    }
    /// Moves a column one place to the left or to the right.
    pub fn move_column(&self, sheet: i64, id: i64, by: i32) -> Result<()> {
        let order: Vec<i64> = self.sheet_columns(sheet)?.iter().map(|c| c.id).collect();
        self.place("sheet_column", &order, id, by)
    }
    pub fn move_row(&self, sheet: i64, id: i64, by: i32) -> Result<()> {
        let order: Vec<i64> = self.sheet_rows(sheet)?.iter().map(|r| r.id).collect();
        self.place("sheet_row", &order, id, by)
    }
    fn place(&self, table: &str, order: &[i64], id: i64, by: i32) -> Result<()> {
        let Some(at) = order.iter().position(|x| *x == id) else { return Ok(()) };
        let to = at as i32 + by;
        if to < 0 || to >= order.len() as i32 {
            return Ok(());
        }
        let mut order = order.to_vec();
        let moved = order.remove(at);
        order.insert(to as usize, moved);
        let tx = self.conn.unchecked_transaction()?;
        for (i, id) in order.iter().enumerate() {
            self.conn.execute(&format!("UPDATE {table} SET position = ?2 WHERE id = ?1"), params![id, i as i64])?;
        }
        tx.commit()?;
        Ok(())
    }
    /// Adds a row at the end, with the values of the row `like` when one is given.
    pub fn add_row(&self, sheet: i64, name: &str, like: Option<i64>) -> Result<i64> {
        let rows = self.sheet_rows(sheet)?;
        if rows.len() >= MAX_ROWS {
            return Err(StoreError::Invalid(format!("A table holds {MAX_ROWS} rows at most")));
        }
        check_row(&rows, None, name)?;
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute("INSERT INTO sheet_row (sheet_id, name, position) VALUES (?1, ?2, (SELECT coalesce(max(position), -1) + 1 FROM sheet_row WHERE sheet_id = ?1))", params![sheet, name])?;
        let id = self.conn.last_insert_rowid();
        if let Some(like) = like {
            self.conn.execute("INSERT INTO sheet_cell (row_id, column_id, value) SELECT ?1, column_id, value FROM sheet_cell WHERE row_id = ?2", params![id, like])?;
        }
        tx.commit()?;
        Ok(id)
    }
    pub fn rename_row(&self, sheet: i64, id: i64, name: &str) -> Result<()> {
        check_row(&self.sheet_rows(sheet)?, Some(id), name)?;
        self.conn.execute("UPDATE sheet_row SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }
    pub fn delete_row(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM sheet_row WHERE id = ?1", params![id])?;
        Ok(())
    }
    pub fn set_cell(&self, row: i64, column: i64, value: &str) -> Result<()> {
        if value.is_empty() {
            self.conn.execute("DELETE FROM sheet_cell WHERE row_id = ?1 AND column_id = ?2", params![row, column])?;
        } else {
            self.conn.execute("INSERT INTO sheet_cell (row_id, column_id, value) VALUES (?1, ?2, ?3) ON CONFLICT (row_id, column_id) DO UPDATE SET value = ?3", params![row, column, value])?;
        }
        Ok(())
    }
}

fn sheet_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 40 || name.chars().any(|c| !(c.is_alphanumeric() || matches!(c, ' ' | '_' | '-'))) {
        return Err(StoreError::Invalid("A table's name is 1 to 40 letters, digits, spaces, - and _".to_string()));
    }
    Ok(name)
}

fn check_row(rows: &[Row], own: Option<i64>, name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(StoreError::Invalid("A row needs an id".to_string()));
    }
    // Assets are files: two ids that differ only in case are one file on this system.
    if rows.iter().any(|r| Some(r.id) != own && r.name.to_lowercase() == name.to_lowercase()) {
        return Err(StoreError::Invalid(format!("The table has a row {name} already")));
    }
    Ok(())
}

/// The error of a name that is taken, in words.
pub(crate) fn taken(e: rusqlite::Error, words: &str) -> StoreError {
    match &e {
        rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation => StoreError::Invalid(words.to_string()),
        _ => e.into(),
    }
}

/// One table with all it holds, for the checks and the export.
pub struct Whole {
    pub sheet: Sheet,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
}

/// What is wrong in a table. `exists` tells whether a file of the project is there.
pub fn check(table: &Whole, all: &HashMap<i64, Vec<(i64, String)>>, exists: &dyn Fn(&str) -> bool) -> Vec<Issue> {
    let mut out = Vec::new();
    for row in &table.rows {
        let mut add = |column: &Column, words: String| out.push(Issue { row: row.id, column: column.id, words: format!("{}, {}: {words}", row.name, column.name) });
        for column in &table.columns {
            let value = row.cell(column.id);
            match column.kind {
                Type::Ref if !value.is_empty() => {
                    let there = column.options.parse().ok().and_then(|id: i64| all.get(&id)).is_some_and(|rows| rows.iter().any(|(id, _)| id.to_string() == value));
                    if !there {
                        add(column, "points at a row that is gone".to_string());
                    }
                }
                Type::Choice if !value.is_empty() && !column.values().contains(&value) => add(column, format!("\"{value}\" is not one of the choices")),
                Type::File if !value.is_empty() && !exists(value) => add(column, format!("the file {value} is gone")),
                Type::Local if value.is_empty() => add(column, "no text".to_string()),
                _ => {}
            }
        }
    }
    out
}

/// The C# class of a table's rows.
pub fn class_file(table: &Whole, classes: &HashMap<i64, String>) -> String {
    let class = &table.sheet.class;
    let mut enums = String::new();
    let mut fields = String::new();
    for column in &table.columns {
        let field = identifier(&column.name, true);
        let kind = match column.kind {
            Type::Text => "string".to_string(),
            Type::Local => {
                fields.push_str("        // The key of the text in CedarHub's Localization.\n");
                "string".to_string()
            }
            Type::Int => "int".to_string(),
            Type::Float => "float".to_string(),
            Type::Bool => "bool".to_string(),
            Type::File => "UnityEngine.Object".to_string(),
            Type::Ref => column.options.parse().ok().and_then(|id: i64| classes.get(&id)).cloned().unwrap_or_else(|| "ScriptableObject".to_string()),
            Type::Choice => {
                let name = format!("{class}{}", identifier(&column.name, false));
                // None comes first: a cell nothing is picked in.
                let mut values = vec!["None".to_string()];
                for v in column.values() {
                    let v = identifier(v, false);
                    if !values.contains(&v) {
                        values.push(v);
                    }
                }
                enums.push_str(&format!("    public enum {name} {{ {} }}\n\n", values.join(", ")));
                name
            }
        };
        fields.push_str(&format!("        public {kind} {field};\n"));
    }
    format!("// Made by CedarHub from the data table \"{}\". An export replaces this file:\n// keep code of your own in another one.\nusing UnityEngine;\n\nnamespace CedarHub.Data\n{{\n{enums}    public sealed class {class} : ScriptableObject\n    {{\n        public string id;\n{fields}    }}\n}}\n", table.sheet.name)
}

/// The rows of a table as JSON, in the shape the importer reads.
pub fn data_file(table: &Whole, sheets: &[Sheet], all: &HashMap<i64, Vec<(i64, String)>>, unity_dir: Option<&Path>) -> String {
    let rows: Vec<_> = table.rows.iter().map(|row| {
        let cells: Vec<_> = table.columns.iter().map(|column| {
            let value = row.cell(column.id);
            let value = match column.kind {
                Type::Local => if value.is_empty() { String::new() } else { text_key(&table.sheet.name, &row.name, &column.name) },
                Type::Choice => if value.is_empty() { "None".to_string() } else { identifier(value, false) },
                Type::Ref => column.options.parse::<i64>().ok().and_then(|id| {
                    let name = &all.get(&id)?.iter().find(|(row, _)| row.to_string() == value)?.1;
                    Some(format!("{}/{name}", sheets.iter().find(|s| s.id == id)?.name))
                }).unwrap_or_default(),
                // Unity knows only the files of its own project.
                Type::File => match unity_dir {
                    Some(dir) => Path::new(value).strip_prefix(dir).ok().filter(|p| p.starts_with("Assets")).map(crate::workspace::slashed).unwrap_or_default(),
                    None => value.to_string(),
                },
                Type::Bool => if value == "true" { "true".to_string() } else { "false".to_string() },
                _ => value.to_string(),
            };
            json!({ "field": identifier(&column.name, true), "kind": column.kind.id(), "value": value })
        }).collect();
        json!({ "id": row.name, "cells": cells })
    }).collect();
    let mut text = serde_json::to_string_pretty(&json!({ "table": table.sheet.name, "type": format!("CedarHub.Data.{}", table.sheet.class), "rows": rows })).unwrap_or_default();
    text.push('\n');
    text
}

const IMPORTER: &str = include_str!("../assets/unity/CedarHubDataImporter.cs");

impl State {
    /// Reads the tables anew. The cell in hand stays while its row and column do.
    pub fn refresh_sheets(&mut self) {
        let mut desk = std::mem::take(&mut self.sheets);
        (desk.list, desk.columns, desk.rows, desk.others, desk.issues) = Default::default();
        if let Some(store) = &self.store {
            desk.list = store.sheets().unwrap_or_default();
            if !desk.list.iter().any(|s| Some(s.id) == desk.open) {
                desk.open = desk.list.first().map(|s| s.id);
            }
            for sheet in &desk.list {
                let rows = store.sheet_rows(sheet.id).unwrap_or_default();
                desk.others.insert(sheet.id, rows.iter().map(|r| (r.id, r.name.clone())).collect());
                if Some(sheet.id) == desk.open {
                    desk.columns = store.sheet_columns(sheet.id).unwrap_or_default();
                    desk.rows = rows;
                }
            }
        }
        if let (Some(sheet), Some(root)) = (desk.sheet().cloned(), &self.root) {
            let whole = Whole { sheet, columns: std::mem::take(&mut desk.columns), rows: std::mem::take(&mut desk.rows) };
            desk.issues = check(&whole, &desk.others, &|rel| root.size(Path::new(rel)).is_some());
            (desk.columns, desk.rows) = (whole.columns, whole.rows);
        }
        if let Some((row, column)) = desk.cell
            && !(desk.rows.iter().any(|r| r.id == row) && (column == ID || desk.columns.iter().any(|c| c.id == column)))
        {
            (desk.cell, desk.typing) = (None, false);
        }
        self.sheets = desk;
    }

    pub fn open_sheet(&mut self, id: i64) {
        self.cell_done(false);
        (self.sheets.open, self.sheets.cell, self.sheets.typing, self.sheets.rename) = (Some(id), None, false, None);
        self.sheets.query = TextEdit::new("");
        self.sheets.page = PAGE;
        self.armed.clear();
        self.refresh_sheets();
    }

    /// Makes a table: empty with the name typed, or one of [`PRESETS`].
    pub fn add_sheet(&mut self, preset: Option<usize>) {
        let typed = self.sheets.name.text.trim().to_string();
        let made = match preset.and_then(|i| PRESETS.get(i)) {
            Some((_, name, class, columns)) => {
                // A second table of a kind gets a number.
                let name = (1..100).map(|n| if n == 1 { name.to_string() } else { format!("{name} {n}") }).find(|n| !self.sheets.list.iter().any(|s| s.name.eq_ignore_ascii_case(n))).unwrap_or_default();
                let class = if self.sheets.list.iter().any(|s| s.class == *class) { class_of(&name) } else { class.to_string() };
                self.db(|store| store.add_sheet(&name, &class, columns))
            }
            None => self.db(|store| store.add_sheet(&typed, &class_of(&typed), &[("Title", Type::Local, "")])),
        };
        if let Some(id) = made {
            self.sheets.name = TextEdit::new("");
            self.open_sheet(id);
        }
    }

    /// The fields of the table's name and class.
    pub fn sheet_rename(&mut self) {
        self.sheets.rename = self.sheets.sheet().map(|s| (TextEdit::new(&s.name), TextEdit::new(&s.class)));
    }
    pub fn sheet_rename_done(&mut self) {
        let (Some(id), Some((name, class))) = (self.sheets.open, self.sheets.rename.as_ref().map(|(a, b)| (a.text.clone(), b.text.clone()))) else { return };
        let class = if class.trim().is_empty() { class_of(&name) } else { identifier(&class, false) };
        if self.sheets.list.iter().any(|s| s.id != id && s.class == class) {
            return self.error(format!("Another table makes the class {class} already"));
        }
        if self.db(|store| store.rename_sheet(id, &name, &class)).is_some() {
            self.sheets.rename = None;
            self.refresh_sheets();
        }
    }

    /// The first press names what would go; the second does it.
    pub fn second_press(&mut self, what: &str) -> bool {
        if self.armed == what {
            self.armed.clear();
            return true;
        }
        self.armed = what.to_string();
        false
    }

    pub fn delete_sheet(&mut self) {
        let Some(id) = self.sheets.open else { return };
        self.db(|store| store.delete_sheet(id));
        (self.sheets.open, self.sheets.cell, self.sheets.typing) = (None, None, false);
        self.refresh_sheets();
    }

    /// Adds a row under the others and opens its id for typing.
    pub fn add_row(&mut self, like: Option<i64>) {
        self.cell_done(false);
        let Some(sheet) = self.sheets.sheet().cloned() else { return };
        let base = match like.and_then(|id| self.sheets.rows.iter().find(|r| r.id == id)) {
            Some(row) => row.name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('_').to_string(),
            None => sheet.class.to_lowercase(),
        };
        let name = (if like.is_some() { 2 } else { 1 }..).map(|n| format!("{base}_{n}")).find(|n| !self.sheets.rows.iter().any(|r| r.name.eq_ignore_ascii_case(n))).unwrap_or_default();
        if let Some(id) = self.db(|store| store.add_row(sheet.id, &name, like)) {
            self.sheets.query = TextEdit::new("");
            self.refresh_sheets();
            // The new row stands at the end: it has to be drawn.
            self.sheets.page = self.sheets.page.max(self.sheets.rows.len());
            self.cell_type(id, ID);
        }
    }

    pub fn delete_row(&mut self, id: i64) {
        self.db(|store| store.delete_row(id));
        (self.sheets.cell, self.sheets.typing) = (None, false);
        self.refresh_sheets();
    }

    pub fn move_row(&mut self, id: i64, by: i32) {
        if let Some(sheet) = self.sheets.open {
            self.db(|store| store.move_row(sheet, id, by));
            self.refresh_sheets();
        }
    }

    /// Opens a cell: a text or a number for typing, yes / no changes at once, a choice opens
    /// its list.
    pub fn cell_press(&mut self, row: i64, column: i64, tx: &mut Tx) {
        if self.sheets.cell == Some((row, column)) && self.sheets.typing {
            return;
        }
        if !self.cell_done(false) {
            return;
        }
        self.sheets.cell = Some((row, column));
        match self.sheets.columns.iter().find(|c| c.id == column).map(|c| c.kind) {
            Some(Type::Bool) => {
                let on = self.sheets.rows.iter().find(|r| r.id == row).is_some_and(|r| r.cell(column) == "true");
                self.cell_set(if on { "" } else { "true" });
            }
            Some(Type::Choice | Type::Ref) => self.menu = Some("cell".to_string()),
            _ => {
                self.cell_type(row, column);
                tx.focus("cell-edit", true);
            }
        }
    }

    /// Puts the caret into a cell.
    fn cell_type(&mut self, row: i64, column: i64) {
        let value = self.sheets.rows.iter().find(|r| r.id == row).map(|r| r.cell(column).to_string()).unwrap_or_default();
        self.sheets.edit = TextEdit::new(&value);
        self.sheets.edit.set_selection(0, value.len());
        (self.sheets.cell, self.sheets.typing) = (Some((row, column)), true);
    }

    /// Writes a value into the cell in hand.
    pub fn cell_set(&mut self, value: &str) {
        let Some((row, column)) = self.sheets.cell else { return };
        self.db(|store| store.set_cell(row, column, value));
        self.refresh_sheets();
    }

    /// Ends the typing in a cell: keeps the text, or with `drop` lets it go. False when the
    /// text does not fit the column, which is said.
    pub fn cell_done(&mut self, drop: bool) -> bool {
        let (Some((row, column)), true) = (self.sheets.cell, self.sheets.typing) else { return true };
        let typed = self.sheets.edit.text.clone();
        let same = self.sheets.rows.iter().find(|r| r.id == row).is_none_or(|r| r.cell(column) == typed.trim());
        if !drop && !same {
            let done = if column == ID {
                let Some(sheet) = self.sheets.open else { return true };
                self.db(|store| store.rename_row(sheet, row, &row_name(&typed)))
            } else {
                let kind = self.sheets.columns.iter().find(|c| c.id == column).map_or(Type::Text, |c| c.kind);
                match accept(kind, &typed) {
                    Ok(value) => self.db(|store| store.set_cell(row, column, &value)),
                    Err(e) => {
                        self.error(e);
                        None
                    }
                }
            };
            if done.is_none() {
                return false;
            }
            self.refresh_sheets();
        }
        self.sheets.typing = false;
        true
    }

    /// Return and Tab: keeps the cell and opens the one below, or the next one to type in.
    pub fn cell_next(&mut self, down: i32, right: i32, tx: &mut Tx) {
        let Some((row, column)) = self.sheets.cell else { return };
        if !self.cell_done(false) {
            return;
        }
        let rows: Vec<i64> = self.sheets.shown().iter().map(|r| r.id).collect();
        let columns: Vec<i64> = std::iter::once(ID).chain(self.sheets.columns.iter().filter(|c| !matches!(c.kind, Type::Bool | Type::Choice | Type::Ref)).map(|c| c.id)).collect();
        let (Some(r), Some(c)) = (rows.iter().position(|x| *x == row), columns.iter().position(|x| *x == column)) else { return };
        // The end of a row leads to the start of the next one.
        let c = c as i32 + right;
        let (r, c) = if c < 0 { (r as i32 - 1, columns.len() as i32 - 1) } else if c >= columns.len() as i32 { (r as i32 + 1, 0) } else { (r as i32 + down, c) };
        if let Some(row) = usize::try_from(r).ok().and_then(|r| rows.get(r)) {
            self.cell_type(*row, columns[c as usize]);
            tx.focus("cell-edit", true);
        }
    }

    /// Opens the dialog of a new column, or of the column `id`.
    pub fn ask_column(&mut self, id: Option<i64>) {
        if self.prompt.is_some() || self.sheets.open.is_none() || !self.cell_done(false) {
            return;
        }
        let column = id.and_then(|id| self.sheets.columns.iter().find(|c| c.id == id)).cloned();
        self.armed.clear();
        self.sheets.column = Some(match column {
            Some(c) => ColumnDraft { id, name: TextEdit::new(&c.name), kind: c.kind, other: c.options.parse().ok().filter(|_| c.kind == Type::Ref), options: TextEdit::new(if c.kind == Type::Choice { &c.options } else { "" }) },
            None => ColumnDraft { id: None, name: TextEdit::new(""), kind: Type::Text, options: TextEdit::new(""), other: None },
        });
        self.prompt = Some(Prompt::Column);
    }

    pub fn save_column(&mut self) {
        let (Some(sheet), Some(draft)) = (self.sheets.open, &self.sheets.column) else { return };
        let (id, name, kind) = (draft.id, draft.name.text.clone(), draft.kind);
        let options = match kind {
            Type::Choice => draft.options.text.split([',', '\n']).map(str::trim).filter(|v| !v.is_empty()).collect::<Vec<_>>().join(", "),
            Type::Ref => draft.other.map(|o| o.to_string()).unwrap_or_default(),
            _ => String::new(),
        };
        if options.is_empty() && matches!(kind, Type::Choice | Type::Ref) {
            return self.error(if kind == Type::Choice { "Write the choices, with commas between them" } else { "Pick the table its rows come from" });
        }
        if self.db(|store| store.save_column(sheet, id, &name, kind, &options)).is_some() {
            (self.prompt, self.sheets.column) = (None, None);
            self.refresh_sheets();
        }
    }

    pub fn delete_column(&mut self) {
        let Some(id) = self.sheets.column.as_ref().and_then(|c| c.id) else { return };
        self.db(|store| store.delete_column(id));
        (self.prompt, self.sheets.column) = (None, None);
        self.refresh_sheets();
    }

    pub fn move_column(&mut self, by: i32) {
        let (Some(sheet), Some(id)) = (self.sheets.open, self.sheets.column.as_ref().and_then(|c| c.id)) else { return };
        self.db(|store| store.move_column(sheet, id, by));
        self.refresh_sheets();
    }

    /// Picks a picture of the project for the cell in hand.
    pub fn cell_picture(&mut self) {
        self.sheets.typing = false;
        self.ask_picture_for(PictureUse::Cell);
    }

    fn whole_sheets(&self) -> Result<Vec<Whole>> {
        let Some(store) = &self.store else { return Ok(Vec::new()) };
        store.sheets()?.into_iter().map(|sheet| Ok(Whole { columns: store.sheet_columns(sheet.id)?, rows: store.sheet_rows(sheet.id)?, sheet })).collect()
    }

    /// Shows the files an export of every table would write.
    pub fn export_sheets(&mut self) {
        if !self.cell_done(false) {
            return;
        }
        let tables = match self.whole_sheets() {
            Ok(tables) => tables,
            Err(e) => return self.error(e),
        };
        let (dir, unity) = self.export_dir("Data", "data");
        let unity_dir = self.root.as_ref().and_then(crate::unity::locate).map(|(dir, _)| dir);
        let classes: HashMap<i64, String> = tables.iter().map(|t| (t.sheet.id, t.sheet.class.clone())).collect();
        if classes.values().collect::<BTreeSet<_>>().len() < classes.len() {
            return self.error("Two tables make the same class. Rename one of them first.");
        }
        let sheets = self.sheets.list.clone();
        let mut files: Vec<(PathBuf, String)> = Vec::new();
        let mut outside = 0;
        for table in &tables {
            files.push((dir.join(format!("{}.cs", table.sheet.class)), class_file(table, &classes)));
            files.push((dir.join(format!("{}.json", table.sheet.name)), data_file(table, &sheets, &self.sheets.others, unity_dir.as_deref())));
            if let Some(unity) = &unity_dir {
                let files = table.columns.iter().filter(|c| c.kind == Type::File);
                outside += files.map(|c| table.rows.iter().filter(|r| !r.cell(c.id).is_empty() && !Path::new(r.cell(c.id)).starts_with(unity.join("Assets"))).count()).sum::<usize>();
            }
        }
        if files.is_empty() {
            return;
        }
        files.push((dir.join("Editor").join("CedarHubDataImporter.cs"), IMPORTER.to_string()));
        let mut about = format!("Tables: {}. A ScriptableObject class and a JSON file for each, and the script that makes one asset per row.", tables.len());
        if !unity {
            about.push_str(" The project has no Unity folder, so they go into data/ of the project.");
        }
        if outside > 0 {
            about.push_str(&format!(" Cells that name a file outside the Unity project: {outside}. They stay empty there until that file is copied into Unity."));
        }
        self.ask_export(about, unity, files);
    }

    /// Puts the texts of every "Text to translate" column into Localization.
    pub(crate) fn sheet_texts(&self) -> Vec<(String, String, String)> {
        self.whole_sheets().unwrap_or_default().iter().flat_map(|table| {
            table.columns.iter().filter(|c| c.kind == Type::Local).flat_map(|c| {
                table.rows.iter().filter(|r| !r.cell(c.id).is_empty()).map(|r| (text_key(&table.sheet.name, &r.name, &c.name), r.cell(c.id).to_string(), format!("{}: {}", table.sheet.name, c.name)))
            }).collect::<Vec<_>>()
        }).collect()
    }

    /// Says how a press on a thing that goes for good works.
    pub fn say_again(&mut self, what: &str) {
        self.notice = Some(Notice::Info(format!("Press again to delete {what}. This cannot be undone.")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_names_of_csharp() {
        assert_eq!(identifier("Main story", false), "MainStory");
        assert_eq!(identifier("Main story", true), "mainStory");
        assert_eq!(identifier("class", true), "classValue");
        assert_eq!(identifier("2 hands", true), "_2Hands");
        assert_eq!(identifier("Цена в лавке", true), "ценаВЛавке");
        assert_eq!((class_of("Enemies"), class_of("Items"), class_of("Balance"), class_of("Glass")), ("Enemy".into(), "Item".into(), "BalanceRow".into(), "GlassRow".into()));
        assert_eq!(row_name(" rusty key! "), "rusty_key");
    }

    #[test]
    fn a_cell_takes_only_what_fits_its_column() {
        assert_eq!(accept(Type::Int, " 1 200 "), Ok("1200".into()));
        assert!(accept(Type::Int, "1.5").is_err());
        assert_eq!(accept(Type::Float, "1,5"), Ok("1.5".into()));
        assert!(accept(Type::Float, "fast").is_err());
        assert_eq!(accept(Type::Float, ""), Ok(String::new()));
    }

    #[test]
    fn tables_keep_references_over_a_rename_and_are_written_for_unity() {
        let s = Store::in_memory().unwrap();
        let items = s.add_sheet("Items", "Item", PRESETS[0].3).unwrap();
        let enemies = s.add_sheet("Enemies", "Enemy", &[("Drops", Type::Ref, &items.to_string()), ("Boss", Type::Bool, "")]).unwrap();
        assert!(s.add_sheet("items", "Other", &[]).is_err(), "a name is taken in any case");
        let lamp = s.add_row(items, "lamp", None).unwrap();
        assert!(s.add_row(items, "Lamp", None).is_err());
        let rat = s.add_row(enemies, "rat", None).unwrap();
        let columns = s.sheet_columns(items).unwrap();
        let of = |name: &str| columns.iter().find(|c| c.name == name).unwrap().id;
        s.set_cell(lamp, of("Title"), "Lamp").unwrap();
        s.set_cell(lamp, of("Kind"), "Tool").unwrap();
        s.set_cell(lamp, of("Price"), "12").unwrap();
        s.set_cell(lamp, of("Icon"), "Game/Assets/lamp.png").unwrap();
        let drops = s.sheet_columns(enemies).unwrap()[0].id;
        s.set_cell(rat, drops, &lamp.to_string()).unwrap();
        s.rename_row(items, lamp, "oil_lamp").unwrap();
        let sheets = s.sheets().unwrap();
        let whole = |i: usize| Whole { sheet: sheets[i].clone(), columns: s.sheet_columns(sheets[i].id).unwrap(), rows: s.sheet_rows(sheets[i].id).unwrap() };
        let all: HashMap<_, _> = sheets.iter().map(|x| (x.id, s.sheet_rows(x.id).unwrap().into_iter().map(|r| (r.id, r.name)).collect())).collect();
        let classes = sheets.iter().map(|x| (x.id, x.class.clone())).collect();
        let data = |i: usize| -> serde_json::Value { serde_json::from_str(&data_file(&whole(i), &sheets, &all, Some(Path::new("Game")))).unwrap() };
        assert_eq!(data(1)["rows"][0]["cells"][0]["value"], "Items/oil_lamp");
        let cells = data(0)["rows"][0]["cells"].clone();
        assert_eq!((&cells[0]["value"], &cells[2]["value"], &cells[6]["value"]), (&json!("items.oil_lamp.title"), &json!("Tool"), &json!("Assets/lamp.png")));
        let class = class_file(&whole(0), &classes);
        assert!(class.contains("public enum ItemKind { None, Tool, Key, Food, Part }") && class.contains("public ItemKind kind;") && class.contains("public int price;"), "{class}");
        assert!(class_file(&whole(1), &classes).contains("public Item drops;"));
        // The description is empty, the file is not there; a deleted row is missed.
        let issues = check(&whole(0), &all, &|_| false);
        assert_eq!(issues.len(), 2);
        s.delete_row(lamp).unwrap();
        let all = [(items, Vec::new())].into();
        assert_eq!(check(&whole(1), &all, &|_| true)[0].words, "rat, Drops: points at a row that is gone");
        // Another type keeps only what fits it.
        s.save_column(enemies, Some(drops), "Drops", Type::Int, "").unwrap();
        assert_eq!(s.sheet_rows(enemies).unwrap()[0].cell(drops), "");
    }
}
