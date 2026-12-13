//! The state of the Tools section: which tool is in use and what is typed in each. The texts
//! live in memory until CedarHub closes or another project opens; only a pressed Save, Write
//! or Make puts anything into the project.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use rune::{FileDialogOptions, Latest, TextEdit, Tx};

use crate::app::{Notice, Prompt, State, Tab};
use crate::exports::Body;
use crate::formats::{self, Differs, Form, Node, Wrong};
use crate::gitlog::Change;
use crate::scripts::{self, TEMPLATES};
use crate::tools::{self, DiffLine, Entry, Flags, Level, Match, Rows, Shape};
use crate::workspace::{FsError, Root, slashed};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Data,
    Diff,
    Regex,
    Markdown,
    Mermaid,
    Git,
    Log,
    Sql,
    Script,
    Folders,
    Guid,
    Colour,
    Gradient,
    Noise,
    Atlas,
    Sheet,
    Resize,
    Units,
    Vectors,
    Sounds,
    Rename,
    Terminal,
    Http,
    Play,
    Shelf,
}

impl Tool {
    pub const GROUPS: [(&'static str, &'static [Tool]); 6] = [
        ("Texts", &[Tool::Data, Tool::Diff, Tool::Regex, Tool::Markdown, Tool::Mermaid]),
        ("Pictures", &[Tool::Colour, Tool::Gradient, Tool::Noise, Tool::Atlas, Tool::Sheet, Tool::Resize]),
        ("Numbers", &[Tool::Units, Tool::Vectors, Tool::Guid]),
        ("Files", &[Tool::Rename, Tool::Sounds, Tool::Folders, Tool::Script]),
        ("Look inside", &[Tool::Git, Tool::Log, Tool::Sql]),
        ("Run", &[Tool::Terminal, Tool::Http, Tool::Play, Tool::Shelf]),
    ];

    pub fn all() -> impl Iterator<Item = Tool> {
        Tool::GROUPS.iter().flat_map(|(_, tools)| tools.iter().copied())
    }

    pub fn id(self) -> &'static str {
        match self {
            Tool::Data => "data",
            Tool::Diff => "diff",
            Tool::Regex => "regex",
            Tool::Markdown => "markdown",
            Tool::Mermaid => "mermaid",
            Tool::Git => "git",
            Tool::Log => "log",
            Tool::Sql => "sql",
            Tool::Script => "script",
            Tool::Folders => "folders",
            Tool::Guid => "guid",
            Tool::Colour => "colour",
            Tool::Gradient => "gradient",
            Tool::Noise => "noise",
            Tool::Atlas => "atlas",
            Tool::Sheet => "sheet",
            Tool::Resize => "resize",
            Tool::Units => "units",
            Tool::Vectors => "vectors",
            Tool::Sounds => "sounds",
            Tool::Rename => "rename",
            Tool::Terminal => "terminal",
            Tool::Http => "http",
            Tool::Play => "play",
            Tool::Shelf => "shelf",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tool::Data => "JSON, YAML, XML",
            Tool::Diff => "Compare data",
            Tool::Regex => "Regex",
            Tool::Markdown => "Markdown",
            Tool::Mermaid => "Mermaid diagram",
            Tool::Git => "Git diff",
            Tool::Log => "Logs",
            Tool::Sql => "SQLite",
            Tool::Script => "C# script",
            Tool::Folders => "Folder structure",
            Tool::Guid => "GUID",
            Tool::Colour => "Colour",
            Tool::Gradient => "Gradient",
            Tool::Noise => "Noise texture",
            Tool::Atlas => "Texture atlas",
            Tool::Sheet => "Sprite sheet",
            Tool::Resize => "Resize pictures",
            Tool::Units => "Units",
            Tool::Vectors => "Vectors",
            Tool::Sounds => "Convert sounds",
            Tool::Rename => "Rename files",
            Tool::Terminal => "Terminal",
            Tool::Http => "HTTP client",
            Tool::Play => "Script playground",
            Tool::Shelf => "Scripts and macros",
        }
    }

    /// Words the palette finds it by.
    pub fn words(self) -> &'static str {
        match self {
            Tool::Data => "toml format validate minify convert editor",
            Tool::Diff => "json diff difference",
            Tool::Regex => "regular expression playground",
            Tool::Markdown => "preview scratch note",
            Tool::Mermaid => "flowchart sequence graph",
            Tool::Git => "changes commit uncommitted",
            Tool::Log => "unity editor console error warning player",
            Tool::Sql => "database viewer query table",
            Tool::Script => "unity template monobehaviour scriptableobject class",
            Tool::Folders => "directories outline tree",
            Tool::Guid => "uuid identifier",
            Tool::Colour => "color picker hex rgb hsv hsl convert",
            Tool::Gradient => "colors ramp",
            Tool::Noise => "perlin worley normal map generator",
            Tool::Atlas => "packer sprites pack",
            Tool::Sheet => "animation frames viewer",
            Tool::Resize => "image size scale convert png jpeg webp",
            Tool::Units => "converter pixels metres frames speed",
            Tool::Vectors => "calculator distance angle dot cross coordinates quaternion",
            Tool::Sounds => "audio converter wav ogg mp3",
            Tool::Rename => "batch renamer names",
            Tool::Terminal => "shell console command line zsh bash",
            Tool::Http => "request api rest get post curl web",
            Tool::Play => "javascript js rune sandbox code",
            Tool::Shelf => "automation my own shell javascript steps",
        }
    }

    /// The files it opens, by their ends; none means any text.
    fn takes(self) -> &'static [&'static str] {
        match self {
            Tool::Data | Tool::Diff => &["json", "yaml", "yml", "toml", "xml", "uxml", "asmdef", "asmref", "inputactions", "csproj", "svg", "plist"],
            Tool::Markdown => &["md", "markdown"],
            Tool::Mermaid => &["mmd", "mermaid"],
            Tool::Log => &["log", "txt"],
            Tool::Colour | Tool::Sheet | Tool::Atlas | Tool::Resize => &["png", "jpg", "jpeg", "webp", "gif", "bmp"],
            Tool::Sounds => &["wav", "ogg", "mp3", "flac", "aiff", "aif", "m4a"],
            Tool::Sql => &["db", "sqlite", "sqlite3", "db3"],
            _ => &[],
        }
    }
}

/// Keeps what was counted from some texts until one of them changes.
pub struct Memo<T>(RefCell<Option<(Vec<String>, Rc<T>)>>);

impl<T> Default for Memo<T> {
    fn default() -> Memo<T> {
        Memo(RefCell::new(None))
    }
}

impl<T> Memo<T> {
    pub fn of(&self, from: &[&str], count: impl FnOnce() -> T) -> Rc<T> {
        if let Some((key, made)) = &*self.0.borrow() && key.iter().map(String::as_str).eq(from.iter().copied()) {
            return made.clone();
        }
        let made = Rc::new(count());
        *self.0.borrow_mut() = Some((from.iter().map(|t| t.to_string()).collect(), made.clone()));
        made
    }
}

/// Where a picked file goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Goes {
    #[default]
    Tool,
    /// The right side of a comparison.
    Right,
    /// A folder is picked, for the renamer.
    Folder,
}

/// What the database answers in the background.
pub enum Answer {
    Tables(Result<Vec<(String, i64)>, String>),
    Rows(Result<Rows, String>),
}

/// How many lines, entries or differences are shown at first, and by More.
pub const SHOWN: usize = 200;

type Found = Result<Vec<Match>, String>;
type Compared = Result<Vec<Differs>, (bool, Wrong)>;

pub struct Bench {
    pub tool: Tool,
    pub craft: crate::craft::Craft,
    /// Files to pick from in the dialog, and the words that narrow them.
    pub files: Vec<PathBuf>,
    pub query: TextEdit,
    pub into: Goes,
    pub save_path: TextEdit,
    pub save_error: String,
    /// What was copied last, so its button can say so.
    pub copied: &'static str,
    pub shown: usize,

    pub data: TextEdit,
    pub form: Form,
    pub checked: Memo<Result<Node, Wrong>>,
    pub file_checked: Memo<Result<Node, Wrong>>,
    /// The project file a text came from, per tool that saves.
    pub from: [Option<PathBuf>; 3],

    pub left: TextEdit,
    pub right: TextEdit,
    pub compared: Memo<Compared>,

    pub pattern: TextEdit,
    pub flags: Flags,
    pub tried: TextEdit,
    pub with: TextEdit,
    pub found: Memo<Found>,
    pub replaced: Memo<Result<String, String>>,

    pub markdown: TextEdit,
    pub mermaid: TextEdit,

    /// The commit whose files are listed (none: what is not committed), and the open file.
    pub commit: Option<String>,
    pub changes: Vec<Change>,
    pub change: Option<Change>,
    pub diff: Vec<DiffLine>,

    pub log: Option<(String, PathBuf)>,
    pub log_cut: bool,
    pub entries: Vec<Entry>,
    pub levels: [bool; 3],
    pub log_find: TextEdit,
    pub newest: bool,
    pub entry: Option<usize>,

    pub database: Option<PathBuf>,
    pub tables: Vec<(String, i64)>,
    pub table: Option<String>,
    pub sql: TextEdit,
    /// The query whose rows are shown: the field may have been typed in since.
    pub ran: String,
    pub rows: Rows,
    pub skip: usize,
    pub sql_error: String,
    pub answer: Latest<Answer>,

    pub template: usize,
    pub name: TextEdit,
    pub space: TextEdit,
    pub second: TextEdit,

    pub outline: TextEdit,
    pub inside: TextEdit,

    pub count: usize,
    pub shape: Shape,
    pub by_time: bool,
    pub guids: String,
}

impl Default for Bench {
    fn default() -> Bench {
        let empty = || TextEdit::new("");
        Bench {
            tool: Tool::default(), craft: Default::default(),
            files: Vec::new(), query: empty(), into: Goes::Tool, save_path: empty(), save_error: String::new(), copied: "", shown: SHOWN,
            data: empty(), form: Form::Json, checked: Memo::default(), file_checked: Memo::default(), from: Default::default(),
            left: empty(), right: empty(), compared: Memo::default(),
            pattern: empty(), flags: Flags::default(), tried: empty(), with: empty(), found: Memo::default(), replaced: Memo::default(),
            markdown: empty(), mermaid: TextEdit::new(DIAGRAMS[0].1),
            commit: None, changes: Vec::new(), change: None, diff: Vec::new(),
            log: None, log_cut: false, entries: Vec::new(), levels: [true, true, false], log_find: empty(), newest: true, entry: None,
            database: None, tables: Vec::new(), table: None, sql: empty(), ran: String::new(), rows: Rows::default(), skip: 0, sql_error: String::new(), answer: Latest::default(),
            template: 0, name: empty(), space: empty(), second: empty(),
            outline: TextEdit::new(tools::OUTLINES[0].1), inside: empty(),
            count: 1, shape: Shape::default(), by_time: false, guids: String::new(),
        }
    }
}

/// Diagrams to begin with.
pub const DIAGRAMS: [(&str, &str); 6] = [
    ("Flowchart", "flowchart TD\n    start([Start]) --> door{Is the door locked?}\n    door -- yes --> key[Find the key]\n    key --> door\n    door -- no --> inside([Inside])\n"),
    ("Sequence", "sequenceDiagram\n    participant P as Player\n    participant D as Door\n    P->>D: Use\n    D-->>P: Needs a key\n    P->>D: Use the key\n    D-->>P: Opens\n"),
    ("States", "stateDiagram-v2\n    [*] --> Idle\n    Idle --> Chase: sees the player\n    Chase --> Attack: is near\n    Attack --> Chase: is far\n    Chase --> Idle: loses the player\n"),
    ("Classes", "classDiagram\n    class Item {\n        +string id\n        +int price\n        +Use()\n    }\n    class Weapon {\n        +int damage\n    }\n    Item <|-- Weapon\n"),
    ("Data", "erDiagram\n    PLAYER ||--o{ ITEM : carries\n    ITEM }o--|| KIND : is\n    PLAYER {\n        string id\n        int health\n    }\n"),
    ("Mind map", "mindmap\n  root((Level))\n    Goal\n      Main\n      Side\n    Danger\n      Enemies\n      Traps\n    Reward\n"),
];

/// The place in `from` of a tool whose text is saved.
fn slot(tool: Tool) -> Option<usize> {
    match tool {
        Tool::Data => Some(0),
        Tool::Markdown => Some(1),
        Tool::Mermaid => Some(2),
        _ => None,
    }
}

impl Bench {
    /// Another project: what belongs to the old one goes, what was typed stays.
    pub fn leave(&mut self) {
        self.answer.cancel();
        self.craft.leave();
        (self.from, self.commit, self.change, self.log, self.database, self.table, self.entry) = Default::default();
        (self.changes, self.diff, self.entries, self.tables) = Default::default();
        (self.rows, self.sql, self.ran) = (Rows::default(), TextEdit::new(""), String::new());
    }

    pub fn source(&self) -> Option<&PathBuf> {
        slot(self.tool).and_then(|i| self.from[i].as_ref())
    }

    pub fn check(&self) -> Rc<Result<Node, Wrong>> {
        self.checked.of(&[self.form.label(), &self.data.text], || formats::read(&self.data.text, self.form))
    }

    pub fn compare(&self) -> Rc<Compared> {
        self.compared.of(&[&self.left.text, &self.right.text], || {
            let read = |text: &str, right| formats::read(text, Form::guess(text).unwrap_or_default()).map_err(|e| (right, e));
            Ok(formats::differs(&read(&self.left.text, false)?, &read(&self.right.text, true)?))
        })
    }

    fn flag_word(&self) -> String {
        format!("{:?}", self.flags)
    }

    pub fn matches(&self) -> Rc<Found> {
        self.found.of(&[&self.pattern.text, &self.flag_word(), &self.tried.text], || tools::matches(&self.pattern.text, self.flags, &self.tried.text))
    }

    pub fn replacement(&self) -> Rc<Result<String, String>> {
        self.replaced.of(&[&self.pattern.text, &self.flag_word(), &self.tried.text, &self.with.text], || tools::replaced(&self.pattern.text, self.flags, &self.tried.text, &self.with.text))
    }

    /// The entries of the log that the levels and the words let through, with their places.
    pub fn log_entries(&self) -> Vec<(usize, &Entry)> {
        let words = crate::find::words(&self.log_find.text);
        let fits = |e: &Entry| {
            self.levels[e.level as usize] && (words.is_empty() || {
                let low = format!("{}\n{}", e.head, e.more.join("\n")).to_lowercase();
                words.iter().all(|w| low.contains(w.as_str()))
            })
        };
        let mut out: Vec<_> = self.entries.iter().enumerate().filter(|(_, e)| fits(e)).collect();
        if self.newest { out.reverse(); }
        out
    }

    pub fn script(&self) -> Result<(String, String), String> {
        scripts::script(&TEMPLATES[self.template], &self.name.text, &self.space.text, &self.second.text)
    }

    /// The files of the dialog that hold every word typed.
    pub fn choices(&self) -> Vec<&PathBuf> {
        let words = crate::find::words(&self.query.text);
        self.files.iter().filter(|f| { let path = slashed(f).to_lowercase(); words.iter().all(|w| path.contains(w.as_str())) }).take(60).collect()
    }
}

/// Replaces the whole text of a field as one step of its Undo.
pub(crate) fn refill(edit: &mut TextEdit, text: &str) {
    edit.undo_group(|e| {
        e.set_selection(0, e.text.len());
        e.insert(text);
        e.set_selection(0, 0);
    });
}

impl State {
    pub fn set_tool(&mut self, tool: Tool) {
        (self.bench.tool, self.bench.copied, self.bench.shown) = (tool, "", SHOWN);
        self.menu = None;
        match tool {
            Tool::Git => self.bench_git(),
            Tool::Http => self.web_load(),
            Tool::Shelf => self.shelf_load(),
            Tool::Play => if self.play.run.is_none() && self.play.live { self.play_run(); },
            Tool::Rename => { let dir = self.bench.craft.dir.clone(); self.names_in(&dir); }
            Tool::Log if self.bench.log.is_none() => if let Some((name, path)) = (self.unity_logs)().into_iter().next() { self.open_log(&name, &path) },
            _ => {}
        }
    }

    pub fn open_tool(&mut self, tool: Tool) {
        self.bench.tool = tool;
        self.set_tab(Tab::Tools);
    }

    pub fn bench_copy(&mut self, what: &'static str, text: String, tx: &mut Tx) {
        tx.copy(text);
        self.bench.copied = what;
    }

    // ── Files in and out ───────────────────────────────────────────────────────────────────

    /// Lists the files of the project the tool in use can open.
    pub fn ask_tool_file(&mut self, into: Goes) {
        if self.prompt.is_some() { return; }
        let Some(root) = &self.root else { return };
        let ends = self.bench.tool.takes();
        let mut files = crate::find::scan(root).paths;
        files.retain(|f| ends.is_empty() || f.extension().and_then(|x| x.to_str()).is_some_and(|x| ends.contains(&x.to_lowercase().as_str())));
        // CedarHub's own database lies in a hidden folder, and is a good one to look into.
        let own = Path::new(".cedarhub").join(crate::store::FILE);
        if self.bench.tool == Tool::Sql && root.path().join(&own).is_file() { files.insert(0, own); }
        (self.bench.files, self.bench.query, self.bench.into) = (files, TextEdit::new(""), into);
        self.prompt = Some(Prompt::ToolFile);
    }

    pub fn ask_tool_disk(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Open a file to look at".into(), directory: self.root.as_ref().map(|r| r.path().to_path_buf()), ..Default::default() };
        if crate::craft::list_of(self.bench.tool).is_some() {
            return tx.open_files(options, |s: &mut State, result, _| match result {
                Ok(None) => {}
                Ok(Some(paths)) => {
                    s.prompt = None;
                    for path in paths { s.tool_path(&path); }
                }
                Err(e) => s.error(format!("Cannot show the file dialog: {e}")),
            });
        }
        tx.open_file(options, |s: &mut State, result, _| match result {
            Ok(Some(path)) => s.tool_path(&path),
            Ok(None) => {}
            Err(e) => s.error(format!("Cannot show the file dialog: {e}")),
        });
    }

    /// Opens a file from anywhere on this computer in the tool in use. It is only read.
    pub fn tool_path(&mut self, path: &Path) {
        if let Some(rel) = self.root.as_ref().and_then(|r| r.rel_of(path)) {
            return self.tool_file(&rel);
        }
        if crate::craft::list_of(self.bench.tool).is_none() { self.prompt = None; }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match self.bench.tool {
            Tool::Log => self.open_log(&name, path),
            Tool::Sql => self.open_database(path.to_path_buf()),
            Tool::Colour | Tool::Sheet | Tool::Atlas | Tool::Resize | Tool::Sounds => self.craft_open(&name, path, None),
            _ => {
                let read = path.parent().ok_or_else(|| "This is no file.".to_string()).and_then(|dir| Root::open(dir).and_then(|r| r.read_text(Path::new(&name))).map_err(|e| e.to_string()));
                match read {
                    Ok(text) => self.tool_text(&name, text, None),
                    Err(e) => self.error(e),
                }
            }
        }
    }

    /// Opens a file of the project in the tool in use.
    pub fn tool_file(&mut self, rel: &Path) {
        // Where several files are taken the dialog stays open, and a second press drops one.
        if self.bench.into == Goes::Folder { return self.names_in(rel); }
        if crate::craft::list_of(self.bench.tool).is_none() { self.prompt = None; }
        let Some(root) = self.root.clone() else { return };
        let path = match root.file_path(rel) {
            Ok(path) => path,
            Err(e) => return self.error(e),
        };
        match self.bench.tool {
            Tool::Log => self.open_log(&slashed(rel), &path),
            Tool::Sql => self.open_database(path),
            Tool::Colour | Tool::Sheet | Tool::Atlas | Tool::Resize | Tool::Sounds => self.craft_open(&slashed(rel), &path, Some(rel.to_path_buf())),
            _ => match root.read_text(rel) {
                Ok(text) => self.tool_text(&slashed(rel), text, Some(rel.to_path_buf())),
                Err(e) => self.error(e),
            },
        }
    }

    fn tool_text(&mut self, name: &str, text: String, rel: Option<PathBuf>) {
        let b = &mut self.bench;
        let edit = TextEdit::new(&text);
        match b.tool {
            Tool::Diff => if b.into == Goes::Right { b.right = edit } else { b.left = edit },
            Tool::Data => (b.data, b.form) = (edit, Form::of(name).or_else(|| Form::guess(&text)).unwrap_or_default()),
            Tool::Markdown => b.markdown = edit,
            Tool::Mermaid => b.mermaid = edit,
            Tool::Regex => b.tried = edit,
            _ => return,
        }
        if let Some(i) = slot(b.tool) { b.from[i] = rel; }
    }

    /// Asks where the text of the tool in use is saved: the file it came from at first.
    pub fn ask_tool_save(&mut self) {
        if self.prompt.is_some() { return; }
        let craft = self.craft_usual();
        let b = &mut self.bench;
        let usual = match b.tool {
            Tool::Data => format!("Docs/data.{}", b.form.ext()),
            Tool::Markdown => "Docs/note.md".to_string(),
            Tool::Mermaid => "Docs/diagram.mmd".to_string(),
            Tool::Http => match &self.web.reply { Some(r) => format!("Docs/response.{}", r.ext()), None => return },
            _ => match craft { Some(path) => path, None => return },
        };
        b.save_path = TextEdit::new(b.source().map_or(usual, |p| slashed(p)));
        b.save_error.clear();
        self.prompt = Some(Prompt::ToolSave);
    }

    /// Saves the text into the file named. A new file is written at once; one that is there
    /// goes through the list of an export, which says what would be replaced.
    pub fn tool_save(&mut self) {
        let Some(root) = self.root.clone() else { return };
        let tool = self.bench.tool;
        let typed = self.bench.save_path.text.trim().to_string();
        if self.craft_usual().is_some() {
            let typed = if typed.to_lowercase().ends_with(".png") { typed } else { format!("{typed}.png") };
            match self.named(&root, &typed) {
                Ok(rel) => { self.prompt = None; self.craft_save(rel) }
                Err(e) => self.bench.save_error = e,
            }
            return;
        }
        let body = match tool {
            Tool::Data => Body::Text(self.bench.data.text.clone()),
            Tool::Markdown => Body::Text(self.bench.markdown.text.clone()),
            Tool::Http => Body::Bytes(self.web.reply.as_ref().map(|r| r.body.clone()).unwrap_or_default()),
            _ => Body::Text(self.bench.mermaid.text.clone()),
        };
        let rel = match self.named(&root, &typed) {
            Ok(rel) => rel,
            Err(e) => { self.bench.save_error = e; return; }
        };
        self.prompt = None;
        if let Some(i) = slot(tool) { self.bench.from[i] = Some(rel.clone()); }
        if root.size(&rel).is_some() {
            if self.doc.as_ref().is_some_and(|d| d.rel == rel && d.dirty()) {
                return self.error(format!("{} is open in Project Files with unsaved changes. Save or discard them first.", slashed(&rel)));
            }
            return self.ask_export(format!("The text of {} into a file that is there already.", tool.label()), false, vec![(rel, body)]);
        }
        match crate::exports::write(&root, &rel, &body) {
            Ok(()) => {
                self.rebuild_rows();
                self.notice = Some(Notice::Info(format!("Saved {}", slashed(&rel))));
            }
            Err(e) => self.error(e),
        }
    }

    /// The path in the project that was typed, when a file may be written there.
    fn named(&self, root: &Root, typed: &str) -> Result<PathBuf, String> {
        let rel = PathBuf::from(typed.replace('\\', "/"));
        if typed.is_empty() || typed.ends_with('/') || rel.is_absolute() { return Err("Type a path in the project, such as Docs/data.json.".to_string()); }
        for part in rel.iter() { Root::check_name(&part.to_string_lossy()).map_err(|e: FsError| e.to_string())?; }
        if self.locked(&rel) { return Err("This folder belongs to the Unity project and is read-only here.".to_string()); }
        if root.path().join(&rel).is_dir() { return Err("There is a folder of this name.".to_string()); }
        Ok(rel)
    }

    // ── JSON, YAML, TOML, XML ──────────────────────────────────────────────────────────────

    /// `rel`, when CedarHub may write a file there.
    pub(crate) fn writable(&self, rel: &Path) -> Result<PathBuf, String> {
        let root = self.root.as_ref().ok_or("Choose a project folder first.")?;
        self.named(root, &slashed(rel))
    }

    pub fn data_tidy(&mut self) {
        match formats::tidy(&self.bench.data.text, self.bench.form) {
            Ok((text, whole)) => {
                refill(&mut self.bench.data, &text);
                if !whole { self.notice = Some(Notice::Info("Only spaces and blank lines were tidied, so comments and the writing of values stay.".to_string())); }
            }
            Err(e) => self.error(e),
        }
    }

    pub fn data_tight(&mut self) {
        match formats::json(&self.bench.data.text) {
            Ok(node) => refill(&mut self.bench.data, &formats::to_json(&node, true)),
            Err(e) => self.error(e),
        }
    }

    /// Turns the text into another form. Comments have no place in the value and go.
    pub fn data_turn(&mut self, to: Form) {
        let made = formats::read(&self.bench.data.text, self.bench.form).map_err(|e| e.to_string()).and_then(|node| formats::write(&node, to));
        match made {
            Ok(text) => {
                let lost = self.bench.form != Form::Json && self.bench.data.text.contains(if self.bench.form == Form::Xml { "<!--" } else { "#" });
                refill(&mut self.bench.data, &text);
                self.bench.form = to;
                // It is another text now: Save does not go over the file it came from.
                self.bench.from[0] = None;
                self.notice = Some(Notice::Info(format!("Now {}.{} Undo brings the text back.", to.label(), if lost { " Comments have no place in a value and are gone." } else { "" })));
            }
            Err(e) => self.error(e),
        }
    }

    /// Puts the caret where the mistake is.
    pub fn data_go(&mut self, tx: &mut Tx) {
        let Err(Wrong { at: Some(at), .. }) = &*self.bench.check() else { return };
        let byte = formats::byte_of(&self.bench.data.text, *at);
        self.bench.data.set_selection(byte, byte);
        tx.focus("tool-data", true);
    }

    /// The data file open in Project Files: its form, and what is wrong in it.
    pub fn doc_check(&self) -> Option<(Form, Rc<Result<Node, Wrong>>)> {
        let doc = self.doc.as_ref()?;
        let form = Form::of(&doc.name)?;
        Some((form, self.bench.file_checked.of(&[form.label(), &doc.edit.text], || formats::read(&doc.edit.text, form))))
    }

    pub fn doc_go(&mut self, tx: &mut Tx) {
        let Some((_, checked)) = self.doc_check() else { return };
        if let (Err(Wrong { at: Some(at), .. }), Some(doc)) = (&*checked, self.doc.as_mut()) {
            let byte = formats::byte_of(&doc.edit.text, *at);
            doc.edit.set_selection(byte, byte);
            tx.focus("editor", true);
        }
    }

    /// Tidies the data file open in Project Files. Like typing, nothing is written before Save.
    pub fn doc_tidy(&mut self) {
        let Some(doc) = self.doc.as_mut() else { return };
        let Some(form) = Form::of(&doc.name) else { return };
        match formats::tidy(&doc.edit.text, form) {
            Ok((text, _)) => refill(&mut doc.edit, &text),
            Err(e) => self.error(e),
        }
    }

    // ── Git ────────────────────────────────────────────────────────────────────────────────

    /// Reads the commits and what is not committed, and shows the changes of the commit in hand.
    pub fn bench_git(&mut self) {
        self.refresh_commits();
        if self.bench.commit.as_ref().is_some_and(|h| !self.commits.iter().any(|c| c.hash == *h)) { self.bench.commit = None; }
        let commit = self.bench.commit.clone();
        self.show_commit(commit);
    }

    pub fn show_commit(&mut self, hash: Option<String>) {
        let Some(repo) = self.repo.clone() else {
            (self.bench.changes, self.bench.change, self.bench.diff) = Default::default();
            return;
        };
        let changes = match &hash {
            Some(hash) => crate::gitlog::files(&repo, std::slice::from_ref(hash)).map(|f| f.into_iter().next().unwrap_or_default()),
            None => crate::gitlog::changes(&repo),
        };
        let kept = self.bench.change.take().filter(|_| hash == self.bench.commit);
        (self.bench.commit, self.bench.diff) = (hash, Vec::new());
        match changes {
            Ok(changes) => {
                let next = kept.and_then(|k| changes.iter().find(|c| c.path == k.path).cloned()).or_else(|| changes.first().cloned());
                self.bench.changes = changes;
                if let Some(next) = next { self.open_change(next); }
            }
            Err(e) => { self.bench.changes.clear(); self.error(e) }
        }
    }

    pub fn open_change(&mut self, change: Change) {
        let Some(repo) = self.repo.clone() else { return };
        self.bench.shown = SHOWN;
        match crate::gitlog::diff(&repo, self.bench.commit.as_deref(), &change.path, change.what == '?') {
            Ok(diff) => self.bench.diff = tools::diff_lines(&diff),
            Err(e) => self.bench.diff = vec![DiffLine { side: tools::Side::Head, old: None, new: None, text: e }],
        }
        self.bench.change = Some(change);
    }

    // ── Logs ───────────────────────────────────────────────────────────────────────────────

    pub fn open_log(&mut self, name: &str, path: &Path) {
        match tools::tail(path) {
            Ok((text, cut)) => {
                let b = &mut self.bench;
                (b.entries, b.log_cut, b.entry, b.shown) = (tools::entries(&text), cut, None, SHOWN);
                b.log = Some((name.to_string(), path.to_path_buf()));
            }
            Err(e) => self.error(format!("Cannot read {name}: {e}")),
        }
    }

    pub fn log_again(&mut self) {
        if let Some((name, path)) = self.bench.log.clone() { self.open_log(&name, &path); }
    }

    /// The script of the game an entry names (`Assets/...cs`), when it is in the project.
    pub fn log_file(&self, e: &Entry) -> Option<PathBuf> {
        let root = self.root.as_ref()?;
        std::iter::once(&e.head).chain(&e.more).find_map(|line| {
            let from = line.find("Assets/")?;
            let to = from + line[from..].find(".cs")? + 3;
            self.game_dirs.iter().map(|d| d.parent().filter(|_| d.ends_with("Assets")).unwrap_or(d).join(&line[from..to])).find(|rel| root.size(rel).is_some())
        })
    }

    // ── SQLite ─────────────────────────────────────────────────────────────────────────────

    pub fn open_database(&mut self, path: PathBuf) {
        let b = &mut self.bench;
        (b.tables, b.table, b.sql, b.ran, b.rows, b.skip) = (Vec::new(), None, TextEdit::new(""), String::new(), Rows::default(), 0);
        b.sql_error.clear();
        b.database = Some(path.clone());
        b.answer.request(path, |path| Answer::Tables(tools::tables(&path)));
    }

    pub fn open_table(&mut self, name: &str) {
        self.bench.table = Some(name.to_string());
        self.bench.sql = TextEdit::new(format!("SELECT * FROM {}", tools::named(name)));
        self.run_sql();
    }

    pub fn run_sql(&mut self) {
        self.bench.ran = self.bench.sql.text.trim().to_string();
        self.sql_page(0);
    }

    pub fn sql_page(&mut self, skip: usize) {
        let b = &mut self.bench;
        let Some(path) = b.database.clone().filter(|_| !b.ran.is_empty()) else { return };
        b.skip = skip;
        b.answer.request((path, b.ran.clone(), skip), |(path, sql, skip)| Answer::Rows(tools::query(&path, &sql, skip)));
    }

    /// Lands what the database answered; true when it did.
    pub fn bench_poll(&mut self) -> bool {
        let drawn = self.craft_poll();
        let Some(answer) = self.bench.answer.take() else { return drawn };
        let b = &mut self.bench;
        b.sql_error.clear();
        match answer {
            Answer::Tables(Ok(tables)) => {
                let first = tables.iter().find(|(_, n)| *n > 0).or(tables.first()).map(|(n, _)| n.clone());
                b.tables = tables;
                if let Some(first) = first { self.open_table(&first); }
            }
            Answer::Rows(Ok(rows)) => b.rows = rows,
            Answer::Tables(Err(e)) => b.sql_error = e,
            Answer::Rows(Err(e)) => (b.sql_error, b.rows) = (e, Rows::default()),
        }
        true
    }

    // ── Made anew ──────────────────────────────────────────────────────────────────────────

    pub fn set_template(&mut self, i: usize) {
        self.bench.template = i;
        self.bench.second = TextEdit::new(TEMPLATES[i].second.map_or("", |s| s.1));
    }

    /// The script into the game's `Assets/CedarHub/Scripts` (or `Scripts` of a project
    /// without Unity), after the usual list of files.
    pub fn write_script(&mut self) {
        let (file, text) = match self.bench.script() { Ok(made) => made, Err(e) => return self.error(e) };
        let (mut dir, unity) = self.export_dir("Scripts", "Scripts");
        if TEMPLATES[self.bench.template].editor { dir = dir.join("Editor"); }
        self.ask_export("A C# script for the game.".to_string(), unity, vec![(dir.join(file), Body::Text(text))]);
    }

    /// The folders of the outline with whether each is there already.
    pub fn planned_folders(&self) -> Result<Vec<(PathBuf, bool)>, String> {
        let root = self.root.as_ref().ok_or("Choose a project folder first.")?;
        let inside = self.bench.inside.text.trim().trim_matches('/');
        let base = if inside.is_empty() { PathBuf::new() } else { self.named_dir(inside)? };
        let mut out: Vec<(PathBuf, bool)> = base.ancestors().filter(|a| !a.as_os_str().is_empty()).map(|a| (a.to_path_buf(), false)).collect();
        out.reverse();
        out.extend(tools::outline(&self.bench.outline.text)?.into_iter().map(|p| (base.join(p), false)));
        for (rel, there) in &mut out {
            if self.locked(rel) { return Err(format!("{} belongs to the Unity project and is read-only here.", slashed(rel))); }
            let at = root.path().join(&rel);
            if at.is_file() { return Err(format!("{} is a file already.", slashed(rel))); }
            *there = at.is_dir();
        }
        Ok(out)
    }

    fn named_dir(&self, typed: &str) -> Result<PathBuf, String> {
        let rel = PathBuf::from(typed);
        for part in rel.iter() { Root::check_name(&part.to_string_lossy()).map_err(|e| e.to_string())?; }
        Ok(rel)
    }

    /// Makes the folders that are not there. Nothing that is there is touched.
    pub fn make_folders(&mut self) {
        let Some(root) = self.root.clone() else { return };
        let planned = match self.planned_folders() { Ok(planned) => planned, Err(e) => return self.error(e) };
        let mut made = 0;
        for (rel, _) in planned.iter().filter(|(_, there)| !there) {
            let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match root.create_dir(rel.parent().unwrap_or(Path::new("")), &name) {
                Ok(_) => made += 1,
                Err(e) => { self.error(format!("{e}. {made} folders were made.")); break; }
            }
        }
        self.rebuild_rows();
        if !matches!(self.notice, Some(Notice::Error(_))) { self.notice = Some(Notice::Info(format!("Folders made: {made}"))); }
    }

    pub fn make_guids(&mut self) {
        self.bench.guids = tools::guids(self.bench.count, self.bench.shape, self.bench.by_time);
        self.bench.copied = "";
    }
}

/// The levels of a log with how many entries each has.
pub fn counts(entries: &[Entry]) -> [(Level, usize); 3] {
    Level::ALL.map(|l| (l, entries.iter().filter(|e| e.level == l).map(|e| e.times).sum()))
}
