//! What the small tools of the Tools section count: expressions, identifiers, folders from an
//! outline, logs, the lines of a diff and the rows of a database. No state and no screen here.

use std::path::{Path, PathBuf};

// ── Regular expressions ─────────────────────────────────────────────────────────────────────

/// The longest text an expression is tried on, and the most matches that are shown.
pub const MAX_TRIED: usize = 200 * 1024;
pub const MAX_MATCHES: usize = 500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub ignore_case: bool,
    /// `^` and `$` at every line.
    pub lines: bool,
    /// `.` takes a line break too.
    pub dot_all: bool,
}

/// A match: its range in bytes, and its groups by name or number with what they hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub range: (usize, usize),
    pub groups: Vec<(String, Option<String>)>,
}

fn expression(pattern: &str, flags: Flags) -> Result<fancy_regex::Regex, String> {
    // The names of groups as C# writes them, `(?<name>...)`, are read as they are.
    fancy_regex::RegexBuilder::new(pattern).case_insensitive(flags.ignore_case).multi_line(flags.lines).dot_matches_new_line(flags.dot_all).backtrack_limit(200_000).build()
        .map_err(|e| format!("The expression cannot be read: {e}"))
}

pub fn matches(pattern: &str, flags: Flags, text: &str) -> Result<Vec<Match>, String> {
    if pattern.is_empty() { return Ok(Vec::new()); }
    if text.len() > MAX_TRIED { return Err(format!("The text is too long to try on: {} KB at most.", MAX_TRIED / 1024)); }
    let re = expression(pattern, flags)?;
    let names: Vec<String> = re.capture_names().enumerate().map(|(i, n)| n.map_or(i.to_string(), str::to_string)).collect();
    let mut out = Vec::new();
    for found in re.captures_iter(text).take(MAX_MATCHES) {
        let found = found.map_err(|e| format!("It gave up: {e}. A repeat inside a repeat can take forever."))?;
        let Some(all) = found.get(0) else { continue };
        out.push(Match { range: (all.start(), all.end()), groups: (1..names.len()).map(|i| (names[i].clone(), found.get(i).map(|g| g.as_str().to_string()))).collect() });
    }
    Ok(out)
}

/// The text with every match replaced; `$1` and `${name}` are the groups.
pub fn replaced(pattern: &str, flags: Flags, text: &str, with: &str) -> Result<String, String> {
    if pattern.is_empty() || text.len() > MAX_TRIED { return Ok(text.to_string()); }
    expression(pattern, flags)?.try_replacen(text, 0, with).map(|t| t.into_owned()).map_err(|e| e.to_string())
}

/// The expression as a line of C#.
pub fn as_csharp(pattern: &str, flags: Flags) -> String {
    let mut options = Vec::new();
    if flags.ignore_case { options.push("RegexOptions.IgnoreCase"); }
    if flags.lines { options.push("RegexOptions.Multiline"); }
    if flags.dot_all { options.push("RegexOptions.Singleline"); }
    let options = if options.is_empty() { String::new() } else { format!(", {}", options.join(" | ")) };
    format!("new Regex(@\"{}\"{options})", pattern.replace('"', "\"\""))
}

// ── Identifiers ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Dashes,
    /// As in the `.meta` files of Unity.
    Plain,
    Braces,
    Upper,
    CSharp,
}

impl Shape {
    pub const ALL: [Shape; 5] = [Shape::Dashes, Shape::Plain, Shape::Braces, Shape::Upper, Shape::CSharp];

    pub fn label(self) -> &'static str {
        match self {
            Shape::Dashes => "With dashes",
            Shape::Plain => "Unity .meta",
            Shape::Braces => "{Braces}",
            Shape::Upper => "UPPER CASE",
            Shape::CSharp => "C#",
        }
    }
}

/// `count` new identifiers, one a line: random (version 4) or in the order of time (version 7).
pub fn guids(count: usize, shape: Shape, by_time: bool) -> String {
    (0..count).map(|_| {
        let id = if by_time { uuid::Uuid::now_v7() } else { uuid::Uuid::new_v4() };
        match shape {
            Shape::Dashes => id.to_string(),
            Shape::Plain => id.simple().to_string(),
            Shape::Braces => format!("{{{id}}}"),
            Shape::Upper => id.to_string().to_uppercase(),
            Shape::CSharp => format!("new System.Guid(\"{id}\")"),
        }
    }).collect::<Vec<_>>().join("\n")
}

// ── Folders ─────────────────────────────────────────────────────────────────────────────────

/// Outlines of folders to begin with.
pub const OUTLINES: [(&str, &str); 4] = [
    ("Art of the game", "Art\n  Characters\n    Player\n    Enemies\n    NPC\n  Environment\n    Props\n    Tiles\n    Backgrounds\n  UI\n    Icons\n    Fonts\n  VFX\n"),
    ("Sound", "Audio\n  Music\n    Stems\n  SFX\n    Player\n    Enemies\n    World\n    UI\n  Voice\n    EN\n    RU\n"),
    ("Design texts", "Docs\n  Design\n    Mechanics\n    Levels\n    Characters\n  Story\n    Dialogues\n    Lore\n  Production\n    Meetings\n    Milestones\n"),
    ("A level", "Levels\n  Level 01\n    Blockout\n    References\n    Screenshots\n    Notes\n"),
];

pub const MAX_FOLDERS: usize = 300;

/// The folders an outline names, outer ones first: a line is a folder, what is set in further
/// lies inside it. Tabs, spaces and the lines of a drawn tree all set in; `a/b` names both.
pub fn outline(text: &str) -> Result<Vec<PathBuf>, String> {
    let mut open: Vec<(usize, PathBuf)> = Vec::new();
    let mut out: Vec<PathBuf> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.replace('\t', "    ");
        let name = line.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '│' | '├' | '└' | '─' | '|' | '`' | '-' | '+' | '*' | '•'));
        if name.trim().is_empty() { continue; }
        let deep = line.chars().count() - name.chars().count();
        while open.last().is_some_and(|(d, _)| *d >= deep) { open.pop(); }
        let mut path = open.last().map(|(_, p)| p.clone()).unwrap_or_default();
        for part in name.trim().trim_end_matches('/').split('/') {
            let part = part.trim();
            crate::workspace::Root::check_name(part).map_err(|e| format!("Line {}: {e}", n + 1))?;
            path.push(part);
            if !out.contains(&path) { out.push(path.clone()); }
        }
        open.push((deep, path));
        if out.len() > MAX_FOLDERS { return Err(format!("More than {MAX_FOLDERS} folders at once.")); }
    }
    Ok(out)
}

// ── Logs ────────────────────────────────────────────────────────────────────────────────────

/// Only the end of a long log is read.
pub const LOG_TAIL: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Level {
    Error,
    Warning,
    Info,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Error, Level::Warning, Level::Info];
    pub fn label(self) -> &'static str {
        match self {
            Level::Error => "Errors",
            Level::Warning => "Warnings",
            Level::Info => "Rest",
        }
    }
}

/// One thing a log says: its first line, the lines under it, and how often it stands there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub level: Level,
    pub line: usize,
    pub head: String,
    pub more: Vec<String>,
    pub times: usize,
}

fn level(line: &str) -> Level {
    let low = line.to_lowercase();
    let word = |w: &str| low.match_indices(w).any(|(i, _)| {
        let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != '_');
        edge(low[..i].chars().next_back()) && edge(low[i + w.len()..].chars().next())
    });
    // "0 errors" and the like are good news.
    let none = ["0 error", "no error", "without error", "errors: 0", "error: 0"].iter().any(|w| low.contains(w));
    if !none && (word("error") || word("errors") || word("exception") || word("fatal") || word("failed") || word("panicked") || low.split(|c: char| !c.is_alphanumeric()).any(|w| w.len() > 9 && w.ends_with("exception"))) {
        Level::Error
    } else if word("warning") || word("warn") {
        Level::Warning
    } else {
        Level::Info
    }
}

/// Whether a line belongs to the one before it: a step of a stack, or set in.
fn follows(line: &str) -> bool {
    let cut = line.trim_start();
    cut.len() < line.len() || cut.starts_with("at ") || cut.starts_with("(Filename:") || cut.starts_with("UnityEngine.") || cut.starts_with("UnityEditor.") || cut.starts_with("System.")
        || (cut.contains(" (at ") && cut.ends_with(')')) || (cut.contains(":") && cut.contains("(") && cut.ends_with(')') && !cut.contains(": ") && !cut[..cut.find('(').unwrap_or(0)].contains(' '))
}

/// The entries of a log in their order; the same entry again is counted on the first one.
pub fn entries(text: &str) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut fresh = true;
    for (i, line) in text.lines().enumerate() {
        let line = line.trim_end();
        if line.is_empty() { fresh = true; continue; }
        match out.last_mut() {
            Some(last) if follows(line) && (!fresh || line.starts_with("(Filename:")) => if last.more.len() < 200 { last.more.push(line.trim_start().to_string()) },
            _ => out.push(Entry { level: level(line), line: i + 1, head: line.to_string(), more: Vec::new(), times: 1 }),
        }
        fresh = false;
    }
    let mut seen: std::collections::HashMap<(String, Vec<String>), usize> = std::collections::HashMap::new();
    let mut kept: Vec<Entry> = Vec::new();
    for e in out {
        match seen.entry((e.head.clone(), e.more.clone())) {
            std::collections::hash_map::Entry::Occupied(at) => kept[*at.get()].times += 1,
            std::collections::hash_map::Entry::Vacant(at) => { at.insert(kept.len()); kept.push(e); }
        }
    }
    kept
}

/// The logs Unity writes outside the project, those that are there: its editor, the run before,
/// and the last player.
pub fn unity_logs() -> Vec<(String, PathBuf)> {
    let Some(dir) = (if cfg!(target_os = "macos") { std::env::home_dir().map(|h| h.join("Library/Logs/Unity")) } else if cfg!(windows) { std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Unity/Editor")) } else { std::env::home_dir().map(|h| h.join(".config/unity3d")) }) else { return Vec::new() };
    [("Unity editor", "Editor.log"), ("Unity editor, the run before", "Editor-prev.log"), ("Last player", "Player.log")].into_iter().map(|(name, file)| (name.to_string(), dir.join(file))).filter(|(_, p)| p.is_file()).collect()
}

/// The end of the log at `path`, from the start of a line. Bytes that are no text are marked.
pub fn tail(path: &Path) -> std::io::Result<(String, bool)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let cut = size > LOG_TAIL;
    if cut { file.seek(SeekFrom::Start(size - LOG_TAIL))?; }
    let mut bytes = Vec::new();
    file.take(LOG_TAIL).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok((if cut { text.split_once('\n').map(|(_, t)| t.to_string()).unwrap_or(text) } else { text }, cut))
}

// ── Diffs ───────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Same,
    Added,
    Removed,
    /// The line that says where a part begins, or what git says of the file.
    Head,
}

/// A line of a diff with its number before and after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub side: Side,
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub text: String,
}

/// The lines of the diff of one file as git writes it.
pub fn diff_lines(diff: &str) -> Vec<DiffLine> {
    let mut out = Vec::new();
    let (mut old, mut new, mut inside) = (0, 0, false);
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("@@ ") {
            let start = |sign: char| rest.split(' ').find_map(|p| p.strip_prefix(sign)).and_then(|p| p.split(',').next()).and_then(|n| n.parse::<usize>().ok()).unwrap_or(1);
            (old, new, inside) = (start('-'), start('+'), true);
            out.push(DiffLine { side: Side::Head, old: None, new: None, text: line.to_string() });
            continue;
        }
        if !inside {
            // Of the head only what tells something: a new mode, a rename, a binary file.
            if line.starts_with("Binary") || line.starts_with("rename") || line.starts_with("new file") || line.starts_with("deleted file") {
                out.push(DiffLine { side: Side::Head, old: None, new: None, text: line.to_string() });
            }
            continue;
        }
        let (side, text) = match line.chars().next() {
            Some('+') => (Side::Added, &line[1..]),
            Some('-') => (Side::Removed, &line[1..]),
            Some(' ') => (Side::Same, &line[1..]),
            Some('\\') => { out.push(DiffLine { side: Side::Head, old: None, new: None, text: line[1..].trim().to_string() }); continue; }
            Some('d') if line.starts_with("diff --git") => { inside = false; continue; }
            _ => (Side::Same, line),
        };
        out.push(DiffLine { side, old: (side != Side::Added).then_some(old), new: (side != Side::Removed).then_some(new), text: text.to_string() });
        if side != Side::Added { old += 1; }
        if side != Side::Removed { new += 1; }
    }
    out
}

// ── Databases ───────────────────────────────────────────────────────────────────────────────

/// The rows of one page, and the longest cell that is shown whole.
pub const PAGE: usize = 100;
const CELL: usize = 400;
/// A query is stopped after this long.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);

/// The answer to a query: the columns, the rows, and whether there were more.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub more: bool,
}

/// Opens a database to read: nothing in it can be changed through this.
fn database(path: &Path) -> Result<rusqlite::Connection, String> {
    use rusqlite::OpenFlags;
    let conn = rusqlite::Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(|e| format!("Cannot open the database: {e}"))?;
    conn.pragma_update(None, "query_only", true).map_err(|e| format!("This is not an SQLite database: {e}"))?;
    Ok(conn)
}

/// The tables and views of the database with the count of their rows.
pub fn tables(path: &Path) -> Result<Vec<(String, i64)>, String> {
    let conn = database(path)?;
    let names: Vec<String> = conn.prepare("SELECT name FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY type, name COLLATE NOCASE")
        .and_then(|mut q| q.query_map([], |r| r.get(0))?.collect()).map_err(|e| format!("This is not an SQLite database: {e}"))?;
    Ok(names.into_iter().map(|name| {
        let count = conn.query_row(&format!("SELECT count(*) FROM {}", named(&name)), [], |r| r.get(0)).unwrap_or(-1);
        (name, count)
    }).collect())
}

/// A name of a table inside a query.
pub fn named(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Runs one query that only reads and gives the rows from `skip` on, a page of them.
pub fn query(path: &Path, sql: &str, skip: usize) -> Result<Rows, String> {
    let conn = database(path)?;
    let stop = conn.get_interrupt_handle();
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let watch = std::thread::spawn(move || if wait.recv_timeout(PATIENCE) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) { stop.interrupt() });
    let out = (|| {
        let mut q = conn.prepare(sql)?;
        let columns: Vec<String> = q.column_names().map(str::to_string).collect();
        let count = columns.len();
        let mut out = Rows { columns, ..Rows::default() };
        let mut rows = q.query([])?;
        let mut n = 0;
        while let Some(row) = rows.next()? {
            n += 1;
            if n <= skip { continue; }
            if out.rows.len() == PAGE { out.more = true; break; }
            out.rows.push((0..count).map(|i| row.get_ref(i).map(cell).unwrap_or_default()).collect());
        }
        Ok::<_, rusqlite::Error>(out)
    })();
    drop(done);
    let _ = watch.join();
    out.map_err(|e| match e {
        rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::OperationInterrupted => "The query took longer than 10 seconds and was stopped.".to_string(),
        rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ReadOnly => "The viewer only reads: a query cannot change the database.".to_string(),
        rusqlite::Error::MultipleStatement => "One query at a time.".to_string(),
        e => e.to_string(),
    })
}

fn cell(value: rusqlite::types::ValueRef) -> String {
    use rusqlite::types::ValueRef;
    match value {
        ValueRef::Null => "NULL".to_string(),
        ValueRef::Integer(n) => n.to_string(),
        ValueRef::Real(n) => n.to_string(),
        ValueRef::Text(t) => {
            let text = String::from_utf8_lossy(t);
            if text.chars().count() > CELL { text.chars().take(CELL).chain(['…']).collect() } else { text.into_owned() }
        }
        ValueRef::Blob(b) => format!("({} bytes)", b.len()),
    }
}

// ── Names ───────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Case {
    #[default]
    Same,
    Lower,
    Upper,
    Snake,
    Kebab,
    Pascal,
}

impl Case {
    pub const ALL: [Case; 6] = [Case::Same, Case::Lower, Case::Upper, Case::Snake, Case::Kebab, Case::Pascal];
    pub fn label(self) -> &'static str {
        match self {
            Case::Same => "As it is",
            Case::Lower => "lower",
            Case::Upper => "UPPER",
            Case::Snake => "snake_case",
            Case::Kebab => "kebab-case",
            Case::Pascal => "PascalCase",
        }
    }
    pub fn of(self, name: &str) -> String {
        // Words end at spaces and marks, and where a small letter meets a capital one.
        let words = || {
            let mut out: Vec<String> = vec![String::new()];
            let mut before = ' ';
            for c in name.chars() {
                if !c.is_alphanumeric() { out.push(String::new()); } else {
                    if c.is_uppercase() && (before.is_lowercase() || before.is_numeric()) { out.push(String::new()); }
                    if let Some(last) = out.last_mut() { last.push(c); }
                }
                before = c;
            }
            out.retain(|w| !w.is_empty());
            out
        };
        match self {
            Case::Same => name.to_string(),
            Case::Lower => name.to_lowercase(),
            Case::Upper => name.to_uppercase(),
            Case::Snake => words().join("_").to_lowercase(),
            Case::Kebab => words().join("-").to_lowercase(),
            Case::Pascal => words().iter().map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().chain(c.as_str().to_lowercase().chars()).collect::<String>()).unwrap_or_default() }).collect(),
        }
    }
}

/// How names of files are changed, in this order. The extension stays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Naming {
    pub find: String,
    pub with: String,
    /// `find` is a regular expression, and `with` may name its groups.
    pub regex: bool,
    pub case: Case,
    pub before: String,
    pub after: String,
    /// A number at the end, of this many digits; 0 for none.
    pub digits: usize,
}

impl Naming {
    pub fn names(&self, old: &[String]) -> Result<Vec<String>, String> {
        let re = if self.regex && !self.find.is_empty() { Some(expression(&self.find, Flags::default())?) } else { None };
        old.iter().enumerate().map(|(i, name)| {
            let at = name.rfind('.').filter(|at| *at > 0).unwrap_or(name.len());
            let (stem, end) = name.split_at(at);
            let stem = match &re {
                Some(re) => re.try_replacen(stem, 0, self.with.as_str()).map_err(|e| e.to_string())?.into_owned(),
                None if self.find.is_empty() => stem.to_string(),
                None => stem.replace(&self.find, &self.with),
            };
            let number = if self.digits > 0 { format!("{:0w$}", i + 1, w = self.digits) } else { String::new() };
            let stem = format!("{}{}{}{number}", self.before, self.case.of(&stem), self.after);
            if stem.trim().is_empty() { return Err(format!("Nothing would be left of {name}.")); }
            Ok(format!("{stem}{end}"))
        }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions_find_groups_and_replace() {
        let text = "hp: 10, mp: 25\nHP: 7";
        let flags = Flags { ignore_case: true, ..Flags::default() };
        let found = matches(r"(?<stat>hp|mp): (\d+)", flags, text).unwrap();
        assert_eq!(found.len(), 3);
        assert_eq!(found[1].range, (8, 14));
        assert_eq!(found[1].groups, [("stat".to_string(), Some("mp".to_string())), ("2".to_string(), Some("25".to_string()))]);
        assert_eq!(replaced(r"(?<stat>hp|mp): (\d+)", flags, text, "${stat}=$2").unwrap(), "hp=10, mp=25\nHP=7");
        assert_eq!(matches("^HP", Flags { lines: true, ..Flags::default() }, text).unwrap().len(), 1);
        // What C# has and simpler readers lack.
        assert_eq!(matches(r"\d+(?=\n)", Flags::default(), text).unwrap().len(), 1);
        assert!(matches("(", Flags::default(), text).is_err());
        assert!(matches(r"^((?:x|xx)+)+\1y", Flags::default(), &"x".repeat(60)).is_err(), "it gives up");
        assert_eq!(as_csharp("a\"b", flags), "new Regex(@\"a\"\"b\", RegexOptions.IgnoreCase)");
        assert_eq!(matches("", Flags::default(), text).unwrap(), []);
        assert!(matches("x*", Flags::default(), "ab").unwrap().len() == 3, "empty matches end");
    }

    #[test]
    fn identifiers_are_all_different() {
        let made = guids(50, Shape::Plain, false);
        let lines: std::collections::HashSet<&str> = made.lines().collect();
        assert_eq!(lines.len(), 50);
        assert!(lines.iter().all(|l| l.len() == 32 && l.bytes().all(|c| c.is_ascii_hexdigit())));
        assert!(guids(1, Shape::Braces, true).starts_with('{'));
        assert_eq!(guids(1, Shape::Upper, false).len(), 36);
    }

    #[test]
    fn an_outline_becomes_folders() {
        let drawn = "Art\n├── Characters\n│   └── Player\n└── UI\nDocs/Design\n\tLevels\n";
        let said: Vec<String> = outline(drawn).unwrap().iter().map(|p| crate::workspace::slashed(p)).collect();
        assert_eq!(said, ["Art", "Art/Characters", "Art/Characters/Player", "Art/UI", "Docs", "Docs/Design", "Docs/Design/Levels"]);
        assert!(outline("Art\n  ..").is_err());
        assert!(outline("a:b").unwrap_err().starts_with("Line 1"));
        for (name, text) in OUTLINES { assert!(outline(text).unwrap().len() > 4, "{name}"); }
    }

    #[test]
    fn a_log_is_read_as_entries() {
        let log = "Start\nAssets/A.cs(3,4): error CS0103: no name\nNullReferenceException: Object reference\n  at Player.Update () [0x0] in A.cs:3\nUnityEngine.Debug:Log (object)\n\n(Filename: A.cs Line: 3)\n\nAssets/B.cs(1,1): warning CS0168: not used\nAssets/B.cs(1,1): warning CS0168: not used\nBuild done with 0 errors\nEnemyDiedException was thrown\n";
        let all = entries(log);
        let said: Vec<_> = all.iter().map(|e| (e.level, e.line, e.more.len(), e.times)).collect();
        assert_eq!(said, [(Level::Info, 1, 0, 1), (Level::Error, 2, 0, 1), (Level::Error, 3, 3, 1), (Level::Warning, 9, 0, 2), (Level::Info, 11, 0, 1), (Level::Error, 12, 0, 1)]);
    }

    #[test]
    fn a_diff_is_numbered() {
        let diff = "diff --git a/x b/x\nindex 1..2 100644\n--- a/x\n+++ b/x\n@@ -3,3 +3,4 @@ fn x\n same\n-old\n+new\n+-- more\n same\n\\ No newline at end of file\n";
        let lines = diff_lines(diff);
        assert_eq!(lines.iter().map(|l| (l.side, l.old, l.new)).collect::<Vec<_>>(), [
            (Side::Head, None, None), (Side::Same, Some(3), Some(3)), (Side::Removed, Some(4), None), (Side::Added, None, Some(4)), (Side::Added, None, Some(5)), (Side::Same, Some(5), Some(6)), (Side::Head, None, None),
        ]);
        assert_eq!(lines[4].text, "-- more");
    }

    #[test]
    fn a_database_is_only_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("save.db");
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE \"my items\" (id INTEGER, name TEXT, icon BLOB); CREATE TABLE empty (x);").unwrap();
        for i in 0..150 { conn.execute("INSERT INTO \"my items\" VALUES (?1, ?2, x'00ff')", rusqlite::params![i, if i == 3 { None } else { Some(format!("item {i}")) }]).unwrap(); }
        drop(conn);
        assert_eq!(tables(&path).unwrap(), [("empty".to_string(), 0), ("my items".to_string(), 150)]);
        let sql = format!("SELECT * FROM {}", named("my items"));
        let page = query(&path, &sql, 0).unwrap();
        assert_eq!((page.columns.len(), page.rows.len(), page.more), (3, 100, true));
        assert_eq!(page.rows[3], ["3", "NULL", "(2 bytes)"]);
        assert_eq!(query(&path, &sql, 100).unwrap().rows.len(), 50);
        assert!(query(&path, "DELETE FROM empty", 0).unwrap_err().contains("only reads"));
        assert!(query(&path, "SELECT 1; SELECT 2", 0).is_err());
        assert!(query(&path, "SELEC", 0).is_err());
        std::fs::write(dir.path().join("no.db"), "not a database at all, just some words in a file").unwrap();
        assert!(tables(&dir.path().join("no.db")).is_err());
        assert!(tables(&dir.path().join("gone.db")).is_err());
        assert!(!dir.path().join("gone.db").exists());
    }

    #[test]
    fn names_change_by_rule_and_keep_their_extension() {
        let old: Vec<String> = ["Lamp old.png", "lampOil Final.tar.gz", "x.wav"].map(String::from).to_vec();
        let n = |naming: Naming| naming.names(&old).unwrap();
        assert_eq!(n(Naming::default()), old);
        assert_eq!(n(Naming { case: Case::Snake, before: "sfx_".into(), ..Naming::default() }), ["sfx_lamp_old.png", "sfx_lamp_oil_final_tar.gz", "sfx_x.wav"]);
        assert_eq!(n(Naming { find: " old".into(), after: "_".into(), digits: 2, ..Naming::default() })[0], "Lamp_01.png");
        assert_eq!(n(Naming { find: r"(\w+) (\w+)".into(), with: "$2 $1".into(), regex: true, case: Case::Pascal, ..Naming::default() })[0], "OldLamp.png");
        assert!(Naming { find: "x".into(), ..Naming::default() }.names(&old).is_err());
        assert!(Naming { find: "(".into(), regex: true, ..Naming::default() }.names(&old).is_err());
    }
}
