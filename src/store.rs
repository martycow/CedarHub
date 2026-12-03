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

use crate::workspace::Root;

pub const DIR: &str = ".cedarhub";
pub const FILE: &str = "cedarhub.db";

const SCHEMA_VERSION: i64 = 4;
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
const MIGRATIONS: [&str; 3] = ["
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
-- Version 3: documents, lenses and reviews are entities too, so they can be linked. The kind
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
"];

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
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%SZ', 'now')";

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Task,
    Block,
    File,
    Document,
    /// A lens: the user's own reference and notes for one way of looking at a design.
    Lens,
    /// A lens review: lenses applied to blocks, a mechanic or a document.
    Review,
}

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Kind::Task => "task",
            Kind::Block => "block",
            Kind::File => "file",
            Kind::Document => "document",
            Kind::Lens => "lens",
            Kind::Review => "review",
        }
    }

    fn parse(s: &str) -> Kind {
        match s {
            "task" => Kind::Task,
            "block" => Kind::Block,
            "document" => Kind::Document,
            "lens" => Kind::Lens,
            "review" => Kind::Review,
            _ => Kind::File,
        }
    }
}

pub const TASK_STATUSES: [(&str, &str); 3] = [("todo", "To do"), ("doing", "Doing"), ("done", "Done")];
pub const BLOCK_STATUSES: [(&str, &str); 3] = [("draft", "Draft"), ("review", "Review"), ("final", "Final")];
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

/// One stored version of a design block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockVersion {
    pub version: i64,
    pub title: String,
    pub body_md: String,
    /// UTC, `YYYY-MM-DDTHH:MM:SSZ`.
    pub created_at: String,
}

/// A lens or a lens review: a title and one Markdown text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub body_md: String,
    /// Lens: the user's reference to their card or book (a number, a page). Review: empty.
    pub tag: String,
}

/// A design document: an ordered selection of design blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub id: String,
    pub title: String,
    pub sections: i64,
    /// A block of some section has a newer version than the one the section uses.
    pub stale: bool,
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
    conn: Connection,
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

    fn open_at(root: &Root) -> Result<Store> {
        // A `.cedarhub` that is a link out of the project must not receive the data.
        let dir = fs::canonicalize(root.path().join(DIR))?;
        if !dir.starts_with(root.path()) {
            return Err(StoreError::Outside(PathBuf::from(DIR)));
        }
        Store::init(Connection::open(dir.join(FILE))?)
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
        let dir = fs::canonicalize(root.path().join(DIR))?;
        if !dir.starts_with(root.path()) {
            return Err(StoreError::Outside(PathBuf::from(DIR)));
        }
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
            "SELECT t.id, t.title, t.status, t.notes_md, t.priority, t.due_date FROM task t JOIN entity e ON e.id = t.id
             ORDER BY t.status = 'done', t.priority DESC, e.created_at, t.id",
        )?;
        let rows = q.query_map([], |r| {
            Ok(Task { id: r.get(0)?, title: r.get(1)?, status: r.get(2)?, notes_md: r.get(3)?, priority: r.get(4)?, due_date: r.get(5)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_task(&self, title: &str) -> Result<String> {
        let title = check_title(title)?;
        let tx = self.conn.unchecked_transaction()?;
        let id = self.new_entity(Kind::Task)?;
        self.conn.execute("INSERT INTO task (id, title) VALUES (?1, ?2)", params![id, title])?;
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
            "UPDATE task SET title = ?2, status = ?3, notes_md = ?4, priority = ?5, due_date = ?6 WHERE id = ?1",
            params![task.id, title, task.status, task.notes_md, task.priority, due],
        )?;
        self.touch(&task.id)?;
        tx.commit()?;
        Ok(())
    }

    // ── Design blocks ──────────────────────────────────────────────────────────────────────

    /// All blocks by category, then title.
    pub fn blocks(&self) -> Result<Vec<Block>> {
        let mut q = self.conn.prepare("SELECT id, title, category, status, body_md, version FROM block ORDER BY lower(category), lower(title), id")?;
        let rows = q.query_map([], |r| {
            Ok(Block { id: r.get(0)?, title: r.get(1)?, category: r.get(2)?, status: r.get(3)?, body_md: r.get(4)?, version: r.get(5)? })
        })?;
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

    // ── Lenses and lens reviews ────────────────────────────────────────────────────────────

    /// Table, text column and tag column of a lens or review.
    fn note_table(kind: Kind) -> Result<(&'static str, &'static str, &'static str)> {
        match kind {
            Kind::Lens => Ok(("lens", "note_md", "ref")),
            Kind::Review => Ok(("review", "body_md", "''")),
            _ => Err(StoreError::Invalid("Not a lens or a review".to_string())),
        }
    }

    /// All lenses by title, or all reviews, newest first.
    pub fn notes(&self, kind: Kind) -> Result<Vec<Note>> {
        let (table, text, tag) = Store::note_table(kind)?;
        let order = if kind == Kind::Lens { "lower(n.title), n.id" } else { "e.created_at DESC, n.id DESC" };
        let mut q = self.conn.prepare(&format!("SELECT n.id, n.title, n.{text}, {tag} FROM {table} n JOIN entity e ON e.id = n.id ORDER BY {order}"))?;
        let rows = q.query_map([], |r| Ok(Note { id: r.get(0)?, title: r.get(1)?, body_md: r.get(2)?, tag: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_note(&self, kind: Kind, title: &str, body_md: &str) -> Result<String> {
        let (table, text, _) = Store::note_table(kind)?;
        let title = check_title(title)?;
        let tx = self.conn.unchecked_transaction()?;
        let id = self.new_entity(kind)?;
        self.conn.execute(&format!("INSERT INTO {table} (id, title, {text}) VALUES (?1, ?2, ?3)"), params![id, title, body_md])?;
        tx.commit()?;
        Ok(id)
    }

    pub fn save_note(&self, kind: Kind, note: &Note) -> Result<()> {
        let (table, text, _) = Store::note_table(kind)?;
        let title = check_title(&note.title)?;
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute(&format!("UPDATE {table} SET title = ?2, {text} = ?3 WHERE id = ?1"), params![note.id, title, note.body_md])?;
        if kind == Kind::Lens {
            self.conn.execute("UPDATE lens SET ref = ?2 WHERE id = ?1", params![note.id, note.tag.trim()])?;
        }
        self.touch(&note.id)?;
        tx.commit()?;
        Ok(())
    }

    // ── Design documents ───────────────────────────────────────────────────────────────────

    /// All documents by title.
    pub fn documents(&self) -> Result<Vec<Document>> {
        let mut q = self.conn.prepare(
            "SELECT d.id, d.title, count(s.block_id), coalesce(max(s.block_version < b.version), 0)
             FROM document d LEFT JOIN document_section s ON s.document_id = d.id LEFT JOIN block b ON b.id = s.block_id
             GROUP BY d.id, d.title ORDER BY lower(d.title), d.id",
        )?;
        let rows = q.query_map([], |r| Ok(Document { id: r.get(0)?, title: r.get(1)?, sections: r.get(2)?, stale: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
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
        let path = rel.to_string_lossy();
        if let Some(id) = self.conn.query_row("SELECT id FROM file_ref WHERE rel_path = ?1", params![path], |r| r.get(0)).optional()? {
            return Ok(id);
        }
        let tx = self.conn.unchecked_transaction()?;
        let id = self.new_entity(Kind::File)?;
        self.conn.execute("INSERT INTO file_ref (id, rel_path) VALUES (?1, ?2)", params![id, path])?;
        tx.commit()?;
        Ok(id)
    }

    /// The project path a file reference points to.
    pub fn file_path(&self, id: &str) -> Result<Option<PathBuf>> {
        Ok(self.conn.query_row("SELECT rel_path FROM file_ref WHERE id = ?1", params![id], |r| r.get::<_, String>(0)).optional()?.map(PathBuf::from))
    }

    /// Follows a rename of the file or folder `old` to `new`, so references keep pointing at
    /// the same files. A reference already at a new path is left alone.
    pub fn rename_path(&self, old: &Path, new: &Path) -> Result<()> {
        let mut q = self.conn.prepare("SELECT id, rel_path FROM file_ref")?;
        let refs: Vec<(String, String)> = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        for (id, path) in refs {
            if let Ok(rest) = Path::new(&path).strip_prefix(old) {
                let moved = if rest.as_os_str().is_empty() { new.to_path_buf() } else { new.join(rest) };
                self.conn.execute("UPDATE OR IGNORE file_ref SET rel_path = ?2 WHERE id = ?1", params![id, moved.to_string_lossy()])?;
            }
        }
        Ok(())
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

    /// Everything linked to `id`, by kind, then title.
    pub fn linked(&self, id: &str) -> Result<Vec<Linked>> {
        let mut q = self.conn.prepare(
            "SELECT e.id, e.kind, coalesce(b.title, t.title, f.rel_path, d.title, n.title, r.title) AS name, l.relation
             FROM link l
             JOIN entity e ON e.id = CASE WHEN l.from_id = ?1 THEN l.to_id ELSE l.from_id END
             LEFT JOIN block b ON b.id = e.id LEFT JOIN task t ON t.id = e.id LEFT JOIN file_ref f ON f.id = e.id
             LEFT JOIN document d ON d.id = e.id LEFT JOIN lens n ON n.id = e.id LEFT JOIN review r ON r.id = e.id
             WHERE l.from_id = ?1 OR l.to_id = ?1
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
        assert_eq!(s.documents().unwrap(), [Document { id: doc.clone(), title: "GDD".to_string(), sections: 2, stale: false }]);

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
        // The cascade from the rebuilt entity table still works.
        s.delete("b").unwrap();
        assert!(s.blocks().unwrap().is_empty() && s.linked("t").unwrap().is_empty());

        // Version 2: a document becomes an entity and can be linked.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&format!("{SCHEMA} {} PRAGMA user_version = 2;", MIGRATIONS[0])).unwrap();
        conn.execute_batch("INSERT INTO document (id, title, created_at, updated_at) VALUES ('d', 'GDD', 'then', 'then');").unwrap();
        let s = Store::init(conn).unwrap();
        let review = s.add_note(Kind::Review, "First look", "").unwrap();
        s.link(&review, "d").unwrap();
        assert_eq!(s.linked(&review).unwrap()[0], Linked { id: "d".to_string(), kind: Kind::Document, title: "GDD".to_string(), relation: "relates".to_string() });
        s.delete_document("d").unwrap();
        assert!(s.linked(&review).unwrap().is_empty());
    }

    #[test]
    fn lenses_and_reviews_are_notes_that_link() {
        let s = Store::in_memory().unwrap();
        let lens = s.add_note(Kind::Lens, " Surprise ", "").unwrap();
        let review = s.add_note(Kind::Review, "Night watch", "## Findings\n").unwrap();
        assert!(s.add_note(Kind::Task, "x", "").is_err() && s.add_note(Kind::Lens, " ", "").is_err());
        let mut note = s.notes(Kind::Lens).unwrap().remove(0);
        assert_eq!((note.title.as_str(), note.tag.as_str()), ("Surprise", ""));
        (note.body_md, note.tag) = ("My own note.".to_string(), " card 4 ".to_string());
        s.save_note(Kind::Lens, &note).unwrap();
        assert_eq!(s.notes(Kind::Lens).unwrap()[0], Note { id: lens.clone(), title: "Surprise".to_string(), body_md: "My own note.".to_string(), tag: "card 4".to_string() });
        s.link(&review, &lens).unwrap();
        assert_eq!(s.linked(&review).unwrap()[0].kind, Kind::Lens);
        s.delete(&lens).unwrap();
        assert!(s.notes(Kind::Lens).unwrap().is_empty() && s.linked(&review).unwrap().is_empty());
        assert_eq!(s.notes(Kind::Review).unwrap()[0].body_md, "## Findings\n");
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
        assert_eq!((block.version, block.status.as_str()), (1, "draft"));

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
