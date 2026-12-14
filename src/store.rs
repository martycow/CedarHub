//! The project database: tasks, design blocks, file references and links between them.
//!
//! It is one SQLite file, `.cedarhub/cedarhub.db` inside the project root (user decision,
//! 2026-12-03). It is created on the first write, never by just opening a folder. The SQL
//! stays portable (text ids, text timestamps, no SQLite-only types) in case the data moves to
//! a server database for two-person work.
//!
//! Every task, block and file reference is an `entity` with a stable id, so links survive
//! renames. Block and task text is Markdown.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};

use crate::relief::Relief;
use crate::workspace::Root;

pub const DIR: &str = ".cedarhub";
pub const FILE: &str = "cedarhub.db";

pub const SCHEMA_VERSION: i64 = 20;
const SCHEMA: &str = "
CREATE TABLE entity (
    id         TEXT PRIMARY KEY,
    kind       TEXT NOT NULL CHECK (kind IN ('task', 'block', 'file')),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE block (
    id       TEXT PRIMARY KEY REFERENCES entity (id) ON DELETE CASCADE,
    title    TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT '',
    status   TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'review', 'final')),
    body_md  TEXT NOT NULL DEFAULT '',
    version  INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE block_version (
    block_id   TEXT NOT NULL REFERENCES block (id) ON DELETE CASCADE,
    version    INTEGER NOT NULL,
    title      TEXT NOT NULL,
    body_md    TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (block_id, version)
);
CREATE TABLE task (
    id       TEXT PRIMARY KEY REFERENCES entity (id) ON DELETE CASCADE,
    title    TEXT NOT NULL,
    status   TEXT NOT NULL DEFAULT 'todo' CHECK (status IN ('todo', 'doing', 'done')),
    notes_md TEXT NOT NULL DEFAULT '',
    priority INTEGER NOT NULL DEFAULT 0 CHECK (priority BETWEEN 0 AND 3),
    due_date TEXT
);
CREATE TABLE file_ref (
    id           TEXT PRIMARY KEY REFERENCES entity (id) ON DELETE CASCADE,
    rel_path     TEXT NOT NULL UNIQUE,
    content_hash TEXT NOT NULL DEFAULT ''
);
CREATE TABLE link (
    from_id    TEXT NOT NULL REFERENCES entity (id) ON DELETE CASCADE,
    to_id      TEXT NOT NULL REFERENCES entity (id) ON DELETE CASCADE,
    relation   TEXT NOT NULL DEFAULT 'relates',
    created_at TEXT NOT NULL,
    PRIMARY KEY (from_id, to_id, relation),
    CHECK (from_id <> to_id)
);
";

/// Changes since schema version 1, applied in order to a database that is older: entry `i`
/// takes it from version `i + 1` to `i + 2`.
const MIGRATIONS: [&str; 19] = ["
CREATE TABLE document (
    id         TEXT PRIMARY KEY,
    title      TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE document_section (
    document_id   TEXT NOT NULL REFERENCES document (id) ON DELETE CASCADE,
    position      INTEGER NOT NULL,
    block_id      TEXT NOT NULL REFERENCES block (id) ON DELETE CASCADE,
    block_version INTEGER NOT NULL,
    PRIMARY KEY (document_id, position)
);
", "
-- Version 3: documents are entities too, so they can be linked. Lenses and lens reviews came
-- with it and were removed from the app later; their tables stay so older databases keep
-- their rows. The kind
-- check cannot be altered in place, so the table is rebuilt (foreign keys are off meanwhile).
CREATE TABLE entity_new (
    id         TEXT PRIMARY KEY,
    kind       TEXT NOT NULL CHECK (kind IN ('task', 'block', 'file', 'document', 'lens', 'review')),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
INSERT INTO entity_new (id, kind, created_at, updated_at) SELECT id, kind, created_at, updated_at FROM entity;
INSERT INTO entity_new (id, kind, created_at, updated_at) SELECT id, 'document', created_at, updated_at FROM document;
DROP TABLE entity;
ALTER TABLE entity_new RENAME TO entity;
CREATE TABLE lens (
    id      TEXT PRIMARY KEY REFERENCES entity (id) ON DELETE CASCADE,
    title   TEXT NOT NULL,
    note_md TEXT NOT NULL DEFAULT '',
    ref     TEXT NOT NULL DEFAULT ''
);
CREATE TABLE review (
    id      TEXT PRIMARY KEY REFERENCES entity (id) ON DELETE CASCADE,
    title   TEXT NOT NULL,
    body_md TEXT NOT NULL DEFAULT ''
);
", "
CREATE TABLE proposal (
    id           TEXT PRIMARY KEY,
    created_at   TEXT NOT NULL,
    source       TEXT NOT NULL,
    action       TEXT NOT NULL CHECK (action IN ('new_task', 'new_block', 'edit_block')),
    target       TEXT REFERENCES entity (id) ON DELETE CASCADE,
    base_version INTEGER,
    title        TEXT NOT NULL,
    body_md      TEXT NOT NULL DEFAULT '',
    note         TEXT NOT NULL DEFAULT ''
);
", "
-- Version 5: the task tracker. Tasks get a backlog status and the time they were done (the
-- status check cannot be altered in place, so the table is rebuilt), and coloured tags. A
-- document remembers its last export, so an out-of-date exported file can be found.
CREATE TABLE task_new (
    id       TEXT PRIMARY KEY REFERENCES entity (id) ON DELETE CASCADE,
    title    TEXT NOT NULL,
    status   TEXT NOT NULL DEFAULT 'todo' CHECK (status IN ('backlog', 'todo', 'doing', 'done')),
    notes_md TEXT NOT NULL DEFAULT '',
    priority INTEGER NOT NULL DEFAULT 0 CHECK (priority BETWEEN 0 AND 3),
    due_date TEXT,
    done_at  TEXT
);
INSERT INTO task_new (id, title, status, notes_md, priority, due_date, done_at)
    SELECT t.id, t.title, t.status, t.notes_md, t.priority, t.due_date,
           CASE WHEN t.status = 'done' THEN (SELECT e.updated_at FROM entity e WHERE e.id = t.id) END
    FROM task t;
DROP TABLE task;
ALTER TABLE task_new RENAME TO task;
CREATE TABLE tag (
    name  TEXT PRIMARY KEY COLLATE NOCASE,
    color INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE task_tag (
    task_id TEXT NOT NULL REFERENCES task (id) ON DELETE CASCADE,
    tag     TEXT NOT NULL COLLATE NOCASE REFERENCES tag (name) ON DELETE CASCADE ON UPDATE CASCADE,
    PRIMARY KEY (task_id, tag)
);
ALTER TABLE document ADD COLUMN exported_path TEXT;
ALTER TABLE document ADD COLUMN exported_hash TEXT;
ALTER TABLE document ADD COLUMN exported_at TEXT;
", "
-- Version 6: requests an MCP client left for the running app, confirmed in Telegram. The bot
-- and those requests are gone (2026-12-09); the table stays in older databases and is not read.
CREATE TABLE request (
    id         TEXT PRIMARY KEY,
    created_at TEXT NOT NULL,
    source     TEXT NOT NULL,
    kind       TEXT NOT NULL,
    args       TEXT NOT NULL,
    state      TEXT NOT NULL DEFAULT 'waiting'
);
", "
-- Version 7: tags on project files (pictures and other media), found again by the search in
-- Media. The path is the file's, relative to the project, with `/`.
CREATE TABLE file_tag (
    rel_path TEXT NOT NULL,
    tag      TEXT NOT NULL COLLATE NOCASE,
    PRIMARY KEY (rel_path, tag)
);
CREATE INDEX file_tag_by_tag ON file_tag (tag);
-- What the user says about a media file: stars (0 to 3) and a description; for a generated
-- file also the prompt as it went and the settings of the generation.
CREATE TABLE file_meta (
    rel_path    TEXT PRIMARY KEY,
    rating      INTEGER NOT NULL DEFAULT 0,
    description TEXT NOT NULL DEFAULT '',
    prompt      TEXT NOT NULL DEFAULT '',
    settings    TEXT NOT NULL DEFAULT ''
);
CREATE TABLE file_comment (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    rel_path   TEXT NOT NULL,
    created_at TEXT NOT NULL,
    body       TEXT NOT NULL
);
CREATE INDEX file_comment_by_path ON file_comment (rel_path);
", "
-- Version 8. A build of 2026-12-06 marked a database as version 7 with `file_tag` alone, so
-- `file_meta` and `file_comment` are made here when they are missing.
CREATE TABLE IF NOT EXISTS file_meta (
    rel_path    TEXT PRIMARY KEY,
    rating      INTEGER NOT NULL DEFAULT 0,
    description TEXT NOT NULL DEFAULT '',
    prompt      TEXT NOT NULL DEFAULT '',
    settings    TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS file_comment (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    rel_path   TEXT NOT NULL,
    created_at TEXT NOT NULL,
    body       TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS file_comment_by_path ON file_comment (rel_path);
-- A task can stand under one other task (its parent), which itself stands under none.
ALTER TABLE task ADD COLUMN parent_id TEXT REFERENCES task (id) ON DELETE CASCADE;
", "
-- Version 9: a task has a short number (#12), which a commit message can name, and may be a
-- milestone of the timeline. Existing tasks are numbered in the order they were made.
ALTER TABLE task ADD COLUMN number INTEGER;
ALTER TABLE task ADD COLUMN milestone INTEGER NOT NULL DEFAULT 0;
UPDATE task SET number = (
    SELECT count(*) FROM task o JOIN entity oe ON oe.id = o.id JOIN entity me ON me.id = task.id
    WHERE oe.created_at < me.created_at OR (oe.created_at = me.created_at AND o.id <= task.id));
", "
-- Version 10: a generated file remembers the file it was made from, and boards: a free
-- canvas of pictures, notes and blocks ('mood' is a moodboard, 'map' a world map) with
-- lines between its items.
ALTER TABLE file_meta ADD COLUMN parent TEXT NOT NULL DEFAULT '';
CREATE TABLE board (
    id         TEXT PRIMARY KEY,
    kind       TEXT NOT NULL,
    title      TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE TABLE board_item (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    board_id TEXT NOT NULL REFERENCES board (id) ON DELETE CASCADE,
    kind     TEXT NOT NULL,
    target   TEXT NOT NULL DEFAULT '',
    body     TEXT NOT NULL DEFAULT '',
    x        REAL NOT NULL,
    y        REAL NOT NULL
);
CREATE INDEX board_item_by_board ON board_item (board_id);
CREATE TABLE board_edge (
    a INTEGER NOT NULL REFERENCES board_item (id) ON DELETE CASCADE,
    b INTEGER NOT NULL REFERENCES board_item (id) ON DELETE CASCADE,
    PRIMARY KEY (a, b),
    CHECK (a < b)
);
", "
-- Version 11: an order of the blocks set by hand (within their category), and a page of
-- text per category of blocks, keyed by the category's name in lower case.
ALTER TABLE block ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
CREATE TABLE category_page (
    name       TEXT PRIMARY KEY,
    body_md    TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);
", "
-- Version 12: a thing on a board has a size of its own (0: the usual one) and a colour, and a
-- board keeps what is drawn on it: brush strokes ('pen'), lines ('line') and arrows ('arrow').
-- The points are 'x,y x,y ...' in points of the canvas; an end tied to a thing follows it.
ALTER TABLE board_item ADD COLUMN w REAL NOT NULL DEFAULT 0;
ALTER TABLE board_item ADD COLUMN h REAL NOT NULL DEFAULT 0;
ALTER TABLE board_item ADD COLUMN color INTEGER NOT NULL DEFAULT 0;
CREATE TABLE board_line (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    board_id TEXT NOT NULL REFERENCES board (id) ON DELETE CASCADE,
    kind     TEXT NOT NULL,
    points   TEXT NOT NULL,
    color    INTEGER NOT NULL DEFAULT 0,
    width    REAL NOT NULL,
    a        INTEGER REFERENCES board_item (id) ON DELETE CASCADE,
    b        INTEGER REFERENCES board_item (id) ON DELETE CASCADE
);
CREATE INDEX board_line_by_board ON board_line (board_id);
", "
-- Version 13: how the text of a thing on a board is set: its size (0 to 3), its side (0 left,
-- 1 middle, 2 right), the look of what holds it (0 filled, 1 a frame, 2 nothing) and its colour
-- (0: what reads on the fill).
ALTER TABLE board_item ADD COLUMN text_size INTEGER NOT NULL DEFAULT 1;
ALTER TABLE board_item ADD COLUMN align INTEGER NOT NULL DEFAULT 0;
ALTER TABLE board_item ADD COLUMN look INTEGER NOT NULL DEFAULT 0;
ALTER TABLE board_item ADD COLUMN ink INTEGER NOT NULL DEFAULT 0;
", "
-- Version 14: a thing on a board can be locked, has a level (the lower ones lie under the higher
-- ones) and, on a world map, a mark that says what a place is; a path of a map has a name, a
-- direction (0 both ways, 1 from a to b, 2 from b to a) and a look (0 open, 1 locked, 2 secret).
ALTER TABLE board_item ADD COLUMN locked INTEGER NOT NULL DEFAULT 0;
ALTER TABLE board_item ADD COLUMN level INTEGER NOT NULL DEFAULT 0;
ALTER TABLE board_item ADD COLUMN mark INTEGER NOT NULL DEFAULT 0;
ALTER TABLE board_edge ADD COLUMN name TEXT NOT NULL DEFAULT '';
ALTER TABLE board_edge ADD COLUMN way INTEGER NOT NULL DEFAULT 0;
ALTER TABLE board_edge ADD COLUMN look INTEGER NOT NULL DEFAULT 0;
", "
-- The milestone a task belongs to, and what keeps the task from being done.
ALTER TABLE task ADD COLUMN goal_id TEXT REFERENCES entity(id) ON DELETE SET NULL;
ALTER TABLE task ADD COLUMN blocked TEXT NOT NULL DEFAULT '';
-- Time spent on a task in the focus mode. The title stays when the task goes.
CREATE TABLE focus (
    id         INTEGER PRIMARY KEY,
    task_id    TEXT REFERENCES entity(id) ON DELETE SET NULL,
    title      TEXT NOT NULL,
    started_at TEXT NOT NULL,
    seconds    INTEGER NOT NULL DEFAULT 0
);
-- Data tables of the game: typed columns, rows with an id of their own.
CREATE TABLE sheet (
    id    INTEGER PRIMARY KEY,
    name  TEXT NOT NULL UNIQUE COLLATE NOCASE,
    class TEXT NOT NULL
);
CREATE TABLE sheet_column (
    id       INTEGER PRIMARY KEY,
    sheet_id INTEGER NOT NULL REFERENCES sheet(id) ON DELETE CASCADE,
    name     TEXT NOT NULL,
    kind     TEXT NOT NULL,
    options  TEXT NOT NULL DEFAULT '',
    position INTEGER NOT NULL
);
CREATE TABLE sheet_row (
    id       INTEGER PRIMARY KEY,
    sheet_id INTEGER NOT NULL REFERENCES sheet(id) ON DELETE CASCADE,
    name     TEXT NOT NULL,
    position INTEGER NOT NULL
);
CREATE TABLE sheet_cell (
    row_id    INTEGER NOT NULL REFERENCES sheet_row(id) ON DELETE CASCADE,
    column_id INTEGER NOT NULL REFERENCES sheet_column(id) ON DELETE CASCADE,
    value     TEXT NOT NULL,
    PRIMARY KEY (row_id, column_id)
);
-- The texts of the game in two languages. `stale` names the language whose text is older
-- than the other one.
CREATE TABLE string (
    id    INTEGER PRIMARY KEY,
    name  TEXT NOT NULL UNIQUE,
    ru    TEXT NOT NULL DEFAULT '',
    en    TEXT NOT NULL DEFAULT '',
    note  TEXT NOT NULL DEFAULT '',
    stale TEXT NOT NULL DEFAULT ''
);
-- Dialogues: a tree of lines and choices. `jump` leads to another node of the same dialogue.
CREATE TABLE dialogue (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);
CREATE TABLE dialogue_node (
    id          INTEGER PRIMARY KEY,
    dialogue_id INTEGER NOT NULL REFERENCES dialogue(id) ON DELETE CASCADE,
    parent_id   INTEGER REFERENCES dialogue_node(id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    kind        TEXT NOT NULL,
    speaker     TEXT NOT NULL DEFAULT '',
    text        TEXT NOT NULL DEFAULT '',
    needs       TEXT NOT NULL DEFAULT '',
    does        TEXT NOT NULL DEFAULT '',
    jump        INTEGER REFERENCES dialogue_node(id) ON DELETE SET NULL
);
-- What CedarHub wrote as an export, to tell its own file from one changed by hand.
CREATE TABLE export (
    path TEXT PRIMARY KEY,
    hash TEXT NOT NULL
);
", "
-- Music: a piece is one JSON text (see music::Song). A cue says which piece and state a place
-- of a world map (`place:<block id>`) or a scene of the game (`scene:<name>`) asks for.
CREATE TABLE music (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    data TEXT NOT NULL
);
CREATE TABLE music_cue (
    target   TEXT PRIMARY KEY,
    music_id INTEGER NOT NULL REFERENCES music(id) ON DELETE CASCADE,
    state    INTEGER NOT NULL
);
", "
-- Version 17: the relief of a world map: a height for every cell of a grid (16 bits each, the
-- low byte first), what a contour step stands for in metres, and what of it is shown.
CREATE TABLE board_relief (
    board_id TEXT PRIMARY KEY REFERENCES board (id) ON DELETE CASCADE,
    heights  BLOB NOT NULL,
    metres   INTEGER NOT NULL,
    show     INTEGER NOT NULL
);
", "
-- Version 18: five statuses of a block ('final' is 'finished' now, the other two stay), so the
-- table with the check is rebuilt; and the place a category has in the list of blocks, how much
-- it matters (1 key, 0 normal, -1 minor) and its colour (0 none), keyed by its name in lower case.
CREATE TABLE block_new (
    id       TEXT PRIMARY KEY REFERENCES entity (id) ON DELETE CASCADE,
    title    TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT '',
    status   TEXT NOT NULL DEFAULT 'none' CHECK (status IN ('none', 'in_progress', 'draft', 'review', 'finished')),
    body_md  TEXT NOT NULL DEFAULT '',
    version  INTEGER NOT NULL DEFAULT 1,
    position INTEGER NOT NULL DEFAULT 0
);
INSERT INTO block_new (id, title, category, status, body_md, version, position)
    SELECT id, title, category, CASE status WHEN 'final' THEN 'finished' ELSE status END, body_md, version, position FROM block;
DROP TABLE block;
ALTER TABLE block_new RENAME TO block;
CREATE TABLE block_category (
    name     TEXT PRIMARY KEY,
    position INTEGER NOT NULL DEFAULT 0,
    level    INTEGER NOT NULL DEFAULT 0,
    color    INTEGER NOT NULL DEFAULT 0
);
", "
-- Version 19: the findings of the project check the user waved off, by their keys.
CREATE TABLE check_skip (
    key  TEXT PRIMARY KEY,
    at   TEXT NOT NULL
);
", "
-- Version 20: how high a thing of a world map stands when the map is seen aslant, in contour
-- steps; 0 for the usual height of its kind.
ALTER TABLE board_item ADD COLUMN tall REAL NOT NULL DEFAULT 0;
"];

/// How many colours a tag can have; the UI maps the number to a colour.
pub const TAG_COLORS: i64 = 8;
/// The longest tag name, in characters.
pub const MAX_TAG_CHARS: usize = 24;

/// A tag of tasks: a name, one of [`TAG_COLORS`] colours and how many tasks carry it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub color: i64,
    pub tasks: i64,
}

/// How many proposals may wait at once; more are refused until the user has dealt with some.
pub const MAX_PROPOSALS: usize = 50;
/// The longest text a proposal may carry.
pub const MAX_PROPOSAL_BYTES: usize = 256 * 1024;

/// What a proposal would do when the user applies it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    NewTask,
    NewBlock,
    EditBlock,
}

impl Action {
    pub const ALL: [Action; 3] = [Action::NewTask, Action::NewBlock, Action::EditBlock];

    pub fn id(self) -> &'static str {
        match self {
            Action::NewTask => "new_task",
            Action::NewBlock => "new_block",
            Action::EditBlock => "edit_block",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::NewTask => "New task",
            Action::NewBlock => "New design block",
            Action::EditBlock => "Change to a design block",
        }
    }
}

/// A change an outside client (an MCP client) asks for. It waits in the project database and
/// changes nothing until the user applies it in the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub id: String,
    /// UTC, `YYYY-MM-DDTHH:MM:SSZ`.
    pub created_at: String,
    /// Who sent it, as the client names itself; not verified.
    pub source: String,
    pub action: Action,
    /// The block an edit is for.
    pub target: Option<String>,
    /// The version of that block the client had read.
    pub base_version: Option<i64>,
    /// The title of the new record, or the new title of the block.
    pub title: String,
    /// The task notes or the block text.
    pub body_md: String,
    /// The client's reason, shown to the user.
    pub note: String,
}

/// SQL for the current UTC time as text, e.g. `2026-12-03T09:30:00Z`.
pub(crate) const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%SZ', 'now')";

#[derive(Debug)]
pub enum StoreError {
    /// The database folder resolves outside the project root.
    Outside(PathBuf),
    /// The file was written by a newer CedarHub.
    Newer(i64),
    Invalid(String),
    Io(std::io::Error),
    Sql(rusqlite::Error),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Outside(p) => write!(f, "{} is outside the project root", p.display()),
            StoreError::Newer(v) => write!(f, "The project database is version {v}; this CedarHub knows up to {SCHEMA_VERSION}"),
            StoreError::Invalid(why) => write!(f, "{why}"),
            StoreError::Io(e) => write!(f, "Cannot open the project database: {e}"),
            StoreError::Sql(e) => write!(f, "Project database error: {e}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> StoreError {
        StoreError::Sql(e)
    }
}

impl From<std::io::Error> for StoreError {
    fn from(e: std::io::Error) -> StoreError {
        StoreError::Io(e)
    }
}

type Result<T> = std::result::Result<T, StoreError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Task,
    Block,
    File,
    Document,
}

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Kind::Task => "task",
            Kind::Block => "block",
            Kind::File => "file",
            Kind::Document => "document",
        }
    }

    fn parse(s: &str) -> Kind {
        match s {
            "task" => Kind::Task,
            "block" => Kind::Block,
            "document" => Kind::Document,
            _ => Kind::File,
        }
    }
}

pub const TASK_STATUSES: [(&str, &str); 4] = [("backlog", "Backlog"), ("todo", "To do"), ("doing", "Doing"), ("done", "Done")];
/// From nothing said about a block to nothing left to do; a new block has the first one.
pub const BLOCK_STATUSES: [(&str, &str); 5] = [("none", "None"), ("in_progress", "In progress"), ("draft", "Draft"), ("review", "Review"), ("finished", "Finished")];

/// The name of a block's status.
pub fn block_status(value: &str) -> &'static str {
    BLOCK_STATUSES.iter().find(|(v, _)| *v == value).map_or("None", |(_, name)| name)
}
/// The local date (`YYYY-MM-DD`) and hour of the day, from SQLite's clock.
/// A time in seconds since 1970 as local `YYYY-MM-DD HH:MM`.
pub fn local_stamp(secs: u64) -> Option<String> {
    let conn = Connection::open_in_memory().ok()?;
    conn.query_row("SELECT strftime('%Y-%m-%d %H:%M', ?1, 'unixepoch', 'localtime')", params![secs as i64], |r| r.get(0)).ok()
}

/// The most stars a file can have.
pub const MAX_STARS: i64 = 3;
/// The longest description or comment of a file, in characters.
pub const MAX_FILE_TEXT: usize = 4000;

/// What the project database keeps about one media file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileMeta {
    /// 0 to [`MAX_STARS`].
    pub rating: i64,
    pub description: String,
    /// For a generated file: the prompt as it went, and the provider, model and settings.
    pub prompt: String,
    pub settings: String,
    /// For a generated file made as a variation: the path of the file it was made from.
    pub parent: String,
}

/// A free canvas: a moodboard (`mood`) or a world map (`map`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board {
    pub id: String,
    pub title: String,
    pub items: i64,
}

/// One thing on a board, by its top left corner in points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoardItem {
    pub id: i64,
    /// `image` (`target` is a file path), `note` or `text` (`body` is the text; a `text` is
    /// typed on the canvas), `shape` (`target` is which one, `body` the text in it),
    /// `container` (an area under the other things; `body` is its subtitle or empty) or `block`
    /// (`target` is a block id).
    pub kind: String,
    pub target: String,
    pub body: String,
    pub x: f64,
    pub y: f64,
    /// The size in points; 0 for the usual size of its kind.
    pub w: f64,
    pub h: f64,
    /// 0 for the plain look, else one of the colours things are drawn in.
    pub color: i64,
    /// The size of its text: 0 (small) to 3 (the largest).
    pub text_size: i64,
    /// 0 left, 1 middle, 2 right.
    pub align: i64,
    /// 0 filled, 1 a frame, 2 neither.
    pub look: i64,
    /// The colour of its text: 0 for what reads on the fill, else a colour's number plus one.
    pub ink: i64,
    /// It stays as it is until it is unlocked.
    pub locked: bool,
    /// Things of a higher level lie over those of a lower one.
    pub level: i64,
    /// What a place of a world map is: 0 for nothing in particular, else one of `board::MARKS`.
    pub mark: i64,
    /// How high it stands, in contour steps; 0 for the usual height of its kind (`tilt::usual`).
    pub tall: f64,
}

/// A path of a world map between two things, `a` the one with the smaller id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BoardEdge {
    pub a: i64,
    pub b: i64,
    pub name: String,
    /// 0 both ways, 1 from `a` to `b`, 2 from `b` to `a`.
    pub way: i64,
    /// 0 open, 1 locked, 2 secret.
    pub look: i64,
}

/// The longest name of a path, in characters.
pub const MAX_PATH_NAME: usize = 60;

/// Something drawn on a board: a brush stroke (`pen`), a `line` or an `arrow` (from the first
/// point to the last).
#[derive(Clone, Debug, PartialEq)]
pub struct BoardLine {
    pub id: i64,
    pub kind: String,
    pub points: Vec<[f32; 2]>,
    pub color: i64,
    pub width: f64,
    /// The things its ends are tied to.
    pub a: Option<i64>,
    pub b: Option<i64>,
}

fn points_text(points: &[[f32; 2]]) -> String {
    points.iter().map(|[x, y]| format!("{x:.1},{y:.1}")).collect::<Vec<_>>().join(" ")
}

/// The most strokes, lines and arrows one board holds, and the most points of one.
pub const MAX_BOARD_LINES: i64 = 1000;
pub const MAX_LINE_POINTS: usize = 2000;
/// The longest text typed on the canvas of a board, in characters.
pub const MAX_BOARD_TEXT: usize = 2000;
/// The longest note of a board, in characters.
pub const MAX_BOARD_NOTE: usize = 400;
/// The most items one board holds.
pub const MAX_BOARD_ITEMS: i64 = 200;

/// A comment on a media file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileComment {
    pub id: i64,
    /// Local `YYYY-MM-DD HH:MM`.
    pub at: String,
    pub body: String,
}

/// The longest reason a task can be blocked by, in characters.
pub const MAX_BLOCKED: usize = 200;

pub const PRIORITIES: [(i64, &str); 4] = [(0, "None"), (1, "Low"), (2, "Medium"), (3, "High")];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub status: String,
    pub notes_md: String,
    pub priority: i64,
    /// `YYYY-MM-DD`.
    pub due_date: Option<String>,
    /// UTC time the task was created, and the time it became done (while it is done).
    pub created_at: String,
    pub done_at: Option<String>,
    /// Tag names, in alphabetical order. Changed with [`Store::tag_task`], not by `save_task`.
    pub tags: Vec<String>,
    /// The task this one stands under. A task with a parent has no tasks under it. Set when
    /// the task is made ([`Store::add_subtask`]), not by `save_task`.
    pub parent: Option<String>,
    /// The short number of the task, from 1 in the order tasks were made: `#12` in a commit
    /// message names it. Never reused.
    pub number: i64,
    /// A milestone of the timeline. Changed with [`Store::set_milestone`].
    pub milestone: bool,
    /// The milestone this task belongs to. Changed with [`Store::set_goal`].
    pub goal: Option<String>,
    /// What keeps the task from being done; empty when nothing does. Changed with
    /// [`Store::set_blocked`].
    pub blocked: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub id: String,
    pub title: String,
    pub category: String,
    pub status: String,
    pub body_md: String,
    /// Grows by one each time the title or body is saved changed.
    pub version: i64,
}

/// What the list of blocks is ordered by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlockSort {
    /// By category, then by title: the order blocks are stored and exported in.
    #[default]
    Category,
    Name,
    Status,
    /// By the time a block was made.
    Created,
    /// By the time a block was last changed.
    Edited,
    /// By category, then in the order set by hand (dragging a block up or down).
    Custom,
}

impl BlockSort {
    pub const ALL: [BlockSort; 6] = [BlockSort::Category, BlockSort::Custom, BlockSort::Name, BlockSort::Status, BlockSort::Created, BlockSort::Edited];

    pub fn label(self) -> &'static str {
        match self {
            BlockSort::Category => "Category",
            BlockSort::Name => "Name",
            BlockSort::Status => "Status",
            BlockSort::Created => "Created",
            BlockSort::Edited => "Edited",
            BlockSort::Custom => "Custom",
        }
    }

    /// The order and its direction as the settings keep them: `name`, `edited desc`.
    pub fn to_setting(self, descending: bool) -> String {
        if self == BlockSort::Category && !descending {
            return String::new();
        }
        format!("{}{}", self.label().to_lowercase(), if descending { " desc" } else { "" })
    }

    pub fn from_setting(value: &str) -> (BlockSort, bool) {
        let mut words = value.split_whitespace();
        let by = words.next().and_then(|w| BlockSort::ALL.into_iter().find(|s| s.label().eq_ignore_ascii_case(w))).unwrap_or_default();
        (by, words.next() == Some("desc"))
    }
}

/// What the user set for a category of blocks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Category {
    /// The name in lower case; empty for the blocks with no category.
    pub name: String,
    /// Its place in the list, from 1; 0 when none was given.
    pub position: i64,
    /// One of [`LEVELS`].
    pub level: i64,
    /// 0 for none, else the number of a tag colour plus one.
    pub color: i64,
}

/// How much a category matters.
pub const LEVELS: [(i64, &str); 3] = [(1, "Key"), (0, "Normal"), (-1, "Minor")];

/// What categories are ordered by: the place given to them, then (for those without one, which
/// come last) the name.
pub fn category_rank(categories: &[Category], name: &str) -> (i64, String) {
    let key = name.trim().to_lowercase();
    let place = categories.iter().find(|c| c.name == key).map_or(0, |c| c.position);
    (if place > 0 { place } else { i64::MAX }, key)
}

/// Orders `blocks`, their categories in the order of [`category_rank`]. `by_time` holds the block ids from the oldest to the newest for the two
/// orders by time (see [`Store::block_ids_by_time`]), and in the order set by hand for
/// [`BlockSort::Custom`] (see [`Store::block_ids_by_position`]). Ties fall back to the title.
pub fn sort_blocks(blocks: &mut [Block], by: BlockSort, descending: bool, by_time: &[String], categories: &[Category]) {
    let name = |b: &Block| b.title.to_lowercase();
    let status = |b: &Block| BLOCK_STATUSES.iter().position(|(s, _)| *s == b.status).unwrap_or(0);
    let group = |b: &Block| category_rank(categories, &b.category);
    let age = |b: &Block| by_time.iter().position(|id| *id == b.id).unwrap_or(usize::MAX);
    blocks.sort_by(|a, b| {
        let order = match by {
            BlockSort::Category => group(a).cmp(&group(b)),
            BlockSort::Name => name(a).cmp(&name(b)),
            BlockSort::Status => status(a).cmp(&status(b)),
            BlockSort::Created | BlockSort::Edited => age(a).cmp(&age(b)),
            // The categories stay in their groups; inside a group the hand-set order counts.
            BlockSort::Custom => group(a).cmp(&group(b)).then_with(|| age(a).cmp(&age(b))),
        };
        let order = if descending { order.reverse() } else { order };
        order.then_with(|| name(a).cmp(&name(b))).then_with(|| a.id.cmp(&b.id))
    });
}

/// One stored version of a design block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockVersion {
    pub version: i64,
    pub title: String,
    pub body_md: String,
    /// UTC, `YYYY-MM-DDTHH:MM:SSZ`.
    pub created_at: String,
}

/// A design document: an ordered selection of design blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub id: String,
    pub title: String,
    pub sections: i64,
    /// A block of some section has a newer version than the one the section uses.
    pub stale: bool,
    /// The last export: the project path it was written to and a hash of the text written.
    pub exported: Option<(String, String)>,
}

/// One section of a design document: a block at the version it was taken at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub block_id: String,
    /// The block version this section shows.
    pub version: i64,
    /// The newest version of the block.
    pub latest: i64,
    /// Title and body of the block at `version`.
    pub title: String,
    pub body_md: String,
}

impl Section {
    pub fn stale(&self) -> bool {
        self.version < self.latest
    }
}

/// The other end of a link of one entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linked {
    pub id: String,
    pub kind: Kind,
    /// The task or block title, or the file path.
    pub title: String,
    pub relation: String,
}

/// Whether `s` is a calendar date written `YYYY-MM-DD`.
/// The days of a month, and the weekday of its first day (0 is Monday).
pub fn month_shape(year: i32, month: u32) -> (u32, u32) {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 31,
    };
    // Sakamoto's method gives 0 for Sunday.
    let offsets = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let sunday_first = (y + y / 4 - y / 100 + y / 400 + offsets[(month.clamp(1, 12) - 1) as usize] + 1).rem_euclid(7);
    (days, ((sunday_first + 6) % 7) as u32)
}

pub fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || !s.bytes().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit()) {
        return false;
    }
    let (y, m, d): (u32, u32, u32) = (s[..4].parse().unwrap_or(0), s[5..7].parse().unwrap_or(0), s[8..].parse().unwrap_or(0));
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&d)
}

fn check_title(title: &str) -> Result<&str> {
    let title = title.trim();
    if title.is_empty() { Err(StoreError::Invalid("Enter a title".to_string())) } else { Ok(title) }
}

fn one_of(value: &str, allowed: &[(&str, &str)]) -> Result<()> {
    if allowed.iter().any(|(id, _)| *id == value) { Ok(()) } else { Err(StoreError::Invalid(format!("Unknown status {value}"))) }
}

pub struct Store {
    pub(crate) conn: Connection,
}

/// Writes the heights of a world map, or takes them off.
fn write_relief(conn: &Connection, board: &str, relief: Option<&Relief>) -> Result<()> {
    match relief {
        Some(r) => conn.execute("INSERT OR REPLACE INTO board_relief (board_id, heights, metres, show) VALUES (?1, ?2, ?3, ?4)", params![board, r.bytes(), r.metres, r.show])?,
        None => conn.execute("DELETE FROM board_relief WHERE board_id = ?1", params![board])?,
    };
    Ok(())
}

impl Store {
    /// The database path for `root`.
    pub fn path(root: &Root) -> PathBuf {
        root.path().join(DIR).join(FILE)
    }

    /// Opens the database of `root` when it exists; a project without one has no data yet.
    pub fn open(root: &Root) -> Result<Option<Store>> {
        if !Store::path(root).is_file() {
            return Ok(None);
        }
        Store::open_at(root).map(Some)
    }

    /// Opens the database of `root`, creating `.cedarhub/cedarhub.db` when it is missing.
    pub fn create(root: &Root) -> Result<Store> {
        fs::create_dir_all(root.path().join(DIR))?;
        Store::open_at(root)
    }

    /// The folder of the database. A `.cedarhub` that is a link out of the project must not
    /// receive the data.
    pub fn dir(root: &Root) -> Result<PathBuf> {
        let dir = fs::canonicalize(root.path().join(DIR))?;
        if !dir.starts_with(root.path()) {
            return Err(StoreError::Outside(PathBuf::from(DIR)));
        }
        Ok(dir)
    }

    fn open_at(root: &Root) -> Result<Store> {
        Store::init(Connection::open(Store::dir(root)?.join(FILE))?)
    }

    /// Opens the database of `root` for reading only: nothing is created and nothing is
    /// upgraded, so a database of an older CedarHub is refused until the app has opened it.
    pub fn open_read_only(root: &Root) -> Result<Option<Store>> {
        Store::open_as_is(root, false)
    }

    /// As [`Store::open_read_only`], but able to write: for adding proposals. It still never
    /// creates or upgrades the database.
    pub fn open_existing(root: &Root) -> Result<Option<Store>> {
        Store::open_as_is(root, true)
    }

    fn open_as_is(root: &Root, write: bool) -> Result<Option<Store>> {
        if !Store::path(root).is_file() {
            return Ok(None);
        }
        let dir = Store::dir(root)?;
        let flags = if write { rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE } else { rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY };
        let conn = Connection::open_with_flags(dir.join(FILE), flags)?;
        // The app may hold the file while it writes.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match version {
            v if v > SCHEMA_VERSION => Err(StoreError::Newer(v)),
            v if v < SCHEMA_VERSION => Err(StoreError::Invalid("The project database is from an older CedarHub. Open the project in CedarHub once to upgrade it.".to_string())),
            _ => Ok(Some(Store { conn })),
        }
    }

    /// A database in memory, for tests.
    pub fn in_memory() -> Result<Store> {
        Store::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Store> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(StoreError::Newer(version));
        }
        if version < SCHEMA_VERSION {
            // A new file gets the version 1 schema first; then every later change in order.
            // Foreign keys are off while tables are rebuilt, and checked before the commit.
            let base = if version == 0 { SCHEMA } else { "" };
            let changes = MIGRATIONS[(version.max(1) - 1) as usize..].concat();
            conn.pragma_update(None, "foreign_keys", false)?;
            conn.execute_batch(&format!("BEGIN; {base} {changes}"))?;
            let broken = conn.prepare("PRAGMA foreign_key_check")?.exists([])?;
            if broken {
                conn.execute_batch("ROLLBACK;")?;
                return Err(StoreError::Invalid("The project database could not be upgraded: its links are inconsistent".to_string()));
            }
            conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}; COMMIT;"))?;
            conn.pragma_update(None, "foreign_keys", true)?;
        }
        Ok(Store { conn })
    }

    fn new_entity(&self, kind: Kind) -> Result<String> {
        let id = uuid::Uuid::now_v7().to_string();
        self.conn.execute(&format!("INSERT INTO entity (id, kind, created_at, updated_at) VALUES (?1, ?2, {NOW}, {NOW})"), params![id, kind.id()])?;
        Ok(id)
    }

    fn touch(&self, id: &str) -> Result<()> {
        self.conn.execute(&format!("UPDATE entity SET updated_at = {NOW} WHERE id = ?1"), params![id])?;
        Ok(())
    }

    /// Deletes a task, block or file reference with its versions and links.
    pub fn delete(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM entity WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ── Proposals ──────────────────────────────────────────────────────────────────────────

    /// The waiting proposals, oldest first.
    pub fn proposals(&self) -> Result<Vec<Proposal>> {
        let mut q = self.conn.prepare("SELECT id, created_at, source, action, target, base_version, title, body_md, note FROM proposal ORDER BY created_at, id")?;
        let rows = q.query_map([], |r| {
            let action: String = r.get(3)?;
            Ok(Proposal {
                id: r.get(0)?,
                created_at: r.get(1)?,
                source: r.get(2)?,
                action: Action::ALL.into_iter().find(|a| a.id() == action).unwrap_or(Action::NewTask),
                target: r.get(4)?,
                base_version: r.get(5)?,
                title: r.get(6)?,
                body_md: r.get(7)?,
                note: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Stores a proposal to wait for the user. Nothing else in the project changes. An edit
    /// must name an existing block; its current version is recorded as the base.
    pub fn add_proposal(&self, source: &str, action: Action, target: Option<&str>, title: &str, body_md: &str, note: &str) -> Result<String> {
        let title = check_title(title)?;
        if body_md.len() > MAX_PROPOSAL_BYTES || note.len() > MAX_PROPOSAL_BYTES {
            return Err(StoreError::Invalid("The text is too long for a proposal".to_string()));
        }
        let waiting: i64 = self.conn.query_row("SELECT count(*) FROM proposal", [], |r| r.get(0))?;
        if waiting as usize >= MAX_PROPOSALS {
            return Err(StoreError::Invalid(format!("{MAX_PROPOSALS} proposals are waiting already; the user has to apply or reject some first")));
        }
        let (target, base) = match action {
            Action::EditBlock => {
                let id = target.ok_or_else(|| StoreError::Invalid("An edit needs the id of a block".to_string()))?;
                let version = self.conn.query_row("SELECT version FROM block WHERE id = ?1", params![id], |r| r.get::<_, i64>(0)).optional()?;
                (Some(id), Some(version.ok_or_else(|| StoreError::Invalid(format!("No design block has the id {id}")))?))
            }
            _ => (None, None),
        };
        let id = uuid::Uuid::now_v7().to_string();
        let source: String = source.chars().filter(|c| !c.is_control()).take(80).collect();
        self.conn.execute(
            &format!("INSERT INTO proposal (id, created_at, source, action, target, base_version, title, body_md, note) VALUES (?1, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"),
            params![id, source.trim(), action.id(), target, base, title, body_md, note.trim()],
        )?;
        Ok(id)
    }

    /// Removes a proposal without doing what it asks.
    pub fn reject_proposal(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM proposal WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Does what the proposal asks and removes it. Returns the kind and id of the record that
    /// was made or changed. A block edit becomes a new version; the earlier ones stay.
    pub fn apply_proposal(&self, id: &str) -> Result<(Kind, String)> {
        let proposal = self.proposals()?.into_iter().find(|p| p.id == id).ok_or_else(|| StoreError::Invalid("The proposal is gone".to_string()))?;
        let done = match proposal.action {
            Action::NewTask => {
                let task = self.add_task(&proposal.title)?;
                if !proposal.body_md.is_empty() {
                    let mut t = self.tasks()?.into_iter().find(|t| t.id == task).ok_or_else(|| StoreError::Invalid("The new task is gone".to_string()))?;
                    t.notes_md = proposal.body_md.clone();
                    self.save_task(&t)?;
                }
                (Kind::Task, task)
            }
            Action::NewBlock | Action::EditBlock => {
                let block = match (&proposal.action, &proposal.target) {
                    (Action::EditBlock, Some(target)) => target.clone(),
                    (Action::EditBlock, None) => return Err(StoreError::Invalid("The block of this proposal is gone".to_string())),
                    _ => self.add_block(&proposal.title)?,
                };
                let mut b = self.blocks()?.into_iter().find(|b| b.id == block).ok_or_else(|| StoreError::Invalid("The block of this proposal is gone".to_string()))?;
                b.title = proposal.title.clone();
                b.body_md = proposal.body_md.clone();
                self.save_block(&b)?;
                (Kind::Block, block)
            }
        };
        self.reject_proposal(id)?;
        Ok(done)
    }

    // ── Tasks ──────────────────────────────────────────────────────────────────────────────

    /// All tasks: open ones first, then by priority and creation.
    pub fn tasks(&self) -> Result<Vec<Task>> {
        let mut q = self.conn.prepare(
            "SELECT t.id, t.title, t.status, t.notes_md, t.priority, t.due_date, e.created_at, t.done_at,
                    (SELECT group_concat(name, char(31)) FROM (SELECT g.name FROM task_tag x JOIN tag g ON g.name = x.tag WHERE x.task_id = t.id ORDER BY lower(g.name))),
                    t.parent_id, coalesce(t.number, 0), t.milestone, t.goal_id, t.blocked
             FROM task t JOIN entity e ON e.id = t.id
             ORDER BY t.status = 'done', t.priority DESC, e.created_at, t.id",
        )?;
        let rows = q.query_map([], |r| {
            let tags: Option<String> = r.get(8)?;
            Ok(Task {
                id: r.get(0)?,
                title: r.get(1)?,
                status: r.get(2)?,
                notes_md: r.get(3)?,
                priority: r.get(4)?,
                due_date: r.get(5)?,
                created_at: r.get(6)?,
                done_at: r.get(7)?,
                tags: tags.map(|t| t.split('\u{1f}').map(str::to_string).collect()).unwrap_or_default(),
                parent: r.get(9)?,
                number: r.get(10)?,
                milestone: r.get::<_, i64>(11)? != 0,
                goal: r.get(12)?,
                blocked: r.get(13)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The date `days` days from `date`, `YYYY-MM-DD`.
    pub fn date_from(&self, date: &str, days: i64) -> Result<String> {
        Ok(self.conn.query_row("SELECT coalesce(date(?1, ?2), '')", params![date, format!("{days:+} days")], |r| r.get(0))?)
    }

    /// How many days `b` is after `a`.
    pub fn days_between(&self, a: &str, b: &str) -> Result<i64> {
        Ok(self.conn.query_row("SELECT coalesce(cast(julianday(?2) - julianday(?1) AS INTEGER), 0)", params![a, b], |r| r.get(0))?)
    }

    /// Makes a task a milestone of the timeline, or an ordinary task again.
    pub fn set_milestone(&self, id: &str, on: bool) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute("UPDATE task SET milestone = ?2, goal_id = CASE WHEN ?2 THEN NULL ELSE goal_id END WHERE id = ?1", params![id, on as i64])?;
        if !on {
            // Nothing belongs to a task that is no milestone any more.
            self.conn.execute("UPDATE task SET goal_id = NULL WHERE goal_id = ?1", params![id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Puts a task under a milestone, or under none. A milestone belongs to no other one.
    pub fn set_goal(&self, id: &str, goal: Option<&str>) -> Result<()> {
        if let Some(goal) = goal {
            let fits: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM task WHERE id = ?1 AND milestone = 1) AND EXISTS (SELECT 1 FROM task WHERE id = ?2 AND milestone = 0)", params![goal, id], |r| r.get(0))?;
            if !fits {
                return Err(StoreError::Invalid("Only an ordinary task can belong to a milestone".to_string()));
            }
        }
        self.conn.execute("UPDATE task SET goal_id = ?2 WHERE id = ?1", params![id, goal])?;
        Ok(())
    }

    /// Says what keeps the task from being done; an empty text says nothing does.
    pub fn set_blocked(&self, id: &str, why: &str) -> Result<()> {
        let why: String = why.trim().chars().take(MAX_BLOCKED).collect();
        self.conn.execute("UPDATE task SET blocked = ?2 WHERE id = ?1", params![id, why])?;
        Ok(())
    }

    /// Today's date where the user is, `YYYY-MM-DD`, for telling overdue tasks.
    pub fn today(&self) -> Result<String> {
        Ok(self.conn.query_row("SELECT date('now', 'localtime')", [], |r| r.get(0))?)
    }

    /// The local date of a stored UTC time, `YYYY-MM-DD`.
    pub fn local_date(&self, stamp: &str) -> Result<String> {
        Ok(self.conn.query_row("SELECT coalesce(date(?1, 'localtime'), '')", [stamp], |r| r.get(0))?)
    }

    /// The local date `days` days from today, `YYYY-MM-DD`.
    pub fn date_after(&self, days: i64) -> Result<String> {
        Ok(self.conn.query_row("SELECT date('now', 'localtime', ?1)", [format!("{days:+} days")], |r| r.get(0))?)
    }

    /// All tags in use, by name, with the number of tasks that carry each.
    pub fn tags(&self) -> Result<Vec<Tag>> {
        let mut q = self.conn.prepare("SELECT g.name, g.color, count(x.task_id) FROM tag g LEFT JOIN task_tag x ON x.tag = g.name GROUP BY g.name ORDER BY lower(g.name)")?;
        let rows = q.query_map([], |r| Ok(Tag { name: r.get(0)?, color: r.get(1)?, tasks: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Puts the tag on the task. A new tag gets the next colour.
    pub fn tag_task(&self, task: &str, name: &str) -> Result<()> {
        let name = name.trim().trim_start_matches('#').trim();
        if name.is_empty() || name.chars().count() > MAX_TAG_CHARS || name.chars().any(|c| c.is_control() || c == ',') {
            return Err(StoreError::Invalid(format!("A tag is 1 to {MAX_TAG_CHARS} characters, without commas")));
        }
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute("INSERT OR IGNORE INTO tag (name, color) VALUES (?1, (SELECT count(*) FROM tag) % ?2)", params![name, TAG_COLORS])?;
        self.conn.execute("INSERT OR IGNORE INTO task_tag (task_id, tag) VALUES (?1, (SELECT name FROM tag WHERE name = ?2))", params![task, name])?;
        self.touch(task)?;
        tx.commit()?;
        Ok(())
    }

    /// Takes the tag off the task. A tag no task carries is forgotten.
    pub fn untag_task(&self, task: &str, name: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute("DELETE FROM task_tag WHERE task_id = ?1 AND tag = ?2", params![task, name])?;
        self.conn.execute("DELETE FROM tag WHERE name = ?1 AND NOT EXISTS (SELECT 1 FROM task_tag WHERE tag = ?1)", params![name])?;
        self.touch(task)?;
        tx.commit()?;
        Ok(())
    }

    /// Gives the tag the next of the [`TAG_COLORS`] colours.
    pub fn cycle_tag_color(&self, name: &str) -> Result<()> {
        self.conn.execute("UPDATE tag SET color = (color + 1) % ?2 WHERE name = ?1", params![name, TAG_COLORS])?;
        Ok(())
    }

    /// Renames a task tag everywhere. A name another tag has joins the two under that tag.
    pub fn rename_tag(&self, old: &str, new: &str) -> Result<()> {
        let new = new.trim().trim_start_matches('#').trim();
        if new.is_empty() || new.chars().count() > MAX_TAG_CHARS || new.chars().any(|c| c.is_control() || c == ',') {
            return Err(StoreError::Invalid(format!("A tag is 1 to {MAX_TAG_CHARS} characters, without commas")));
        }
        let tx = self.conn.unchecked_transaction()?;
        if new.to_lowercase() == old.to_lowercase() {
            // Only the spelling changes.
            self.conn.execute("UPDATE tag SET name = ?2 WHERE name = ?1", params![old, new])?;
        } else if let Some(other) = self.conn.query_row("SELECT name FROM tag WHERE name = ?1", params![new], |r| r.get::<_, String>(0)).optional()? {
            self.conn.execute("INSERT OR IGNORE INTO task_tag (task_id, tag) SELECT task_id, ?2 FROM task_tag WHERE tag = ?1", params![old, other])?;
            self.conn.execute("DELETE FROM tag WHERE name = ?1", params![old])?;
        } else {
            self.conn.execute("UPDATE tag SET name = ?2 WHERE name = ?1", params![old, new])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Takes a task tag off every task and forgets it.
    pub fn delete_tag(&self, name: &str) -> Result<()> {
        self.conn.execute("DELETE FROM tag WHERE name = ?1", params![name])?;
        Ok(())
    }

    /// Renames a file tag on every file. A name another tag has joins the two.
    pub fn rename_file_tag(&self, old: &str, new: &str) -> Result<()> {
        let new = new.trim().trim_start_matches('#').trim();
        if new.is_empty() || new.chars().count() > MAX_TAG_CHARS || new.chars().any(|c| c.is_control() || c == ',' || c.is_whitespace()) {
            return Err(StoreError::Invalid(format!("A file tag is 1 to {MAX_TAG_CHARS} characters, without commas and spaces")));
        }
        let tx = self.conn.unchecked_transaction()?;
        if new.to_lowercase() == old.to_lowercase() {
            self.conn.execute("UPDATE file_tag SET tag = ?2 WHERE tag = ?1", params![old, new])?;
        } else {
            // The other tag keeps its spelling.
            let known: Option<String> = self.conn.query_row("SELECT tag FROM file_tag WHERE tag = ?1 LIMIT 1", params![new], |r| r.get(0)).optional()?;
            self.conn.execute("UPDATE OR IGNORE file_tag SET tag = ?2 WHERE tag = ?1", params![old, known.as_deref().unwrap_or(new)])?;
            // What is left carried both tags already.
            self.conn.execute("DELETE FROM file_tag WHERE tag = ?1", params![old])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Takes a file tag off every file.
    pub fn delete_file_tag(&self, name: &str) -> Result<()> {
        self.conn.execute("DELETE FROM file_tag WHERE tag = ?1", params![name])?;
        Ok(())
    }

    pub fn add_task(&self, title: &str) -> Result<String> {
        let title = check_title(title)?;
        let tx = self.conn.unchecked_transaction()?;
        let id = self.new_entity(Kind::Task)?;
        self.conn.execute("INSERT INTO task (id, title, number) VALUES (?1, ?2, (SELECT coalesce(max(number), 0) + 1 FROM task))", params![id, title])?;
        tx.commit()?;
        Ok(id)
    }

    /// Adds a task under the task `parent`. Only one level: a task that stands under another
    /// takes none under itself.
    pub fn add_subtask(&self, parent: &str, title: &str) -> Result<String> {
        let title = check_title(title)?;
        let above: Option<Option<String>> = self.conn.query_row("SELECT parent_id FROM task WHERE id = ?1", params![parent], |r| r.get(0)).optional()?;
        match above {
            None => return Err(StoreError::Invalid("The task to add under is gone".to_string())),
            Some(Some(_)) => return Err(StoreError::Invalid("A subtask cannot have subtasks of its own".to_string())),
            Some(None) => {}
        }
        let tx = self.conn.unchecked_transaction()?;
        let id = self.new_entity(Kind::Task)?;
        self.conn.execute("INSERT INTO task (id, title, parent_id, number) VALUES (?1, ?2, ?3, (SELECT coalesce(max(number), 0) + 1 FROM task))", params![id, title, parent])?;
        tx.commit()?;
        Ok(id)
    }

    /// Writes every field of `task`.
    pub fn save_task(&self, task: &Task) -> Result<()> {
        let title = check_title(&task.title)?;
        one_of(&task.status, &TASK_STATUSES)?;
        if !(0..=3).contains(&task.priority) {
            return Err(StoreError::Invalid("Unknown priority".to_string()));
        }
        let due = task.due_date.as_deref().map(str::trim).filter(|d| !d.is_empty());
        if due.is_some_and(|d| !valid_date(d)) {
            return Err(StoreError::Invalid("Write the due date as YYYY-MM-DD".to_string()));
        }
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute(
            &format!("UPDATE task SET title = ?2, status = ?3, notes_md = ?4, priority = ?5, due_date = ?6,
                 done_at = CASE WHEN ?3 = 'done' THEN coalesce(done_at, {NOW}) END WHERE id = ?1"),
            params![task.id, title, task.status, task.notes_md, task.priority, due],
        )?;
        self.touch(&task.id)?;
        tx.commit()?;
        Ok(())
    }

    // ── Design blocks ──────────────────────────────────────────────────────────────────────

    /// All blocks by category (in the order the user gave them), then title.
    pub fn blocks(&self) -> Result<Vec<Block>> {
        let mut q = self.conn.prepare("SELECT id, title, category, status, body_md, version FROM block")?;
        let rows = q.query_map([], |r| {
            Ok(Block { id: r.get(0)?, title: r.get(1)?, category: r.get(2)?, status: r.get(3)?, body_md: r.get(4)?, version: r.get(5)? })
        })?;
        let mut blocks: Vec<Block> = rows.collect::<rusqlite::Result<_>>()?;
        sort_blocks(&mut blocks, BlockSort::Category, false, &[], &self.categories()?);
        Ok(blocks)
    }

    /// The ids of the blocks in the order set by hand. Blocks never moved stand by title.
    pub fn block_ids_by_position(&self) -> Result<Vec<String>> {
        let mut q = self.conn.prepare("SELECT id FROM block ORDER BY position, lower(title), id")?;
        let rows = q.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Writes the order set by hand: `ids` from the first to the last. Blocks not named keep
    /// their place numbers.
    pub fn set_block_positions(&self, ids: &[String]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for (n, id) in ids.iter().enumerate() {
            tx.execute("UPDATE block SET position = ?2 WHERE id = ?1", params![id, n as i64 + 1])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// What was set for the categories of blocks: place, importance, colour.
    pub fn categories(&self) -> Result<Vec<Category>> {
        let mut q = self.conn.prepare("SELECT name, position, level, color FROM block_category ORDER BY position, name")?;
        let rows = q.query_map([], |r| Ok(Category { name: r.get(0)?, position: r.get(1)?, level: r.get(2)?, color: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Writes the order of the categories: `names` from the first to the last. One not named
    /// keeps the number it has.
    pub fn set_category_order(&self, names: &[String]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for (n, name) in names.iter().enumerate() {
            tx.execute("INSERT INTO block_category (name, position) VALUES (?1, ?2) ON CONFLICT (name) DO UPDATE SET position = excluded.position", params![name.trim().to_lowercase(), n as i64 + 1])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Writes how much a category matters and its colour.
    pub fn set_category_look(&self, name: &str, level: i64, color: i64) -> Result<()> {
        if !LEVELS.iter().any(|(l, _)| *l == level) || !(0..=TAG_COLORS).contains(&color) {
            return Err(StoreError::Invalid("Unknown look of a category".to_string()));
        }
        self.conn.execute("INSERT INTO block_category (name, level, color) VALUES (?1, ?2, ?3) ON CONFLICT (name) DO UPDATE SET level = excluded.level, color = excluded.color", params![name.trim().to_lowercase(), level, color])?;
        Ok(())
    }

    /// The page of a category of blocks (Markdown), empty when none was written.
    pub fn category_page(&self, name: &str) -> Result<String> {
        let page = self.conn.query_row("SELECT body_md FROM category_page WHERE name = ?1", params![name.trim().to_lowercase()], |r| r.get(0)).optional()?;
        Ok(page.unwrap_or_default())
    }

    /// Writes the page of a category of blocks; an empty page is removed.
    pub fn save_category_page(&self, name: &str, body: &str) -> Result<()> {
        let key = name.trim().to_lowercase();
        if body.trim().is_empty() {
            self.conn.execute("DELETE FROM category_page WHERE name = ?1", params![key])?;
        } else {
            self.conn.execute(&format!("INSERT INTO category_page (name, body_md, updated_at) VALUES (?1, ?2, {NOW}) ON CONFLICT (name) DO UPDATE SET body_md = excluded.body_md, updated_at = excluded.updated_at"), params![key, body])?;
        }
        Ok(())
    }

    /// The ids of the blocks from the oldest to the newest: by the time each was made, or
    /// (`edited`) by the time each was last changed. Blocks of one second keep the order they
    /// were made in.
    pub fn block_ids_by_time(&self, edited: bool) -> Result<Vec<String>> {
        let column = if edited { "updated_at" } else { "created_at" };
        let mut q = self.conn.prepare(&format!("SELECT b.id FROM block b JOIN entity e ON e.id = b.id ORDER BY e.{column}, e.rowid"))?;
        let rows = q.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The findings of the project check that were waved off.
    pub fn check_skips(&self) -> Result<Vec<String>> {
        let mut q = self.conn.prepare("SELECT key FROM check_skip")?;
        let rows = q.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn skip_check(&self, key: &str) -> Result<()> {
        self.conn.execute(&format!("INSERT OR REPLACE INTO check_skip (key, at) VALUES (?1, {NOW})"), params![key])?;
        Ok(())
    }

    pub fn clear_check_skips(&self) -> Result<()> {
        self.conn.execute("DELETE FROM check_skip", [])?;
        Ok(())
    }

    /// How many whole days ago each task was changed last.
    pub fn days_untouched(&self) -> Result<Vec<(String, i64)>> {
        let mut q = self.conn.prepare("SELECT id, CAST(julianday('now') - julianday(updated_at) AS INTEGER) FROM entity WHERE kind = 'task'")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_block(&self, title: &str) -> Result<String> {
        let title = check_title(title)?;
        let tx = self.conn.unchecked_transaction()?;
        let id = self.new_entity(Kind::Block)?;
        self.conn.execute("INSERT INTO block (id, title) VALUES (?1, ?2)", params![id, title])?;
        self.conn.execute(&format!("INSERT INTO block_version (block_id, version, title, body_md, created_at) VALUES (?1, 1, ?2, '', {NOW})"), params![id, title])?;
        tx.commit()?;
        Ok(id)
    }

    /// Adds a prepared block: a title, a category and a starting body, stored as version 1.
    pub fn add_block_with(&self, title: &str, category: &str, body: &str) -> Result<String> {
        let title = check_title(title)?;
        let tx = self.conn.unchecked_transaction()?;
        let id = self.new_entity(Kind::Block)?;
        self.conn.execute("INSERT INTO block (id, title, category, body_md) VALUES (?1, ?2, ?3, ?4)", params![id, title, category.trim(), body])?;
        self.conn.execute(&format!("INSERT INTO block_version (block_id, version, title, body_md, created_at) VALUES (?1, 1, ?2, ?3, {NOW})"), params![id, title, body])?;
        tx.commit()?;
        Ok(id)
    }

    /// Writes every field of `block` except its version, which grows by one (with a snapshot
    /// in `block_version`) when the title or body changed. Returns the version now stored.
    pub fn save_block(&self, block: &Block) -> Result<i64> {
        let title = check_title(&block.title)?;
        one_of(&block.status, &BLOCK_STATUSES)?;
        let tx = self.conn.unchecked_transaction()?;
        let (old_title, old_body, version): (String, String, i64) =
            self.conn.query_row("SELECT title, body_md, version FROM block WHERE id = ?1", params![block.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let version = if old_title != title || old_body != block.body_md { version + 1 } else { version };
        self.conn.execute(
            "UPDATE block SET title = ?2, category = ?3, status = ?4, body_md = ?5, version = ?6 WHERE id = ?1",
            params![block.id, title, block.category.trim(), block.status, block.body_md, version],
        )?;
        self.conn.execute(
            &format!("INSERT OR IGNORE INTO block_version (block_id, version, title, body_md, created_at) VALUES (?1, ?2, ?3, ?4, {NOW})"),
            params![block.id, version, title, block.body_md],
        )?;
        self.touch(&block.id)?;
        tx.commit()?;
        Ok(version)
    }

    /// How many versions of the block are stored.
    pub fn block_versions(&self, id: &str) -> Result<i64> {
        Ok(self.conn.query_row("SELECT count(*) FROM block_version WHERE block_id = ?1", params![id], |r| r.get(0))?)
    }

    /// The stored versions of the block, newest first.
    pub fn block_history(&self, id: &str) -> Result<Vec<BlockVersion>> {
        let mut q = self.conn.prepare("SELECT version, title, body_md, created_at FROM block_version WHERE block_id = ?1 ORDER BY version DESC")?;
        let rows = q.query_map(params![id], |r| Ok(BlockVersion { version: r.get(0)?, title: r.get(1)?, body_md: r.get(2)?, created_at: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ── Design documents ───────────────────────────────────────────────────────────────────

    /// All documents by title.
    pub fn documents(&self) -> Result<Vec<Document>> {
        let mut q = self.conn.prepare(
            "SELECT d.id, d.title, count(s.block_id), coalesce(max(s.block_version < b.version), 0), d.exported_path, d.exported_hash
             FROM document d LEFT JOIN document_section s ON s.document_id = d.id LEFT JOIN block b ON b.id = s.block_id
             GROUP BY d.id, d.title ORDER BY lower(d.title), d.id",
        )?;
        let rows = q.query_map([], |r| Ok(Document { id: r.get(0)?, title: r.get(1)?, sections: r.get(2)?, stale: r.get(3)?, exported: r.get::<_, Option<String>>(4)?.zip(r.get::<_, Option<String>>(5)?) }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Remembers what the document was last exported as.
    pub fn set_exported(&self, id: &str, path: &str, hash: &str) -> Result<()> {
        let path = crate::workspace::slashed(Path::new(path));
        self.conn.execute(&format!("UPDATE document SET exported_path = ?2, exported_hash = ?3, exported_at = {NOW} WHERE id = ?1"), params![id, path, hash])?;
        Ok(())
    }

    pub fn add_document(&self, title: &str) -> Result<String> {
        let title = check_title(title)?;
        let tx = self.conn.unchecked_transaction()?;
        let id = self.new_entity(Kind::Document)?;
        self.conn.execute(&format!("INSERT INTO document (id, title, created_at, updated_at) VALUES (?1, ?2, {NOW}, {NOW})"), params![id, title])?;
        tx.commit()?;
        Ok(id)
    }

    pub fn rename_document(&self, id: &str, title: &str) -> Result<()> {
        let title = check_title(title)?;
        self.conn.execute(&format!("UPDATE document SET title = ?2, updated_at = {NOW} WHERE id = ?1"), params![id, title])?;
        Ok(())
    }

    /// Deletes the document and its list of sections; the blocks stay.
    pub fn delete_document(&self, id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute("DELETE FROM document WHERE id = ?1", params![id])?;
        self.conn.execute("DELETE FROM entity WHERE id = ?1 AND kind = 'document'", params![id])?;
        tx.commit()?;
        Ok(())
    }

    /// The sections of the document in order, each with the block text at its version.
    pub fn sections(&self, document: &str) -> Result<Vec<Section>> {
        let mut q = self.conn.prepare(
            "SELECT s.block_id, s.block_version, b.version, v.title, v.body_md
             FROM document_section s JOIN block b ON b.id = s.block_id
             JOIN block_version v ON v.block_id = s.block_id AND v.version = s.block_version
             WHERE s.document_id = ?1 ORDER BY s.position",
        )?;
        let rows = q.query_map(params![document], |r| Ok(Section { block_id: r.get(0)?, version: r.get(1)?, latest: r.get(2)?, title: r.get(3)?, body_md: r.get(4)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Replaces the section list of the document with `(block, version)` in this order.
    fn set_sections(&self, document: &str, sections: &[(String, i64)]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute("DELETE FROM document_section WHERE document_id = ?1", params![document])?;
        for (position, (block, version)) in sections.iter().enumerate() {
            self.conn.execute(
                "INSERT INTO document_section (document_id, position, block_id, block_version) VALUES (?1, ?2, ?3, ?4)",
                params![document, position as i64, block, version],
            )?;
        }
        self.conn.execute(&format!("UPDATE document SET updated_at = {NOW} WHERE id = ?1"), params![document])?;
        tx.commit()?;
        Ok(())
    }

    /// Changes the section list of the document: `change` gets `(block, used version, newest
    /// version)` for each section in order.
    fn edit_sections(&self, document: &str, change: impl FnOnce(&mut Vec<(String, i64, i64)>)) -> Result<()> {
        let mut list: Vec<_> = self.sections(document)?.into_iter().map(|s| (s.block_id, s.version, s.latest)).collect();
        change(&mut list);
        self.set_sections(document, &list.into_iter().map(|(block, version, _)| (block, version)).collect::<Vec<_>>())
    }

    /// Appends the block at its newest version as the last section.
    pub fn add_section(&self, document: &str, block: &str) -> Result<()> {
        let version: i64 = self.conn.query_row("SELECT version FROM block WHERE id = ?1", params![block], |r| r.get(0))?;
        self.edit_sections(document, |list| list.push((block.to_string(), version, version)))
    }

    pub fn remove_section(&self, document: &str, index: usize) -> Result<()> {
        self.edit_sections(document, |list| {
            if index < list.len() {
                list.remove(index);
            }
        })
    }

    /// Moves the section at `index` one place up (`delta` -1) or down (+1).
    pub fn move_section(&self, document: &str, index: usize, delta: i32) -> Result<()> {
        self.edit_sections(document, |list| {
            let to = index as i64 + delta as i64;
            if index < list.len() && (0..list.len() as i64).contains(&to) {
                list.swap(index, to as usize);
            }
        })
    }

    /// Takes the newest block version into the section at `index`, or into all with `None`.
    pub fn update_sections(&self, document: &str, index: Option<usize>) -> Result<()> {
        self.edit_sections(document, |list| {
            for (i, section) in list.iter_mut().enumerate() {
                if index.is_none_or(|only| only == i) {
                    section.1 = section.2;
                }
            }
        })
    }

    // ── Files and links ────────────────────────────────────────────────────────────────────

    /// The id of the reference to the project file `rel`, created when there is none.
    pub fn file_ref(&self, rel: &Path) -> Result<String> {
        let path = crate::workspace::slashed(rel);
        if let Some(id) = self.known_file(rel)? {
            return Ok(id);
        }
        let tx = self.conn.unchecked_transaction()?;
        let id = self.new_entity(Kind::File)?;
        self.conn.execute("INSERT INTO file_ref (id, rel_path) VALUES (?1, ?2)", params![id, path])?;
        tx.commit()?;
        Ok(id)
    }

    /// The id of a project file something is linked to, when it has one. Only reads.
    pub fn known_file(&self, rel: &Path) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT id FROM file_ref WHERE rel_path = ?1", params![crate::workspace::slashed(rel)], |r| r.get(0)).optional()?)
    }

    /// The project path a file reference points to.
    pub fn file_path(&self, id: &str) -> Result<Option<PathBuf>> {
        Ok(self.conn.query_row("SELECT rel_path FROM file_ref WHERE id = ?1", params![id], |r| r.get::<_, String>(0)).optional()?.map(PathBuf::from))
    }

    /// The tags of the project file `rel`, by name.
    pub fn file_tags(&self, rel: &Path) -> Result<Vec<String>> {
        let mut q = self.conn.prepare("SELECT tag FROM file_tag WHERE rel_path = ?1 ORDER BY lower(tag)")?;
        let rows = q.query_map(params![crate::workspace::slashed(rel)], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Puts the tag on the file. The same rules as for a task's tag; a tag is spelled the way
    /// it was first written.
    pub fn tag_file(&self, rel: &Path, name: &str) -> Result<()> {
        let name = name.trim().trim_start_matches('#').trim();
        if name.is_empty() || name.chars().count() > MAX_TAG_CHARS || name.chars().any(|c| c.is_control() || c == ',' || c.is_whitespace()) {
            return Err(StoreError::Invalid(format!("A file tag is 1 to {MAX_TAG_CHARS} characters, without commas and spaces")));
        }
        let known: Option<String> = self.conn.query_row("SELECT tag FROM file_tag WHERE tag = ?1 LIMIT 1", params![name], |r| r.get(0)).optional()?;
        self.conn.execute("INSERT OR IGNORE INTO file_tag (rel_path, tag) VALUES (?1, ?2)", params![crate::workspace::slashed(rel), known.as_deref().unwrap_or(name)])?;
        Ok(())
    }

    /// Takes the tag off the file.
    pub fn untag_file(&self, rel: &Path, name: &str) -> Result<()> {
        self.conn.execute("DELETE FROM file_tag WHERE rel_path = ?1 AND tag = ?2", params![crate::workspace::slashed(rel), name])?;
        Ok(())
    }

    /// Every file tag in use with the number of files that carry it, by name.
    pub fn file_tag_counts(&self) -> Result<Vec<(String, i64)>> {
        let mut q = self.conn.prepare("SELECT min(tag), count(*) FROM file_tag GROUP BY lower(tag) ORDER BY lower(tag)")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every tagged file with its tags: (path, tag) pairs.
    pub fn tagged_files(&self) -> Result<Vec<(PathBuf, String)>> {
        let mut q = self.conn.prepare("SELECT rel_path, tag FROM file_tag ORDER BY rel_path")?;
        let rows = q.query_map([], |r| Ok((PathBuf::from(r.get::<_, String>(0)?), r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Forgets the tags, stars, description and comments of the deleted file or folder `rel`.
    pub fn forget_path(&self, rel: &Path) -> Result<()> {
        let path = crate::workspace::slashed(rel);
        for table in ["file_tag", "file_meta", "file_comment"] {
            self.conn.execute(&format!("DELETE FROM {table} WHERE rel_path = ?1 OR substr(rel_path, 1, length(?1) + 1) = ?1 || '/'"), params![path])?;
        }
        Ok(())
    }

    /// The stars, the description and the generation record of the file `rel`; empty when
    /// nothing was stored.
    pub fn file_meta(&self, rel: &Path) -> Result<FileMeta> {
        let found = self.conn.query_row("SELECT rating, description, prompt, settings, parent FROM file_meta WHERE rel_path = ?1", params![crate::workspace::slashed(rel)],
            |r| Ok(FileMeta { rating: r.get(0)?, description: r.get(1)?, prompt: r.get(2)?, settings: r.get(3)?, parent: r.get(4)? })).optional()?;
        Ok(found.unwrap_or_default())
    }

    fn meta_row(&self, rel: &Path) -> Result<String> {
        let path = crate::workspace::slashed(rel);
        self.conn.execute("INSERT OR IGNORE INTO file_meta (rel_path) VALUES (?1)", params![path])?;
        Ok(path)
    }

    /// Gives the file 0 to [`MAX_STARS`] stars.
    pub fn set_file_rating(&self, rel: &Path, stars: i64) -> Result<()> {
        if !(0..=MAX_STARS).contains(&stars) {
            return Err(StoreError::Invalid(format!("A file has 0 to {MAX_STARS} stars")));
        }
        let path = self.meta_row(rel)?;
        self.conn.execute("UPDATE file_meta SET rating = ?2 WHERE rel_path = ?1", params![path, stars])?;
        Ok(())
    }

    pub fn set_file_description(&self, rel: &Path, text: &str) -> Result<()> {
        if text.chars().count() > MAX_FILE_TEXT {
            return Err(StoreError::Invalid(format!("A description is up to {MAX_FILE_TEXT} characters")));
        }
        let path = self.meta_row(rel)?;
        self.conn.execute("UPDATE file_meta SET description = ?2 WHERE rel_path = ?1", params![path, text.trim()])?;
        Ok(())
    }

    /// Records what a generated file was made from: the prompt as it went, the settings, and
    /// for a variation the file it started from (`parent`, else empty).
    pub fn set_file_generation(&self, rel: &Path, prompt: &str, settings: &str, parent: &str) -> Result<()> {
        let path = self.meta_row(rel)?;
        self.conn.execute("UPDATE file_meta SET prompt = ?2, settings = ?3, parent = ?4 WHERE rel_path = ?1", params![path, prompt, settings, parent])?;
        Ok(())
    }

    /// The generated files made from the file `rel`, by path.
    pub fn file_children(&self, rel: &Path) -> Result<Vec<String>> {
        let mut q = self.conn.prepare("SELECT rel_path FROM file_meta WHERE parent = ?1 ORDER BY rel_path")?;
        let rows = q.query_map(params![crate::workspace::slashed(rel)], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ── Boards ──────────────────────────────────────────────────────────────────────────

    /// The boards of one kind, oldest first.
    pub fn boards(&self, kind: &str) -> Result<Vec<Board>> {
        let mut q = self.conn.prepare("SELECT b.id, b.title, (SELECT count(*) FROM board_item i WHERE i.board_id = b.id) FROM board b WHERE b.kind = ?1 ORDER BY b.created_at, b.id")?;
        let rows = q.query_map(params![kind], |r| Ok(Board { id: r.get(0)?, title: r.get(1)?, items: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_board(&self, kind: &str, title: &str) -> Result<String> {
        let title = check_title(title)?;
        let id = uuid::Uuid::now_v7().to_string();
        self.conn.execute(&format!("INSERT INTO board (id, kind, title, created_at) VALUES (?1, ?2, ?3, {NOW})"), params![id, kind, title])?;
        Ok(id)
    }

    pub fn rename_board(&self, id: &str, title: &str) -> Result<()> {
        let title = check_title(title)?;
        self.conn.execute("UPDATE board SET title = ?2 WHERE id = ?1", params![id, title])?;
        Ok(())
    }

    /// Deletes a board with everything on it. The files and blocks it showed stay.
    pub fn delete_board(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM board WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn board_items(&self, board: &str) -> Result<Vec<BoardItem>> {
        let mut q = self.conn.prepare("SELECT id, kind, target, body, x, y, w, h, color, text_size, align, look, ink, locked, level, mark, tall FROM board_item WHERE board_id = ?1 ORDER BY id")?;
        let rows = q.query_map(params![board], |r| Ok(BoardItem { id: r.get(0)?, kind: r.get(1)?, target: r.get(2)?, body: r.get(3)?, x: r.get(4)?, y: r.get(5)?, w: r.get(6)?, h: r.get(7)?, color: r.get(8)?, text_size: r.get(9)?, align: r.get(10)?, look: r.get(11)?, ink: r.get(12)?, locked: r.get(13)?, level: r.get(14)?, mark: r.get(15)?, tall: r.get(16)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Puts a picture (`image`, target a file path), a note (`note`, body its text) or a block
    /// (`block`, target its id) on a board.
    pub fn add_board_item(&self, board: &str, kind: &str, target: &str, body: &str, x: f64, y: f64) -> Result<i64> {
        one_of(kind, &[("image", ""), ("note", ""), ("text", ""), ("shape", ""), ("container", ""), ("block", ""), ("forest", ""), ("waterfall", ""), ("lake", ""), ("hills", ""), ("mountains", ""), ("save", ""), ("resource", ""), ("npc", "")])?;
        if body.chars().count() > MAX_BOARD_NOTE {
            return Err(StoreError::Invalid(format!("A note is up to {MAX_BOARD_NOTE} characters")));
        }
        let count: i64 = self.conn.query_row("SELECT count(*) FROM board_item WHERE board_id = ?1", params![board], |r| r.get(0))?;
        if count >= MAX_BOARD_ITEMS {
            return Err(StoreError::Invalid(format!("A board holds up to {MAX_BOARD_ITEMS} things")));
        }
        self.conn.execute("INSERT INTO board_item (board_id, kind, target, body, x, y) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![board, kind, target, body.trim(), x, y])?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Writes the place, size, colour and text of things on a board, all or none.
    pub fn save_board_items(&self, items: &[BoardItem]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for i in items {
            let body: String = i.body.chars().take(MAX_BOARD_TEXT).collect();
            tx.execute("UPDATE board_item SET x = ?2, y = ?3, w = ?4, h = ?5, color = ?6, body = ?7, text_size = ?8, align = ?9, look = ?10, ink = ?11, locked = ?12, level = ?13, mark = ?14, tall = ?15 WHERE id = ?1", params![i.id, i.x, i.y, i.w, i.h, i.color, body, i.text_size, i.align, i.look, i.ink, i.locked, i.level, i.mark, i.tall])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Lets a mark of a map stand for another block (or for none), under the name `body`.
    pub fn set_board_target(&self, id: i64, target: &str, body: &str) -> Result<()> {
        let body: String = body.chars().take(MAX_BOARD_TEXT).collect();
        self.conn.execute("UPDATE board_item SET target = ?2, body = ?3 WHERE id = ?1", params![id, target, body])?;
        Ok(())
    }

    /// Where blocks stand on boards and maps, by the name of the board.
    pub fn block_uses(&self) -> Result<Vec<crate::resources::Use>> {
        let mut q = self.conn.prepare("SELECT i.target, b.id, b.kind, b.title, count(*), min(i.id) FROM board_item i JOIN board b ON b.id = i.board_id WHERE i.kind IN ('block', 'resource', 'npc') AND i.target <> '' GROUP BY i.target, b.id ORDER BY b.title, b.id")?;
        let rows = q.query_map([], |r| Ok(crate::resources::Use { block: r.get(0)?, board: r.get(1)?, kind: r.get(2)?, title: r.get(3)?, count: r.get(4)?, item: r.get(5)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Puts a board back to what it held before: exactly these things, lines and paths, under
    /// the ids they had.
    pub fn restore_board(&self, board: &str, items: &[BoardItem], lines: &[BoardLine], edges: &[BoardEdge], relief: Option<&Relief>) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        write_relief(&tx, board, relief)?;
        // The lines and paths of the things go with them.
        tx.execute("DELETE FROM board_line WHERE board_id = ?1", params![board])?;
        tx.execute("DELETE FROM board_item WHERE board_id = ?1", params![board])?;
        for i in items {
            tx.execute("INSERT INTO board_item (id, board_id, kind, target, body, x, y, w, h, color, text_size, align, look, ink, locked, level, mark, tall) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)", params![i.id, board, i.kind, i.target, i.body, i.x, i.y, i.w, i.h, i.color, i.text_size, i.align, i.look, i.ink, i.locked, i.level, i.mark, i.tall])?;
        }
        for l in lines {
            tx.execute("INSERT INTO board_line (id, board_id, kind, points, color, width, a, b) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)", params![l.id, board, l.kind, points_text(&l.points), l.color, l.width, l.a, l.b])?;
        }
        for e in edges {
            tx.execute("INSERT INTO board_edge (a, b, name, way, look) VALUES (?1, ?2, ?3, ?4, ?5)", params![e.a, e.b, e.name, e.way, e.look])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The heights of a world map, when it has any.
    pub fn board_relief(&self, board: &str) -> Result<Option<Relief>> {
        let row = self.conn.query_row("SELECT heights, metres, show FROM board_relief WHERE board_id = ?1", params![board], |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get(1)?, r.get(2)?))).optional()?;
        Ok(row.and_then(|(heights, metres, show)| Relief::from_bytes(&heights, metres, show)))
    }

    pub fn save_board_relief(&self, board: &str, relief: Option<&Relief>) -> Result<()> {
        write_relief(&self.conn, board, relief)
    }

    /// What is drawn on a board, oldest first.
    pub fn board_lines(&self, board: &str) -> Result<Vec<BoardLine>> {
        let mut q = self.conn.prepare("SELECT id, kind, points, color, width, a, b FROM board_line WHERE board_id = ?1 ORDER BY id")?;
        let rows = q.query_map(params![board], |r| {
            let points: String = r.get(2)?;
            let points = points.split(' ').filter_map(|p| p.split_once(',')).filter_map(|(x, y)| Some([x.parse().ok()?, y.parse().ok()?])).collect();
            Ok(BoardLine { id: r.get(0)?, kind: r.get(1)?, points, color: r.get(3)?, width: r.get(4)?, a: r.get(5)?, b: r.get(6)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Keeps a stroke, line or arrow on a board; its `id` is given here.
    pub fn add_board_line(&self, board: &str, line: &BoardLine) -> Result<i64> {
        if line.points.len() < 2 || line.points.len() > MAX_LINE_POINTS {
            return Err(StoreError::Invalid(format!("A line has 2 to {MAX_LINE_POINTS} points")));
        }
        let count: i64 = self.conn.query_row("SELECT count(*) FROM board_line WHERE board_id = ?1", params![board], |r| r.get(0))?;
        if count >= MAX_BOARD_LINES {
            return Err(StoreError::Invalid(format!("A board holds up to {MAX_BOARD_LINES} strokes and lines")));
        }
        self.conn.execute("INSERT INTO board_line (board_id, kind, points, color, width, a, b) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", params![board, line.kind, points_text(&line.points), line.color, line.width, line.a, line.b])?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn delete_board_line(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM board_line WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn delete_board_item(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM board_item WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// The paths of a board.
    pub fn board_edges(&self, board: &str) -> Result<Vec<BoardEdge>> {
        let mut q = self.conn.prepare("SELECT e.a, e.b, e.name, e.way, e.look FROM board_edge e JOIN board_item i ON i.id = e.a WHERE i.board_id = ?1 ORDER BY e.a, e.b")?;
        let rows = q.query_map(params![board], |r| Ok(BoardEdge { a: r.get(0)?, b: r.get(1)?, name: r.get(2)?, way: r.get(3)?, look: r.get(4)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Writes the name, the direction and the look of a path.
    pub fn save_board_edge(&self, e: &BoardEdge) -> Result<()> {
        let name: String = e.name.trim().chars().take(MAX_PATH_NAME).collect();
        self.conn.execute("UPDATE board_edge SET name = ?3, way = ?4, look = ?5 WHERE a = ?1 AND b = ?2", params![e.a, e.b, name, e.way, e.look])?;
        Ok(())
    }

    /// Draws a line between two items of one board, or removes the one there is. Returns
    /// whether there is a line now.
    pub fn toggle_board_edge(&self, a: i64, b: i64) -> Result<bool> {
        let (a, b) = (a.min(b), a.max(b));
        if a == b {
            return Ok(false);
        }
        if self.conn.execute("DELETE FROM board_edge WHERE a = ?1 AND b = ?2", params![a, b])? > 0 {
            return Ok(false);
        }
        self.conn.execute("INSERT INTO board_edge (a, b) SELECT ?1, ?2 WHERE (SELECT board_id FROM board_item WHERE id = ?1) = (SELECT board_id FROM board_item WHERE id = ?2)", params![a, b])?;
        Ok(self.conn.changes() > 0)
    }

    /// The stars of every rated file.
    pub fn file_ratings(&self) -> Result<Vec<(PathBuf, i64)>> {
        let mut q = self.conn.prepare("SELECT rel_path, rating FROM file_meta WHERE rating > 0")?;
        let rows = q.query_map([], |r| Ok((PathBuf::from(r.get::<_, String>(0)?), r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The comments on the file, oldest first.
    pub fn file_comments(&self, rel: &Path) -> Result<Vec<FileComment>> {
        let mut q = self.conn.prepare("SELECT id, strftime('%Y-%m-%d %H:%M', created_at, 'localtime'), body FROM file_comment WHERE rel_path = ?1 ORDER BY id")?;
        let rows = q.query_map(params![crate::workspace::slashed(rel)], |r| Ok(FileComment { id: r.get(0)?, at: r.get(1)?, body: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_file_comment(&self, rel: &Path, body: &str) -> Result<()> {
        let body = body.trim();
        if body.is_empty() || body.chars().count() > MAX_FILE_TEXT {
            return Err(StoreError::Invalid(format!("A comment is 1 to {MAX_FILE_TEXT} characters")));
        }
        self.conn.execute(&format!("INSERT INTO file_comment (rel_path, created_at, body) VALUES (?1, {NOW}, ?2)"), params![crate::workspace::slashed(rel), body])?;
        Ok(())
    }

    pub fn delete_file_comment(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM file_comment WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Every file of the project the records name by its path.
    fn named_files(&self) -> Result<std::collections::BTreeSet<String>> {
        let mut q = self.conn.prepare("SELECT rel_path FROM file_tag UNION SELECT rel_path FROM file_meta UNION SELECT parent FROM file_meta WHERE parent <> ''
            UNION SELECT rel_path FROM file_comment UNION SELECT rel_path FROM file_ref UNION SELECT target FROM board_item WHERE kind = 'image' AND target <> ''")?;
        let mut files: std::collections::BTreeSet<String> = q.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        for (id, _) in self.pieces()? {
            let Ok(Some(song)) = self.piece(id) else { continue };
            files.extend(song.clips.into_iter().map(|c| c.file).chain(song.states.into_iter().map(|s| s.stinger)).filter(|f| !f.is_empty()));
        }
        Ok(files)
    }

    /// Records of files that went from an old top folder into `PreProduction` outside CedarHub
    /// follow them ([`Root::moved_to`]); says how many files. No file is touched.
    pub fn follow_moved(&self, root: &Root) -> Result<usize> {
        let moved: Vec<(String, PathBuf)> = self.named_files()?.into_iter().filter_map(|old| { let new = root.moved_to(Path::new(&old), false)?; Some((old, new)) }).collect();
        if moved.is_empty() {
            return Ok(0);
        }
        for (old, new) in &moved {
            self.rename_path(Path::new(old), new)?;
        }
        // A record that the new place has too stays under the old path and is not counted.
        let left = self.named_files()?;
        Ok(moved.iter().filter(|(old, _)| !left.contains(old)).count())
    }

    /// Follows a rename of the file or folder `old` to `new`, so references keep pointing at
    /// the same files. A reference already at a new path is left alone.
    pub fn rename_path(&self, old: &Path, new: &Path) -> Result<()> {
        let mut q = self.conn.prepare("SELECT DISTINCT rel_path FROM file_tag")?;
        let tagged: Vec<String> = q.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        for path in tagged {
            if let Ok(rest) = Path::new(&path).strip_prefix(old) {
                let moved = if rest.as_os_str().is_empty() { new.to_path_buf() } else { new.join(rest) };
                self.conn.execute("UPDATE OR IGNORE file_tag SET rel_path = ?2 WHERE rel_path = ?1", params![path, crate::workspace::slashed(&moved)])?;
            }
        }
        for table in ["file_meta", "file_comment"] {
            let mut q = self.conn.prepare(&format!("SELECT DISTINCT rel_path FROM {table}"))?;
            let known: Vec<String> = q.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            for path in known {
                if let Ok(rest) = Path::new(&path).strip_prefix(old) {
                    let moved = if rest.as_os_str().is_empty() { new.to_path_buf() } else { new.join(rest) };
                    self.conn.execute(&format!("UPDATE OR IGNORE {table} SET rel_path = ?2 WHERE rel_path = ?1"), params![path, crate::workspace::slashed(&moved)])?;
                }
            }
        }
        // What names a file by its path follows too: the source of a variation, a picture on a board.
        for (table, column, only) in [("file_meta", "parent", ""), ("board_item", "target", " AND kind = 'image'")] {
            let mut q = self.conn.prepare(&format!("SELECT DISTINCT {column} FROM {table} WHERE {column} <> ''{only}"))?;
            let known: Vec<String> = q.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            for path in known {
                if let Ok(rest) = Path::new(&path).strip_prefix(old) {
                    let moved = if rest.as_os_str().is_empty() { new.to_path_buf() } else { new.join(rest) };
                    self.conn.execute(&format!("UPDATE {table} SET {column} = ?2 WHERE {column} = ?1{only}"), params![path, crate::workspace::slashed(&moved)])?;
                }
            }
        }
        let mut q = self.conn.prepare("SELECT id, rel_path FROM file_ref")?;
        let refs: Vec<(String, String)> = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        for (id, path) in refs {
            if let Ok(rest) = Path::new(&path).strip_prefix(old) {
                let moved = if rest.as_os_str().is_empty() { new.to_path_buf() } else { new.join(rest) };
                self.conn.execute("UPDATE OR IGNORE file_ref SET rel_path = ?2 WHERE id = ?1", params![id, crate::workspace::slashed(&moved)])?;
            }
        }
        self.rename_music(old, new)
    }

    /// Links two entities. Links have no direction for the user: one pair is stored once.
    pub fn link(&self, a: &str, b: &str) -> Result<()> {
        if a == b {
            return Err(StoreError::Invalid("An item cannot link to itself".to_string()));
        }
        let (from, to) = if a < b { (a, b) } else { (b, a) };
        self.conn.execute(&format!("INSERT OR IGNORE INTO link (from_id, to_id, relation, created_at) VALUES (?1, ?2, 'relates', {NOW})"), params![from, to])?;
        Ok(())
    }

    pub fn unlink(&self, a: &str, b: &str) -> Result<()> {
        self.conn.execute("DELETE FROM link WHERE (from_id = ?1 AND to_id = ?2) OR (from_id = ?2 AND to_id = ?1)", params![a, b])?;
        Ok(())
    }

    /// Every link between tasks, blocks, documents and files, as the two titles (a file by its
    /// path), for the link graph.
    pub fn link_titles(&self) -> Result<Vec<(String, String)>> {
        let name = |side: &str| format!("(SELECT coalesce(b.title, t.title, f.rel_path, d.title) FROM entity e LEFT JOIN block b ON b.id = e.id LEFT JOIN task t ON t.id = e.id LEFT JOIN file_ref f ON f.id = e.id LEFT JOIN document d ON d.id = e.id WHERE e.id = l.{side})");
        let mut q = self.conn.prepare(&format!("SELECT {}, {} FROM link l ORDER BY l.created_at, l.from_id, l.to_id", name("from_id"), name("to_id")))?;
        let rows = q.query_map([], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().filter_map(|(a, b)| Some((a?, b?))).collect())
    }

    /// Everything linked to `id`, by kind, then title.
    pub fn linked(&self, id: &str) -> Result<Vec<Linked>> {
        let mut q = self.conn.prepare(
            "SELECT e.id, e.kind, coalesce(b.title, t.title, f.rel_path, d.title) AS name, l.relation
             FROM link l
             JOIN entity e ON e.id = CASE WHEN l.from_id = ?1 THEN l.to_id ELSE l.from_id END
             LEFT JOIN block b ON b.id = e.id LEFT JOIN task t ON t.id = e.id LEFT JOIN file_ref f ON f.id = e.id
             LEFT JOIN document d ON d.id = e.id
             WHERE (l.from_id = ?1 OR l.to_id = ?1) AND e.kind IN ('task', 'block', 'file', 'document')
             ORDER BY e.kind, lower(name), e.id",
        )?;
        let rows = q.query_map(params![id], |r| Ok(Linked { id: r.get(0)?, kind: Kind::parse(&r.get::<_, String>(1)?), title: r.get(2)?, relation: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_keep_block_versions_and_go_stale() {
        let s = Store::in_memory().unwrap();
        let (a, b) = (s.add_block("Controls").unwrap(), s.add_block("Enemies").unwrap());
        let doc = s.add_document("  GDD ").unwrap();
        s.add_section(&doc, &a).unwrap();
        s.add_section(&doc, &b).unwrap();
        s.move_section(&doc, 1, -1).unwrap();
        s.move_section(&doc, 0, -1).unwrap();
        let titles = |s: &Store| s.sections(&doc).unwrap().iter().map(|x| (x.title.clone(), x.version, x.stale())).collect::<Vec<_>>();
        assert_eq!(titles(&s), [("Enemies".to_string(), 1, false), ("Controls".to_string(), 1, false)]);
        assert_eq!(s.documents().unwrap(), [Document { id: doc.clone(), title: "GDD".to_string(), sections: 2, stale: false, exported: None }]);

        // A newer block version leaves the section on the old text, marked stale.
        let mut block = s.blocks().unwrap().into_iter().find(|x| x.id == a).unwrap();
        block.body_md = "WASD".to_string();
        s.save_block(&block).unwrap();
        assert_eq!(titles(&s)[1], ("Controls".to_string(), 1, true));
        assert_eq!(s.sections(&doc).unwrap()[1].body_md, "");
        assert!(s.documents().unwrap()[0].stale);
        s.update_sections(&doc, None).unwrap();
        assert_eq!((titles(&s)[1].clone(), s.sections(&doc).unwrap()[1].body_md.as_str()), (("Controls".to_string(), 2, false), "WASD"));

        s.remove_section(&doc, 0).unwrap();
        assert_eq!(titles(&s).len(), 1);
        // Deleting a block takes its sections with it; deleting a document keeps the blocks.
        s.delete(&a).unwrap();
        assert_eq!(s.documents().unwrap()[0].sections, 0);
        s.delete_document(&doc).unwrap();
        assert!(s.documents().unwrap().is_empty() && s.blocks().unwrap().len() == 1);
    }

    #[test]
    fn proposals_wait_until_applied_or_rejected() {
        let s = Store::in_memory().unwrap();
        let block = s.add_block("Night watch").unwrap();
        let edit = s.add_proposal("probe\n", Action::EditBlock, Some(&block), "Night watch", "Eight hours.", " why ").unwrap();
        let task = s.add_proposal("probe", Action::NewTask, None, "Tune the lamp", "Notes.", "").unwrap();
        let new = s.add_proposal("probe", Action::NewBlock, None, "Fog", "Dusk.", "").unwrap();
        assert!(s.add_proposal("probe", Action::EditBlock, Some("nope"), "x", "y", "").is_err());
        assert!(s.add_proposal("probe", Action::EditBlock, None, "x", "y", "").is_err());
        assert!(s.add_proposal("probe", Action::NewTask, None, " ", "", "").is_err());
        assert!(s.add_proposal("probe", Action::NewBlock, None, "Big", &"x".repeat(MAX_PROPOSAL_BYTES + 1), "").is_err());
        let waiting = s.proposals().unwrap();
        assert_eq!(waiting.len(), 3);
        assert_eq!((waiting[0].source.as_str(), waiting[0].note.as_str(), waiting[0].base_version), ("probe", "why", Some(1)));
        // Nothing has changed yet.
        assert_eq!((s.blocks().unwrap().len(), s.tasks().unwrap().len(), s.blocks().unwrap()[0].version), (1, 0, 1));

        assert_eq!(s.apply_proposal(&edit).unwrap(), (Kind::Block, block.clone()));
        let b = s.blocks().unwrap().into_iter().find(|b| b.id == block).unwrap();
        assert_eq!((b.body_md.as_str(), b.version, s.block_versions(&block).unwrap()), ("Eight hours.", 2, 2));
        let (kind, id) = s.apply_proposal(&task).unwrap();
        assert_eq!((kind, s.tasks().unwrap()[0].id == id, s.tasks().unwrap()[0].notes_md.as_str()), (Kind::Task, true, "Notes."));
        s.reject_proposal(&new).unwrap();
        assert!(s.proposals().unwrap().is_empty() && s.blocks().unwrap().len() == 1);
        assert!(s.apply_proposal(&new).is_err());

        // A proposal for a block goes with the block; the inbox has a limit.
        let gone = s.add_proposal("probe", Action::EditBlock, Some(&block), "t", "b", "").unwrap();
        s.delete(&block).unwrap();
        assert!(s.proposals().unwrap().iter().all(|p| p.id != gone));
        for i in 0..MAX_PROPOSALS {
            s.add_proposal("probe", Action::NewTask, None, &format!("t{i}"), "", "").unwrap();
        }
        assert!(s.add_proposal("probe", Action::NewTask, None, "one more", "", "").is_err());
    }

    #[test]
    fn older_databases_are_upgraded_in_place() {
        // Version 1: tasks, blocks and a link between them.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&format!("{SCHEMA} PRAGMA user_version = 1;")).unwrap();
        conn.execute_batch(
            "INSERT INTO entity (id, kind, created_at, updated_at) VALUES ('t', 'task', '', ''), ('b', 'block', '', '');
             INSERT INTO task (id, title) VALUES ('t', 'Kept');
             INSERT INTO block (id, title) VALUES ('b', 'Block');
             INSERT INTO block_version (block_id, version, title, body_md, created_at) VALUES ('b', 1, 'Block', '', '');
             INSERT INTO link (from_id, to_id, created_at) VALUES ('t', 'b', '');",
        ).unwrap();
        let s = Store::init(conn).unwrap();
        assert_eq!(s.tasks().unwrap()[0].title, "Kept");
        assert_eq!(s.linked("t").unwrap()[0].title, "Block");
        let version: i64 = s.conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert_eq!(s.tasks().unwrap().iter().map(|t| t.number).collect::<Vec<_>>(), [1], "an older task gets a number");
        // The cascade from the rebuilt entity table still works.
        s.delete("b").unwrap();
        assert!(s.blocks().unwrap().is_empty() && s.linked("t").unwrap().is_empty());

        // Version 17: the statuses of blocks are renamed and nothing else of a block changes.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&format!("{SCHEMA} {} PRAGMA user_version = 17;", MIGRATIONS[..16].concat())).unwrap();
        conn.execute_batch(
            "INSERT INTO entity (id, kind, created_at, updated_at) VALUES ('a', 'block', '', ''), ('b', 'block', '', ''), ('c', 'block', '', ''), ('d', 'document', '', '');
             INSERT INTO block (id, title, category, status, body_md, version, position) VALUES ('a', 'A', 'X', 'draft', 'one', 1, 3), ('b', 'B', 'X', 'review', 'two', 2, 1), ('c', 'C', 'X', 'final', 'three', 3, 2);
             INSERT INTO block_version (block_id, version, title, body_md, created_at) VALUES ('c', 3, 'C', 'three', '');
             INSERT INTO document (id, title, created_at, updated_at) VALUES ('d', 'GDD', '', '');
             INSERT INTO document_section (document_id, position, block_id, block_version) VALUES ('d', 1, 'c', 3);
             INSERT INTO link (from_id, to_id, created_at) VALUES ('a', 'c', '');",
        ).unwrap();
        let s = Store::init(conn).unwrap();
        let blocks = s.blocks().unwrap();
        assert_eq!(blocks.iter().map(|b| (b.title.as_str(), b.status.as_str(), b.body_md.as_str(), b.version)).collect::<Vec<_>>(), [("A", "draft", "one", 1), ("B", "review", "two", 2), ("C", "finished", "three", 3)]);
        assert_eq!(s.block_ids_by_position().unwrap(), ["b", "c", "a"]);
        assert!(s.linked("a").unwrap()[0].title == "C" && s.block_versions("c").unwrap() == 1 && s.documents().unwrap()[0].sections == 1);
        s.delete("c").unwrap();
        assert_eq!((s.block_versions("c").unwrap(), s.documents().unwrap()[0].sections), (0, 0), "the cascades still work");

        // Version 2: a document becomes an entity and can be linked.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&format!("{SCHEMA} {} PRAGMA user_version = 2;", MIGRATIONS[0])).unwrap();
        conn.execute_batch("INSERT INTO document (id, title, created_at, updated_at) VALUES ('d', 'GDD', 'then', 'then');").unwrap();
        let s = Store::init(conn).unwrap();
        let review = s.add_task("First look").unwrap();
        s.link(&review, "d").unwrap();
        assert_eq!(s.linked(&review).unwrap()[0], Linked { id: "d".to_string(), kind: Kind::Document, title: "GDD".to_string(), relation: "relates".to_string() });
        s.delete_document("d").unwrap();
        assert!(s.linked(&review).unwrap().is_empty());
    }

    #[test]
    fn tasks_carry_coloured_tags_and_remember_when_they_were_done() {
        let s = Store::in_memory().unwrap();
        let a = s.add_task("Record wind").unwrap();
        let b = s.add_task("Sketch the gate").unwrap();
        s.tag_task(&a, " #Audio ").unwrap();
        s.tag_task(&a, "art").unwrap();
        s.tag_task(&b, "audio").unwrap();
        s.tag_task(&b, "audio").unwrap();
        assert!(s.tag_task(&a, " ").is_err() && s.tag_task(&a, "a,b").is_err() && s.tag_task(&a, &"x".repeat(MAX_TAG_CHARS + 1)).is_err());
        assert_eq!(s.tags().unwrap(), [Tag { name: "art".to_string(), color: 1, tasks: 1 }, Tag { name: "Audio".to_string(), color: 0, tasks: 2 }]);
        let tasks = s.tasks().unwrap();
        assert_eq!((tasks[0].tags.clone(), tasks[1].tags.clone()), (vec!["art".to_string(), "Audio".to_string()], vec!["Audio".to_string()]));
        s.cycle_tag_color("art").unwrap();
        s.untag_task(&a, "audio").unwrap();
        s.untag_task(&b, "Audio").unwrap();
        assert_eq!(s.tags().unwrap(), [Tag { name: "art".to_string(), color: 2, tasks: 1 }]);

        let mut t = s.tasks().unwrap().into_iter().find(|t| t.id == a).unwrap();
        assert!(t.done_at.is_none() && !t.created_at.is_empty());
        // Tasks are numbered in the order they are made, and a number is not given twice.
        assert_eq!(s.tasks().unwrap().iter().map(|t| (t.title.as_str(), t.number, t.milestone)).collect::<Vec<_>>(), [("Record wind", 1, false), ("Sketch the gate", 2, false)]);
        s.set_milestone(&b, true).unwrap();
        assert!(s.tasks().unwrap()[1].milestone);
        assert_eq!((s.date_from("2026-12-30", 3).unwrap(), s.days_between("2026-12-30", "2027-01-02").unwrap()), ("2027-01-02".to_string(), 3));
        t.status = "done".to_string();
        s.save_task(&t).unwrap();
        assert!(s.tasks().unwrap().into_iter().find(|t| t.id == a).unwrap().done_at.is_some());
        t.status = "backlog".to_string();
        s.save_task(&t).unwrap();
        let t = s.tasks().unwrap().into_iter().find(|t| t.id == a).unwrap();
        assert_eq!((t.status.as_str(), t.done_at, t.tags), ("backlog", None, vec!["art".to_string()]));
        s.delete(&a).unwrap();
        assert!(s.tags().unwrap().iter().all(|g| g.tasks == 0));
    }

    #[test]
    fn a_version_7_database_without_the_media_tables_gets_them() {
        // What a build of 2026-12-06 left: version 7 with the tags alone.
        let conn = Connection::open_in_memory().unwrap();
        let tags_only = MIGRATIONS[5].split("-- What the user says").next().unwrap();
        conn.execute_batch(&format!("{SCHEMA} {} {tags_only} PRAGMA user_version = 7;", MIGRATIONS[..5].concat())).unwrap();
        conn.execute("INSERT INTO file_tag (rel_path, tag) VALUES ('art/russell.glb', 'hero')", []).unwrap();
        let s = Store::init(conn).unwrap();
        let rel = Path::new("art/russell.glb");
        s.set_file_rating(rel, 2).unwrap();
        s.add_file_comment(rel, "Good").unwrap();
        assert_eq!(s.file_meta(rel).unwrap().rating, 2);
        assert_eq!(s.file_tags(rel).unwrap(), ["hero"]);
        // A database that had them keeps what they held.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&format!("{SCHEMA} {} PRAGMA user_version = 7;", MIGRATIONS[..6].concat())).unwrap();
        conn.execute("INSERT INTO file_meta (rel_path, rating) VALUES ('a.png', 3)", []).unwrap();
        assert_eq!(Store::init(conn).unwrap().file_meta(Path::new("a.png")).unwrap().rating, 3);
    }

    #[test]
    fn tags_are_renamed_joined_and_deleted() {
        let s = Store::in_memory().unwrap();
        let (a, b) = (s.add_task("A").unwrap(), s.add_task("B").unwrap());
        s.tag_task(&a, "audio").unwrap();
        s.tag_task(&b, "sound").unwrap();
        s.tag_task(&b, "art").unwrap();
        s.rename_tag("audio", "Audio").unwrap();
        assert!(s.tags().unwrap().iter().any(|g| g.name == "Audio" && g.tasks == 1));
        s.rename_tag("sound", "audio").unwrap();
        let tags = s.tags().unwrap();
        assert_eq!(tags.iter().map(|g| (g.name.as_str(), g.tasks)).collect::<Vec<_>>(), [("art", 1), ("Audio", 2)]);
        assert!(s.rename_tag("art", "a,b").is_err());
        s.delete_tag("art").unwrap();
        assert_eq!(s.tasks().unwrap().iter().find(|t| t.id == b).unwrap().tags, ["Audio"]);

        let (x, y) = (Path::new("a.png"), Path::new("b.png"));
        s.tag_file(x, "dock").unwrap();
        s.tag_file(y, "dock").unwrap();
        s.tag_file(y, "harbour").unwrap();
        s.rename_file_tag("dock", "Dock").unwrap();
        assert_eq!(s.file_tags(x).unwrap(), ["Dock"]);
        s.rename_file_tag("Dock", "harbour").unwrap();
        assert_eq!(s.file_tag_counts().unwrap(), [("harbour".to_string(), 2)]);
        assert!(s.rename_file_tag("harbour", "two words").is_err());
        s.delete_file_tag("harbour").unwrap();
        assert!(s.file_tag_counts().unwrap().is_empty());
    }

    #[test]
    fn a_month_has_its_days_and_its_first_weekday() {
        assert_eq!(month_shape(2026, 12), (31, 1)); // 1 December 2026 is a Tuesday
        assert_eq!(month_shape(2024, 2), (29, 3)); // 1 February 2024 is a Thursday
        assert_eq!(month_shape(2026, 2), (28, 6)); // 1 February 2026 is a Sunday
        assert_eq!(month_shape(2027, 1), (31, 4)); // 1 January 2027 is a Friday
    }

    #[test]
    fn subtasks_stand_one_level_deep_and_go_with_their_task() {
        let s = Store::in_memory().unwrap();
        let top = s.add_task("Build the dock").unwrap();
        let sub = s.add_subtask(&top, "Model the crane").unwrap();
        assert!(s.add_subtask(&sub, "Too deep").is_err());
        assert!(s.add_subtask("no-such-id", "Orphan").is_err());
        let tasks = s.tasks().unwrap();
        assert_eq!(tasks.iter().find(|t| t.id == sub).unwrap().parent.as_deref(), Some(top.as_str()));
        assert_eq!(tasks.iter().find(|t| t.id == top).unwrap().parent, None);
        // Saving a subtask keeps its place.
        let mut t = tasks.into_iter().find(|t| t.id == sub).unwrap();
        t.status = "done".to_string();
        s.save_task(&t).unwrap();
        assert_eq!(s.tasks().unwrap().iter().find(|t| t.id == sub).unwrap().parent.as_deref(), Some(top.as_str()));
        s.delete(&top).unwrap();
        assert!(s.tasks().unwrap().is_empty(), "subtasks go with their task");
    }

    #[test]
    fn lens_rows_of_older_projects_stay_but_are_not_shown() {
        // Lenses and lens reviews were removed from CedarHub. Their tables and rows are left
        // in older databases; nothing lists them, and links to them are not followed.
        let s = Store::in_memory().unwrap();
        let task = s.add_task("Tune the lamp").unwrap();
        s.conn.execute_batch(&format!("INSERT INTO entity (id, kind, created_at, updated_at) VALUES ('l', 'lens', 'then', 'then');
            INSERT INTO lens (id, title) VALUES ('l', 'Old lens');
            INSERT INTO link (from_id, to_id, relation, created_at) VALUES ('l', '{task}', 'relates', 'then');")).unwrap();
        assert!(s.linked(&task).unwrap().is_empty());
        assert_eq!(s.conn.query_row("SELECT count(*) FROM lens", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }

    #[test]
    fn tasks_round_trip_and_validate() {
        let s = Store::in_memory().unwrap();
        assert!(matches!(s.add_task("  "), Err(StoreError::Invalid(_))));
        let a = s.add_task("  Record wind ").unwrap();
        let b = s.add_task("Fix gate").unwrap();
        let mut task = s.tasks().unwrap().into_iter().find(|t| t.id == b).unwrap();
        assert_eq!((task.title.as_str(), task.status.as_str(), task.priority, &task.due_date), ("Fix gate", "todo", 0, &None));

        task.priority = 3;
        task.notes_md = "- **now**".to_string();
        task.due_date = Some("2027-02-28".to_string());
        s.save_task(&task).unwrap();
        assert_eq!(s.tasks().unwrap()[0], task, "the high priority task comes first");

        let mut done = s.tasks().unwrap().into_iter().find(|t| t.id == a).unwrap();
        assert_eq!(done.title, "Record wind");
        done.status = "done".to_string();
        s.save_task(&done).unwrap();
        assert_eq!(s.tasks().unwrap().last().unwrap().id, a, "done tasks go last");

        for (field, bad) in [("due", "2027-02-30"), ("due", "tomorrow"), ("status", "paused"), ("title", " ")] {
            let mut t = task.clone();
            match field {
                "due" => t.due_date = Some(bad.to_string()),
                "status" => t.status = bad.to_string(),
                _ => t.title = bad.to_string(),
            }
            assert!(matches!(s.save_task(&t), Err(StoreError::Invalid(_))), "{field} {bad}");
        }
        assert_eq!(s.tasks().unwrap()[0], task, "a refused save changes nothing");
        assert!(valid_date("2028-02-29") && !valid_date("2027-02-29") && !valid_date("2027-13-01") && !valid_date("27-1-1"));
    }

    #[test]
    fn blocks_keep_a_version_for_every_content_change() {
        let s = Store::in_memory().unwrap();
        let id = s.add_block("Controls").unwrap();
        let mut block = s.blocks().unwrap().remove(0);
        assert_eq!((block.version, block.status.as_str()), (1, "none"));

        // Status and category are not content: no new version.
        block.status = "review".to_string();
        block.category = "controls".to_string();
        assert_eq!(s.save_block(&block).unwrap(), 1);
        block.body_md = "# Controls\n\nWASD".to_string();
        assert_eq!(s.save_block(&block).unwrap(), 2);
        assert_eq!(s.save_block(&block).unwrap(), 2, "saving unchanged content keeps the version");
        block.title = "Movement".to_string();
        assert_eq!(s.save_block(&block).unwrap(), 3);
        assert_eq!(s.block_versions(&id).unwrap(), 3);
        let history = s.block_history(&id).unwrap();
        assert_eq!(history.iter().map(|v| v.version).collect::<Vec<_>>(), [3, 2, 1]);
        assert_eq!((history[2].body_md.as_str(), history[0].created_at.len()), ("", 20));
        let stored = s.blocks().unwrap().remove(0);
        assert_eq!((stored.title.as_str(), stored.category.as_str(), stored.status.as_str(), stored.version), ("Movement", "controls", "review", 3));
    }

    #[test]
    fn links_join_tasks_blocks_and_files_and_follow_renames() {
        let s = Store::in_memory().unwrap();
        let task = s.add_task("Record wind").unwrap();
        let block = s.add_block("Audio").unwrap();
        let file = s.file_ref(Path::new("notes/relay.md")).unwrap();
        assert_eq!(s.file_ref(Path::new("notes/relay.md")).unwrap(), file, "one reference per path");
        s.link(&task, &block).unwrap();
        s.link(&block, &task).unwrap();
        s.link(&task, &file).unwrap();
        assert!(matches!(s.link(&task, &task), Err(StoreError::Invalid(_))));

        let of_task: Vec<_> = s.linked(&task).unwrap().into_iter().map(|l| (l.kind, l.title)).collect();
        assert_eq!(of_task, [(Kind::Block, "Audio".to_string()), (Kind::File, "notes/relay.md".to_string())]);
        assert_eq!(s.linked(&block).unwrap().len(), 1, "a pair is linked once, seen from both ends");

        s.rename_path(Path::new("notes"), Path::new("field")).unwrap();
        assert_eq!(s.file_path(&file).unwrap(), Some(PathBuf::from("field/relay.md")));
        assert_eq!(s.linked(&task).unwrap()[1].title, "field/relay.md");

        s.unlink(&block, &task).unwrap();
        assert_eq!(s.linked(&block).unwrap(), []);
        s.delete(&task).unwrap();
        assert_eq!(s.linked(&file).unwrap(), [], "deleting an entity removes its links");
        assert_eq!(s.tasks().unwrap(), []);
    }

    #[test]
    fn the_database_lives_in_the_project_and_is_created_on_demand() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("project")).unwrap();
        let root = Root::open(&tmp.path().join("project")).unwrap();
        assert!(Store::open(&root).unwrap().is_none());
        assert!(!root.path().join(DIR).exists(), "opening a project creates nothing");

        let id = Store::create(&root).unwrap().add_block("Controls").unwrap();
        assert!(Store::path(&root).is_file());
        let again = Store::open(&root).unwrap().expect("the database is found again");
        assert_eq!(again.blocks().unwrap()[0].id, id);
        again.conn.pragma_update(None, "user_version", 99).unwrap();
        drop(again);
        assert!(matches!(Store::open(&root), Err(StoreError::Newer(99))));
    }

    #[cfg(unix)]
    #[test]
    fn a_database_folder_linked_out_of_the_project_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("project")).unwrap();
        fs::create_dir(tmp.path().join("elsewhere")).unwrap();
        let root = Root::open(&tmp.path().join("project")).unwrap();
        std::os::unix::fs::symlink(tmp.path().join("elsewhere"), root.path().join(DIR)).unwrap();
        assert!(matches!(Store::create(&root), Err(StoreError::Outside(_))));
        assert!(!tmp.path().join("elsewhere").join(FILE).exists());
    }
}
