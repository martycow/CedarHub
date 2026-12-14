//! Application state and actions. Views only read this state and call these actions.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::keys::Credentials;
use rune::{FileDialogOptions, FontSmoothing, Image, ImageCache, Latest, Pixels, Player, PlayerState, TextEdit, Tx, Waker};

use crate::ai::{self, Ask, KeyOp, KeyState, Mode, Provider};

use crate::markdown::{self, Format};
use crate::settings::{H1_STEPS, H2_STEPS, Settings, Smoothing, TREE_WIDTH};
use crate::document;
use crate::media;
use crate::model::{self, Mesh};
use crate::store::{Action, Block, BlockSort, BlockVersion, Document, Kind, Linked, Proposal, Section, Store, Tag, Task};
use crate::workspace::{self, Delete, MAX_IMAGE_BYTES, MAX_MODEL_BYTES, Root};

/// One visible line of the project tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub rel: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub open: bool,
    /// A file CedarHub cannot show (an unsupported format, such as `.psd`).
    pub unsupported: bool,
}

/// Whether CedarHub can show the file `rel`: a picture, sound, video or model it reads (or one
/// Blender converts for it), or text within the editor's limit. Told by the name where the
/// name says it, else by the first bytes of the file.
pub fn previewable(root: &Root, rel: &Path) -> bool {
    let name = rel.to_string_lossy();
    if is_image(&name) || is_sound(&name) || is_video(&name) || model::is_model(&name) || crate::blender::converts(&name) {
        return true;
    }
    if model::is_foreign_model(&name) {
        return false;
    }
    let Ok((size, head)) = root.sniff(rel, 2048) else { return false };
    if size > crate::workspace::MAX_TEXT_BYTES || head.contains(&0) {
        return false;
    }
    // A cut in the middle of a character at the end of the sample is still text.
    match std::str::from_utf8(&head) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none() && head.len() - e.valid_up_to() < 4,
    }
}

/// The open text document.
pub struct Doc {
    pub rel: PathBuf,
    pub name: String,
    pub edit: TextEdit,
    /// Editor text at the last load or save; the document is dirty when the editor differs.
    baseline: String,
    /// File content at the last load or save, to notice changes made outside the app.
    disk: String,
    /// The file uses CRLF line ends; the editor works with LF and Save converts back.
    pub crlf: bool,
}

impl Doc {
    pub fn dirty(&self) -> bool {
        self.edit.text != self.baseline
    }

    /// The text as it was saved or loaded last.
    pub fn baseline(&self) -> &str {
        &self.baseline
    }

    fn output(&self) -> String {
        if self.crlf { self.edit.text.replace('\n', "\r\n") } else { self.edit.text.clone() }
    }
}

/// The sections of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    /// What the game is, its screenshots and the dashboard of the project.
    Overview,
    Files,
    Tasks,
    Blocks,
    Documents,
    /// What AI clients proposed through the MCP server, waiting for Apply or Reject.
    Inbox,
    /// Numbers about the tracker, the design texts and the project's files. Read-only.
    Stats,
    Tools,
    /// The gallery: pictures, sounds, videos and models by folder.
    Media,
    /// Everything that generates media with AI: pictures, 3D models, sounds, music. For
    /// concepts and prototypes only, which is what its label says.
    Generate,
    /// The dev log: what happened on each day (tasks, commits, generated files). Read-only.
    Log,
    /// Boards: free canvases of pictures and notes (moodboards).
    Boards,
    /// World maps: places of the game joined by paths.
    Maps,
    Resources,
    /// Dialogues: lines and choices with conditions.
    Dialogues,
    /// Tables of items, enemies, quests and balance.
    Data,
    /// The texts of the game in two languages.
    Texts,
    /// The music of the game: written here, played on a synth, laid in layers and states.
    Music,
}

/// The size of a board's canvas, in points, and the grid its items snap to.
/// The id of the draft that holds the page of a category of blocks: this prefix, then the
/// category's name in lower case.
pub const CATEGORY_PAGE: &str = "category:";

pub const BOARD_SIZE: (f32, f32) = (5280.0, 3520.0);
pub const BOARD_GRID: f32 = 11.0;
/// The size of a thing on a board.
pub const BOARD_ITEM: (f32, f32) = (176.0, 154.0);

/// One day, week or month of the dev log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Day {
    /// The day (`YYYY-MM-DD`, local), the week (`YYYY-Www`) or the month (`YYYY-MM`). Its note
    /// goes by this name.
    pub date: String,
    /// The first and the last day of a week or a month.
    pub span: Option<(String, String)>,
    /// Tasks marked done and tasks made on the day: (number, title, id).
    pub done: Vec<(i64, String, String)>,
    pub added: Vec<(i64, String, String)>,
    pub commits: Vec<crate::gitlog::Commit>,
    /// Files of the folder generated media is saved into that were written on the day.
    pub generated: Vec<PathBuf>,
    /// The seconds spent in the focus mode.
    pub focus: i64,
    /// The day's note, `devlog/<date>.md`, when it exists.
    pub note: Option<PathBuf>,
}

impl Day {
    /// The name with the days it covers.
    pub fn title(&self) -> String {
        match &self.span {
            Some((from, to)) => format!("{} ({from} to {to})", self.date),
            None => self.date.clone(),
        }
    }

    /// The day as Markdown: the start of its note.
    pub fn markdown(&self) -> String {
        let mut out = format!("# Dev log {}\n", self.title());
        let tasks = |list: &[(i64, String, String)]| list.iter().map(|(n, title, _)| format!("- #{n} {title}\n")).collect::<String>();
        if !self.done.is_empty() {
            out.push_str(&format!("\n## Done\n\n{}", tasks(&self.done)));
        }
        if !self.added.is_empty() {
            out.push_str(&format!("\n## New tasks\n\n{}", tasks(&self.added)));
        }
        if !self.commits.is_empty() {
            out.push_str("\n## Commits\n\n");
            for c in &self.commits {
                out.push_str(&format!("- `{}` {} ({})\n", c.hash, c.subject, c.time));
            }
        }
        if !self.generated.is_empty() {
            out.push_str("\n## Generated\n\n");
            for rel in &self.generated {
                out.push_str(&format!("- {}\n", workspace::slashed(rel)));
            }
        }
        if self.focus > 0 {
            out.push_str(&format!("\n## Focus\n\n{}\n", crate::focus::spoken(self.focus)));
        }
        out.push_str("\n## Notes\n\n");
        out
    }
}

/// The folder the notes of the dev log are written into.
pub const LOG_DIR: &str = "devlog";
/// How many days back the dev log looks, and how many when it stands by weeks or by months;
/// the week or month that day falls into is shown whole.
pub const LOG_DAYS: i64 = 30;
pub const LOG_WEEKS_DAYS: i64 = 12 * 7;
pub const LOG_MONTHS_DAYS: i64 = 365;

/// What the Log tab shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogView {
    /// A card per day with everything that happened.
    #[default]
    Days,
    /// The same per week (from Monday) and per month.
    Weeks,
    Months,
    /// The commits of the repository, to look through and to make a dev log from.
    Commits,
}

/// The Log tab's commits: what is shown, ticked and looked into.
#[derive(Clone, Debug, Default)]
pub struct CommitDesk {
    /// Only commits of the last this many days; `None` for all that were read.
    pub days: Option<i64>,
    pub picked: BTreeSet<String>,
    /// The commit ticked last, where a range picked with Shift starts.
    anchor: Option<String>,
    /// The commit that is open, with the files it changed.
    pub open: Option<(String, Vec<crate::gitlog::Change>)>,
    pub shown: usize,
    /// The working folder, read in the background when the tab opens.
    pub status: Option<crate::gitlog::Status>,
}

/// The periods the commits are narrowed to.
pub const COMMIT_DAYS: [Option<i64>; 4] = [Some(7), Some(30), Some(90), None];

/// How the tasks are shown while none is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskView {
    #[default]
    Board,
    List,
    Timeline,
    Milestones,
}

/// What the board and the list of tasks are narrowed to, apart from a tag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskOnly {
    #[default]
    All,
    Overdue,
    /// Due in the next seven days.
    Soon,
    High,
}

impl TaskOnly {
    pub const ALL: [(TaskOnly, &'static str, &'static str); 4] = [
        (TaskOnly::All, "all", "Every task"), (TaskOnly::Overdue, "overdue", "Overdue"), (TaskOnly::Soon, "soon", "Due in 7 days"), (TaskOnly::High, "high", "High priority"),
    ];
}

/// The order of the tasks of a column and of the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskSort {
    #[default]
    Priority,
    Due,
    Newest,
    Title,
}

impl TaskSort {
    pub const ALL: [(TaskSort, &'static str, &'static str); 4] = [
        (TaskSort::Priority, "priority", "Priority"), (TaskSort::Due, "due", "Due date"), (TaskSort::Newest, "newest", "Newest first"), (TaskSort::Title, "title", "Title"),
    ];
}

/// The timeline: its first day, how many days it spans, and a row per task with a due date:
/// (task, the day its bar starts, the day it is due), days counted from the first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Timeline {
    pub start: String,
    pub days: i64,
    pub today: i64,
    pub rows: Vec<(Task, i64, i64)>,
    /// Open tasks without a due date: they have no place on the line.
    pub undated: usize,
}

/// The longest span the timeline draws, in days.
pub const TIMELINE_DAYS: i64 = 126;

impl Tab {
    /// The sections in the order of the strip (user request 2026-12-12), the first one shown
    /// when the app starts.
    pub const ALL: [Tab; 18] = [Tab::Overview, Tab::Files, Tab::Tasks, Tab::Inbox, Tab::Blocks, Tab::Boards, Tab::Maps, Tab::Resources, Tab::Documents, Tab::Dialogues, Tab::Data, Tab::Texts, Tab::Music, Tab::Media, Tab::Log, Tab::Stats, Tab::Tools, Tab::Generate];

    /// The name on the strip.
    pub fn label(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Files => "Project Files",
            Tab::Tasks => "Tasks",
            Tab::Inbox => "Inbox",
            Tab::Blocks => "Blocks",
            Tab::Boards => "Boards",
            Tab::Maps => "World Maps",
            Tab::Resources => "Resources",
            Tab::Documents => "GDD",
            Tab::Dialogues => "Dialogues",
            Tab::Data => "Data Tables",
            Tab::Texts => "Localization",
            Tab::Music => "Music",
            Tab::Media => "Media",
            Tab::Log => "Log",
            Tab::Stats => "Stats",
            Tab::Tools => "Tools",
            // What is made here is for concepts and prototypes, never the final game's assets.
            Tab::Generate => "AI Concepts",
        }
    }

    /// The name its element goes by, which stays when the label changes.
    pub fn id(self) -> &'static str {
        match self {
            Tab::Files => "Files",
            Tab::Generate => "Generate",
            Tab::Maps => "Maps",
            Tab::Data => "Data",
            Tab::Texts => "Texts",
            Tab::Music => "Music",
            other => other.label(),
        }
    }

    /// Sections with nothing to save: every change in them is written at once.
    pub fn immediate(self) -> bool {
        matches!(self, Tab::Documents | Tab::Inbox | Tab::Stats | Tab::Media | Tab::Generate | Tab::Log | Tab::Boards | Tab::Maps | Tab::Resources | Tab::Dialogues | Tab::Data | Tab::Texts | Tab::Music | Tab::Tools)
    }

    /// The kind of boards a section shows: moodboards (`mood`) or world maps (`map`).
    pub fn canvas(self) -> Option<&'static str> {
        match self {
            Tab::Boards => Some("mood"),
            Tab::Maps => Some("map"),
            _ => None,
        }
    }

    /// The kind of record a section lists.
    pub fn kind(self) -> Option<Kind> {
        match self {
            Tab::Overview | Tab::Files | Tab::Documents | Tab::Inbox | Tab::Stats | Tab::Media | Tab::Generate | Tab::Log | Tab::Boards | Tab::Maps | Tab::Resources | Tab::Dialogues | Tab::Data | Tab::Texts | Tab::Music | Tab::Tools => None,
            Tab::Tasks => Some(Kind::Task),
            Tab::Blocks => Some(Kind::Block),
        }
    }
}

/// The task or block open for editing. Its text fields reach the database on Save; status
/// and priority are written when they are picked.
pub struct Draft {
    pub id: String,
    pub kind: Kind,
    pub title: TextEdit,
    /// Task notes or block body, Markdown.
    pub body: TextEdit,
    /// Task: the due date (`YYYY-MM-DD` or empty). Block: the category.
    pub extra: TextEdit,
    /// Task: what keeps it from being done.
    pub blocked: TextEdit,
    baseline: [String; 3],
    blocked_kept: String,
    pub links: Vec<Linked>,
}

impl Draft {
    fn new(id: &str, kind: Kind, title: &str, body: &str, extra: &str) -> Draft {
        let edit = |text: &str| {
            let mut e = TextEdit::new(text);
            e.set_selection(0, 0);
            e
        };
        Draft { id: id.to_string(), kind, title: edit(title), body: edit(body), extra: edit(extra), baseline: [title.to_string(), body.to_string(), extra.to_string()], blocked: edit(""), blocked_kept: String::new(), links: Vec::new() }
    }

    /// Every field, and every field as it was saved last, in one order.
    pub fn texts(&self) -> Vec<String> {
        [&self.title, &self.body, &self.extra, &self.blocked].map(|e| e.text.clone()).to_vec()
    }
    pub fn saved_texts(&self) -> Vec<String> {
        self.baseline.iter().chain([&self.blocked_kept]).cloned().collect()
    }

    /// The same with what blocks the task.
    fn blocked_by(self, why: &str) -> Draft {
        Draft { blocked: TextEdit::new(why), blocked_kept: why.to_string(), ..self }
    }

    pub fn dirty(&self) -> bool {
        [&self.title.text, &self.body.text, &self.extra.text] != [&self.baseline[0], &self.baseline[1], &self.baseline[2]] || self.blocked.text.trim() != self.blocked_kept
    }
}

/// The open file that is not text: a picture, a sound, a video or a 3D model.
pub struct Asset {
    pub rel: PathBuf,
    pub name: String,
    pub kind: AssetKind,
    /// Width and height in pixels; zero for anything but a picture.
    pub size: [u32; 2],
    /// File size in bytes.
    pub bytes: usize,
}

pub enum AssetKind {
    Image(Image),
    /// A sound or a video and the redraw ticker that runs while it plays.
    Sound(Player, Ticker),
    Video(Player, Ticker),
    Model(Box<ModelView>),
    /// A format CedarHub names but cannot show (FBX, .blend); it opens in its own application.
    Foreign,
}

impl AssetKind {
    pub fn player(&self) -> Option<&Player> {
        match self {
            AssetKind::Sound(p, _) | AssetKind::Video(p, _) => Some(p),
            _ => None,
        }
    }

    /// A word for the status bar.
    pub fn label(&self) -> &'static str {
        match self {
            AssetKind::Image(_) => "Image",
            AssetKind::Sound(..) => "Sound",
            AssetKind::Video(..) => "Video",
            AssetKind::Model(_) | AssetKind::Foreign => "3D model",
        }
    }
}

/// The "ghost" of a dragged file or card: a small copy that follows the pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ghost {
    pub label: String,
    /// The picture whose thumbnail the ghost shows (a gallery tile).
    pub thumb: Option<PathBuf>,
    /// A file (the ghost shows the file icon) and not a task card.
    pub file: bool,
    /// How many more files move with it.
    pub more: usize,
}

/// A 3D model in the viewer: its triangles, how it is turned and the picture drawn from that.
pub struct ModelView {
    pub mesh: Mesh,
    pub view: model::View,
    pub pixels: Pixels,
    /// The size of the picture, in pixels of the screen once the viewer is laid out.
    size: (usize, usize),
}

impl ModelView {
    /// The longest side of the picture; a larger viewer scales it up.
    const SIDE: f32 = 1800.0;

    fn new(mesh: Mesh) -> ModelView {
        let view = ModelView { mesh, view: model::View::default(), pixels: Pixels::new(), size: (960, 720) };
        view.draw(true);
        view
    }

    /// Draws the model; not `fine` while it is being turned. A clear ground, so the model
    /// sits on the paper like a picture.
    fn draw(&self, fine: bool) {
        let (w, h) = self.size;
        self.pixels.set(w as u32, h as u32, model::render(&self.mesh, self.view, w, h, if fine { model::FINE } else { 1 }, [0x6f, 0xa5, 0x8a]));
    }
}

/// Wakes the window a few times a second while a clip plays, so its time is redrawn. It stops
/// when dropped.
pub struct Ticker(Arc<std::sync::atomic::AtomicBool>);

impl Ticker {
    fn start(waker: Option<Waker>) -> Ticker {
        let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
        if let Some(waker) = waker {
            let flag = alive.clone();
            std::thread::spawn(move || {
                while flag.load(std::sync::atomic::Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    waker();
                }
            });
        }
        Ticker(alive)
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

pub use crate::media::{is_image, is_sound, is_video};

/// What a name typed into the name dialog is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameOp {
    /// A new file in this folder.
    NewFile(PathBuf),
    /// A new folder in this folder.
    NewDir(PathBuf),
    Rename(PathBuf),
    /// A new title for the design document with this id.
    RenameDocument(String),
}

/// Something the user asked for that would drop unsaved changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    Open(PathBuf),
    /// Open this task or block for editing.
    Record(Kind, String),
    /// Close the open task and show the board again.
    Board,
    ChooseRoot,
    /// Open this folder as the project: one of the last projects.
    OpenRoot(PathBuf),
    /// Open the new project wizard; its Create changes the project.
    NewProject,
    Close,
    Quit,
}

/// The kinds of record that open in an editor with Save: one may be open per kind.
pub const RECORD_KINDS: [Kind; 2] = [Kind::Task, Kind::Block];


/// The project folder that files attached from outside the project are copied into.
pub const ATTACHMENTS: &str = "attachments";
/// How many pictures the picture picker shows at first, and adds with More.
pub const PICTURE_PAGE: usize = 24;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prompt {
    /// Tools: picks a file to open, or names one to save into.
    ToolFile,
    ToolSave,
    /// Heights of a map for Unity: how large it is there. Then heights from a file.
    TerrainOut,
    TerrainIn,
    /// Blocks as Markdown files: what would be written is shown.
    Mirror,
    /// Quick capture: an idea, a task, a bug or a decision is typed.
    Capture,
    /// Waits for Restore or Cancel before this copy takes the place of the project database.
    RestoreCopy(PathBuf),
    /// Text an earlier run left unsaved ([`crate::safety::Safety::found`]): each is restored or let go.
    Recover,
    /// The document is dirty and `Intent` waits for Save, Discard or Cancel.
    Unsaved(Intent),
    /// The file changed on disk since it was loaded; Save waits for Overwrite, Reload or Cancel.
    Conflict,
    /// Waits for a name in [`State::name_edit`], then Create / Rename or Cancel.
    Name(NameOp),
    /// Waits for Delete or Cancel before deleting this entry.
    Delete(PathBuf),
    /// Waits for Delete or Cancel before deleting this task or block.
    DeleteRecord(Kind, String),
    /// Waits for a pick of what to link the open task or block to.
    Link,
    /// The tag editor: the tags of tasks and of files, each renamed, recoloured or deleted.
    Tags,
    /// Shows [`State::versions`] of the open block; waits for Restore or Close.
    History,
    /// Waits for a pick of the block to add to the open design document.
    AddSection,
    /// Waits for Delete or Cancel before deleting this design document.
    DeleteDocument(String),
    /// The exported file exists already; waits for Replace or Cancel.
    ExportOver(PathBuf),
    /// The AI request in [`State::ai_job`]: confirm, wait, then review the reply.
    Ai,
    /// The block presets: pick one, add its blocks, or save the project's blocks as one.
    Presets,
    /// The Unity editor's tools in [`State::unity_editor`]: connect, pick, confirm, read the answer.
    UnityEditor,
    /// Waits for Delete or Cancel before deleting these gallery files.
    DeleteMany(Vec<PathBuf>),
    /// Waits for a rule in [`State::batch_rule`] to rename these gallery files by.
    BatchRename(Vec<PathBuf>),
    /// Waits for Copy or Cancel before the open asset is copied into the Unity project.
    ToUnity(PathBuf),
    /// Waits for Import or Cancel before the open model is imported into the running Blender.
    ToBlender(PathBuf),
    /// Waits for a pick of the folder this file moves into.
    MoveTo(PathBuf),
    /// Waits for a pick of the folder generated files are saved into.
    SaveInto,
    /// The dialog of a new task, [`State::new_task`].
    NewTask,
    /// The picker of a picture to put into the text of the editor.
    Picture,
    /// The picker of what the picture form takes from the project.
    Sources,
    /// The command palette and search of the whole project (Cmd+K).
    Palette,
    /// The graph of the links between texts, tasks, blocks and files.
    Graph,
    /// The main colours of the open picture.
    Swatches,
    /// The rubber duck: an idea said or typed, to be turned into tasks.
    Duck,
    /// The files of [`State::export`]: waits for Write or Cancel.
    Export,
    /// The end of the day: what goes into the dev log.
    Day,
    /// Makes or changes a column of the open data table, [`crate::sheets::Desk::column`].
    Column,
    /// Waits for Take or Cancel before the texts of a CSV file come into Localization.
    Texts,
    /// The synth, the keyboard and the input of the Music section.
    Devices,
    /// The picker of a sound of the project for a cell of a piece, or for the start of a state.
    Sound,
    /// Waits for Create or Cancel before the project folder becomes a git repository.
    GitInit,
    /// Waits for Update or Cancel before the installed app is rebuilt and replaced.
    Update,
    /// The new project wizard in [`State::wizard`]. Nothing is written before Create.
    NewProject,
}

/// The new project wizard: what was picked so far.
pub struct Wizard {
    /// An index into [`Wizard::STEPS`].
    pub step: usize,
    pub name: TextEdit,
    /// The folder the project's own folder is made in.
    pub parent: PathBuf,
    /// One editor per entry of [`Wizard::FIELDS`].
    pub fields: Vec<TextEdit>,
    /// The block preset to start with, an index into [`State::presets`].
    pub preset: Option<usize>,
    pub error: Option<String>,
}

impl Wizard {
    pub const STEPS: [&str; 4] = ["Name and place", "About the game", "First blocks", "Check and create"];
    /// The fields of the game's description asked for, as indexes into [`crate::game::FIELDS`].
    pub const FIELDS: [usize; 4] = [0, 1, 2, 7];

    /// The folder Create would make, or why it cannot.
    pub fn target(&self) -> Result<PathBuf, String> {
        crate::project::target(&self.parent, &self.name.text)
    }
}

/// The game's page, shown for the game's folder: its description, the pictures its panels
/// show, and where their turn stands.
pub struct GamePage {
    /// One editor per entry of [`crate::game::FIELDS`].
    pub fields: Vec<TextEdit>,
    pub saved: crate::game::Game,
    pub shots: Vec<PathBuf>,
    /// Moves on by one every few seconds; panel `i` shows picture `step + i`.
    pub step: usize,
}

impl GamePage {
    /// How many screenshot panels the page has, and how long each picture stays.
    pub const PANELS: usize = 3;
    pub const TURN_SECONDS: u64 = 5;

    fn game(&self) -> crate::game::Game {
        let mut game = crate::game::Game::default();
        for (value, field) in game.values.iter_mut().zip(&self.fields) {
            *value = field.text.trim().chars().take(crate::game::MAX_FIELD_CHARS).collect();
        }
        game
    }

    pub fn dirty(&self) -> bool {
        self.game() != self.saved
    }

    /// The picture panel `panel` shows now.
    pub fn shot(&self, panel: usize) -> Option<&PathBuf> {
        if self.shots.is_empty() || (panel >= self.shots.len()) { None } else { self.shots.get((self.step + panel) % self.shots.len()) }
    }

    /// Whether the pictures take turns: only when there are more of them than panels.
    pub fn turns(&self) -> bool {
        self.shots.len() > GamePage::PANELS
    }
}

/// What a typeface is picked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontUse {
    Window,
    Text,
}

/// The sections of the settings dialog, one shown at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsPage {
    #[default]
    Appearance,
    Editor,
    Ai,
    Generation,
    Mcp,
    Data,
    Updates,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 7] = [SettingsPage::Appearance, SettingsPage::Editor, SettingsPage::Ai, SettingsPage::Generation, SettingsPage::Mcp, SettingsPage::Data, SettingsPage::Updates];

    pub fn id(self) -> &'static str {
        match self {
            SettingsPage::Appearance => "appearance",
            SettingsPage::Editor => "editor",
            SettingsPage::Ai => "ai",
            SettingsPage::Generation => "generation",
            SettingsPage::Mcp => "mcp",
            SettingsPage::Data => "data",
            SettingsPage::Updates => "updates",
        }
    }

    /// The name on its tab, and what it is about.
    pub fn title(self) -> (&'static str, &'static str) {
        match self {
            SettingsPage::Appearance => ("Appearance", "How the window looks."),
            SettingsPage::Editor => ("Editor", "How texts and Markdown are shown. The texts themselves do not change."),
            SettingsPage::Ai => ("AI provider", "Who answers the AI buttons and the chat. A button shows its request and asks before it is sent."),
            SettingsPage::Generation => ("Generation", "The keys and programs that make concept pictures, sounds, music and models."),
            SettingsPage::Mcp => ("MCP server", "What AI clients outside CedarHub may read and propose."),
            SettingsPage::Data => ("Data", "Where the tasks, blocks, boards and dialogues of this project are kept, and the copies of them."),
            SettingsPage::Updates => ("Updates", "The version installed, and newer ones."),
        }
    }
}

/// Where the update of the installed app stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateState {
    /// Nobody has looked yet.
    Idle,
    Checking,
    UpToDate,
    Found(crate::update::Found),
    Installing,
    /// The new build is in place; the script's last lines.
    Installed(String),
    Failed(String),
}

/// A command of the project tree's context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeCmd {
    Open,
    Rename,
    MoveTo,
    Delete,
    NewFile,
    NewDir,
}

/// Where an AI request stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiStage {
    /// Nothing is sent yet; waits for Send or Cancel.
    Confirm,
    Waiting,
    /// The reply is in [`AiJob::result`]; waits for the user to keep or discard it.
    Done,
    Failed(String),
}

/// A gallery tile being dragged onto a folder: the file's path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaDrag(pub PathBuf);

/// How many tiles the gallery shows at first and adds with "More".
pub const MEDIA_PAGE: usize = 60;
/// The side of a gallery thumbnail in points.
pub const THUMB: f32 = 132.0;
/// The longer side of a screenshot panel's picture in points.
pub const SHOT: f32 = 330.0;

/// A task card being dragged over the board: the task's id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardDrag(pub String);

/// One turn of the AI chat panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatTurn {
    /// The designer's turn; otherwise the reply.
    pub user: bool,
    pub text: String,
    /// What was attached to the message, or who replied.
    pub note: String,
    /// The text that was attached, with its name, for asking again.
    pub attached: Option<(String, String)>,
    /// For a reply: what of the project went along with the question.
    pub sources: Vec<crate::context::Source>,
}

/// A command of the palette that is not "go to this thing".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Settings,
    Chat,
    Capture,
    Check,
    Mirror,
    NewTask,
    NewFile,
    NewFolder,
    Overview,
    Graph,
    ChooseFolder,
    CollapseTree,
    TagEditor,
    GenImage,
    GenModel,
    GenSound,
    GenMusic,
    NewProject,
    Save,
    InsertPicture,
    InsertLink,
    Duck,
    Focus,
    EndDay,
    Play,
    Devices,
}

/// The commands the palette offers: what each does, and the words it is found by.
pub const ACTS: [(Act, &str, &str); 26] = [
    (Act::Save, "Save", "write store cmd+s"),
    (Act::Capture, "Quick note: idea, task, bug or decision", "capture jot thought inbox adr new create cmd+j"),
    (Act::NewTask, "New task", "create add todo card"),
    (Act::NewFile, "New file", "create add document note"),
    (Act::NewFolder, "New folder", "create add directory"),
    (Act::Overview, "Project overview", "game page about dashboard"),
    (Act::Graph, "Link graph", "links backlinks map connections"),
    (Act::InsertLink, "Insert a link [[...]]", "wiki backlink reference"),
    (Act::InsertPicture, "Insert a picture", "image img"),
    (Act::GenImage, "Generate: AI image", "picture concept art leonardo openai"),
    (Act::GenModel, "Generate: AI 3D", "model blender"),
    (Act::GenSound, "Generate: AI sound", "audio effect elevenlabs"),
    (Act::NewProject, "New empty project", "create wizard folder start"),
    (Act::GenMusic, "Generate: AI music", "song track score elevenlabs"),
    (Act::Duck, "Rubber duck: say an idea, get tasks", "voice dictation speak brain dump"),
    (Act::Focus, "Focus on one task", "timer pomodoro concentrate round"),
    (Act::EndDay, "Finish the day", "end summary dev log time spent"),
    (Act::Play, "Play or stop the music", "piece synth sequencer tune"),
    (Act::Devices, "Music devices", "midi synth keyboard audio input recorder"),
    (Act::Mirror, "Blocks as Markdown files", "export blocks repository git agents docs markdown mirror"),
    (Act::Check, "Check the project", "loose ends broken links missing pictures health problems duplicates"),
    (Act::TagEditor, "Edit tags", "rename delete colour"),
    (Act::CollapseTree, "Collapse the project tree", "fold hierarchy"),
    (Act::Chat, "Show or hide the AI chat", "assistant panel"),
    (Act::Settings, "Settings", "preferences skin keys provider mcp"),
    (Act::ChooseFolder, "Choose the project folder", "open root cmd+o"),
];

/// Where a line of the palette leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Go {
    Tab(Tab),
    Tool(crate::bench::Tool),
    /// A script or a macro of the user's own, by its name.
    Script(String),
    Macro(String),
    Act(Act),
    Ref(crate::find::Ref),
    /// The board narrowed to one tag of tasks.
    TaskTag(String),
    /// The media that carry one tag.
    MediaTag(String),
}

/// One line of the palette: what it is, its name, and for a search hit the line that matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub go: Go,
    pub kind: &'static str,
    pub title: String,
    pub line: String,
}

/// The most lines the palette shows: they fit without scrolling, so the arrow keys never
/// leave what is in sight.
pub const PALETTE_LINES: usize = 12;

/// A text the user edits, as the AI buttons name it: they are the same set wherever text is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextPlace {
    /// The open file, by its path.
    Doc(PathBuf),
    /// The notes of a task or the text of a block, by the record's id.
    Record(Kind, String),
}

/// One AI request, from the confirmation to the reviewed reply.
pub struct AiJob {
    pub ask: Ask,
    pub stage: AiStage,
    /// What is sent, in words: "the design document X".
    pub subject: String,
    /// The text that is sent and the reply, both shown read-only.
    pub preview: TextEdit,
    pub result: TextEdit,
    /// The title of the document or the id of the review the request is about.
    pub(crate) target: String,
    /// For a request from a text editor's AI buttons: the text it came from and the bytes of
    /// it that were sent, which the reply replaces.
    pub(crate) span: Option<(TextPlace, std::ops::Range<usize>)>,
}

/// Something the project says that a picture can be made from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The description of the game on the Overview tab.
    Game,
    /// A design block, a design document, a task or a text file.
    Item(crate::find::Ref),
}

/// How much of one source, and of all of them, goes into a prompt-writing request.
pub const SOURCE_CHARS: usize = 6_000;
pub const SOURCES_CHARS: usize = 24_000;

/// Whether a searched word fits a file: `#word` is one of its tags spelled in full, another word
/// stands in its name or in a tag. All of it in small letters.
fn has_word(word: &str, name: &str, tags: &[String]) -> bool {
    match word.strip_prefix('#') {
        Some(tag) => tags.iter().any(|t| t == tag),
        None => name.contains(word) || tags.iter().any(|t| t.contains(word)),
    }
}

/// Whether `stars` fit the filter: at least so many, or none at all for 0.
fn has_stars(wanted: Option<i64>, stars: i64) -> bool {
    wanted.is_none_or(|n| if n == 0 { stars == 0 } else { stars >= n })
}

/// What the picture picker does with a picked picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PictureUse {
    /// Puts it into the text of the editor.
    #[default]
    Text,
    Board,
    /// Lays it under everything on the open board.
    Ground,
    /// Takes it as a reference of the picture form, or drops it again.
    Reference,
    /// Names it in the cell in hand of a data table.
    Cell,
    /// Shows it as the picture of a resource.
    Resource,
}

/// Where a media generation stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GenStage {
    /// The prompt is being written; nothing has been sent.
    Edit,
    Waiting,
    Failed(String),
    /// The bytes are here and wait for Save or Discard.
    Done,
}

/// One file that came back from a generation; in memory only until Save.
pub struct GenResult {
    pub bytes: Vec<u8>,
    /// A picture, decoded for the dialog.
    pub image: Option<(Image, [u32; 2])>,
}

/// A reference picture of the picture form. Read once into memory; nothing is copied into the
/// project.
pub struct GenRef {
    pub name: String,
    /// Where it lies in the project, for one picked there.
    pub rel: Option<PathBuf>,
    /// What the form shows of it.
    pub thumb: Image,
    pub picture: ai::Picture,
    pub bytes: u64,
}

/// One media generation, from the prompt to the file.
pub struct GenJob {
    pub what: crate::generate::What,
    pub prompt: TextEdit,
    /// Images from OpenAI: an index into [`crate::generate::IMAGE_SIZES`].
    pub size: usize,
    /// Sounds and music: an index into the kind's [`crate::generate::What::lengths`].
    pub seconds: usize,
    /// Music: no voice, whatever the prompt says.
    pub instrumental: bool,
    /// Images: where the picture comes from.
    pub via: crate::generate::Via,
    /// Images from Leonardo: the model and its settings.
    pub leonardo: crate::leonardo::Options,
    /// Leonardo: the sides of a size of the user's own, as typed. They are read and brought
    /// inside the model's limits on Send.
    pub width: TextEdit,
    pub height: TextEdit,
    /// Pictures: the words of the game's style, which go after the prompt on Send, and the
    /// name a style is saved under.
    pub style_text: TextEdit,
    pub style_name: TextEdit,
    /// The prompt writer (pictures only): a few words on what is wanted, and reference pictures
    /// held in memory. They go to the AI provider only through its own confirmed request.
    pub brief: TextEdit,
    /// The kind of picture the writer is asked for, an index into [`crate::generate::SHOTS`].
    pub shot: usize,
    /// The reference pictures. The first [`ai::MAX_PICTURES`] go with a prompt-writing request
    /// the user confirms, all of them go to Leonardo on Send.
    pub refs: Vec<GenRef>,
    /// Cards: the ids of the cards the user switched off for this form, of the cards the last
    /// prompt-writing request described, and of the cards a written prompt already describes;
    /// and the card lines that went after the prompt on the last Send.
    pub cards_off: Vec<String>,
    pub cards_asked: Vec<String>,
    pub cards_written: Vec<String>,
    pub cast_text: String,
    /// The prompt as it went on the last Send and the settings in a line: kept with a saved result.
    pub record: (String, String),
    /// A variation: the file this generation starts from. Kept with a saved result.
    pub parent: Option<PathBuf>,
    /// Music asked for from the Music section: the piece, the part and the state it is for.
    pub stem: Option<(i64, u32, u32)>,
    pub stage: GenStage,
    pub results: Vec<GenResult>,
    /// The result on show, when several pictures came back.
    pub shown: usize,
}

impl GenJob {
    pub fn request(&self, command: &str) -> crate::generate::Request {
        let mut leonardo = self.leonardo.clone();
        if leonardo.custom.is_some() {
            let sizes = leonardo.model().sizes;
            let (w, h) = sizes[leonardo.size.min(sizes.len() - 1)];
            let side = |edit: &TextEdit, or: u32| edit.text.trim().parse().unwrap_or(or);
            leonardo.custom = Some((side(&self.width, w), side(&self.height, h)));
        }
        leonardo.refs = self.refs.iter().map(|r| crate::leonardo::Reference { name: r.name.clone(), data: r.picture.data.clone() }).collect();
        leonardo.fit();
        crate::generate::Request {
            what: self.what,
            prompt: self.sent_prompt(),
            model: String::new(),
            size: crate::generate::IMAGE_SIZES[self.size].to_string(),
            seconds: self.what.lengths().get(self.seconds).copied().unwrap_or(0),
            instrumental: self.instrumental,
            command: command.to_string(),
            via: self.via,
            leonardo,
        }
    }
}

impl GenJob {
    /// The prompt as it goes out: a picture's gets the style text after it.
    pub fn sent_prompt(&self) -> String {
        let prompt = match self.what {
            crate::generate::What::Image if !self.cast_text.is_empty() => crate::styles::join(&format!("{}\n{}", self.prompt.text.trim(), self.cast_text), &self.style_text.text),
            crate::generate::What::Image => crate::styles::join(&self.prompt.text, &self.style_text.text),
            _ => self.prompt.text.trim().to_string(),
        };
        prompt.chars().take(crate::generate::MAX_PROMPT_CHARS).collect()
    }
}

/// The reference pictures of `cast` as Leonardo references, as far as one request takes them
/// next to the references already there. Also says how many pictures do not go.
pub fn card_refs(root: Option<&Root>, cast: &[crate::cards::Card], options: &crate::leonardo::Options) -> (Vec<crate::leonardo::Reference>, usize) {
    use crate::leonardo::{MAX_REFS, Reference};
    let wanted: usize = cast.iter().map(|c| c.refs.len()).sum();
    let Some(root) = root else { return (Vec::new(), wanted) };
    let mut out: Vec<Reference> = Vec::new();
    for card in cast {
        for rel in &card.refs {
            if options.refs.len() + out.len() >= MAX_REFS {
                break;
            }
            let Some(picture) = root.read_bytes(rel, ai::MAX_PICTURE_BYTES).ok().and_then(|bytes| ai::Picture::new(&bytes)) else { continue };
            let name = format!("{} ({})", rel.file_name().unwrap_or_default().to_string_lossy(), card.name);
            out.push(Reference { name, data: picture.data });
        }
    }
    let left = wanted - out.len();
    (out, left)
}

/// The line of a prompt-writing request that names the game's style: CedarHub puts those words
/// after the prompt itself, so the writer is told not to repeat them.
fn style_line(style: &str) -> String {
    let style = style.trim();
    if style.is_empty() { String::new() } else { format!("Game style (CedarHub adds these words after your prompt; write a prompt that fits them and do not repeat them): {style}\n") }
}

/// Background work the user waits for, each with its own indicator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    /// An AI request from a dialog (format, ideas, tasks, generate, the prompt writer).
    Ai,
    Chat,
    /// A picture, sound or model on the Generate tab.
    Generate,
    /// A model list asked from the provider in Settings.
    Models,
    /// Blender converting a model for the viewer, or importing one.
    Blender,
    /// The Unity editor listing its tools or running one.
    Unity,
    /// Looking for new commits, or building and installing them.
    Update,
    /// Blender drawing the pictures of 3D models for the tiles.
    Previews,
    /// The HTTP client waiting for an answer.
    Web,
}

impl Busy {
    pub const ALL: [Busy; 9] = [Busy::Ai, Busy::Chat, Busy::Generate, Busy::Models, Busy::Blender, Busy::Unity, Busy::Update, Busy::Previews, Busy::Web];
    /// How often the indicator steps, in milliseconds.
    pub const STEP_MS: u64 = 250;
}

/// A key of a media provider, kept in the credential store and set in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKey {
    Sound,
    Leonardo,
}

impl MediaKey {
    /// The keys of the generation providers.
    pub const ALL: [MediaKey; 2] = [MediaKey::Sound, MediaKey::Leonardo];
    const EVERY: [MediaKey; 2] = MediaKey::ALL;

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn service(self) -> &'static str {
        match self {
            MediaKey::Sound => crate::generate::ELEVENLABS_SERVICE,
            MediaKey::Leonardo => crate::leonardo::SERVICE,
        }
    }

    /// The prefix of the element keys of its settings row.
    pub fn id(self) -> &'static str {
        match self {
            MediaKey::Sound => "sound-key",
            MediaKey::Leonardo => "leonardo-key",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            MediaKey::Sound => "ElevenLabs key",
            MediaKey::Leonardo => "Leonardo key",
        }
    }

    /// What the key is for, under its name in Settings.
    pub fn about(self) -> &'static str {
        match self {
            MediaKey::Sound => "Sound effects and music. A request costs credits of this key.",
            MediaKey::Leonardo => "Concept pictures by Nano Banana and GPT Image. A request costs credits of this key.",
        }
    }
}

/// One [`MediaKey`] as Settings shows it.
pub struct MediaKeySlot {
    pub edit: TextEdit,
    pub state: KeyState,
    reply: Latest<KeyState>,
}

impl MediaKeySlot {
    fn new() -> MediaKeySlot {
        MediaKeySlot { edit: TextEdit::new("").secure(), state: KeyState::Unknown, reply: Latest::default() }
    }
}

/// The width of a thumbnail in the list of generated files.
pub const GENERATED_THUMB: f32 = 44.0;

/// The folder generated media was saved into before every project had `Concept`. A project
/// that has it goes on with it.
pub const GENERATED_DIR: &str = "generated";

/// Where the Unity editor dialog stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnityStage {
    /// Nothing is started yet; waits for Connect.
    Idle,
    /// The relay is asked for the editor's tools.
    Listing,
    /// The tools are listed; one can be picked and its arguments written.
    Ready,
    /// Run was pressed: the tool and its arguments are shown, and nothing runs before "Run in Unity".
    Confirm,
    Running,
    /// The answer is in `result`.
    Done,
    Failed(String),
}

/// The Unity editor dialog: the tools the editor offers and the one being run.
pub struct UnityEditor {
    pub stage: UnityStage,
    pub tools: Vec<crate::mcp_client::Tool>,
    pub picked: Option<usize>,
    /// The arguments of the picked tool, as JSON text.
    pub arguments: TextEdit,
    pub error: Option<String>,
    pub result: TextEdit,
}

/// How the editor's tools are listed and run; tests put functions of their own here.
pub type UnityLister = fn(&str, &Path) -> Result<Vec<crate::mcp_client::Tool>, String>;
pub type UnityCaller = fn(&str, &Path, &str, &serde_json::Value) -> Result<String, String>;

/// Where the model list of the chosen provider stands in the settings dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelsState {
    Idle,
    Loading,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Info(String),
    Error(String),
}

pub struct State {
    pub settings: Settings,
    /// Where settings are stored; `None` keeps them in memory only.
    settings_path: Option<PathBuf>,
    pub root: Option<Root>,
    expanded: BTreeSet<PathBuf>,
    pub rows: Vec<Row>,
    pub doc: Option<Doc>,
    /// The open image; `doc` is `None` while one is shown.
    pub asset: Option<Asset>,
    /// Model viewer: the view when the drag that turns it began.
    pub model_grab: model::View,
    pub(crate) waker: Option<Waker>,
    /// The tree row the New / Rename / Delete commands act on.
    pub selected: Option<PathBuf>,
    /// The field of the name dialog, and what is wrong with its content.
    pub name_edit: TextEdit,
    pub name_error: Option<String>,
    /// How Delete removes entries: the app uses the Trash, tests delete for good.
    pub delete: Delete,
    pub(crate) images: ImageCache,
    /// Images of the open Markdown document by project path; `None` when one cannot be shown.
    inline: RefCell<HashMap<PathBuf, Option<Image>>>,
    pub tab: Tab,
    /// The project database; `None` until the project has one (it is created on first write).
    pub(crate) store: Option<Store>,
    pub tasks: Vec<Task>,
    /// The tags tasks carry, the tag the board and the list are narrowed to, the "add a tag"
    /// field of the open task, and today's date (`YYYY-MM-DD`) for overdue marks.
    pub tags: Vec<Tag>,
    pub tag_filter: Option<String>,
    /// Markdown is read, not edited: the Preview of every text editor.
    /// The open design document is shown as its Markdown source, not as a page to read.
    pub gdd_source: bool,
    pub preview: bool,
    /// Only the text is shown: no sidebar, no list beside it.
    pub wide_text: bool,
    /// The details beside an open task, block or media file are in sight.
    pub details: bool,
    /// What the list of files and the list of blocks are narrowed to.
    pub file_find: TextEdit,
    pub block_find: TextEdit,
    pub task_only: TaskOnly,
    pub task_sort: TaskSort,
    /// The cards of the board that show their subtasks.
    pub open_cards: BTreeSet<String>,
    pub tag_edit: TextEdit,
    /// The generated files made from the open file (its variations).
    pub asset_children: Vec<String>,
    /// The main colours of the open picture, while their dialog is open; and whether "Use as
    /// my skin" was pressed once (the second press replaces the user's own skin).
    pub swatches: Vec<crate::swatch::Rgb>,
    pub swatch_armed: bool,
    /// Boards: the moodboards of the project, the open one with its items and lines, the item
    /// picked on it, the fields a new board and a new note are typed in, and whether Delete
    /// board was pressed once.
    pub boards: Vec<crate::store::Board>,
    pub board: Option<String>,
    pub board_items: Vec<crate::store::BoardItem>,
    pub board_edges: Vec<crate::store::BoardEdge>,
    pub board_pick: Option<i64>,
    pub board_new: TextEdit,
    pub board_armed: bool,
    /// The tools of the canvas, what is drawn on it and the drag in work.
    pub desk: crate::board::Desk,
    /// Which boards the tab shows: `mood` (moodboards) or `map` (world maps).
    pub board_kind: &'static str,
    /// The board that was open in the other section.
    board_other: Option<String>,
    /// A world map: the field a place is named in, and the place a path is being drawn from
    /// (the next thing pressed is its other end).
    pub board_place: TextEdit,
    pub board_link: Option<i64>,
    /// What was said to the rubber duck.
    pub duck: TextEdit,
    /// The task in focus, and the second its timer was drawn at last.
    pub focus: Option<crate::focus::Focus>,
    pub focus_drawn: u64,
    /// The end of the day: what is written, and the user's own words.
    pub day_text: String,
    pub day_words: TextEdit,
    /// The field that makes a milestone, and the one that makes a task under the named one.
    pub goal_new: TextEdit,
    /// The Resources page.
    pub stock: crate::resources::Stock,
    /// The first picture attached to each resource and character, by the block's id.
    pub block_pictures: HashMap<String, PathBuf>,
    /// What is filled in in the dialog of a new task.
    pub new_task: crate::newtask::NewTask,
    /// The files an export would write.
    pub export: Option<crate::exports::Plan>,
    /// What the next press on the same button takes away; a first press only names it.
    pub armed: String,
    pub sheets: crate::sheets::Desk,
    pub texts: crate::texts::Desk,
    pub talk: crate::dialogue::Desk,
    /// The Music section, and the sound and MIDI devices it uses.
    pub music: crate::studio::Desk,
    pub bench: crate::bench::Bench,
    /// The tools that run something: terminals, the HTTP client, the playground, and the
    /// user's own scripts and macros.
    pub terms: crate::workshop::Terms,
    pub web: crate::workshop::Web,
    /// How a request of the HTTP client goes out; tests put a stand-in here.
    pub web_send: crate::http::Sender,
    pub play: crate::play::Play,
    pub shelf: crate::workshop::Shelf,
    /// The logs Unity writes outside the project.
    pub unity_logs: fn() -> Vec<(String, PathBuf)>,
    pub rig: Box<dyn crate::audio::Rig>,
    pub picture_use: PictureUse,
    /// What the picture form takes from the project, kept while CedarHub runs, and the field
    /// that narrows the list they are picked from.
    pub gen_sources: Vec<Source>,
    pub source_query: TextEdit,
    /// The commits of the game's repository as read last, newest first, the repository they
    /// came from, and what reads them (a stand-in in tests).
    pub commits: Vec<crate::gitlog::Commit>,
    pub repo: Option<PathBuf>,
    pub git_reader: fn(&Path, Option<&str>) -> Result<Vec<crate::gitlog::Commit>, String>,
    /// The days of the dev log, newest first.
    pub log: Vec<Day>,
    pub log_view: LogView,
    pub commit_desk: CommitDesk,
    git_status: Latest<Result<crate::gitlog::Status, String>>,
    /// Tasks without an open task: the board or the timeline.
    pub task_view: TaskView,
    /// The project's files as read last, for the palette, the search and the `[[...]]` links;
    /// and the links found in the texts: (from, to).
    pub project: crate::find::Files,
    pub wiki: Vec<(crate::find::Ref, crate::find::Ref)>,
    /// The texts changed since the links were read.
    links_stale: bool,
    /// The palette: what is typed, the line the arrow keys are on, and whether a pick puts a
    /// `[[...]]` link into the text instead of going there.
    pub palette_query: TextEdit,
    pub palette_at: usize,
    /// The words `palette_at` belongs to: with others typed the mark is at the first line.
    palette_for: String,
    /// The text of the field in hand when [`State::typed`] looked last.
    typed: String,
    pub palette_insert: bool,
    /// The picture picker: the project's pictures, newest first, what is typed to narrow
    /// them, and how many show.
    pub pictures: Vec<media::Item>,
    pub picture_query: TextEdit,
    pub picture_shown: usize,
    /// The folder whose pictures the picker shows, with those inside it; empty for all.
    pub picture_dir: PathBuf,
    /// The folders whose own folders show in the picker's tree.
    pub picture_open: BTreeSet<PathBuf>,
    /// The fewest stars a picture of the picker has; 0 for those without any.
    pub picture_stars: Option<i64>,
    /// The tags of the pictures in the picker, in small letters.
    pub picture_tags: HashMap<PathBuf, Vec<String>>,
    /// The focus is in a tag field or among the tags offered next to it: the picker shows.
    pub tag_picking: bool,
    /// The focus is in the category field of a block or among the categories offered next to it.
    pub category_picking: bool,
    /// What was set for the categories of blocks, and the category whose menu is open (its name
    /// in lower case).
    pub categories: Vec<crate::store::Category>,
    pub group_menu: Option<String>,
    /// Settings: which typeface is being picked, what narrows the list, and the installed ones
    /// once they are read (`font_lister` finds them; tests put a stand-in there).
    pub font_pick: Option<FontUse>,
    pub font_find: TextEdit,
    pub faces: Option<Vec<crate::fonts::Face>>,
    pub font_lister: fn() -> Vec<crate::fonts::Face>,
    faces_reply: Latest<Vec<crate::fonts::Face>>,
    /// The tag editor: the tag being renamed (whether it is a file tag, its name) with the
    /// field of the new name, and the tag whose Delete was pressed once.
    pub tag_rename: Option<(bool, String)>,
    pub tag_rename_edit: TextEdit,
    pub tag_doomed: Option<(bool, String)>,
    /// The title of the subtask being typed under the open task.
    pub subtask_edit: TextEdit,
    /// The calendar of the open task's due date: the year and the month (1 to 12) it shows.
    pub calendar: Option<(i32, u32)>,
    /// The open menu of a button, by its name; it stands under the element `menu:<name>`.
    pub menu: Option<String>,
    /// Overview: the description is open for editing (else it is shown to be read).
    pub brief_edit: bool,
    pub today: String,
    pub blocks: Vec<Block>,
    pub task_draft: Option<Draft>,
    pub block_draft: Option<Draft>,
    /// The "new task" / "new block" title field.
    pub new_title: TextEdit,
    pub documents: Vec<Document>,
    /// The id of the design document open in Documents.
    pub document: Option<String>,
    /// The sections of the open design document.
    pub sections: Vec<Section>,
    /// The assembled Markdown of the open design document, shown read-only.
    pub assembled: TextEdit,
    /// The stored versions of the open block while the History prompt is up, newest first.
    pub versions: Vec<BlockVersion>,
    /// The version shown in the History prompt, an index into `versions`.
    pub version_pick: usize,
    /// How the exported file of each exported document relates to the document now, by id.
    pub exports: HashMap<String, document::Export>,
    /// The file counts of the Statistics screen; scanned when the screen opens or on Refresh.
    pub files: Option<crate::stats::Files>,
    /// The Unity project inside the root, read with the files for Statistics.
    pub unity: Option<crate::unity::Project>,
    /// The waiting proposals of MCP clients, oldest first, and the id of the one shown.
    pub proposals: Vec<Proposal>,
    /// The cards of the project: blocks that describe a character, object, place or creature.
    pub cards: Vec<crate::cards::Card>,
    pub proposal: Option<String>,
    /// The text of the shown proposal and, for a block edit, the block's text now. Read-only.
    pub proposed: TextEdit,
    pub proposed_now: TextEdit,
    pub notice: Option<Notice>,
    pub prompt: Option<Prompt>,
    /// The settings dialog is open.
    /// Gallery: the folder shown, all folders, the media of the shown folder, the order, the
    /// kind shown (all when `None`), how many tiles are shown, and the drag in progress.
    pub media_dir: PathBuf,
    pub media_folders: Vec<media::Folder>,
    pub media_partial: bool,
    pub media_items: Vec<media::Item>,
    pub media_sort: media::Sort,
    pub media_desc: bool,
    pub media_filter: Option<media::Kind>,
    pub media_shown: usize,
    pub media_drag: Option<PathBuf>,
    pub media_drop: Option<PathBuf>,
    /// The project tree's context menu: the row it is for and where it opens, in window points.
    pub tree_menu: Option<(PathBuf, [f32; 2])>,
    /// The folder row a dragged file is over.
    pub tree_drop: Option<PathBuf>,
    /// Thumbnails of the shown folder, decoded small and off the UI thread.
    thumbs: RefCell<HashMap<PathBuf, Option<Image>>>,
    /// Board: the task being dragged and the status column under it.
    pub dragging: Option<String>,
    pub drop_status: Option<&'static str>,
    /// Where the pointer is during the drag, in window points.
    pub drag_at: Option<[f32; 2]>,
    /// What follows the pointer while something is dragged.
    pub ghost: Option<Ghost>,
    /// The AI chat: its turns (kept in memory only), the message being typed, whether the open
    /// item goes along, and the request on its way.
    pub chat: Vec<ChatTurn>,
    pub chat_edit: TextEdit,
    pub chat_attach: bool,
    pub chat_waiting: bool,
    pub chat_error: Option<String>,
    pub chat_context: crate::chat::Context,
    pub(crate) chat_reply: Latest<Result<String, String>>,
    pub settings_open: bool,
    /// The section shown; it stays from one opening to the next.
    pub settings_page: SettingsPage,
    /// Names in the texts that are not links yet.
    pub named: crate::mentions::Named,
    /// What is typed in quick capture.
    pub capture: crate::capture::Capture,
    /// Blocks as Markdown files, while its dialog is open.
    pub mirror: crate::mirror::Shown,
    /// Heights on their way to Unity or from a file.
    pub terrain: crate::terrain::Shown,
    /// Loose ends of the project.
    pub check: crate::check::Checking,
    /// Copies of the database and unsaved text.
    pub safety: crate::safety::Safety,
    /// The focus is in a Markdown text (or on its formatting toolbar): the toolbar shows.
    pub editing: bool,
    /// The AI request the [`Prompt::Ai`] dialog shows.
    pub ai_job: Option<AiJob>,
    /// Sends AI requests; tests replace it, so they never reach a provider.
    pub ai_runner: ai::Runner,
    /// How the model list of a provider is fetched; tests put a function of their own here.
    pub models_runner: ai::ModelsRunner,
    /// The models each provider listed, kept until CedarHub closes.
    pub model_lists: [Vec<String>; 4],
    pub models_state: ModelsState,
    models_reply: Latest<(Provider, Result<Vec<String>, String>)>,
    /// The credential store API keys live in: the Keychain in the app, memory in headless runs.
    pub keys: Credentials,
    ai_reply: Latest<Result<String, String>>,
    /// The media generation the Generate tab shows.
    pub gen_job: Option<GenJob>,
    /// The media files of `generated/`, newest first, read when the Generate tab opens.
    pub generated: Vec<media::Item>,
    /// How many of them the list shows; More adds a page.
    pub generated_shown: usize,
    /// The game's page, once the game's folder was pressed; its pictures, decoded small; the
    /// timer of their turns; and whether the last poll moved them (so the change is animated).
    pub game_page: Option<GamePage>,
    shots: RefCell<HashMap<PathBuf, Option<Image>>>,
    game_tick: Latest<()>,
    pub game_moved: bool,
    /// The style presets next to the settings file, and whether Delete was pressed once.
    pub styles: Vec<crate::styles::Style>,
    pub style_delete_armed: bool,
    /// What generation cost, read with the files for Statistics.
    pub spending: Vec<crate::spend::Entry>,
    /// The update of the installed app: its state, the folder the app sits in (`None` when
    /// this is not an installed app), and what looks for commits and installs them.
    pub update: UpdateState,
    pub update_dest: Option<PathBuf>,
    /// The repository updates come from, or why there is none.
    pub update_repo: Result<PathBuf, String>,
    pub update_checker: crate::update::Checker,
    pub update_installer: crate::update::Installer,
    /// Looks for new commits once the window is up. Set by the real app only.
    pub update_at_start: bool,
    update_check: Latest<Result<crate::update::Found, String>>,
    update_install: Latest<Result<String, String>>,
    /// Sends media generations; tests put a stand-in here.
    pub gen_runner: crate::generate::Runner,
    gen_reply: Latest<Result<Vec<Vec<u8>>, String>>,
    /// Settings: the ElevenLabs key field and what the Keychain holds.
    /// The folders that are the Unity project (the game itself); CedarHub only reads in them.
    pub game_dirs: Vec<PathBuf>,
    /// Gallery: the open file is shown inside Media, with Back.
    pub media_view: bool,
    /// When each file of `generated` was saved, as local text, in the same order.
    pub generated_when: Vec<String>,
    /// Settings: the 22 colour fields of the user's own skin, and the built-in skin a second
    /// press would copy over it.
    pub palette_edits: Vec<TextEdit>,
    pub palette_armed: Option<&'static str>,
    /// The tags of the open picture, sound, video or model, and the field a new one is typed in.
    pub asset_tags: Vec<String>,
    pub file_tag_edit: TextEdit,
    /// What the project database keeps about the open file: stars, description, generation
    /// record; the description as it is being typed; the comments and the field for a new
    /// one; and when the file was made, as local text.
    pub asset_meta: crate::store::FileMeta,
    pub asset_desc: TextEdit,
    pub asset_comments: Vec<crate::store::FileComment>,
    pub comment_edit: TextEdit,
    pub asset_created: String,
    /// Gallery: the stars of every rated file, and the stars filter: `Some(0)` shows the
    /// files without stars, `Some(n)` those with at least `n`.
    pub media_ratings: HashMap<PathBuf, i64>,
    pub media_stars: Option<i64>,
    /// Settings: which MCP text was copied last (1 the command, 2 the client entry), so its
    /// button says so.
    pub mcp_copied: u8,
    /// Gallery: what is searched for, the files found in the whole project (`None` while the
    /// folder is shown) and every file tag in use with its count.
    pub media_query: TextEdit,
    pub media_found: Option<Vec<media::Item>>,
    pub media_tags: Vec<(String, i64)>,
    /// The tab Back in the viewer returns to, when the file was opened from another tab
    /// (Generate) and is only shown in Media.
    pub media_return: Option<Tab>,
    /// The pictures of the open picture's folder, in the order Previous / Next walk them.
    pub image_peers: Vec<PathBuf>,
    /// Gallery: folders whose subfolders are hidden.
    pub media_collapsed: std::collections::BTreeSet<PathBuf>,
    /// Gallery: the ticked files; the commands above the tiles act on them.
    pub media_picked: std::collections::BTreeSet<PathBuf>,
    /// Gallery: the file a Shift-press ticks from (the last one ticked or unticked by hand).
    pub media_anchor: Option<PathBuf>,
    /// Gallery: where each tile stands, in window points, for the selection rectangle.
    pub media_rects: std::collections::HashMap<PathBuf, [f32; 4]>,
    /// Gallery: the top left corner of the tiles' area, in window points.
    pub media_origin: [f32; 2],
    /// Gallery: the selection rectangle being drawn (start and current point, window points),
    /// with the files ticked before it began (kept when Shift or Cmd was held).
    pub marquee: Option<([f32; 4], std::collections::BTreeSet<PathBuf>)>,
    /// Batch rename: the rule and the first number.
    pub batch_rule: TextEdit,
    /// The new project wizard, while [`Prompt::NewProject`] is open.
    pub wizard: Option<Wizard>,
    /// The block presets dialog: the built-in and the user's presets, and the one shown.
    pub presets: Vec<crate::presets::Preset>,
    pub preset_at: usize,
    /// The name for saving the project's blocks as a preset.
    pub preset_name: TextEdit,
    pub preset_error: Option<String>,
    /// Delete was pressed once on the shown user preset; a second press deletes it.
    pub preset_delete_armed: bool,
    pub batch_error: Option<String>,
    /// Settings: the command of the Blender MCP server.
    pub blender_mcp_edit: TextEdit,
    pub unity_mcp_edit: TextEdit,
    pub unity_editor: Option<UnityEditor>,
    pub unity_lister: UnityLister,
    pub unity_caller: UnityCaller,
    unity_tools_reply: Latest<Result<Vec<crate::mcp_client::Tool>, String>>,
    unity_call_reply: Latest<Result<String, String>>,
    /// The model being imported into the running Blender now.
    pub to_blender_busy: Option<PathBuf>,
    to_blender_reply: Latest<Result<String, String>>,
    /// Imports a model into the running Blender; tests put a stand-in here.
    pub to_blender_runner: fn(&str, &Path) -> Result<String, String>,
    /// The media provider keys, by [`MediaKey::index`].
    pub media_keys: [MediaKeySlot; 2],
    /// When each kind of background work on screen started; `None` while it is not running.
    busy_since: [Option<std::time::Instant>; Busy::ALL.len()],
    /// Counts up while anything is busy, so the indicator moves and the time is redrawn.
    pub busy_frame: u32,
    busy_tick: Latest<()>,
    /// The Blender command, when one is installed. Tests put a stand-in here.
    pub blender: Option<PathBuf>,
    /// The model Blender is converting for the viewer now.
    pub blender_busy: Option<PathBuf>,
    blender_reply: Latest<(PathBuf, Result<Mesh, String>)>,
    /// Models on screen without a picture, the ones Blender is drawing now, and the ones it
    /// has finished with since the last look.
    preview_want: RefCell<BTreeMap<PathBuf, crate::previews::Job>>,
    preview_now: Vec<PathBuf>,
    /// The same for turntables, which wait until every picture is there.
    turn_want: RefCell<BTreeMap<PathBuf, crate::previews::Job>>,
    /// The models whose tiles are on the screen: only these hold a turntable in memory.
    turn_seen: BTreeSet<PathBuf>,
    turn_still: std::cell::Cell<bool>,
    turns: RefCell<HashMap<PathBuf, Option<Image>>>,
    /// Which of them the window drew last.
    turn_drawn: RefCell<BTreeSet<PathBuf>>,
    /// The frame every turntable shows, since when, and where that puts the sheet behind a tile
    /// and behind a row of the list.
    turn_frame: usize,
    turn_at: Option<std::time::Instant>,
    pub turn_tile: rune::Live<[f32; 2]>,
    pub turn_row: rune::Live<[f32; 2]>,
    preview_landed: Arc<std::sync::Mutex<Vec<PathBuf>>>,
    preview_done: Latest<()>,
    key_reply: Latest<KeyState>,
    /// Settings fields: the model of the chosen provider, a new API key.
    pub model_edit: TextEdit,
    /// The key field is secure from the start: masked, no undo, no copy, wiped on drop.
    pub key_edit: TextEdit,
    pub key_state: KeyState,
    /// Target for editor events that arrive after the document closed.
    pub scratch: TextEdit,
}

pub fn rune_smoothing(mode: Smoothing) -> FontSmoothing {
    match mode {
        Smoothing::Default => FontSmoothing::default(),
        Smoothing::Off => FontSmoothing::Off,
        Smoothing::Hinted => FontSmoothing::Hinted,
    }
}

impl State {
    /// Starts with `settings`, reopening `root` (or else the last root) when it still exists.
    pub fn new(settings: Settings, settings_path: Option<PathBuf>, root: Option<PathBuf>) -> State {
        let mut s = State {
            settings,
            settings_path,
            root: None,
            expanded: BTreeSet::new(),
            rows: Vec::new(),
            doc: None,
            asset: None,
            model_grab: model::View::default(),
            waker: None,
            selected: None,
            name_edit: TextEdit::new(""),
            name_error: None,
            delete: Delete::Permanent,
            // Decoding is waited for where an image is opened, so nothing needs waking.
            images: ImageCache::new(Arc::new(|| {})),
            inline: RefCell::new(HashMap::new()),
            tab: Tab::Files,
            store: None,
            tasks: Vec::new(),
            tags: Vec::new(),
            tag_filter: None,
            gdd_source: false,
            preview: false,
            wide_text: false,
            details: true,
            file_find: TextEdit::new(""),
            block_find: TextEdit::new(""),
            task_only: TaskOnly::default(),
            task_sort: TaskSort::default(),
            open_cards: BTreeSet::new(),
            tag_edit: TextEdit::new(""),
            asset_children: Vec::new(),
            swatches: Vec::new(),
            swatch_armed: false,
            boards: Vec::new(),
            board: None,
            board_items: Vec::new(),
            board_edges: Vec::new(),
            board_pick: None,
            board_new: TextEdit::new(""),
            board_armed: false,
            desk: Default::default(),
            picture_use: PictureUse::Text,
            gen_sources: Vec::new(),
            source_query: TextEdit::new(""),
            board_kind: "mood",
            board_other: None,
            board_place: TextEdit::new(""),
            board_link: None,
            duck: TextEdit::new(""),
            focus: None,
            focus_drawn: 0,
            day_text: String::new(),
            day_words: TextEdit::new(""),
            goal_new: TextEdit::new(""),
            stock: Default::default(),
            block_pictures: HashMap::new(),
            new_task: Default::default(),
            export: None,
            armed: String::new(),
            sheets: Default::default(),
            texts: Default::default(),
            talk: Default::default(),
            music: Default::default(),
            bench: Default::default(),
            terms: Default::default(),
            web: Default::default(),
            web_send: crate::http::send,
            play: Default::default(),
            shelf: Default::default(),
            unity_logs: crate::tools::unity_logs,
            rig: Box::new(crate::audio::Silent),
            commits: Vec::new(),
            repo: None,
            git_reader: crate::gitlog::read,
            log: Vec::new(),
            log_view: LogView::default(),
            commit_desk: CommitDesk { days: Some(30), ..CommitDesk::default() },
            git_status: Latest::default(),
            task_view: TaskView::Board,
            project: Default::default(),
            wiki: Vec::new(),
            named: Default::default(),
            links_stale: true,
            palette_query: TextEdit::new(""),
            palette_at: 0,
            palette_for: String::new(),
            typed: String::new(),
            palette_insert: false,
            pictures: Vec::new(),
            picture_query: TextEdit::new(""),
            picture_shown: PICTURE_PAGE,
            picture_dir: PathBuf::new(),
            picture_open: BTreeSet::new(),
            picture_stars: None,
            picture_tags: HashMap::new(),
            tag_picking: false,
            category_picking: false,
            categories: Vec::new(),
            group_menu: None,
            font_pick: None,
            font_find: TextEdit::new(""),
            faces: None,
            font_lister: crate::fonts::installed,
            faces_reply: Latest::default(),
            tag_rename: None,
            tag_rename_edit: TextEdit::new(""),
            tag_doomed: None,
            subtask_edit: TextEdit::new(""),
            calendar: None,
            menu: None,
            brief_edit: false,
            today: String::new(),
            blocks: Vec::new(),
            task_draft: None,
            block_draft: None,
            new_title: TextEdit::new(""),
            exports: HashMap::new(),
            files: None,
            unity: None,
            proposals: Vec::new(),
            cards: Vec::new(),
            proposal: None,
            proposed: TextEdit::new(""),
            proposed_now: TextEdit::new(""),
            documents: Vec::new(),
            document: None,
            sections: Vec::new(),
            assembled: TextEdit::new(""),
            versions: Vec::new(),
            version_pick: 0,
            notice: None,
            prompt: None,
            media_dir: PathBuf::new(),
            media_folders: Vec::new(),
            media_partial: false,
            media_items: Vec::new(),
            media_sort: media::Sort::default(),
            media_desc: false,
            media_filter: None,
            media_shown: MEDIA_PAGE,
            media_drag: None,
            media_drop: None,
            tree_menu: None,
            tree_drop: None,
            thumbs: RefCell::new(HashMap::new()),
            dragging: None,
            drop_status: None,
            drag_at: None,
            ghost: None,
            chat: Vec::new(),
            chat_edit: TextEdit::new(""),
            chat_attach: false,
            chat_waiting: false,
            chat_error: None,
            chat_context: Default::default(),
            chat_reply: Latest::default(),
            settings_open: false,
            settings_page: SettingsPage::default(),
            safety: Default::default(),
            check: Default::default(),
            capture: Default::default(),
            mirror: Default::default(),
            terrain: Default::default(),
            update_repo: crate::update::locate(""),
            editing: false,
            ai_job: None,
            ai_runner: ai::run,
            models_runner: ai::models,
            model_lists: Default::default(),
            models_state: ModelsState::Idle,
            models_reply: Latest::default(),
            wizard: None,
            presets: Vec::new(),
            preset_at: 0,
            preset_name: TextEdit::new(""),
            preset_error: None,
            preset_delete_armed: false,
            keys: Credentials::system(),
            ai_reply: Latest::default(),
            gen_job: None,
            gen_runner: crate::generate::run,
            gen_reply: Latest::default(),
            generated: Vec::new(),
            generated_shown: MEDIA_PAGE,
            game_page: None,
            shots: RefCell::new(HashMap::new()),
            game_tick: Latest::default(),
            game_moved: false,
            styles: Vec::new(),
            style_delete_armed: false,
            spending: Vec::new(),
            update: UpdateState::Idle,
            update_dest: None,
            update_checker: crate::update::check,
            update_installer: crate::update::install,
            update_at_start: false,
            update_check: Latest::default(),
            update_install: Latest::default(),
            game_dirs: Vec::new(),
            media_view: false,
            generated_when: Vec::new(),
            media_return: None,
            palette_edits: Vec::new(),
            palette_armed: None,
            asset_tags: Vec::new(),
            asset_meta: Default::default(),
            asset_desc: TextEdit::new(""),
            asset_comments: Vec::new(),
            comment_edit: TextEdit::new(""),
            asset_created: String::new(),
            media_ratings: HashMap::new(),
            media_stars: None,
            mcp_copied: 0,
            file_tag_edit: TextEdit::new(""),
            media_query: TextEdit::new(""),
            media_found: None,
            media_tags: Vec::new(),
            image_peers: Vec::new(),
            media_collapsed: Default::default(),
            media_picked: Default::default(),
            media_anchor: None,
            media_rects: Default::default(),
            media_origin: [0.0, 0.0],
            marquee: None,
            batch_rule: TextEdit::new(""),
            batch_error: None,
            blender_mcp_edit: TextEdit::new(""),
            unity_mcp_edit: TextEdit::new(""),
            unity_editor: None,
            unity_lister: crate::unity::editor_tools,
            unity_caller: crate::unity::editor_call,
            unity_tools_reply: Latest::default(),
            unity_call_reply: Latest::default(),
            to_blender_busy: None,
            to_blender_reply: Latest::default(),
            to_blender_runner: crate::blender::import_into_scene,
            media_keys: [MediaKeySlot::new(), MediaKeySlot::new()],
            busy_since: [None; Busy::ALL.len()],
            busy_frame: 0,
            busy_tick: Latest::default(),
            blender: crate::blender::find(),
            blender_busy: None,
            blender_reply: Latest::default(),
            preview_want: RefCell::default(),
            preview_now: Vec::new(),
            turn_want: RefCell::default(),
            turn_seen: BTreeSet::new(),
            turn_still: std::cell::Cell::new(false),
            turns: RefCell::default(),
            turn_drawn: RefCell::default(),
            turn_frame: 0,
            turn_at: None,
            turn_tile: rune::Live::new([0.0, 0.0]),
            turn_row: rune::Live::new([0.0, 0.0]),
            preview_landed: Arc::default(),
            preview_done: Latest::default(),
            key_reply: Latest::default(),
            model_edit: TextEdit::new(""),
            key_edit: TextEdit::new("").secure(),
            key_state: KeyState::Unknown,
            scratch: TextEdit::new(""),
        };
        s.load_styles();
        if let Some(path) = root.or_else(|| s.settings.last_root.clone()) {
            s.set_root(&path);
        }
        s
    }

    /// Whether anything has unsaved edits: the document, the open task or the open block.
    pub fn dirty(&self) -> bool {
        self.doc_dirty() || self.game_page.as_ref().is_some_and(GamePage::dirty) || RECORD_KINDS.into_iter().any(|kind| self.draft(kind).is_some_and(Draft::dirty))
    }

    pub fn doc_dirty(&self) -> bool {
        self.doc.as_ref().is_some_and(Doc::dirty)
    }

    /// The open record of `kind`.
    pub fn draft(&self, kind: Kind) -> Option<&Draft> {
        match kind {
            Kind::Task => self.task_draft.as_ref(),
            Kind::Block => self.block_draft.as_ref(),
            Kind::File | Kind::Document => None,
        }
    }

    /// Where the open record of `kind` is kept; `kind` must be one of [`RECORD_KINDS`].
    pub(crate) fn draft_slot(&mut self, kind: Kind) -> &mut Option<Draft> {
        match kind {
            Kind::Task => &mut self.task_draft,
            _ => &mut self.block_draft,
        }
    }

    /// The Markdown text field of the current section: the document, or the open record's body.
    pub(crate) fn active_edit(&mut self) -> Option<&mut TextEdit> {
        match self.tab.kind() {
            None if self.tab.immediate() || self.tab == Tab::Overview => None,
            None => self.doc.as_mut().map(|d| &mut d.edit),
            Some(kind) => self.draft_slot(kind).as_mut().map(|d| &mut d.body),
        }
    }

    pub(crate) fn error(&mut self, e: impl ToString) {
        self.notice = Some(Notice::Error(e.to_string()));
    }

    pub(crate) fn persist_settings(&mut self) {
        if let Some(path) = self.settings_path.clone()
            && let Err(e) = self.settings.save(&path)
        {
            self.error(format!("Cannot save settings to {}: {e}", path.display()));
        }
    }

    /// Opens `path` as the project root, closing the current document.
    pub fn set_root(&mut self, path: &Path) {
        self.save_description();
        self.settle();
        match Root::open(path) {
            Ok(root) => {
                self.drop_unsaved();
                self.focus = None;
                (self.sheets, self.texts, self.talk, self.music) = Default::default();
                self.bench.leave();
                // A script read the project that was open.
                self.play.run = None;
                self.settings.last_root = Some(root.path().to_path_buf());
                self.settings.remember(root.path());
                self.menu = None;
                self.thumbs.borrow_mut().clear();
                self.preview_want.borrow_mut().clear();
                self.turn_want.borrow_mut().clear();
                self.turns_drop();
                self.game_dirs = crate::unity::project_dirs(&root);
                self.root = Some(root);
                self.gen_sources.clear();
                self.git_status.cancel();
                self.commit_desk = CommitDesk { days: self.commit_desk.days, ..CommitDesk::default() };
                self.media_view = false;
                self.board_other = None;
                (self.board, self.board_pick, self.desk) = (None, None, Default::default());
                self.media_return = None;
                self.image_peers.clear();
                (self.media_found, self.media_query) = (None, TextEdit::new(""));
                self.media_collapsed.clear();
                (self.picture_dir, self.picture_open) = (PathBuf::new(), BTreeSet::new());
                self.new_task = Default::default();
                self.stock = Default::default();
                self.media_picked.clear();
                self.expanded.clear();
                self.doc = None;
                self.asset = None;
                self.selected = None;
                self.game_page = None;
                self.brief_edit = false;
                self.shots.borrow_mut().clear();
                self.inline.borrow_mut().clear();
                self.notice = None;
                // Every project has these folders; the missing ones are made, and that is said.
                match self.root.as_ref().map(Root::ensure_required) {
                    Some(Ok(made)) if !made.is_empty() => self.notice = Some(Notice::Info(format!("Added the folders every project has: {}", made.join(", ")))),
                    Some(Err(e)) => self.error(format!("A folder every project has could not be made: {e}")),
                    _ => {}
                }
                // A picked folder that went into `PreProduction` with the others is found there.
                if let Some(root) = &self.root
                    && let Some(new) = root.moved_to(Path::new(&self.settings.gen_dir), true)
                {
                    self.settings.gen_dir = workspace::slashed(&new);
                }
                self.rebuild_rows();
                self.persist_settings();
                self.task_draft = None;
                self.block_draft = None;
                self.document = None;
                self.store = None;
                self.safety_reset();
                self.check.forget();
                match self.backup_before_upgrade() {
                    Ok(()) => if let Some(root) = &self.root {
                        match Store::open(root) {
                            Ok(store) => self.store = store,
                            Err(e) => self.error(format!("{e}. Copies of the database are in Settings, Data")),
                        }
                    },
                    Err(e) => self.error(e),
                }
                match self.store.as_ref().zip(self.root.as_ref()).map(|(store, root)| store.follow_moved(root)) {
                    Some(Ok(0)) | None => {}
                    Some(Ok(n)) => self.notice = Some(Notice::Info(format!("{n} {} found in PreProduction; tags, links and boards follow", if n == 1 { "file was" } else { "files were" }))),
                    Some(Err(e)) => self.error(e),
                }
                self.reload_records();
                self.refresh_links();
                self.chat_forget_project();
                // The screens that read the project when they open read the new one now.
                self.set_tab(self.tab);
                self.find_unsaved();
            }
            Err(e) => self.error(e),
        }
    }

    /// Re-reads the visible part of the tree from disk.
    pub fn rebuild_rows(&mut self) {
        self.rows.clear();
        // Files may have come, gone or moved.
        self.links_stale = true;
        let Some(root) = self.root.clone() else { return };
        let mut failed = None;
        self.push_rows(&root, Path::new(""), 0, &mut failed);
        if let Some(e) = failed {
            self.error(e);
        }
    }

    fn push_rows(&mut self, root: &Root, dir: &Path, depth: usize, failed: &mut Option<String>) {
        let entries = match root.list(dir) {
            Ok(entries) => entries,
            Err(e) => {
                self.expanded.remove(dir);
                failed.get_or_insert(e.to_string());
                return;
            }
        };
        let hide = self.settings.hide_unsupported;
        for entry in entries {
            let unsupported = !entry.is_dir && !previewable(root, &entry.rel);
            // With the filter on, a file that cannot be shown is left out, and so is a folder
            // that holds files but none that can be shown. An empty folder stays.
            if hide && (unsupported || (entry.is_dir && Self::only_unsupported(root, &entry.rel, &mut 3000) == Some(true))) {
                continue;
            }
            let open = entry.is_dir && self.expanded.contains(&entry.rel);
            self.rows.push(Row { rel: entry.rel.clone(), name: entry.name, depth, is_dir: entry.is_dir, open, unsupported });
            if open {
                self.push_rows(root, &entry.rel, depth + 1, failed);
            }
        }
    }

    /// Whether the folder `dir` holds files and none of them can be shown; `None` when it
    /// holds no file at all. `budget` bounds the entries looked at: past it the folder counts
    /// as one that has something to show.
    fn only_unsupported(root: &Root, dir: &Path, budget: &mut usize) -> Option<bool> {
        let mut any = false;
        for entry in root.list(dir).ok()? {
            if *budget == 0 {
                return Some(false);
            }
            *budget -= 1;
            if entry.is_dir {
                match Self::only_unsupported(root, &entry.rel, budget) {
                    Some(false) => return Some(false),
                    Some(true) => any = true,
                    None => {}
                }
            } else if previewable(root, &entry.rel) {
                return Some(false);
            } else {
                any = true;
            }
        }
        any.then_some(true)
    }

    /// Project tree: hides or shows the files CedarHub cannot show. The choice is kept.
    pub fn toggle_unsupported(&mut self) {
        self.settings.hide_unsupported = !self.settings.hide_unsupported;
        self.persist_settings();
        self.rebuild_rows();
    }

    pub fn set_dir_open(&mut self, rel: &Path, open: bool) {
        if open {
            self.expanded.insert(rel.to_path_buf());
        } else {
            self.expanded.remove(rel);
        }
        self.rebuild_rows();
    }

    /// A drag began: `label` follows the pointer until [`State::drop_ghost`].
    pub fn lift(&mut self, label: &str, file: Option<&Path>) {
        let thumb = file.filter(|rel| self.thumbs.borrow().get(*rel).is_some_and(Option::is_some)).map(Path::to_path_buf);
        let more = file.filter(|rel| self.media_picked.contains(*rel)).map_or(0, |_| self.media_picked.len().saturating_sub(1));
        self.ghost = Some(Ghost { label: label.to_string(), thumb, file: file.is_some(), more });
        self.drag_at = None;
    }

    /// The drag ended, dropped or not.
    pub fn drop_ghost(&mut self) {
        (self.ghost, self.drag_at) = (None, None);
    }

    pub fn toggle_dir(&mut self, rel: &Path) {
        self.set_dir_open(rel, !self.expanded.contains(rel));
    }

    /// Folds every folder of the project tree. The open file stays open.
    pub fn collapse_tree(&mut self) {
        self.expanded.clear();
        self.rebuild_rows();
    }

    /// Runs `intent`, first asking what to do with unsaved changes when there are any.
    pub fn request(&mut self, intent: Intent, tx: &mut Tx) {
        self.keep_typing();
        if matches!(&intent, Intent::Open(rel) if self.open_rel() == Some(rel.as_path())) {
            return;
        }
        // Only edits the intent would drop need an answer first.
        let at_risk = match &intent {
            Intent::Open(_) => self.doc_dirty(),
            Intent::Record(kind, id) => match self.draft(*kind) {
                Some(open) if &open.id == id => return,
                open => open.is_some_and(Draft::dirty),
            },
            Intent::Board => self.task_draft.as_ref().is_some_and(Draft::dirty),
            _ => self.dirty(),
        };
        if at_risk {
            self.prompt = Some(Prompt::Unsaved(intent));
        } else {
            self.perform(intent, tx);
        }
    }

    fn perform(&mut self, intent: Intent, tx: &mut Tx) {
        match intent {
            Intent::Open(rel) => self.load(&rel),
            Intent::Record(kind, id) => self.open_record(kind, &id),
            Intent::Board => self.task_draft = None,
            Intent::ChooseRoot => {
                let options = FileDialogOptions {
                    title: "Choose project folder".into(),
                    directory: self.root.as_ref().map(|r| r.path().to_path_buf()),
                    ..Default::default()
                };
                tx.open_folder(options, |s: &mut State, result, _| match result {
                    Ok(Some(path)) => s.set_root(&path),
                    Ok(None) => {}
                    Err(e) => s.error(format!("Cannot show the folder dialog: {e}")),
                });
            }
            Intent::OpenRoot(path) => self.set_root(&path),
            Intent::NewProject => self.open_wizard(),
            Intent::Close => {
                self.settle();
                self.let_go();
                tx.close_window();
            }
            Intent::Quit => {
                self.settle();
                self.let_go();
                tx.quit();
            }
        }
    }

    /// Opens the new project wizard. Nothing is written before its Create.
    pub fn open_wizard(&mut self) {
        self.load_presets();
        let beside = self.root.as_ref().and_then(|r| r.path().parent().map(Path::to_path_buf));
        self.wizard = Some(Wizard {
            step: 0,
            name: TextEdit::new(""),
            parent: beside.or_else(crate::paths::home).unwrap_or_default(),
            fields: Wizard::FIELDS.iter().map(|_| TextEdit::new("")).collect(),
            preset: None,
            error: None,
        });
        self.prompt = Some(Prompt::NewProject);
    }

    /// Wizard: shows the folder dialog for the place of the new project.
    pub fn wizard_ask_place(&mut self, tx: &mut Tx) {
        let Some(wizard) = &self.wizard else { return };
        let options = FileDialogOptions { title: "Where to make the project folder".into(), directory: Some(wizard.parent.clone()), ..Default::default() };
        tx.open_folder(options, |s: &mut State, result, _| match (result, s.wizard.as_mut()) {
            (Ok(Some(path)), Some(wizard)) => (wizard.parent, wizard.error) = (path, None),
            (Err(e), _) => s.error(format!("Cannot show the folder dialog: {e}")),
            _ => {}
        });
    }

    /// Wizard: the next step, the previous one, or (on the last step) Create.
    pub fn wizard_step(&mut self, forward: bool) {
        let Some(wizard) = self.wizard.as_mut() else { return };
        wizard.error = None;
        if !forward {
            wizard.step = wizard.step.saturating_sub(1);
            return;
        }
        // The name and the place are checked before going on, and again by Create.
        if let Err(e) = wizard.target() {
            wizard.error = Some(e);
            wizard.step = 0;
            return;
        }
        if wizard.step + 1 < Wizard::STEPS.len() {
            wizard.step += 1;
            return;
        }
        self.wizard_create();
    }

    /// Makes the project folder with its required folders, the description and the blocks
    /// picked, and opens it. An existing folder is never used.
    fn wizard_create(&mut self) {
        let Some(wizard) = self.wizard.as_mut() else { return };
        let root = match crate::project::create(&wizard.parent, &wizard.name.text) {
            Ok(root) => root,
            Err(e) => {
                wizard.error = Some(e);
                return;
            }
        };
        let mut game = crate::game::Game::default();
        for (field, edit) in Wizard::FIELDS.iter().zip(&wizard.fields) {
            game.values[*field] = edit.text.trim().to_string();
        }
        let preset = wizard.preset.and_then(|at| self.presets.get(at)).cloned();
        self.wizard = None;
        self.prompt = None;
        let described = if game.is_empty() { Ok(()) } else { crate::game::save(&root, &game) };
        self.set_root(root.path());
        let mut blocks = 0;
        if let Some(preset) = &preset {
            match self.add_blocks_of(preset) {
                Some((added, _)) => blocks = added,
                None => return self.set_tab(Tab::Overview),
            }
        }
        self.set_tab(Tab::Overview);
        match described {
            Ok(()) => self.notice = Some(Notice::Info(format!("{} is ready: {} folders, {blocks} design blocks", root.name(), workspace::REQUIRED_DIRS.len()))),
            Err(e) => self.error(e),
        }
    }

    /// Loads `rel` into the editor, replacing the current document without asking.
    pub fn open(&mut self, rel: &Path) {
        self.load(rel);
    }

    /// The path of the open document or image.
    pub fn open_rel(&self) -> Option<&Path> {
        self.doc.as_ref().map(|d| d.rel.as_path()).or(self.asset.as_ref().map(|a| a.rel.as_path()))
    }

    fn decode(&self, rel: &Path) -> Result<(Image, [u32; 2], usize), String> {
        let root = self.root.as_ref().ok_or("No project folder is open")?;
        let bytes = root.read_bytes(rel, MAX_IMAGE_BYTES).map_err(|e| e.to_string())?;
        let len = bytes.len();
        let image = self.images.load(bytes);
        let size = image.wait().map_err(|e| format!("Cannot show {}: {e}", rel.display()))?;
        Ok((image, size, len))
    }

    fn load_image(&mut self, rel: &Path) {
        match self.decode(rel) {
            Ok((image, size, bytes)) => {
                let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.show_asset(Asset { rel: rel.to_path_buf(), name, kind: AssetKind::Image(image), size, bytes });
                self.image_peers = self.peers_of(rel);
            }
            Err(e) => self.error(e),
        }
    }

    /// The pictures in the folder of `rel`: in the gallery's order when that folder is the
    /// one shown in Media, else by name.
    fn peers_of(&self, rel: &Path) -> Vec<PathBuf> {
        let dir = rel.parent().unwrap_or(Path::new(""));
        // Opened from a search: the walk goes through the pictures found.
        if let (true, None, Some(found)) = (self.media_view, self.media_return, &self.media_found) {
            let shown: Vec<PathBuf> = found.iter().filter(|i| i.kind == media::Kind::Image).map(|i| i.rel.clone()).collect();
            if shown.iter().any(|p| p == rel) {
                return shown;
            }
        }
        // Opened in Generate: the walk follows the list of saved files.
        if self.media_view && self.tab == Tab::Generate {
            let shown: Vec<PathBuf> = self.generated.iter().filter(|i| i.kind == media::Kind::Image).map(|i| i.rel.clone()).collect();
            if shown.iter().any(|p| p == rel) {
                return shown;
            }
        }
        if self.media_view && self.media_return.is_none() && dir == self.media_dir {
            let shown: Vec<PathBuf> = self.media_items.iter().filter(|i| i.kind == media::Kind::Image).map(|i| i.rel.clone()).collect();
            if shown.iter().any(|p| p == rel) {
                return shown;
            }
        }
        let Some(root) = &self.root else { return Vec::new() };
        media::items(root, dir).into_iter().filter(|i| i.kind == media::Kind::Image).map(|i| i.rel).collect()
    }

    /// Where the open picture stands among the pictures of its folder: (index, count).
    pub fn image_place(&self) -> Option<(usize, usize)> {
        let rel = &self.asset.as_ref().filter(|a| matches!(a.kind, AssetKind::Image(_)))?.rel;
        let at = self.image_peers.iter().position(|p| p == rel)?;
        Some((at, self.image_peers.len()))
    }

    /// Viewer: shows the next (`delta` 1) or the previous (-1) picture of the same folder,
    /// going round at the ends.
    pub fn step_image(&mut self, delta: i32, tx: &mut Tx) {
        let Some((at, count)) = self.image_place() else { return };
        if count < 2 {
            return;
        }
        let next = self.image_peers[(at as i64 + delta as i64).rem_euclid(count as i64) as usize].clone();
        let peers = std::mem::take(&mut self.image_peers);
        self.selected = Some(next.clone());
        self.request(Intent::Open(next.clone()), tx);
        // The walk keeps its list, so a file added meanwhile does not shift the place.
        if self.asset.as_ref().is_some_and(|a| a.rel == next) && peers.contains(&next) {
            self.image_peers = peers;
        }
    }

    fn show_asset(&mut self, asset: Asset) {
        self.drop_preview();
        // What was typed about the file shown before is kept.
        self.save_description();
        self.asset_tags = self.store.as_ref().and_then(|store| store.file_tags(&asset.rel).ok()).unwrap_or_default();
        self.asset_meta = self.store.as_ref().and_then(|store| store.file_meta(&asset.rel).ok()).unwrap_or_default();
        self.asset_children = self.store.as_ref().and_then(|store| store.file_children(&asset.rel).ok()).unwrap_or_default();
        self.asset_comments = self.store.as_ref().and_then(|store| store.file_comments(&asset.rel).ok()).unwrap_or_default();
        self.asset_desc = TextEdit::new(self.asset_meta.description.as_str());
        (self.asset_desc.anchor, self.asset_desc.focus) = (0, 0);
        self.comment_edit = TextEdit::new("");
        self.asset_created = self.root.as_ref().and_then(|root| root.file_path(&asset.rel).ok()).and_then(|path| std::fs::metadata(path).ok())
            .and_then(|meta| meta.created().or_else(|_| meta.modified()).ok())
            .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|d| crate::store::local_stamp(d.as_secs())).unwrap_or_default();
        self.file_tag_edit = TextEdit::new("");
        self.asset = Some(asset);
        self.doc = None;
        self.inline.borrow_mut().clear();
        self.notice = None;
    }

    /// Opens a sound, a video, a 3D model or a model format only another application reads.
    fn load_media(&mut self, rel: &Path) {
        let Some(root) = self.root.clone() else { return };
        let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let Some(bytes) = root.size(rel) else { return self.error(format!("Cannot open {}", rel.display())) };
        let kind = if model::is_model(&name) {
            let folder = rel.parent().unwrap_or(Path::new("")).to_path_buf();
            // Another file a glTF names is read through the same root boundary.
            let sibling = |file: &str| workspace::normalize(&folder.join(file)).and_then(|rel| root.read_bytes(&rel, MAX_MODEL_BYTES).ok());
            let mesh = root.read_bytes(rel, MAX_MODEL_BYTES).map_err(|e| e.to_string()).and_then(|data| model::parse(&name, &data, &sibling));
            match mesh {
                Ok(mesh) => {
                    AssetKind::Model(Box::new(ModelView::new(mesh)))
                }
                Err(e) => return self.error(format!("Cannot show {}: {e}", rel.display())),
            }
        } else if model::is_foreign_model(&name) {
            AssetKind::Foreign
        } else {
            let path = match root.file_path(rel) {
                Ok(path) => path,
                Err(e) => return self.error(e),
            };
            let video = is_video(&name);
            let player = if video { Player::file(path) } else { Player::audio(path) };
            if video {
                player.set_muted(false);
            }
            if let Some(waker) = &self.waker {
                player.set_waker(waker.clone());
            }
            player.preload();
            let ticker = Ticker::start(self.waker.clone());
            if video { AssetKind::Video(player, ticker) } else { AssetKind::Sound(player, ticker) }
        };
        self.show_asset(Asset { rel: rel.to_path_buf(), name, kind, size: [0, 0], bytes: bytes as usize });
        // A model Blender has converted before, or may convert without being asked, opens at once.
        if self.can_preview_with_blender() && (self.settings.model_previews || self.kept_model().is_some()) {
            self.preview_with_blender();
        }
    }

    /// Player: play or pause; from the end it starts again.
    pub fn player_toggle(&mut self) {
        if let Some(p) = self.asset.as_ref().and_then(|a| a.kind.player()) {
            if p.is_playing() { p.pause() } else { p.play() }
        }
    }

    /// Player: jumps to `fraction` of the clip (0 to 1).
    pub fn player_seek(&mut self, fraction: f32) {
        if let Some(p) = self.asset.as_ref().and_then(|a| a.kind.player())
            && let Some(duration) = p.duration()
        {
            p.seek(duration * f64::from(fraction.clamp(0.0, 1.0)));
        }
    }

    pub fn player_loop(&mut self) {
        if let Some(p) = self.asset.as_ref().and_then(|a| a.kind.player()) {
            p.set_looping(!p.looping());
        }
    }

    /// Model viewer: turn, zoom or reset the view, then draw it again.
    pub fn model_view(&mut self, change: impl FnOnce(model::View) -> model::View) {
        if let Some(AssetKind::Model(m)) = self.asset.as_mut().map(|a| &mut a.kind) {
            let next = change(m.view);
            if next != m.view {
                m.view = next;
                m.draw(true);
            }
        }
    }

    /// Model viewer: the hand turns the model; `done` when it lets go. On the way the picture
    /// is drawn faster and its outlines are rougher.
    pub fn model_turn(&mut self, dx: f32, dy: f32, done: bool) {
        let from = self.model_grab;
        if let Some(AssetKind::Model(m)) = self.asset.as_mut().map(|a| &mut a.kind) {
            m.view = from.turned(dx, dy);
            m.draw(done);
        }
    }

    /// Model viewer: it takes `w` x `h` pixels of the screen now.
    pub fn model_size(&mut self, w: f32, h: f32) {
        if let Some(AssetKind::Model(m)) = self.asset.as_mut().map(|a| &mut a.kind) {
            let k = (ModelView::SIDE / w.max(h).max(1.0)).min(1.0);
            let size = ((w * k) as usize, (h * k) as usize);
            if size != m.size && size.0 > 0 && size.1 > 0 {
                m.size = size;
                m.draw(true);
            }
        }
    }

    /// Opens the shown file in the application macOS has for it (Blender for a .blend).
    /// Whether the open model can be converted for the viewer by the Blender found on this Mac.
    pub fn can_preview_with_blender(&self) -> bool {
        self.blender.is_some() && self.asset.as_ref().is_some_and(|a| matches!(a.kind, AssetKind::Foreign) && crate::blender::converts(&a.name))
    }

    /// The viewer moves on from a model Blender is still converting.
    fn drop_preview(&mut self) {
        if let Some(rel) = self.blender_busy.take() {
            self.thumbs.borrow_mut().remove(&rel);
        }
        self.blender_reply.cancel();
    }

    /// The kept GLB copy of the open model, when Blender made one before.
    fn kept_model(&self) -> Option<PathBuf> {
        let rel = &self.asset.as_ref()?.rel;
        let key = crate::previews::key(&self.root.as_ref()?.file_path(rel).ok()?)?;
        Some(crate::previews::model(&self.previews_dir()?, &key)).filter(|path| path.is_file())
    }

    /// Shows the open model through the GLB copy Blender makes of it (no window, no scripts
    /// from the file). The copy is kept, so Blender runs once for a file.
    pub fn preview_with_blender(&mut self) {
        if !self.can_preview_with_blender() || self.blender_busy.is_some() {
            return;
        }
        let (Some(root), Some(blender), Some(rel)) = (self.root.clone(), self.blender.clone(), self.asset.as_ref().map(|a| a.rel.clone())) else { return };
        let Some(dir) = self.previews_dir() else { return };
        let src = match root.file_path(&rel) {
            Ok(path) => path,
            Err(e) => return self.error(e),
        };
        self.notice = None;
        self.blender_busy = Some(rel.clone());
        self.blender_reply.request((blender, dir, src, rel), |(blender, dir, src, rel)| {
            let read = || {
                let key = crate::previews::key(&src).ok_or("The file cannot be read.")?;
                let copy = crate::previews::model(&dir, &key);
                if !copy.is_file() {
                    let mut result = Ok(());
                    let job = crate::previews::Job { key, src: src.clone(), turn: false };
                    crate::previews::run(&blender, &dir, &[job], crate::previews::TIMEOUT, &mut |_, r| result = r);
                    // A model without a picture (nothing in it is shown) may still have a copy.
                    if !copy.is_file() {
                        return Err(result.err().unwrap_or_else(|| "Blender could not convert this file.".to_string()));
                    }
                }
                let size = std::fs::metadata(&copy).map_or(0, |m| m.len());
                if size > MAX_MODEL_BYTES {
                    return Err(format!("The converted model is too large to show ({} MB).", size / (1024 * 1024)));
                }
                let glb = std::fs::read(&copy).map_err(|e| format!("Cannot read the converted model: {e}"))?;
                model::parse("preview.glb", &glb, &|_| None)
            };
            let reply = read();
            (rel, reply)
        });
    }

    // ── Pictures of 3D models ──────────────────────────────────────────────────────────────

    fn previews_dir(&self) -> Option<PathBuf> {
        self.config_dir().map(|dir| dir.join(crate::previews::DIR))
    }

    /// The kept picture of the model `rel`. One that is missing is noted, and Blender makes it
    /// in the background ([`State::previews_sync`]).
    fn model_thumb(&self, rel: &Path, scale: f32) -> Option<Image> {
        let path = self.root.as_ref()?.file_path(rel).ok()?;
        let dir = self.previews_dir()?;
        let key = crate::previews::key(&path).filter(|_| crate::previews::draws(&path.to_string_lossy()))?;
        if let Ok(bytes) = std::fs::read(crate::previews::picture(&dir, &key)) {
            return Some(self.images.load_scaled(bytes, self.tile().max(THUMB), scale));
        }
        if self.settings.model_previews && self.blender.is_some() && crate::previews::failed(&dir, &key).is_none() {
            self.preview_want.borrow_mut().insert(rel.to_path_buf(), crate::previews::Job { key, src: path, turn: false });
            if let Some(waker) = &self.waker {
                waker();
            }
        }
        None
    }

    /// A model's tile came on the screen or left it. Its turntable is in memory only while it
    /// is there.
    pub fn turn_visible(&mut self, rel: &Path, on: bool) {
        if on {
            self.turn_seen.insert(rel.to_path_buf());
        } else {
            self.turn_seen.remove(rel);
            self.turns.borrow_mut().remove(rel);
        }
    }

    fn turns_drop(&mut self) {
        self.turn_seen.clear();
        self.turns.borrow_mut().clear();
    }

    /// The window is drawn anew: what turns in it is counted again. With `still` (the system
    /// asks for less motion) nothing turns.
    pub(crate) fn turns_begin(&self, still: bool) {
        self.turn_still.set(still);
        self.turn_drawn.borrow_mut().clear();
    }

    /// The turntable of the model `rel`, for a tile `wide` points wide: `None` while the tile is
    /// out of sight, or until Blender has drawn it ([`State::previews_sync`]).
    pub fn turntable(&self, rel: &Path, wide: f32, scale: f32) -> Option<Image> {
        if !self.settings.model_turn || self.turn_still.get() || !self.turn_seen.contains(rel) {
            return None;
        }
        self.turn_drawn.borrow_mut().insert(rel.to_path_buf());
        if let Some(known) = self.turns.borrow().get(rel) {
            return known.clone().filter(|image| image.intrinsic_size().is_some());
        }
        let find = || {
            let path = self.root.as_ref()?.file_path(rel).ok()?;
            let dir = self.previews_dir()?;
            let key = crate::previews::key(&path).filter(|_| crate::previews::draws(&path.to_string_lossy()))?;
            if let Ok(bytes) = std::fs::read(crate::previews::turntable(&dir, &key)) {
                // A large tile on a fine screen takes the sheet at three quarters: memory counts.
                let sheet = wide * crate::previews::TURN.0 as f32;
                return Some(self.images.load_scaled(bytes, sheet, scale.min(2400.0 / sheet)));
            }
            if self.settings.model_previews && self.blender.is_some() && crate::previews::picture(&dir, &key).is_file() && !crate::previews::turn_failed(&dir, &key) {
                self.turn_want.borrow_mut().insert(rel.to_path_buf(), crate::previews::Job { key, src: path, turn: true });
                if let Some(waker) = &self.waker {
                    waker();
                }
            }
            None
        };
        let image = find();
        self.turns.borrow_mut().insert(rel.to_path_buf(), image.clone());
        image.filter(|image| image.intrinsic_size().is_some())
    }

    /// Moves the turntables on when their frame has stood long enough, without drawing the
    /// window anew. Returns when to look again; `None` while nothing turns.
    pub fn turn_tick(&mut self) -> Option<std::time::Duration> {
        if !self.settings.model_turn || self.turn_still.get() || self.turn_seen.is_empty() || !matches!(self.tab, Tab::Media | Tab::Generate) {
            self.turn_at = None;
            return None;
        }
        let stands = std::time::Duration::from_millis(crate::previews::TURN_MS);
        let now = std::time::Instant::now();
        let gone = now - *self.turn_at.get_or_insert(now);
        if gone < stands {
            return Some(stands - gone);
        }
        self.turn_at = Some(now);
        self.turn_frame += 1;
        let (column, row) = crate::previews::turn_frame(self.turn_frame);
        for (live, wide) in [(&self.turn_tile, self.tile()), (&self.turn_row, GENERATED_THUMB)] {
            live.set([-(column as f32) * wide, -(row as f32) * wide * 0.75]);
        }
        let drawn = self.turn_drawn.borrow();
        self.turns.borrow_mut().retain(|rel, _| drawn.contains(rel));
        Some(stands)
    }

    /// Settings: the models on tiles turn, or stand still.
    pub fn toggle_model_turn(&mut self) {
        self.settings.model_turn = !self.settings.model_turn;
        self.turn_want.borrow_mut().clear();
        self.turns.borrow_mut().clear();
        self.persist_settings();
    }

    /// Whether the picture of the model `rel` is being made, or waits for its turn.
    pub fn preview_waits(&self, rel: &Path) -> bool {
        self.preview_want.borrow().contains_key(rel) || self.preview_now.iter().any(|r| r == rel)
    }

    /// Takes in the pictures that are ready and starts Blender for the next ones. True when
    /// something changed.
    fn previews_sync(&mut self) -> bool {
        let landed = std::mem::take(&mut *self.preview_landed.lock().unwrap_or_else(|e| e.into_inner()));
        let mut changed = !landed.is_empty();
        for rel in landed {
            self.thumbs.borrow_mut().remove(&rel);
            self.turns.borrow_mut().remove(&rel);
            self.preview_now.retain(|r| *r != rel);
        }
        if self.preview_done.take().is_some() {
            self.preview_now.clear();
            changed = true;
        }
        // The model being opened gets its picture from its own run.
        if let Some(rel) = &self.blender_busy {
            self.preview_want.borrow_mut().remove(rel);
        }
        if self.preview_done.is_pending() || (self.preview_want.borrow().is_empty() && self.turn_want.borrow().is_empty()) {
            return changed;
        }
        let (Some(blender), Some(dir), true) = (self.blender.clone(), self.previews_dir(), self.settings.model_previews) else {
            self.preview_want.borrow_mut().clear();
            self.turn_want.borrow_mut().clear();
            return changed;
        };
        let (mut rels, mut turning, mut jobs) = (Vec::new(), Vec::new(), Vec::new());
        while jobs.len() < crate::previews::BATCH && let Some((rel, job)) = self.preview_want.borrow_mut().pop_first() {
            // Asked for again while Blender was drawing it: it is there by now.
            if crate::previews::picture(&dir, &job.key).is_file() || crate::previews::failed(&dir, &job.key).is_some() {
                self.thumbs.borrow_mut().remove(&rel);
                changed = true;
                continue;
            }
            rels.push(rel);
            jobs.push(job);
        }
        // Turntables come when every picture is there.
        while rels.is_empty() && jobs.len() < crate::previews::TURN_BATCH && let Some((rel, job)) = self.turn_want.borrow_mut().pop_first() {
            jobs.push(job);
            turning.push(rel);
        }
        rels.append(&mut turning);
        if jobs.is_empty() {
            return changed;
        }
        self.preview_now = rels.clone();
        let (landed, waker) = (self.preview_landed.clone(), self.waker.clone());
        self.preview_done.request((), move |()| {
            crate::previews::run(&blender, &dir, &jobs, crate::previews::TIMEOUT, &mut |n, _| {
                landed.lock().unwrap_or_else(|e| e.into_inner()).push(rels[n].clone());
                if let Some(waker) = &waker {
                    waker();
                }
            });
        });
        true
    }

    /// Settings: Blender makes pictures of models on its own, or only when a model is opened
    /// and its button is pressed.
    pub fn toggle_model_previews(&mut self) {
        self.settings.model_previews = !self.settings.model_previews;
        self.preview_want.borrow_mut().clear();
        self.turn_want.borrow_mut().clear();
        self.thumbs.borrow_mut().clear();
        self.turns.borrow_mut().clear();
        self.persist_settings();
    }

    pub fn open_outside(&mut self, tx: &mut Tx) {
        let (Some(root), Some(rel)) = (self.root.clone(), self.asset.as_ref().map(|a| a.rel.clone())) else { return };
        match root.file_path(&rel) {
            Ok(path) => {
                if let Err(e) = tx.open_path(&path) {
                    self.error(format!("Cannot open {}: {e:?}", rel.display()));
                }
            }
            Err(e) => self.error(e),
        }
    }

    /// The image a Markdown document at `doc` shows for the link target `src`: a file inside
    /// the project, relative to the document's folder. Decoded once per open document.
    pub fn inline_image(&self, doc: &Path, src: &str) -> Option<Image> {
        let src = src.trim().trim_start_matches('<').trim_end_matches('>');
        // No web addresses: nothing is fetched from the network.
        if src.is_empty() || src.contains("://") || src.starts_with('/') || !is_image(src) {
            return None;
        }
        // Relative to the document first, then to the project folder: a path written from the
        // project's top (`Art/Logo/x.png` in `docs/spec.md`) is found too.
        let src = src.replace("%20", " ");
        let near = workspace::normalize(&doc.parent().unwrap_or(Path::new("")).join(&src));
        let top = workspace::normalize(Path::new(&src));
        for rel in [near, top].into_iter().flatten() {
            let known = self.inline.borrow().get(&rel).cloned();
            let image = known.unwrap_or_else(|| {
                let image = self.decode(&rel).ok().map(|(image, _, _)| image);
                self.inline.borrow_mut().insert(rel.clone(), image.clone());
                image
            });
            if image.is_some() {
                return image;
            }
        }
        None
    }

    pub(crate) fn load(&mut self, rel: &Path) {
        if self.links_stale {
            self.refresh_links();
        }
        let name = rel.to_string_lossy();
        if is_image(&name) {
            return self.load_image(rel);
        }
        if is_sound(&name) || is_video(&name) || model::is_model(&name) || model::is_foreign_model(&name) {
            return self.load_media(rel);
        }
        let Some(root) = &self.root else { return };
        match root.read_text(rel) {
            Ok(disk) => {
                let crlf = disk.contains("\r\n");
                let mut edit = TextEdit::new(disk.replace("\r\n", "\n"));
                // A new document starts with the caret at its top.
                (edit.anchor, edit.focus) = (0, 0);
                let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.save_description();
                self.doc = Some(Doc { rel: rel.to_path_buf(), name, baseline: edit.text.clone(), edit, disk, crlf });
                self.asset = None;
                self.inline.borrow_mut().clear();
                self.notice = None;
            }
            Err(e) => self.error(e),
        }
    }

    /// Explicit Save. Returns whether the document is now saved; asks first when the file
    /// changed on disk since it was loaded.
    pub fn save(&mut self) -> bool {
        let saved = self.save_now();
        if saved {
            // A saved text may name other things with `[[...]]`: the links are read again.
            self.refresh_links();
        }
        saved
    }

    fn save_now(&mut self) -> bool {
        match self.tab.kind() {
            // A design document has nothing unsaved: every change to it is written at once.
            None if self.tab.immediate() => {
                self.keep_typing();
                true
            }
            None if self.tab == Tab::Overview => self.save_game(),
            None => self.save_doc(),
            Some(kind) => self.save_record(kind),
        }
    }

    /// Saves the document; see [`State::save`].
    pub fn save_doc(&mut self) -> bool {
        let Some(doc) = &self.doc else { return false };
        if !doc.dirty() {
            return true;
        }
        let rel = doc.rel.clone();
        if self.refuse_locked(&rel) {
            return false;
        }
        let (Some(root), Some(doc)) = (&self.root, &self.doc) else { return false };
        match root.read_text(&doc.rel) {
            Ok(current) if current != doc.disk => {
                self.prompt = Some(Prompt::Conflict);
                false
            }
            Ok(_) => self.write(),
            Err(e) => {
                self.error(e);
                false
            }
        }
    }

    fn write(&mut self) -> bool {
        let (Some(root), Some(doc)) = (&self.root, &mut self.doc) else { return false };
        let out = doc.output();
        match root.write_text(&doc.rel, &out) {
            Ok(()) => {
                doc.disk = out;
                doc.baseline = doc.edit.text.clone();
                self.notice = Some(Notice::Info(format!("Saved {}", doc.name)));
                true
            }
            Err(e) => {
                self.error(e);
                false
            }
        }
    }

    /// Unsaved prompt: save, then go on with what was asked.
    pub fn prompt_save(&mut self, tx: &mut Tx) {
        let Some(Prompt::Unsaved(intent)) = self.prompt.take() else { return };
        let saved = match &intent {
            Intent::Open(_) => self.save_doc(),
            Intent::Record(kind, _) => self.save_record(*kind),
            Intent::Board => self.save_record(Kind::Task),
            // Closing or changing the project: everything must be saved first.
            _ => {
                (!self.doc_dirty() || self.save_doc())
                    && (!self.game_page.as_ref().is_some_and(GamePage::dirty) || self.save_game())
                    && RECORD_KINDS.into_iter().all(|kind| !self.draft(kind).is_some_and(Draft::dirty) || self.save_record(kind))
            }
        };
        if saved {
            self.perform(intent, tx);
        }
    }

    /// Unsaved prompt: go on with what was asked without saving. The edits are only dropped
    /// once the new file or root has opened, so a failed load or a cancelled dialog keeps them.
    pub fn prompt_discard(&mut self, tx: &mut Tx) {
        let Some(Prompt::Unsaved(intent)) = self.prompt.take() else { return };
        self.perform(intent, tx);
    }

    pub fn prompt_cancel(&mut self) {
        if self.prompt == Some(Prompt::Ai) {
            // A request on its way is dropped: its reply never lands.
            self.ai_reply.cancel();
            self.ai_job = None;
        }
        if self.prompt == Some(Prompt::UnityEditor) {
            // A call on its way is not stopped in Unity, but its answer is dropped here.
            self.unity_tools_reply.cancel();
            self.unity_call_reply.cancel();
            self.unity_editor = None;
        }
        if self.prompt == Some(Prompt::NewProject) {
            self.wizard = None;
        }
        self.calendar = None;
        self.export = None;
        self.sheets.column = None;
        self.texts.incoming.clear();
        self.prompt = None;
    }

    /// Conflict prompt: write the editor text over the changed file.
    pub fn conflict_overwrite(&mut self) {
        if self.prompt.take() == Some(Prompt::Conflict) {
            self.write();
        }
    }

    /// Conflict prompt: drop the edits and load the file from disk.
    pub fn conflict_reload(&mut self) {
        if self.prompt.take() == Some(Prompt::Conflict)
            && let Some(rel) = self.doc.as_ref().map(|d| d.rel.clone())
        {
            self.load(&rel);
        }
    }

    pub fn set_smoothing(&mut self, mode: Smoothing, tx: &mut Tx) {
        self.settings.font_smoothing = mode;
        tx.set_font_smoothing(rune_smoothing(mode));
        self.persist_settings();
    }

    /// The typeface picked for `what`; empty for Inter.
    pub fn font(&self, what: FontUse) -> &str {
        match what {
            FontUse::Window => &self.settings.font_ui,
            FontUse::Text => &self.settings.font_text,
        }
    }

    /// Settings: opens the list of typefaces for `what`, or closes it. The installed ones are
    /// read the first time, off the UI thread.
    pub fn pick_font(&mut self, what: FontUse) {
        self.font_pick = if self.font_pick == Some(what) { None } else { Some(what) };
        self.font_find = TextEdit::new("");
        if self.font_pick.is_some() && self.faces.is_none() && !self.faces_reply.is_pending() {
            let lister = self.font_lister;
            self.faces_reply.request((), move |()| lister());
        }
    }

    /// Settings: takes the typeface `name` (empty for Inter) for `what`, at once.
    pub fn set_font(&mut self, what: FontUse, name: &str, tx: &mut Tx) {
        use crate::ui::theme::{FAMILY, READ_FAMILY};
        let name = if name == READ_FAMILY || !crate::fonts::usable(name) { "" } else { name };
        match what {
            FontUse::Window => {
                self.settings.font_ui = name.to_string();
                // Tooltips and the like, which name no family, follow too.
                tx.set_font_families(if name.is_empty() { READ_FAMILY } else { name }, FAMILY);
            }
            FontUse::Text => self.settings.font_text = name.to_string(),
        }
        self.persist_settings();
    }

    /// Settings: picks the skin. The default one is stored as nothing.
    pub fn set_skin(&mut self, id: &str) {
        use crate::ui::theme::{CUSTOM, SKINS, parse_palette, skin};
        // What was typed into the palette so far is kept before the look changes.
        self.palette_keep();
        self.palette_armed = None;
        if id == CUSTOM {
            // The first time, the user's skin starts as a copy of the one in use.
            if parse_palette(&self.settings.skin_custom).is_none() {
                self.settings.skin_custom = skin(&self.settings.skin).colors.join(",");
            }
            self.settings.skin = CUSTOM.to_string();
            self.palette_fill();
        } else {
            self.settings.skin = if id == SKINS[0].id { String::new() } else { skin(id).id.to_string() };
        }
        self.persist_settings();
    }

    /// Whether the skin in use is the user's own.
    pub fn skin_is_custom(&self) -> bool {
        self.settings.skin == crate::ui::theme::CUSTOM && crate::ui::theme::parse_palette(&self.settings.skin_custom).is_some()
    }

    /// Settings: fills the 22 colour fields from the stored palette.
    fn palette_fill(&mut self) {
        self.palette_edits = match crate::ui::theme::parse_palette(&self.settings.skin_custom) {
            Some(colors) => colors.iter().map(|c| TextEdit::new(c.as_str())).collect(),
            None => Vec::new(),
        };
    }

    /// The user's palette as the colour fields have it now: while Settings is open, a valid
    /// colour typed into a field shows at once. The stored palette otherwise.
    pub fn palette_live(&self) -> String {
        if self.settings_open && self.skin_is_custom() && self.palette_edits.len() == 22 {
            let stored = crate::ui::theme::parse_palette(&self.settings.skin_custom);
            let colors: Vec<String> = self.palette_edits.iter().enumerate()
                .map(|(i, edit)| crate::ui::theme::valid_hex(&edit.text).or_else(|| stored.as_ref().map(|s| s[i].clone())).unwrap_or_default())
                .collect();
            return colors.join(",");
        }
        self.settings.skin_custom.clone()
    }

    /// Settings: stores the palette as the fields have it (a field that is not a colour keeps
    /// the colour it had). Called on Return in a field, on another skin and when Settings closes.
    pub fn palette_keep(&mut self) {
        if !(self.settings_open && self.skin_is_custom() && self.palette_edits.len() == 22) {
            return;
        }
        let live = self.palette_live();
        if live != self.settings.skin_custom && crate::ui::theme::parse_palette(&live).is_some() {
            self.settings.skin_custom = live;
            self.persist_settings();
        }
        self.palette_fill();
    }

    /// Settings: replaces the user's palette with the colours of the built-in skin `id`. The
    /// first press only arms it, the second does it.
    pub fn palette_copy(&mut self, id: &'static str) {
        if self.palette_armed != Some(id) {
            self.palette_armed = Some(id);
            return;
        }
        self.palette_armed = None;
        self.settings.skin_custom = crate::ui::theme::skin(id).colors.join(",");
        self.persist_settings();
        self.palette_fill();
    }

    /// Turns wrapping of long lines in the text editors on or off.
    pub fn toggle_wrap(&mut self) {
        self.settings.text_wrap = !self.settings.text_wrap;
        self.persist_settings();
    }

    /// Changes the size of Markdown headings of `level` (1 or 2) by `delta` steps, within limits.
    pub fn step_heading(&mut self, level: u8, delta: i32) {
        let (steps, limits) = match level {
            1 => (&mut self.settings.h1_steps, H1_STEPS),
            _ => (&mut self.settings.h2_steps, H2_STEPS),
        };
        let next = limits.clamp(*steps as i32 + delta);
        if next != *steps {
            *steps = next;
            self.persist_settings();
        }
    }

    /// Sets the project tree width within its limits. A drag calls this on every move and
    /// [`State::commit_tree_width`] once at its end.
    pub fn set_tree_width(&mut self, width: f32) {
        if width.is_finite() {
            self.settings.tree_width = TREE_WIDTH.clamp(width.round() as i32);
        }
    }

    pub fn commit_tree_width(&mut self) {
        self.persist_settings();
    }

    /// Whether the current section has a Markdown text that takes formatting commands.
    /// The text of the open file, for its field.
    pub fn doc_edit(&mut self) -> &mut TextEdit {
        match self.doc.as_mut() {
            Some(doc) => &mut doc.edit,
            None => &mut self.scratch,
        }
    }

    /// Does a command of the tree on the open file.
    pub fn on_open_file(&mut self, act: fn(&mut State)) {
        if let Some(rel) = self.doc.as_ref().map(|d| d.rel.clone()) {
            self.selected = Some(rel);
            act(self);
        }
    }

    /// The files whose path holds every word typed into "Find file", the first 200.
    pub fn found_files(&self) -> Vec<PathBuf> {
        let words = crate::find::words(&self.file_find.text);
        self.project.paths.iter().filter(|p| crate::find::in_title(&words, &workspace::slashed(p))).take(200).cloned().collect()
    }

    pub fn can_format(&self) -> bool {
        match self.tab.kind() {
            None => self.tab == Tab::Files && self.doc.as_ref().is_some_and(|d| markdown::is_markdown(&d.name)),
            Some(kind) => self.draft(kind).is_some(),
        }
    }

    /// Applies a toolbar command to the editor's selection as one edit. Like typing, it only
    /// changes the editor text; nothing is written until Save.
    pub fn format(&mut self, format: Format) {
        if !self.can_format() {
            return;
        }
        let Some(edit) = self.active_edit() else { return };
        let (a, b) = edit.range();
        let change = markdown::format(&edit.text, a..b, format);
        // One history step, so a single Undo takes the whole command back.
        edit.undo_group(|e| {
            e.set_selection(change.range.start, change.range.end);
            e.insert(&change.text);
            e.set_selection(change.select.start, change.select.end);
        });
    }

    /// Beautify: tidies the whole Markdown text (aligned tables, spaces, blank lines) as one
    /// edit. Like typing, it only changes the editor text; nothing is written until Save.
    pub fn beautify(&mut self) {
        if !self.can_format() {
            return;
        }
        let Some(edit) = self.active_edit() else { return };
        let Some(change) = markdown::beautify(&edit.text, edit.focus) else { return };
        edit.undo_group(|e| {
            e.set_selection(change.range.start, change.range.end);
            e.insert(&change.text);
            e.set_selection(change.select.start, change.select.end);
        });
    }

    /// How many steps the current section's text can undo and redo.
    pub fn history(&self) -> (usize, usize) {
        match self.tab.kind() {
            None if self.tab.immediate() => (0, 0),
            None => self.doc.as_ref().map_or((0, 0), |d| d.edit.history_len()),
            Some(kind) => self.draft(kind).map_or((0, 0), |d| d.body.history_len()),
        }
    }

    /// Takes back the last typing group or command in the editor. Like typing, it only changes
    /// the editor text; undoing back to the saved text makes the document clean again.
    pub fn undo(&mut self) {
        if let Some(edit) = self.active_edit() {
            edit.undo();
        }
    }

    pub fn redo(&mut self) {
        if let Some(edit) = self.active_edit() {
            edit.redo();
        }
    }

    // ── Project tree commands ──────────────────────────────────────────────────────────────

    /// The folder new entries go to: the selected folder, or the folder of the selected file.
    fn target_dir(&self) -> PathBuf {
        match &self.selected {
            Some(rel) if self.rows.iter().any(|r| &r.rel == rel && r.is_dir) => rel.clone(),
            Some(rel) => rel.parent().map(Path::to_path_buf).unwrap_or_default(),
            None => PathBuf::new(),
        }
    }

    fn ask_name(&mut self, op: NameOp, text: &str) {
        let inside = match &op {
            NameOp::NewFile(dir) | NameOp::NewDir(dir) => Some(dir.join("x")),
            NameOp::Rename(rel) => Some(rel.clone()),
            NameOp::RenameDocument(_) => None,
        };
        if self.root.is_none() || self.prompt.is_some() || inside.is_some_and(|rel| self.refuse_locked(&rel)) {
            return;
        }
        self.name_edit = TextEdit::new(text);
        // Select the name without its extension, ready to be typed over.
        let stem = text.rfind('.').filter(|i| *i > 0).unwrap_or(text.len());
        self.name_edit.set_selection(0, stem);
        self.name_error = None;
        self.prompt = Some(Prompt::Name(op));
    }

    /// Opens the context menu of the tree row `rel` at a point of the window.
    pub fn open_tree_menu(&mut self, rel: &Path, x: f32, y: f32) {
        if self.prompt.is_none() && !self.settings_open {
            self.selected = Some(rel.to_path_buf());
            self.tree_menu = Some((rel.to_path_buf(), [x, y]));
        }
    }

    /// Runs a command of the tree's context menu on the row it was opened for.
    pub fn tree_menu_run(&mut self, cmd: TreeCmd, tx: &mut Tx) {
        let Some((rel, _)) = self.tree_menu.take() else { return };
        self.selected = Some(rel.clone());
        match cmd {
            TreeCmd::Open if self.rows.iter().any(|r| r.rel == rel && r.is_dir) => self.toggle_dir(&rel),
            TreeCmd::Open => self.request(Intent::Open(rel), tx),
            TreeCmd::Rename => self.ask_rename(),
            TreeCmd::MoveTo => self.ask_move(),
            TreeCmd::Delete => self.ask_delete(),
            TreeCmd::NewFile => self.ask_new_file(),
            TreeCmd::NewDir => self.ask_new_dir(),
        }
    }

    /// Asks which folder the selected file moves into.
    pub fn ask_move(&mut self) {
        let (Some(rel), None) = (self.selected.clone(), &self.prompt) else { return };
        if self.rows.iter().any(|r| r.rel == rel && r.is_dir) {
            self.error("Only files can be moved; a folder stays where it is.");
            return;
        }
        if !self.refuse_locked(&rel) {
            // The folder list is the one the gallery keeps.
            self.refresh_media();
            self.prompt = Some(Prompt::MoveTo(rel));
        }
    }

    /// Move dialog: moves the file into the picked folder. Nothing is replaced.
    pub fn move_confirm(&mut self, dir: &Path) {
        if let Some(Prompt::MoveTo(rel)) = self.prompt.clone() {
            self.prompt = None;
            self.move_media(&rel, dir);
        }
    }

    pub fn ask_new_file(&mut self) {
        self.ask_name(NameOp::NewFile(self.target_dir()), "untitled.md");
    }

    pub fn ask_new_dir(&mut self) {
        self.ask_name(NameOp::NewDir(self.target_dir()), "New folder");
    }

    pub fn ask_rename(&mut self) {
        if let Some(rel) = self.selected.clone() {
            if self.refuse_required(&rel) {
                return;
            }
            let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            self.ask_name(NameOp::Rename(rel), &name);
        }
    }

    pub fn ask_delete(&mut self) {
        if let (Some(rel), None) = (self.selected.clone(), &self.prompt)
            && !self.refuse_locked(&rel)
            && !self.refuse_required(&rel)
        {
            self.prompt = Some(Prompt::Delete(rel));
        }
    }

    /// Name dialog: create or rename with the typed name. A refused name keeps the dialog open
    /// and says why.
    pub fn name_submit(&mut self, tx: &mut Tx) {
        let (Some(Prompt::Name(op)), Some(root)) = (self.prompt.clone(), self.root.clone()) else { return };
        let name = self.name_edit.text.trim().to_string();
        if let NameOp::RenameDocument(id) = &op {
            let id = id.clone();
            match self.store_for_write().map(|store| store.rename_document(&id, &name)) {
                Some(Ok(())) => {
                    self.prompt = None;
                    self.reload_records();
                }
                Some(Err(e)) => self.name_error = Some(e.to_string()),
                None => {}
            }
            return;
        }
        let done = match &op {
            NameOp::NewFile(dir) => root.create_file(dir, &name),
            NameOp::NewDir(dir) => root.create_dir(dir, &name),
            NameOp::Rename(rel) if rel.file_name().is_some_and(|old| old.to_string_lossy() == name) => Ok(rel.clone()),
            NameOp::Rename(rel) => root.rename(rel, &name),
            NameOp::RenameDocument(_) => return,
        };
        let new = match done {
            Ok(new) => new,
            Err(e) => {
                self.name_error = Some(e.to_string());
                return;
            }
        };
        self.prompt = None;
        self.notice = None;
        match op {
            NameOp::NewFile(dir) | NameOp::NewDir(dir) => {
                if !dir.as_os_str().is_empty() {
                    self.expanded.insert(dir);
                }
                // A new diagram file starts with a small diagram to change.
                if markdown::is_diagram(&new.to_string_lossy())
                    && let Some(root) = &self.root
                    && root.read_text(&new).is_ok_and(|text| text.is_empty())
                {
                    let _ = root.write_text(&new, "flowchart TD\n    start([Start]) --> next[Next step]\n    next --> done{Done?}\n    done -- yes --> finish([End])\n    done -- no --> next\n");
                }
                self.selected = Some(new.clone());
                self.rebuild_rows();
                if self.tab == Tab::Media {
                    self.refresh_media();
                }
                if self.rows.iter().any(|r| r.rel == new && !r.is_dir) {
                    self.request(Intent::Open(new), tx);
                }
            }
            NameOp::RenameDocument(_) => {}
            NameOp::Rename(old) => {
                // File references in the database follow the rename.
                if let Some(Err(e)) = self.store.as_ref().map(|store| store.rename_path(&old, &new)) {
                    self.error(e);
                }
                self.moved(&old, &new);
                self.reload_records();
                self.rebuild_rows();
                if self.tab == Tab::Media {
                    self.media_picked.clear();
                    self.refresh_media();
                }
            }
        }
    }

    /// Follows a rename of `old` to `new` in everything that names a path under it. Unsaved
    /// edits of a renamed document stay in the editor.
    pub(crate) fn moved(&mut self, old: &Path, new: &Path) {
        let swap = |p: &Path| p.strip_prefix(old).ok().map(|rest| if rest.as_os_str().is_empty() { new.to_path_buf() } else { new.join(rest) });
        let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(doc) = self.doc.as_mut()
            && let Some(rel) = swap(&doc.rel)
        {
            doc.name = name(&rel);
            doc.rel = rel;
        }
        if let Some(asset) = self.asset.as_mut()
            && let Some(rel) = swap(&asset.rel)
        {
            asset.name = name(&rel);
            asset.rel = rel;
        }
        if let Some(rel) = self.selected.as_deref().and_then(swap) {
            self.selected = Some(rel);
        }
        self.expanded = self.expanded.iter().map(|p| swap(p).unwrap_or_else(|| p.clone())).collect();
        self.inline.borrow_mut().clear();
    }

    /// Whether deleting `rel` would drop unsaved edits of the open document.
    pub fn delete_drops_edits(&self, rel: &Path) -> bool {
        self.doc.as_ref().is_some_and(|d| d.dirty() && d.rel.starts_with(rel))
    }

    /// Delete prompt: delete the entry, closing the document or image when it was inside.
    pub fn delete_confirm(&mut self) {
        let (Some(Prompt::Delete(rel)), Some(root)) = (self.prompt.take(), self.root.clone()) else { return };
        if self.refuse_required(&rel) {
            return;
        }
        match root.delete(&rel, self.delete) {
            Ok(()) => {
                if self.doc.as_ref().is_some_and(|d| d.rel.starts_with(&rel)) {
                    self.doc = None;
                }
                // The viewer goes on to the next picture of the walk, or closes.
                let mut next = None;
                if self.asset.as_ref().is_some_and(|a| a.rel.starts_with(&rel)) {
                    if let Some((at, count)) = self.image_place().filter(|(_, count)| *count > 1) {
                        next = Some(self.image_peers[(at + 1) % count].clone()).filter(|peer| !peer.starts_with(&rel));
                    }
                    self.asset = None;
                    let peers: Vec<PathBuf> = std::mem::take(&mut self.image_peers).into_iter().filter(|p| !p.starts_with(&rel)).collect();
                    match next.clone() {
                        Some(peer) => {
                            self.load(&peer);
                            if self.asset.is_some() {
                                self.image_peers = peers;
                            }
                        }
                        None => self.close_asset(),
                    }
                }
                // A file in the Trash keeps no tags here.
                if let Some(store) = &self.store {
                    let _ = store.forget_path(&rel);
                }
                self.selected = next;
                self.expanded.retain(|p| !p.starts_with(&rel));
                // A gallery that showed the folder goes up to the folder around it.
                if self.media_dir.starts_with(&rel) {
                    self.media_dir = rel.parent().map(Path::to_path_buf).unwrap_or_default();
                }
                self.inline.borrow_mut().clear();
                let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let how = if self.delete == Delete::Trash { format!("Moved to {}", crate::paths::TRASH) } else { "Deleted".to_string() };
                self.notice = Some(Notice::Info(format!("{how}: {name}")));
            }
            Err(e) => self.error(e),
        }
        self.rebuild_rows();
        if matches!(self.tab, Tab::Media | Tab::Generate) {
            self.refresh_media();
            self.refresh_generated();
        }
    }

    // ── Tasks and design blocks ────────────────────────────────────────────────────────────

    /// The project database, created on the first write to it.
    fn store_for_write(&mut self) -> Option<&Store> {
        if self.store.is_none() {
            let root = self.root.clone()?;
            if let Err(e) = self.backup_before_upgrade() {
                self.error(e);
                return None;
            }
            match Store::create(&root) {
                Ok(store) => self.store = Some(store),
                Err(e) => self.error(e),
            }
        }
        self.store.as_ref()
    }

    /// Runs `f` on the database and shows its error; `None` when there was one.
    pub(crate) fn db<T>(&mut self, f: impl FnOnce(&Store) -> Result<T, crate::store::StoreError>) -> Option<T> {
        let done = f(self.store_for_write()?);
        match done {
            Ok(value) => Some(value),
            Err(e) => {
                self.error(e);
                None
            }
        }
    }

    /// Re-reads the task and block lists and the links of the open records.
    pub(crate) fn reload_records(&mut self) {
        let (mut tasks, mut blocks, mut failed) = (Vec::new(), Vec::new(), None);
        if let Some(store) = &self.store {
            match (store.tasks(), store.blocks()) {
                (Ok(t), Ok(b)) => (tasks, blocks) = (t, b),
                (Err(e), _) | (_, Err(e)) => failed = Some(e.to_string()),
            }
            for draft in [&mut self.task_draft, &mut self.block_draft].into_iter().flatten() {
                match store.linked(&draft.id) {
                    Ok(links) => draft.links = links,
                    Err(e) => failed = Some(e.to_string()),
                }
            }
        }
        // The list of blocks in the order picked.
        self.categories = self.store.as_ref().and_then(|store| store.categories().ok()).unwrap_or_default();
        let (by, descending) = self.block_sort();
        let by_time = match (&self.store, by) {
            (Some(store), BlockSort::Created | BlockSort::Edited) => store.block_ids_by_time(by == BlockSort::Edited).unwrap_or_default(),
            (Some(store), BlockSort::Custom) => store.block_ids_by_position().unwrap_or_default(),
            _ => Vec::new(),
        };
        crate::store::sort_blocks(&mut blocks, by, descending, &by_time, &self.categories);
        // Cards: the blocks of a card category, each with the pictures attached to it.
        let mut cards = Vec::new();
        self.block_pictures.clear();
        if let Some(store) = &self.store {
            for block in blocks.iter().filter(|b| crate::cards::is_card(&b.category) || b.category.trim().eq_ignore_ascii_case(crate::resources::CATEGORY)) {
                let files: Vec<PathBuf> = store.linked(&block.id).unwrap_or_default().into_iter().filter(|l| l.kind == Kind::File).map(|l| PathBuf::from(l.title)).collect();
                if let Some(picture) = files.iter().find(|f| media::kind(&f.to_string_lossy()) == Some(media::Kind::Image)) {
                    self.block_pictures.insert(block.id.clone(), picture.clone());
                }
                if crate::cards::is_card(&block.category) {
                    cards.extend(crate::cards::Card::from_block(block, &files));
                }
            }
        }
        self.cards = cards;
        (self.tasks, self.blocks) = (tasks, blocks);
        self.refresh_ratings();
        let (mut documents, mut sections) = (Vec::new(), Vec::new());
        if let Some(store) = &self.store {
            match store.documents() {
                Ok(list) => documents = list,
                Err(e) => failed = Some(e.to_string()),
            }
            if let Some(id) = self.document.as_ref().filter(|id| documents.iter().any(|d| &d.id == *id)) {
                match store.sections(id) {
                    Ok(list) => sections = list,
                    Err(e) => failed = Some(e.to_string()),
                }
            } else {
                self.document = None;
            }
        }
        // An exported file is compared with what its document assembles to now.
        let mut exports = HashMap::new();
        if let (Some(store), Some(root)) = (&self.store, &self.root) {
            for d in &documents {
                let Some((path, hash)) = &d.exported else { continue };
                let now = match store.sections(&d.id) {
                    Ok(list) => document::assemble(&d.title, &list),
                    Err(e) => {
                        failed = Some(e.to_string());
                        continue;
                    }
                };
                let on_disk = root.read_text(Path::new(path)).ok();
                exports.insert(d.id.clone(), document::export_state(Some(hash), on_disk.as_deref(), &now));
            }
        }
        self.exports = exports;
        (self.documents, self.sections) = (documents, sections);
        self.chat_stale();
        let assembled = self.open_document().map(|d| document::assemble(&d.title, &self.sections)).unwrap_or_default();
        if self.assembled.text != assembled {
            self.assembled = TextEdit::new(&assembled);
            self.assembled.set_selection(0, 0);
        }
        let mut tags = Vec::new();
        if let Some(store) = &self.store {
            match (store.tags(), store.today()) {
                (Ok(list), Ok(today)) => (tags, self.today) = (list, today),
                (Err(e), _) | (_, Err(e)) => failed = Some(e.to_string()),
            }
        }
        self.tags = tags;
        if self.tag_filter.as_ref().is_some_and(|f| !self.tags.iter().any(|g| &g.name == f)) {
            self.tag_filter = None;
        }
        // Proposals are written by another process (the MCP server), so they are read again
        // with everything else.
        let mut proposals = Vec::new();
        if let Some(store) = &self.store {
            match store.proposals() {
                Ok(list) => proposals = list,
                Err(e) => failed = Some(e.to_string()),
            }
        }
        self.proposals = proposals;
        if !self.proposals.iter().any(|p| Some(&p.id) == self.proposal.as_ref()) {
            self.proposal = self.proposals.first().map(|p| p.id.clone());
        }
        let (proposed, now) = match self.open_proposal() {
            Some(p) => (p.body_md.clone(), self.proposal_block(p).map(|b| b.body_md.clone()).unwrap_or_default()),
            None => Default::default(),
        };
        for (edit, text) in [(&mut self.proposed, proposed), (&mut self.proposed_now, now)] {
            if edit.text != text {
                *edit = TextEdit::new(&text);
                edit.set_selection(0, 0);
            }
        }
        if let Some(e) = failed {
            self.error(e);
        }
    }

    /// Keeps what is being typed in the sections that have no Save of their own.
    fn keep_typing(&mut self) {
        match self.tab {
            Tab::Data => { self.cell_done(false); }
            Tab::Dialogues => self.keep_node(),
            Tab::Texts if self.texts.dirty() => { self.save_text(); }
            Tab::Music => self.keep_music(),
            _ => {}
        }
    }

    /// Before the window closes: what is typed in a cell or a line is kept, and so is the time
    /// of a round in focus.
    pub fn settle(&mut self) {
        self.keep_typing();
        self.music_stop();
        self.focus_end();
    }

    pub fn set_tab(&mut self, tab: Tab) {
        self.keep_typing();
        self.music_stop();
        // A file shown in Generate stays there: it does not follow to Media, nor the other way.
        if tab != self.tab && self.media_view && (tab == Tab::Generate || self.tab == Tab::Generate) {
            self.close_asset();
        }
        if self.tab.canvas().is_some() {
            self.board_text_done();
            self.board_run_done();
            self.board_drop(true);
        }
        if let Some(kind) = tab.canvas() {
            self.set_board_kind(kind);
        }
        if tab != self.tab {
            self.turns_drop();
        }
        self.tab = tab;
        self.menu = None;
        self.armed.clear();
        if let Some(focus) = &mut self.focus {
            focus.shown = false;
        }
        self.media_return = None;
        if tab == Tab::Overview {
            self.open_game_page();
        }
        self.new_title = TextEdit::new("");
        if matches!(tab, Tab::Inbox | Tab::Stats | Tab::Documents) {
            self.reload_records();
        }
        if tab == Tab::Stats {
            self.scan_files();
        }
        if tab == Tab::Overview && self.check.old() || tab == Tab::Stats && self.check.shown {
            self.check_start();
        }
        if tab == Tab::Media {
            self.refresh_media();
        }
        if tab == Tab::Generate {
            self.refresh_generated();
        }
        match tab {
            Tab::Data => self.refresh_sheets(),
            Tab::Texts => self.refresh_texts(),
            // The map shows what plays at a place.
            Tab::Music | Tab::Maps => self.refresh_music(),
            Tab::Dialogues => self.refresh_talk(),
            Tab::Resources => {
                self.reload_records();
                self.refresh_links();
                self.refresh_resources();
            }
            Tab::Tools => self.set_tool(self.bench.tool),
            _ => {}
        }
        if tab == Tab::Tasks {
            self.refresh_commits();
        }
        if tab == Tab::Log {
            self.reload_records();
            self.refresh_log();
        }
        if tab.canvas().is_some() {
            // Files may have changed since the boards were looked at.
            self.desk.pictures.borrow_mut().clear();
            self.desk.ratios.borrow_mut().clear();
            self.desk.history.outside = true;
            self.reload_records();
            self.refresh_boards();
        }
    }

    // ── Variations, the colours of a picture, boards ────────────────────────────────────────

    /// "Like this one, but...": opens the picture form on the prompt the open picture was made
    /// from, as a variation of it. Whatever is saved from the form then names this file as
    /// its source. Nothing is sent before Send.
    pub fn ask_variation(&mut self) {
        let Some(rel) = self.asset.as_ref().filter(|a| matches!(a.kind, AssetKind::Image(_))).map(|a| a.rel.clone()) else { return };
        let prompt = self.asset_meta.prompt.clone();
        if self.gen_job.as_ref().is_some_and(|job| matches!(job.stage, GenStage::Waiting | GenStage::Done)) {
            return self.error("Finish or discard the generation on screen first.");
        }
        // A form of another kind, or of another picture, gives way.
        self.gen_job = None;
        self.set_tab(Tab::Generate);
        self.ask_generate(crate::generate::What::Image);
        if let Some(job) = self.gen_job.as_mut() {
            job.prompt = TextEdit::new(prompt);
            // The stored prompt already ends with the style's words: they are not added again.
            job.style_text = TextEdit::new("");
            job.parent = Some(rel);
        }
    }

    /// The form: makes the generation an ordinary one again, not a variation.
    pub fn drop_variation(&mut self) {
        if let Some(job) = self.gen_job.as_mut() {
            job.parent = None;
        }
    }

    /// Finds the main colours of the open picture and shows them.
    pub fn ask_swatches(&mut self) {
        if self.prompt.is_some() {
            return;
        }
        let Some(AssetKind::Image(image)) = self.asset.as_ref().map(|a| &a.kind) else { return };
        let found = image.pixels().to_rgba().map(|(w, h, rgba)| crate::swatch::palette(w, h, &rgba, crate::swatch::COLORS)).unwrap_or_default();
        if found.is_empty() {
            return self.error("This picture has no colours to take: it is empty or fully transparent.");
        }
        (self.swatches, self.swatch_armed) = (found, false);
        self.prompt = Some(Prompt::Swatches);
    }

    /// The colours dialog: keeps the colours as a new design block of the category Palette.
    pub fn swatches_to_block(&mut self, tx: &mut Tx) {
        let Some(asset) = self.asset.as_ref() else { return };
        let (source, name) = (workspace::slashed(&asset.rel), crate::find::file_title(&asset.rel));
        let title: String = format!("Palette: {name}").chars().take(120).collect();
        let body = crate::swatch::block_text(&source, &self.swatches);
        if let Some(id) = self.db(|store| store.add_block_with(&title, "Palette", &body)) {
            self.prompt = None;
            self.reload_records();
            self.go(&crate::find::Ref::Record(Kind::Block, id), tx);
            self.notice = Some(Notice::Info(format!("Saved as the block \"{title}\"")));
        }
    }

    /// The colours dialog: makes the user's own skin from the colours and puts it on. A skin
    /// of the user's that exists is replaced only on the second press.
    pub fn swatches_to_skin(&mut self) {
        let Some(made) = crate::swatch::skin(&self.swatches) else { return };
        let has_own = crate::ui::theme::parse_palette(&self.settings.skin_custom).is_some();
        if has_own && !self.swatch_armed {
            self.swatch_armed = true;
            return;
        }
        self.settings.skin_custom = made.join(",");
        self.settings.skin = crate::ui::theme::CUSTOM.to_string();
        self.persist_settings();
        self.prompt = None;
        self.notice = Some(Notice::Info("The skin \"Custom\" now has this picture's colours. Settings, Appearance changes it or picks another.".to_string()));
    }

    /// Reads the boards and the open one again.
    pub fn refresh_boards(&mut self) {
        let kind = self.board_kind;
        self.boards = self.store.as_ref().and_then(|store| store.boards(kind).ok()).unwrap_or_default();
        if self.board.as_ref().is_none_or(|id| !self.boards.iter().any(|b| &b.id == id)) {
            self.board = self.boards.first().map(|b| b.id.clone());
            self.board_pick = None;
        }
        let open = self.board.clone();
        self.desk.lines = self.store.as_ref().zip(open.as_ref()).and_then(|(store, id)| store.board_lines(id).ok()).unwrap_or_default();
        let relief = self.store.as_ref().zip(open.as_ref()).and_then(|(store, id)| store.board_relief(id).ok().flatten());
        self.relief_read(relief);
        (self.board_items, self.board_edges) = match (&self.store, open) {
            (Some(store), Some(id)) => (store.board_items(&id).unwrap_or_default(), store.board_edges(&id).unwrap_or_default()),
            _ => Default::default(),
        };
        if self.board_pick.is_some_and(|id| !self.board_items.iter().any(|i| i.id == id)) {
            self.board_pick = None;
        }
        let here: BTreeSet<i64> = self.board_items.iter().map(|i| i.id).collect();
        self.desk.also.retain(|id| here.contains(id));
        if self.desk.text.as_ref().is_some_and(|(id, _)| !here.contains(id)) {
            self.desk.text = None;
        }
        self.board_remember();
    }

    /// Makes a board named by what is typed, and opens it.
    pub fn add_board(&mut self) {
        let title = self.board_new.text.trim().to_string();
        if title.is_empty() || self.root.is_none() {
            return;
        }
        self.board_run_done();
        let kind = self.board_kind;
        if let Some(id) = self.db(|store| store.add_board(kind, &title)) {
            self.board_new = TextEdit::new("");
            self.board_pick_only(None);
            (self.board, self.desk.making) = (Some(id), false);
            self.refresh_boards();
        }
    }

    pub fn open_board(&mut self, id: &str) {
        self.board_run_done();
        self.board_pick_only(None);
        (self.desk.title, self.desk.making) = (None, false);
        (self.board, self.board_armed, self.board_link) = (Some(id.to_string()), false, None);
        self.refresh_boards();
    }

    /// Deletes the open board on the second press. The pictures it showed stay in the project.
    pub fn delete_board(&mut self) {
        let Some(id) = self.board.clone() else { return };
        if !self.board_armed {
            self.board_armed = true;
            return;
        }
        self.board_armed = false;
        self.desk.title = None;
        self.db(|store| store.delete_board(&id));
        self.board = None;
        self.refresh_boards();
    }

    /// Where the next new thing lands on the open board: a free place on a loose grid, so new
    /// things do not pile up on one spot.
    pub(crate) fn board_free_place(&self) -> (f64, f64) {
        let (w, h) = (BOARD_ITEM.0 as f64 + 22.0, BOARD_ITEM.1 as f64 + 22.0);
        for n in 0..crate::store::MAX_BOARD_ITEMS {
            let (x, y) = (22.0 + (n % 6) as f64 * w, 22.0 + (n / 6) as f64 * h);
            let taken = |i: &crate::store::BoardItem| {
                let [left, top, wide, high] = self.board_rect(i).map(f64::from);
                left < x + w - 22.0 && left + wide > x && top < y + h - 22.0 && top + high > y
            };
            if !self.board_items.iter().any(taken) {
                return (x, y);
            }
        }
        (22.0, 22.0)
    }

    /// Opens the picture picker for the open board.
    pub fn ask_board_picture(&mut self) {
        if self.prompt.is_some() || self.board.is_none() {
            return;
        }
        self.list_pictures();
        self.picture_use = PictureUse::Board;
        self.prompt = Some(Prompt::Picture);
    }

    /// Opens the picture picker for something else than a text.
    pub(crate) fn ask_picture_for(&mut self, to: PictureUse) {
        if self.prompt.is_some() || self.root.is_none() {
            return;
        }
        self.list_pictures();
        self.picture_use = to;
        self.prompt = Some(Prompt::Picture);
    }

    /// The same for the ground of a world map.
    pub fn ask_board_ground(&mut self) {
        self.ask_board_picture();
        if self.prompt == Some(Prompt::Picture) {
            self.picture_use = PictureUse::Ground;
        }
    }

    /// Lays the project picture `rel` under everything on the open board, large and locked: a
    /// drawn map the places stand on.
    pub fn board_add_ground(&mut self, rel: &Path) {
        let Some(board) = self.board.clone() else { return };
        let target = workspace::slashed(rel);
        let ratio = self.board_ratio(&target).unwrap_or(4.0 / 3.0);
        let w = 1760.0_f32.min(BOARD_SIZE.1 * ratio);
        let level = self.board_items.iter().map(|i| i.level).min().unwrap_or(0).min(0) - 1;
        let id = self.db(|store| {
            let id = store.add_board_item(&board, "image", &target, "", 0.0, 0.0)?;
            store.save_board_items(&[crate::store::BoardItem { id, w: w as f64, h: (w / ratio) as f64, text_size: 1, level, locked: true, ..Default::default() }])?;
            Ok(id)
        });
        if id.is_some() {
            self.refresh_boards();
            self.board_pick_only(id);
        }
    }

    /// Puts the project picture `rel` on the open board.
    pub fn board_add_picture(&mut self, rel: &Path) {
        let Some(board) = self.board.clone() else { return };
        let (x, y) = self.board_free_place();
        let target = workspace::slashed(rel);
        if let Some(id) = self.db(|store| store.add_board_item(&board, "image", &target, "", x, y)) {
            self.refresh_boards();
            self.board_pick_only(Some(id));
        }
    }

    /// Picks a thing of the board (a second press on it lets go). While a path is being
    /// drawn, the press names its other end instead: the path is drawn, or removed when the
    /// two are joined already.
    pub fn board_pick(&mut self, id: i64) {
        if let Some(from) = self.board_link.take() {
            if from != id {
                self.db(|store| store.toggle_board_edge(from, id));
                self.refresh_boards();
            }
            return;
        }
        let again = self.board_pick == Some(id) && self.desk.also.is_empty();
        self.board_pick_only((!again).then_some(id));
    }

    /// Shows moodboards (`mood`) or world maps (`map`).
    fn set_board_kind(&mut self, kind: &'static str) {
        if self.board_kind != kind {
            self.board_pick_only(None);
            (self.desk.title, self.desk.making) = (None, false);
            // The board of the other section is open again when that is opened.
            let left = std::mem::replace(&mut self.board, self.board_other.take());
            (self.board_kind, self.board_other, self.board_link, self.board_armed) = (kind, left, None, false);
        }
    }

    /// A world map: starts a path from the picked thing (the next thing pressed is its other
    /// end), or gives the started one up.
    pub fn board_path(&mut self) {
        self.board_link = if self.board_link.is_some() { None } else { self.board_pick };
    }

    /// The Place blocks that are not on the open map yet.
    pub fn board_places(&self) -> Vec<&Block> {
        self.blocks.iter().filter(|b| b.category.eq_ignore_ascii_case("place") && !self.board_items.iter().any(|i| i.kind == "block" && i.target == b.id)).collect()
    }

    /// Puts the block `id` on the open board.
    pub fn board_add_block(&mut self, id: &str) {
        let Some(board) = self.board.clone() else { return };
        if self.board_items.iter().any(|i| i.kind == "block" && i.target == id) {
            return self.error("That place is on the map already.");
        }
        let (x, y) = self.board_free_place();
        if let Some(item) = self.db(|store| store.add_board_item(&board, "block", id, "", x, y)) {
            self.refresh_boards();
            self.board_pick_only(Some(item));
        }
    }

    /// A world map: puts the place named in the field on the map. A block of that title is
    /// used as it is; else a new block of the category Place is made, empty but for its
    /// headings.
    pub fn board_add_place(&mut self) {
        let name = self.board_place.text.trim().to_string();
        if name.is_empty() || self.board.is_none() {
            return;
        }
        self.reload_records();
        let known = self.blocks.iter().find(|b| b.title.to_lowercase() == name.to_lowercase()).map(|b| b.id.clone());
        let id = match known {
            Some(id) => Some(id),
            None => self.db(|store| store.add_block_with(&name, "Place", "## What it is\n\n## What happens here\n\n## Ways out\n")),
        };
        if let Some(id) = id {
            self.reload_records();
            self.board_place = TextEdit::new("");
            self.board_add_block(&id);
        }
    }

    /// Opens the rubber duck: a field to say or type an idea into.
    pub fn ask_duck(&mut self) {
        if self.prompt.is_none() {
            self.prompt = Some(Prompt::Duck);
        }
    }

    /// The duck: opens the usual AI confirmation for turning what was said into tasks. Nothing
    /// is sent before Send there; the tasks then wait in the Inbox.
    pub fn duck_tasks(&mut self) {
        if self.prompt != Some(Prompt::Duck) {
            return;
        }
        let text = self.duck.text.trim().to_string();
        if text.is_empty() {
            return self.error("Say or type the idea first.");
        }
        let text: String = text.chars().take(16_000).collect();
        let provider = self.settings.ai_provider;
        let ask = Ask { provider, model: self.settings.ai_models[provider.index()].clone(), mode: Mode::Duck, text, images: Vec::new() };
        self.ai_job = Some(AiJob { preview: TextEdit::new(ask.preview()), ask, stage: AiStage::Confirm, subject: "what you told the rubber duck".to_string(), result: TextEdit::new(""), target: String::new(), span: None });
        self.prompt = Some(Prompt::Ai);
    }

    /// The duck: forgets what was said.
    pub fn duck_clear(&mut self) {
        self.duck = TextEdit::new("");
    }

    /// Moves a thing of the board so that its top left corner is at (`x`, `y`), on the grid
    /// and inside the canvas. Written at once.
    pub fn board_move(&mut self, id: i64, x: f32, y: f32) {
        let Some([_, _, w, h]) = self.board_item(id).map(|i| self.board_rect(i)) else { return };
        let ([x, y], _) = crate::board::dock([x, y, w, h], &[]);
        if let Some(item) = self.board_items.iter_mut().find(|i| i.id == id) {
            (item.x, item.y) = (x as f64, y as f64);
        }
        self.board_store(&[id]);
    }

    /// Moves the picked things by a number of grid steps, together; the edge of the canvas
    /// stops them all.
    pub fn board_nudge(&mut self, dx: f32, dy: f32) {
        let ids = self.board_moving();
        let rects: Vec<[f32; 4]> = ids.iter().filter_map(|id| self.board_item(*id)).map(|i| self.board_rect(i)).collect();
        let (dx, dy) = (dx * BOARD_GRID * 2.0, dy * BOARD_GRID * 2.0);
        if rects.iter().any(|r| r[0] + dx < 0.0 || r[1] + dy < 0.0 || r[0] + r[2] + dx > BOARD_SIZE.0 || r[1] + r[3] + dy > BOARD_SIZE.1) {
            return;
        }
        for item in self.board_items.iter_mut().filter(|i| ids.contains(&i.id)) {
            (item.x, item.y) = (item.x + dx as f64, item.y + dy as f64);
        }
        self.board_store(&ids);
    }

    /// Takes the picked things off the board. The files they showed stay.
    pub fn board_remove(&mut self) {
        self.desk.text = None;
        let ids = self.board_free();
        if ids.is_empty() && self.board_pick.is_some() {
            return self.error("What is picked is locked. Unlock it first.");
        }
        for id in ids {
            self.db(|store| store.delete_board_item(id));
        }
        self.board_pick_only(None);
        self.refresh_boards();
    }

    /// Shows or hides the names of the pictures on boards.
    pub fn toggle_board_names(&mut self) {
        self.settings.board_names = !self.settings.board_names;
        self.persist_settings();
    }

    /// Shows or hides the grid of boards. Things stand on it either way.
    pub fn toggle_board_grid(&mut self) {
        self.settings.board_grid = !self.settings.board_grid;
        self.persist_settings();
    }

    // ── Commits, the dev log and the timeline ───────────────────────────────────────────────

    /// Reads the newest commits of the game's repository again. Only `git log` runs.
    pub fn refresh_commits(&mut self) {
        self.repo = self.root.as_ref().and_then(crate::gitlog::locate);
        self.commits = Vec::new();
        if let Some(repo) = self.repo.clone() {
            match (self.git_reader)(&repo, None) {
                Ok(commits) => self.commits = commits,
                Err(e) => self.error(e),
            }
        }
        let known: BTreeSet<&str> = self.commits.iter().map(|c| c.hash.as_str()).collect();
        self.commit_desk.picked.retain(|hash| known.contains(hash.as_str()));
        if self.commit_desk.open.as_ref().is_some_and(|(hash, _)| !known.contains(hash.as_str())) {
            self.commit_desk.open = None;
        }
    }

    // ── The commits of the Log tab ──────────────────────────────────────────────────────────

    pub fn set_log_view(&mut self, view: LogView) {
        self.log_view = view;
        if view != LogView::Commits {
            self.refresh_log();
        }
    }

    /// Shows the commits of the last `days` days. Ticks that are out of sight then go.
    pub fn set_commit_days(&mut self, days: Option<i64>) {
        self.commit_desk.days = days;
        self.commit_desk.shown = MEDIA_PAGE;
        let seen: BTreeSet<String> = self.period_commits().iter().map(|c| c.hash.clone()).collect();
        self.commit_desk.picked.retain(|hash| seen.contains(hash));
    }

    /// The commits of the picked period, newest first.
    pub fn period_commits(&self) -> Vec<&crate::gitlog::Commit> {
        let since = self.commit_desk.days.and_then(|days| self.days_ago(days - 1));
        self.commits.iter().filter(|c| since.as_ref().is_none_or(|since| c.day >= *since)).collect()
    }

    /// Ticks or unticks a commit; with `range` (Shift) all from the one ticked last to it.
    pub fn pick_commit(&mut self, hash: &str, range: bool) {
        let order: Vec<String> = self.period_commits().iter().map(|c| c.hash.clone()).collect();
        let at = |h: &str| order.iter().position(|o| o == h);
        let from = self.commit_desk.anchor.as_deref().and_then(at).filter(|_| range);
        if let (Some(from), Some(to)) = (from, at(hash)) {
            self.commit_desk.picked.extend(order[from.min(to)..=from.max(to)].iter().cloned());
        } else if !self.commit_desk.picked.remove(hash) {
            self.commit_desk.picked.insert(hash.to_string());
        }
        self.commit_desk.anchor = Some(hash.to_string());
    }

    /// Ticks every commit of the period, or none when all are ticked.
    pub fn pick_all_commits(&mut self) {
        let all: BTreeSet<String> = self.period_commits().iter().map(|c| c.hash.clone()).collect();
        self.commit_desk.picked = if self.commit_desk.picked == all { BTreeSet::new() } else { all };
    }

    /// Opens a commit to its whole message and its files, or closes it again.
    pub fn open_commit(&mut self, hash: &str) {
        if self.commit_desk.open.as_ref().is_some_and(|(open, _)| open == hash) {
            self.commit_desk.open = None;
            return;
        }
        let Some(repo) = self.repo.clone() else { return };
        match crate::gitlog::files(&repo, &[hash.to_string()]) {
            Ok(mut files) => self.commit_desk.open = Some((hash.to_string(), files.pop().unwrap_or_default())),
            Err(e) => self.error(e),
        }
    }

    /// The ticked commits, newest first.
    fn picked_commits(&self) -> Vec<&crate::gitlog::Commit> {
        self.commits.iter().filter(|c| self.commit_desk.picked.contains(&c.hash)).collect()
    }

    /// The name of a dev log of the ticked commits: the day, or the first and the last one.
    fn devlog_name(&self) -> Option<String> {
        let picked = self.picked_commits();
        let (last, first) = (&picked.first()?.day, &picked.last()?.day);
        Some(if first == last { format!("{first} dev log") } else { format!("{first} to {last} dev log") })
    }

    /// Writes `text` as a new file of the dev log folder. A taken name gets a number.
    fn write_devlog(&mut self, name: &str, text: &str) -> Option<PathBuf> {
        let root = self.root.clone()?;
        let dir = Path::new(LOG_DIR);
        let made = if root.list(dir).is_err() { root.create_dir(Path::new(""), LOG_DIR).map(|_| ()) } else { Ok(()) };
        let created = made.and_then(|()| {
            let mut n = 1;
            loop {
                let file = if n == 1 { format!("{name}.md") } else { format!("{name} {n}.md") };
                match root.create_file(dir, &file) {
                    Err(_) if n < 99 && root.size(&dir.join(&file)).is_some() => n += 1,
                    other => break other,
                }
            }
        });
        match created.and_then(|rel| root.write_text(&rel, text).map(|()| rel)) {
            Ok(rel) => {
                self.rebuild_rows();
                Some(rel)
            }
            Err(e) => {
                self.error(e);
                None
            }
        }
    }

    /// The ticked commits as a Markdown list by day, written into the dev log folder and
    /// opened. No AI.
    pub fn devlog_list(&mut self, tx: &mut Tx) {
        let Some(name) = self.devlog_name() else { return };
        let picked: Vec<_> = self.picked_commits().into_iter().map(|c| (c, Vec::new())).collect();
        let text = format!("# Dev log\n\n{}", crate::gitlog::material(&picked));
        if let Some(rel) = self.write_devlog(&name, &text) {
            self.go(&crate::find::Ref::File(rel), tx);
        }
    }

    /// Opens the confirmation of a dev log written by AI from the ticked commits.
    pub fn ask_devlog(&mut self) {
        let Some(name) = self.devlog_name() else { return };
        let picked = self.picked_commits().into_iter().cloned().collect();
        self.ask_devlog_of(&name, picked, &[]);
    }

    /// The same for a day, week or month of the log: its commits and the tasks done in it.
    pub fn ask_log_devlog(&mut self, date: &str) {
        let Some(day) = self.log.iter().find(|d| d.date == date).cloned() else { return };
        self.ask_devlog_of(&format!("{date} dev log"), day.commits, &day.done);
    }

    fn ask_devlog_of(&mut self, name: &str, picked: Vec<crate::gitlog::Commit>, done: &[(i64, String, String)]) {
        if self.prompt.is_some() || (picked.is_empty() && done.is_empty()) {
            return;
        }
        let hashes: Vec<String> = picked.iter().map(|c| c.hash.clone()).collect();
        // A list without files still says what was done.
        let files = self.repo.as_ref().and_then(|repo| crate::gitlog::files(repo, &hashes).ok()).unwrap_or_default();
        let material = |with_files: bool| {
            let list: Vec<_> = picked.iter().enumerate().map(|(i, c)| (c, files.get(i).filter(|_| with_files).cloned().unwrap_or_default())).collect();
            crate::gitlog::material(&list)
        };
        let mut text = String::new();
        if let Some(root) = &self.root {
            // The pitch and the genre, when the overview has them.
            let game = crate::game::load(root);
            for at in [0, 1] {
                if let Some(value) = game.values.get(at).map(|v| v.trim()).filter(|v| !v.is_empty()) {
                    text.push_str(&format!("{}: {value}\n", crate::game::FIELDS[at].1));
                }
            }
            if !text.is_empty() {
                text = format!("# The game\n\n{text}\n");
            }
        }
        if !done.is_empty() {
            text.push_str(&format!("# Tasks finished\n\n{}\n", done.iter().map(|(_, title, _)| format!("- {title}\n")).collect::<String>()));
        }
        if !picked.is_empty() {
            // The files of a long period may be too much: then the messages go alone.
            let mut commits = material(true);
            if (text.len() + commits.len()) as u64 > ai::MAX_CONTEXT_BYTES {
                commits = material(false);
            }
            text.push_str(&format!("# Commits\n\n{commits}"));
        }
        if text.len() as u64 > ai::MAX_CONTEXT_BYTES {
            return self.error(format!("That is more than {} KB of commits. Take a shorter period, or tick fewer of them in Commits.", ai::MAX_CONTEXT_BYTES / 1024));
        }
        let mut subject = if picked.len() == 1 { "one commit".to_string() } else { format!("{} commits", picked.len()) };
        if !done.is_empty() {
            subject.push_str(&format!(" and {} finished task(s)", done.len()));
        }
        let provider = self.settings.ai_provider;
        let ask = Ask { provider, model: self.settings.ai_models[provider.index()].clone(), mode: Mode::Devlog(ai::Edit::Russian), text, images: Vec::new() };
        self.ai_job = Some(AiJob { preview: TextEdit::new(ask.preview()), ask, stage: AiStage::Confirm, subject, result: TextEdit::new(""), target: name.to_string(), span: None });
        self.prompt = Some(Prompt::Ai);
    }

    /// Asks before the project folder becomes a git repository.
    pub fn ask_git_init(&mut self) {
        if self.prompt.is_none() && self.root.is_some() && self.repo.is_none() {
            self.prompt = Some(Prompt::GitInit);
        }
    }

    pub fn git_init_confirm(&mut self) {
        let (Some(Prompt::GitInit), Some(root)) = (self.prompt.take(), self.root.clone()) else { return };
        match crate::gitlog::init(root.path(), &crate::unity::project_dirs(&root)) {
            Ok(()) => {
                self.refresh_log();
                self.notice = Some(Notice::Info("The project folder is a git repository now. Make the first commit in your git client.".to_string()));
            }
            Err(e) => self.error(e),
        }
    }

    /// The commits whose message names the task `#number`, newest first.
    pub fn task_commits(&self, number: i64) -> Vec<&crate::gitlog::Commit> {
        self.commits.iter().filter(|c| number > 0 && c.tasks.contains(&number)).collect()
    }

    /// The local date `days` days ago, also for a project that has no database yet.
    fn days_ago(&self, days: i64) -> Option<String> {
        self.store.as_ref().and_then(|store| store.date_after(-days).ok())
            .or_else(|| crate::store::Store::in_memory().ok().and_then(|store| store.date_after(-days).ok()))
    }

    /// Builds the dev log: every day, week or month of late in which a task was made or done,
    /// a commit was made or a generated file was saved, newest first. Only reads.
    pub fn refresh_log(&mut self) {
        self.refresh_commits();
        self.commit_desk.shown = self.commit_desk.shown.max(MEDIA_PAGE);
        // The last state stays in sight until the new one is read, so the list does not jump.
        if self.repo.is_none() {
            self.commit_desk.status = None;
        }
        if let Some(repo) = self.repo.clone() {
            self.git_status.request(repo, |repo| crate::gitlog::status(&repo));
        }
        self.log.clear();
        let Some(root) = self.root.clone() else { return };
        if self.today.is_empty() {
            // A project without a database has no date of its own yet.
            self.today = self.days_ago(0).unwrap_or_default();
        }
        let view = self.log_view;
        let period = move |date: &str| match view {
            LogView::Weeks => crate::stats::week(date),
            LogView::Months => crate::stats::month(date),
            _ => None,
        };
        let back = match view {
            LogView::Weeks => LOG_WEEKS_DAYS,
            LogView::Months => LOG_MONTHS_DAYS,
            _ => LOG_DAYS,
        };
        let since = self.days_ago(back).map(|day| period(&day).map_or(day, |(_, from, _)| from)).unwrap_or_default();
        let mut days: Vec<Day> = Vec::new();
        let day = |days: &mut Vec<Day>, date: &str| -> usize {
            let (name, span) = period(date).map_or_else(|| (date.to_string(), None), |(name, from, to)| (name, Some((from, to))));
            days.iter().position(|d| d.date == name).unwrap_or_else(|| {
                days.push(Day { date: name, span, ..Day::default() });
                days.len() - 1
            })
        };
        if let Some(store) = &self.store {
            for task in &self.tasks {
                let entry = (task.number, task.title.clone(), task.id.clone());
                if let Ok(date) = store.local_date(&task.created_at) && date.as_str() >= since.as_str() {
                    let at = day(&mut days, &date);
                    days[at].added.push(entry.clone());
                }
                if let Some(Ok(date)) = task.done_at.as_deref().filter(|_| task.status == "done").map(|at| store.local_date(at)) && date.as_str() >= since.as_str() {
                    let at = day(&mut days, &date);
                    days[at].done.push(entry);
                }
            }
        }
        for commit in &self.commits {
            if commit.day.as_str() >= since.as_str() {
                let at = day(&mut days, &commit.day);
                let mut commit = commit.clone();
                if days[at].span.is_some() {
                    // Of a week or a month the day is told too.
                    commit.time = format!("{} {}", commit.day.get(5..).unwrap_or_default(), commit.time);
                }
                days[at].commits.push(commit);
            }
        }
        let mut made = media::items(&root, &self.gen_dir());
        made.sort_by(|a, b| a.modified.cmp(&b.modified).then_with(|| a.name.cmp(&b.name)));
        for item in made {
            if let Some(date) = crate::store::local_stamp(item.modified).and_then(|stamp| stamp.split(' ').next().map(str::to_string)) && date.as_str() >= since.as_str() {
                let at = day(&mut days, &date);
                days[at].generated.push(item.rel);
            }
        }
        if let Some(store) = &self.store {
            for (date, seconds) in store.focus_days(&since).unwrap_or_default() {
                let at = day(&mut days, &date);
                days[at].focus += seconds;
            }
        }
        for d in &mut days {
            let rel = Path::new(LOG_DIR).join(format!("{}.md", d.date));
            d.note = root.size(&rel).map(|_| rel);
        }
        days.sort_by(|a, b| b.date.cmp(&a.date));
        self.log = days;
    }

    /// The dev log: opens the note of a day, week or month, `devlog/<its name>.md`. One without one gets it first,
    /// filled with what the log shows for it; an existing note is never changed here.
    pub fn open_log_note(&mut self, date: &str, tx: &mut Tx) {
        let (Some(root), Some(day)) = (self.root.clone(), self.log.iter().find(|d| d.date == date).cloned()) else { return };
        let rel = match day.note.clone() {
            Some(rel) => rel,
            None => {
                let dir = Path::new(LOG_DIR);
                let made = if root.list(dir).is_err() { root.create_dir(Path::new(""), LOG_DIR).map(|_| ()) } else { Ok(()) };
                match made.and_then(|()| root.create_file(dir, &format!("{date}.md"))).and_then(|rel| root.write_text(&rel, &day.markdown()).map(|()| rel)) {
                    Ok(rel) => rel,
                    Err(e) => return self.error(e),
                }
            }
        };
        self.rebuild_rows();
        self.go(&crate::find::Ref::File(rel), tx);
    }

    /// The date `offset` days after `start`, and its weekday (0 is Monday).
    pub fn day_of(&self, start: &str, offset: i64) -> (String, i64) {
        let date = self.store.as_ref().and_then(|store| store.date_from(start, offset).ok()).unwrap_or_else(|| start.to_string());
        let weekday = self.store.as_ref().and_then(|store| store.days_between("2024-01-01", &date).ok()).unwrap_or(0).rem_euclid(7);
        (date, weekday)
    }

    /// Shows the board or the timeline.
    pub fn set_task_view(&mut self, view: TaskView) {
        self.task_view = view;
    }

    /// Makes the open task a milestone of the timeline, or an ordinary task again. Written
    /// at once, like the status.
    pub fn toggle_milestone(&mut self) {
        let Some(id) = self.task_draft.as_ref().map(|d| d.id.clone()) else { return };
        let on = !self.tasks.iter().any(|t| t.id == id && t.milestone);
        self.db(|store| store.set_milestone(&id, on));
        self.reload_records();
    }

    /// The timeline of the tasks that have a due date, by that date. It starts a week before
    /// the earlier of today and the first due date (but not more than four weeks back from
    /// today) and ends a week after the last one, [`TIMELINE_DAYS`] at most. A bar runs from
    /// the day the task was made to the day it is due.
    pub fn timeline(&self) -> Timeline {
        let Some(store) = &self.store else { return Timeline::default() };
        let days_between = |a: &str, b: &str| store.days_between(a, b).unwrap_or(0);
        let mut dated: Vec<&Task> = self.tasks.iter().filter(|t| self.tag_filter.as_ref().is_none_or(|f| t.tags.contains(f))).filter(|t| t.due_date.as_deref().is_some_and(crate::store::valid_date)).collect();
        dated.sort_by(|a, b| a.due_date.cmp(&b.due_date).then_with(|| b.milestone.cmp(&a.milestone)).then_with(|| a.number.cmp(&b.number)));
        let undated = self.tasks.iter().filter(|t| self.tag_filter.as_ref().is_none_or(|f| t.tags.contains(f))).filter(|t| t.due_date.is_none() && t.status != "done").count();
        let (Some(first), Some(last)) = (dated.first().and_then(|t| t.due_date.clone()), dated.last().and_then(|t| t.due_date.clone())) else {
            return Timeline { undated, ..Timeline::default() };
        };
        let floor = store.date_from(&self.today, -28).unwrap_or_default();
        let early = if first.as_str() < self.today.as_str() { first } else { self.today.clone() };
        let start = store.date_from(if early.as_str() < floor.as_str() { &floor } else { &early }, -7).unwrap_or_default();
        let end = if last.as_str() > self.today.as_str() { last } else { self.today.clone() };
        let days = (days_between(&start, &end) + 8).clamp(28, TIMELINE_DAYS);
        let rows = dated.into_iter().filter_map(|task| {
            let due = days_between(&start, task.due_date.as_deref()?);
            let made = store.local_date(&task.created_at).map(|d| days_between(&start, &d)).unwrap_or(due);
            (0..days).contains(&due).then(|| (task.clone(), made.clamp(0, due), due))
        }).collect();
        Timeline { today: days_between(&start, &self.today), start, days, rows, undated }
    }

    /// Reads the files of the folder results are saved into again, newest first.
    pub fn refresh_generated(&mut self) {
        let dir = self.gen_dir();
        self.generated = self.root.as_ref().map(|root| media::items(root, &dir)).unwrap_or_default();
        self.generated.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
        // Files of one prompt stand together: the series with the newest file first, and
        // inside a series by the number in the name.
        let mut order: Vec<String> = Vec::new();
        for item in &self.generated {
            let key = media::series(&item.name).0;
            if !order.contains(&key) {
                order.push(key);
            }
        }
        self.generated.sort_by_cached_key(|item| {
            let (key, number) = media::series(&item.name);
            (order.iter().position(|k| *k == key), number.unwrap_or(1), item.name.clone())
        });
        self.generated_when = self.generated.iter().map(|item| crate::store::local_stamp(item.modified).unwrap_or_default()).collect();
        self.generated_shown = MEDIA_PAGE;
    }

    /// The project folder generated files are saved into: the one picked in Generate while it
    /// exists and is not the game's, else the usual one.
    pub fn gen_dir(&self) -> PathBuf {
        let picked = workspace::normalize(Path::new(&self.settings.gen_dir)).filter(|rel| !rel.as_os_str().is_empty());
        match (picked, &self.root) {
            (Some(rel), Some(root)) if root.path().join(&rel).is_dir() && !self.locked(&rel) && !rel.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')) => rel,
            _ => self.usual_gen_dir(),
        }
    }

    /// Where results go when no folder is picked: `generated` of an older project, else
    /// `PreProduction/Concept`.
    pub fn usual_gen_dir(&self) -> PathBuf {
        let Some(root) = &self.root else { return PathBuf::from(workspace::CONCEPT_DIR) };
        if root.path().join(GENERATED_DIR).is_dir() {
            return PathBuf::from(GENERATED_DIR);
        }
        root.required_dir(workspace::CONCEPT_DIR).unwrap_or_else(|| PathBuf::from(workspace::CONCEPT_DIR))
    }

    /// Generate: opens the list of the project's folders to pick where results are saved.
    pub fn ask_gen_dir(&mut self) {
        if self.prompt.is_none() && self.root.is_some() {
            // The folder list is the one the gallery keeps.
            self.refresh_media();
            self.prompt = Some(Prompt::SaveInto);
        }
    }

    /// Generate: results are saved into `dir` from now on. Nothing is moved.
    pub fn set_gen_dir(&mut self, dir: &Path) {
        if matches!(self.prompt, Some(Prompt::SaveInto)) {
            self.prompt = None;
        }
        if dir.as_os_str().is_empty() || self.refuse_locked(dir) {
            return;
        }
        self.settings.gen_dir = if dir == self.usual_gen_dir() { String::new() } else { workspace::slashed(dir) };
        self.persist_settings();
        self.refresh_generated();
        self.notice = Some(Notice::Info(format!("Generated files are saved into {}", workspace::slashed(dir))));
    }

    // ── Gallery ─────────────────────────────────────────────────────────────────────────────

    /// Reads the folders and the media of the shown folder again.
    pub fn refresh_media(&mut self) {
        let Some(root) = self.root.clone() else {
            (self.media_folders, self.media_items) = (Vec::new(), Vec::new());
            return;
        };
        (self.media_folders, self.media_partial) = media::folders(&root);
        if !self.media_folders.iter().any(|f| f.rel == self.media_dir) {
            self.media_dir = PathBuf::new();
        }
        // The first look goes to the folder with the most media, not to an empty root.
        if self.media_dir.as_os_str().is_empty() && self.media_folders.first().is_some_and(|f| f.items == 0)
            && let Some(best) = self.media_folders.iter().max_by_key(|f| f.items).filter(|f| f.items > 0)
        {
            self.media_dir = best.rel.clone();
        }
        self.media_items = media::items(&root, &self.media_dir);
        media::sort(&mut self.media_items, self.media_sort, self.media_desc);
        self.media_tags = self.store.as_ref().and_then(|store| store.file_tag_counts().ok()).unwrap_or_default();
        self.refresh_ratings();
        if self.media_found.is_some() {
            self.find_media();
        }
        let here: BTreeSet<&Path> = self.media_items.iter().chain(&self.generated).chain(self.media_found.iter().flatten()).map(|i| i.rel.as_path()).collect();
        self.thumbs.borrow_mut().retain(|rel, _| here.contains(rel.as_path()));
    }

    /// Gallery: looks through the media of the whole project for the words in the search
    /// field. Every word must be in the file's name or in one of its tags; `#word` is a tag
    /// spelled in full. An empty field shows the folder again.
    pub fn search_media(&mut self) {
        self.media_picked.clear();
        self.media_shown = MEDIA_PAGE;
        if self.media_query.text.trim().is_empty() {
            self.media_found = None;
            return;
        }
        self.media_found = Some(Vec::new());
        self.refresh_media();
    }

    /// Reads the stars of the files, which pictures show wherever they are shown small.
    fn refresh_ratings(&mut self) {
        self.media_ratings = self.store.as_ref().and_then(|store| store.file_ratings().ok()).unwrap_or_default().into_iter().collect();
    }

    fn find_media(&mut self) {
        let words: Vec<String> = self.media_query.text.split_whitespace().map(str::to_lowercase).collect();
        let Some(root) = self.root.clone() else { return };
        let tags = self.tags_by_file();
        let mut found = Vec::new();
        for folder in self.media_folders.iter().filter(|f| f.items > 0) {
            for item in media::items(&root, &folder.rel) {
                let name = item.name.to_lowercase();
                let own = tags.get(&item.rel).map_or(&[][..], Vec::as_slice);
                if words.iter().all(|w| has_word(w, &name, own)) {
                    found.push(item);
                }
            }
        }
        media::sort(&mut found, self.media_sort, self.media_desc);
        self.media_found = Some(found);
    }

    /// Gallery: shows every file that carries the tag.
    pub fn search_tag(&mut self, tag: &str) {
        self.media_query = TextEdit::new(format!("#{tag}"));
        self.search_media();
    }

    /// Gallery: back from the search to the folder.
    pub fn clear_search(&mut self) {
        self.media_query = TextEdit::new("");
        self.search_media();
    }

    /// Viewer: puts the tag typed in the field on the open file. Tags live in the project
    /// database, so the file itself is not changed. Spaces become `-`.
    pub fn add_file_tag(&mut self) {
        let Some(rel) = self.asset.as_ref().map(|a| a.rel.clone()) else { return };
        let name = self.file_tag_edit.text.split_whitespace().collect::<Vec<_>>().join("-");
        if self.db(|store| store.tag_file(&rel, &name)).is_some() {
            self.file_tag_edit = TextEdit::new("");
            self.notice = None;
            self.asset_tags = self.store.as_ref().and_then(|store| store.file_tags(&rel).ok()).unwrap_or_default();
            self.media_tags = self.store.as_ref().and_then(|store| store.file_tag_counts().ok()).unwrap_or_default();
        }
    }

    /// Viewer: the tags to offer for the open file. First the tags the project has that this
    /// file does not, narrowed to those holding the typed text (12 at most); then the typed
    /// text as a new tag, when no tag is spelled so.
    pub fn tag_choices(&self) -> (Vec<String>, Option<String>) {
        let typed = self.file_tag_edit.text.split_whitespace().collect::<Vec<_>>().join("-");
        let low = typed.to_lowercase();
        let has = |name: &str| self.asset_tags.iter().any(|t| t.to_lowercase() == name.to_lowercase());
        let known = self.media_tags.iter().map(|(name, _)| name).filter(|name| !has(name) && name.to_lowercase().contains(&low)).take(12).cloned().collect();
        let exists = has(&typed) || self.media_tags.iter().any(|(name, _)| name.to_lowercase() == low);
        (known, (!typed.is_empty() && !exists).then_some(typed))
    }

    /// Viewer: puts the picked tag on the open file.
    pub fn pick_file_tag(&mut self, name: &str) {
        self.file_tag_edit = TextEdit::new(name);
        self.add_file_tag();
    }

    /// Viewer: takes the tag off the open file.
    pub fn remove_file_tag(&mut self, name: &str) {
        let Some(rel) = self.asset.as_ref().map(|a| a.rel.clone()) else { return };
        if self.db(|store| store.untag_file(&rel, name)).is_some() {
            self.asset_tags.retain(|t| t != name);
            self.media_tags = self.store.as_ref().and_then(|store| store.file_tag_counts().ok()).unwrap_or_default();
            // A search by the tag no longer finds this file.
            if self.media_found.is_some() {
                self.find_media();
            }
        }
    }

    /// Whether the description of the open file has edits that are not stored yet.
    pub fn description_dirty(&self) -> bool {
        self.asset.is_some() && self.asset_desc.text.trim() != self.asset_meta.description
    }

    /// Viewer: stores the description of the open file when it was changed. Also called when
    /// the viewer moves on or closes, so what was typed is not lost.
    pub fn save_description(&mut self) {
        if !self.description_dirty() {
            return;
        }
        let Some(rel) = self.asset.as_ref().map(|a| a.rel.clone()) else { return };
        let text = self.asset_desc.text.trim().to_string();
        if self.db(|store| store.set_file_description(&rel, &text)).is_some() {
            self.asset_meta.description = text;
        }
    }

    /// Viewer: gives the open file `stars` (1 to 3); the same number again takes them away.
    pub fn set_rating(&mut self, stars: i64) {
        let Some(rel) = self.asset.as_ref().map(|a| a.rel.clone()) else { return };
        let stars = if self.asset_meta.rating == stars { 0 } else { stars };
        if self.db(|store| store.set_file_rating(&rel, stars)).is_some() {
            self.asset_meta.rating = stars;
            if stars > 0 { self.media_ratings.insert(rel, stars) } else { self.media_ratings.remove(&rel) };
        }
    }

    /// Viewer: adds the typed comment to the open file.
    pub fn add_comment(&mut self) {
        let Some(rel) = self.asset.as_ref().map(|a| a.rel.clone()) else { return };
        let body = self.comment_edit.text.clone();
        if body.trim().is_empty() {
            return;
        }
        if self.db(|store| store.add_file_comment(&rel, &body)).is_some() {
            self.comment_edit = TextEdit::new("");
            self.asset_comments = self.store.as_ref().and_then(|store| store.file_comments(&rel).ok()).unwrap_or_default();
        }
    }

    /// Viewer: removes one comment of the open file.
    pub fn delete_comment(&mut self, id: i64) {
        if self.db(|store| store.delete_file_comment(id)).is_some() {
            self.asset_comments.retain(|c| c.id != id);
        }
    }

    /// Media: asks before the shown folder is deleted with everything in it (moved to the Trash).
    /// The project folder itself is never offered.
    pub fn ask_delete_media_folder(&mut self) {
        let rel = self.media_dir.clone();
        if rel.as_os_str().is_empty() || self.prompt.is_some() || self.refuse_locked(&rel) || self.refuse_required(&rel) {
            return;
        }
        self.prompt = Some(Prompt::Delete(rel));
    }

    /// Whether `rel` is a folder of the project (for the words of the Delete question).
    pub fn is_folder(&self, rel: &Path) -> bool {
        self.root.as_ref().and_then(|root| root.file_path(rel).ok()).is_some_and(|p| p.is_dir())
    }

    /// Viewer: asks before the open file is deleted (moved to the Trash).
    pub fn ask_delete_asset(&mut self) {
        let (Some(rel), None) = (self.asset.as_ref().map(|a| a.rel.clone()), &self.prompt) else { return };
        if !self.refuse_locked(&rel) {
            self.prompt = Some(Prompt::Delete(rel));
        }
    }

    /// Gallery: shows only the files with these stars (see [`State::media_stars`]).
    pub fn set_media_stars(&mut self, stars: Option<i64>) {
        self.media_stars = stars;
        self.media_picked.clear();
        self.media_shown = MEDIA_PAGE;
    }

    /// How many stars the file has.
    pub fn stars(&self, rel: &Path) -> i64 {
        self.media_ratings.get(rel).copied().unwrap_or(0)
    }

    /// Gallery: the width of a tile's picture, in points.
    pub fn tile(&self) -> f32 {
        match self.settings.media_tile.as_str() {
            "s" => 88.0,
            "l" => 264.0,
            _ => THUMB,
        }
    }

    /// Gallery: makes the tiles small (`s`), middle (empty) or large (`l`).
    pub fn set_media_tile(&mut self, size: &str) {
        if self.settings.media_tile != size {
            self.settings.media_tile = size.to_string();
            self.persist_settings();
            // Thumbnails are decoded for the size they are shown at.
            self.thumbs.borrow_mut().clear();
            self.turns.borrow_mut().clear();
        }
    }

    /// Gallery: folds every folder that has folders inside, or unfolds them all when some
    /// are folded already. The project's own row stays open.
    pub fn fold_media_tree(&mut self) {
        if !self.media_collapsed.is_empty() {
            self.media_collapsed.clear();
            return;
        }
        self.media_collapsed = self.media_folders.iter()
            .filter(|f| !f.rel.as_os_str().is_empty() && self.media_folders.iter().any(|g| g.rel.parent() == Some(f.rel.as_path())))
            .map(|f| f.rel.clone()).collect();
    }

    /// The colour of a file tag: the one a task tag of that name has, else one from its letters.
    pub fn file_tag_color(&self, name: &str) -> i64 {
        match self.tags.iter().find(|g| g.name.eq_ignore_ascii_case(name)) {
            Some(known) => known.color,
            None => name.to_lowercase().bytes().map(i64::from).sum::<i64>() % crate::store::TAG_COLORS,
        }
    }

    pub fn open_media_dir(&mut self, dir: &Path) {
        if self.media_view {
            self.close_asset();
        }
        (self.media_found, self.media_query) = (None, TextEdit::new(""));
        self.media_picked.clear();
        if self.media_dir != dir {
            self.turns_drop();
        }
        self.media_dir = dir.to_path_buf();
        self.media_shown = MEDIA_PAGE;
        self.thumbs.borrow_mut().clear();
        self.refresh_media();
    }

    /// Orders the gallery by `sort`; the same order again turns it around.
    /// What the list of blocks is ordered by, and whether the order is turned around.
    pub fn block_sort(&self) -> (BlockSort, bool) {
        BlockSort::from_setting(&self.settings.block_order)
    }

    /// The category of the list of blocks named `key` (in lower case), as the blocks spell it.
    /// An empty key is the blocks with no category.
    pub fn category_name(&self, key: &str) -> Option<String> {
        if key.is_empty() {
            return Some("No category".to_string());
        }
        self.blocks.iter().find(|b| b.category.trim().to_lowercase() == key).map(|b| b.category.trim().to_string())
    }

    /// The categories other blocks have that the open block's category field could take:
    /// those whose name holds what is typed, not the one typed in full, 12 at most.
    pub fn category_choices(&self) -> Vec<String> {
        let typed = self.block_draft.as_ref().map(|d| d.extra.text.trim().to_lowercase()).unwrap_or_default();
        let mut names: Vec<String> = Vec::new();
        for block in &self.blocks {
            let name = block.category.trim();
            let key = name.to_lowercase();
            if !name.is_empty() && key != typed && key.contains(&typed) && !names.iter().any(|n| n.to_lowercase() == key) {
                names.push(name.to_string());
            }
        }
        names.sort_by_key(|n| self.category_rank(n));
        names.truncate(12);
        names
    }

    /// Puts an existing category into the open block's category field (as an edit, written by Save).
    pub fn pick_category(&mut self, name: &str) {
        if let Some(draft) = self.block_draft.as_mut() {
            draft.extra = TextEdit::new(name);
        }
    }

    /// Where a category stands among the others, for sorting.
    pub fn category_rank(&self, name: &str) -> (i64, String) {
        crate::store::category_rank(&self.categories, name)
    }

    /// What was set for the category `key` (in lower case).
    pub fn category_look(&self, key: &str) -> crate::store::Category {
        self.categories.iter().find(|c| c.name == key).cloned().unwrap_or_default()
    }

    /// The categories of the list of blocks, in lower case, from the first to the last shown.
    pub fn category_keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = Vec::new();
        for block in &self.blocks {
            let key = block.category.trim().to_lowercase();
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        keys
    }

    /// Puts the category `key` right before `target` in the list of blocks, or right after it.
    /// Written at once, for this project.
    pub fn move_category(&mut self, key: &str, target: &str, after: bool) {
        let mut keys = self.category_keys();
        if key == target || !matches!(self.block_sort().0, BlockSort::Category | BlockSort::Custom) || !keys.iter().any(|k| k == key) {
            return;
        }
        keys.retain(|k| k != key);
        let Some(at) = keys.iter().position(|k| k == target) else { return };
        keys.insert(if after { at + 1 } else { at }, key.to_string());
        // A list turned around shows the last category first.
        if self.block_sort().1 {
            keys.reverse();
        }
        self.db(|store| store.set_category_order(&keys));
        self.reload_records();
    }

    /// Moves a category by `by` places up or down, as far as the list goes.
    pub fn step_category(&mut self, key: &str, by: i32) {
        let keys = self.category_keys();
        let Some(at) = keys.iter().position(|k| k == key) else { return };
        let to = (at as i32).saturating_add(by).clamp(0, keys.len() as i32 - 1) as usize;
        self.move_category(key, &keys[to], to > at);
    }

    /// Sets how much a category matters and its colour (0 for none).
    pub fn set_category_look(&mut self, key: &str, level: i64, color: i64) {
        self.db(|store| store.set_category_look(key, level, color));
        self.reload_records();
    }

    /// Opens the menu of a category, or closes it.
    pub fn toggle_group_menu(&mut self, key: &str) {
        let open = self.menu.as_deref() == Some("block-group") && self.group_menu.as_deref() == Some(key);
        self.group_menu = (!open).then(|| key.to_string());
        self.menu = (!open).then(|| "block-group".to_string());
    }

    /// Whether the category `key` (in lower case) is folded in the list of blocks.
    pub fn block_group_folded(&self, key: &str) -> bool {
        let key = if key.is_empty() { "-" } else { key };
        self.settings.block_folded.split('|').any(|k| k == key)
    }

    /// Folds or unfolds a category in the list of blocks (`-` stands for the blocks with no
    /// category). The choice is kept.
    pub fn toggle_block_group(&mut self, key: &str) {
        let key = if key.is_empty() { "-" } else { key };
        let mut folded: Vec<&str> = self.settings.block_folded.split('|').filter(|k| !k.is_empty()).collect();
        match folded.iter().position(|k| *k == key) {
            Some(at) => { folded.remove(at); }
            None => folded.push(key),
        }
        self.settings.block_folded = folded.join("|");
        self.persist_settings();
    }

    /// Moves the block `id` in the order set by hand: before the block `target` of the same
    /// category, or after it (`after`). The list switches to the Custom order. Written at once.
    pub fn move_block(&mut self, id: &str, target: &str, after: bool) {
        if id == target {
            return;
        }
        let key = |b: &Block| b.category.trim().to_lowercase();
        let (Some(moved), Some(goal)) = (self.blocks.iter().find(|b| b.id == id), self.blocks.iter().find(|b| b.id == target)) else { return };
        if key(moved) != key(goal) {
            return self.error("A block moves only inside its category. To move it to another one, change its category in the block.");
        }
        if self.block_sort().0 != BlockSort::Custom {
            // The order the list shows now is where the hand-set order starts from.
            let ids: Vec<String> = self.blocks.iter().map(|b| b.id.clone()).collect();
            self.db(|store| store.set_block_positions(&ids));
            self.settings.block_order = BlockSort::Custom.to_setting(false);
            self.persist_settings();
            self.reload_records();
        }
        let mut ids: Vec<String> = self.blocks.iter().map(|b| b.id.clone()).collect();
        ids.retain(|b| b != id);
        let Some(at) = ids.iter().position(|b| b == target) else { return };
        ids.insert(if after { at + 1 } else { at }, id.to_string());
        self.db(|store| store.set_block_positions(&ids));
        self.reload_records();
    }

    /// Moves the open block one place up (`-1`) or down (`1`) inside its category: the same
    /// as dragging it, from the keyboard.
    pub fn step_block(&mut self, by: i32) {
        let Some(id) = self.block_draft.as_ref().map(|d| d.id.clone()).filter(|id| !id.starts_with(CATEGORY_PAGE)) else { return };
        let Some(block) = self.blocks.iter().find(|b| b.id == id) else { return };
        let key = block.category.trim().to_lowercase();
        let same: Vec<String> = self.blocks.iter().filter(|b| b.category.trim().to_lowercase() == key).map(|b| b.id.clone()).collect();
        let Some(at) = same.iter().position(|b| *b == id) else { return };
        let next = at as i32 + by;
        if next < 0 || next as usize >= same.len() {
            return;
        }
        let target = same[next as usize].clone();
        self.move_block(&id, &target, by > 0);
    }

    /// Orders the list of blocks by `sort`; a second press turns the order around. Only the
    /// list changes: blocks, documents and exports stay as they are.
    pub fn set_block_sort(&mut self, sort: BlockSort) {
        let (by, descending) = self.block_sort();
        self.settings.block_order = sort.to_setting(by == sort && !descending);
        self.persist_settings();
        self.reload_records();
    }

    pub fn set_media_sort(&mut self, sort: media::Sort) {
        self.media_desc = self.media_sort == sort && !self.media_desc;
        self.media_sort = sort;
        media::sort(&mut self.media_items, sort, self.media_desc);
    }

    pub fn set_media_filter(&mut self, kind: Option<media::Kind>) {
        self.media_filter = if self.media_filter == kind { None } else { kind };
        self.media_shown = MEDIA_PAGE;
    }

    /// The media of the shown folder that pass the kind filter.
    pub fn shown_media(&self) -> impl Iterator<Item = &media::Item> {
        self.media_found.as_ref().unwrap_or(&self.media_items).iter()
            .filter(|i| self.media_filter.is_none_or(|k| k == i.kind))
            .filter(|i| has_stars(self.media_stars, self.stars(&i.rel)))
    }

    /// The small picture of the image or the 3D model `rel`; decoding runs off the UI thread.
    pub fn thumb(&self, rel: &Path, scale: f32) -> Option<Image> {
        if let Some(known) = self.thumbs.borrow().get(rel) {
            return known.clone();
        }
        let image = if media::kind(&rel.to_string_lossy()) == Some(media::Kind::Model) {
            self.model_thumb(rel, scale)
        } else {
            self.root.as_ref()
                .and_then(|root| root.read_bytes(rel, MAX_IMAGE_BYTES).ok())
                .map(|bytes| self.images.load_scaled(bytes, self.tile().max(THUMB), scale))
        };
        self.thumbs.borrow_mut().insert(rel.to_path_buf(), image.clone());
        image
    }

    /// Gallery: moves the file `rel` into the folder `dir`. Nothing is replaced, and what names
    /// the file (links, the open document) follows it.
    pub fn move_media(&mut self, rel: &Path, dir: &Path) {
        (self.media_drag, self.media_drop, self.tree_drop) = (None, None, None);
        let Some(root) = self.root.clone() else { return };
        if rel.parent().unwrap_or(Path::new("")) == dir || self.refuse_locked(rel) || self.refuse_locked(dir) {
            return;
        }
        // Dragging one of the ticked files moves all of them.
        if self.media_picked.contains(rel) && self.media_picked.len() > 1 {
            let files = self.picked();
            let (mut done, mut failed) = (0, None);
            for file in &files {
                match root.move_to(file, dir) {
                    Ok(new) => {
                        if let Some(Err(e)) = self.store.as_ref().map(|store| store.rename_path(file, &new)) {
                            failed = Some(e.to_string());
                        }
                        self.moved(file, &new);
                        done += 1;
                    }
                    Err(e) => failed = Some(e.to_string()),
                }
            }
            self.media_picked.clear();
            self.reload_records();
            self.rebuild_rows();
            self.refresh_media();
            match failed {
                Some(e) => self.error(format!("Moved {done} of {}. {e}", files.len())),
                None => self.notice = Some(Notice::Info(format!("Moved {done} files to {}", if dir.as_os_str().is_empty() { "the project folder".to_string() } else { dir.display().to_string() }))),
            }
            return;
        }
        match root.move_to(rel, dir) {
            Ok(new) => {
                if let Some(Err(e)) = self.store.as_ref().map(|store| store.rename_path(rel, &new)) {
                    self.error(e);
                } else {
                    let to = if dir.as_os_str().is_empty() { "the project folder".to_string() } else { dir.display().to_string() };
                    self.notice = Some(Notice::Info(format!("Moved {} to {to}", new.file_name().unwrap_or_default().to_string_lossy())));
                }
                self.moved(rel, &new);
                self.reload_records();
                self.rebuild_rows();
                self.refresh_media();
            }
            Err(e) => self.error(e),
        }
    }

    /// Gallery: opens the file in its viewer or player, inside Media. Back returns to the tiles.
    pub fn open_media(&mut self, rel: &Path, tx: &mut Tx) {
        // A file opened in Generate is shown there, next to the list of saved files.
        if self.tab != Tab::Generate {
            self.tab = Tab::Media;
        }
        self.media_return = None;
        self.media_view = true;
        self.selected = Some(rel.to_path_buf());
        self.request(Intent::Open(rel.to_path_buf()), tx);
    }

    /// Closes the open picture, sound, video or model. In Media this returns to the tiles.
    pub fn close_asset(&mut self) {
        self.save_description();
        self.asset = None;
        self.media_view = false;
        self.image_peers.clear();
        if let Some(tab) = self.media_return.take() {
            self.set_tab(tab);
        }
        self.drop_preview();
    }

    /// Whether `rel` is the Unity project or inside it: CedarHub only reads there.
    pub fn locked(&self, rel: &Path) -> bool {
        self.game_dirs.iter().any(|dir| rel.starts_with(dir))
    }

    /// Shows why a change inside the Unity project is refused; true when `rel` is locked.
    /// Whether `rel` is one of the folders every project has: it cannot be renamed or deleted.
    pub fn required(&self, rel: &Path) -> bool {
        workspace::is_required(rel) && self.root.as_ref().is_some_and(|root| root.path().join(rel).is_dir())
    }

    /// Says why a folder every project has stays as it is; true when `rel` is one.
    fn refuse_required(&mut self, rel: &Path) -> bool {
        let required = self.required(rel);
        if required {
            self.error(format!("{} is a folder every project has: it cannot be renamed or deleted. What is inside can.", rel.display()));
        }
        required
    }

    pub(crate) fn refuse_locked(&mut self, rel: &Path) -> bool {
        let Some(dir) = self.game_dirs.iter().find(|dir| rel.starts_with(dir)).cloned() else { return false };
        self.error(format!("{} is the Unity project of the game: CedarHub only reads it. Change it in Unity.", dir.display()));
        true
    }

    /// Gallery: shows or hides the subfolders of `dir`.
    pub fn toggle_media_folder(&mut self, dir: &Path) {
        if !self.media_collapsed.remove(dir) {
            self.media_collapsed.insert(dir.to_path_buf());
        }
    }

    /// Gallery: the folders the list shows, with whether each has subfolders. Folders under a
    /// collapsed one are left out.
    pub fn media_tree(&self) -> Vec<(&media::Folder, bool)> {
        self.media_folders.iter()
            .filter(|f| !self.media_collapsed.iter().any(|c| f.rel != *c && f.rel.starts_with(c)))
            .map(|f| (f, self.media_folders.iter().any(|g| g.rel != f.rel && g.rel.parent() == Some(f.rel.as_path()))))
            .collect()
    }

    /// Gallery: ticks or unticks one file.
    pub fn toggle_pick(&mut self, rel: &Path) {
        if !self.media_picked.remove(rel) {
            self.media_picked.insert(rel.to_path_buf());
        }
        self.media_anchor = Some(rel.to_path_buf());
    }

    /// Gallery, Shift-press: ticks every shown file from the anchor to `rel`, both included
    /// (from the first file when nothing was ticked by hand yet).
    pub fn pick_range(&mut self, rel: &Path) {
        let shown: Vec<PathBuf> = self.shown_media().map(|i| i.rel.clone()).collect();
        let Some(to) = shown.iter().position(|p| p == rel) else { return };
        let from = self.media_anchor.as_ref().and_then(|a| shown.iter().position(|p| p == a)).unwrap_or(0);
        let (a, b) = (from.min(to), from.max(to));
        self.media_picked.extend(shown[a..=b].iter().cloned());
        self.media_anchor = Some(rel.to_path_buf());
    }

    /// Gallery: the selection rectangle starts at `at` (window points). With `keep` the files
    /// ticked now stay ticked.
    pub fn marquee_start(&mut self, at: [f32; 2], keep: bool) {
        let before = if keep { self.media_picked.clone() } else { Default::default() };
        self.marquee = Some(([at[0], at[1], at[0], at[1]], before));
    }

    /// Gallery: the selection rectangle reaches `at`: the shown files whose tiles it touches
    /// are ticked, with those kept from before.
    pub fn marquee_move(&mut self, at: [f32; 2]) {
        let Some((rect, before)) = self.marquee.as_mut() else { return };
        (rect[2], rect[3]) = (at[0], at[1]);
        let (x0, x1) = (rect[0].min(rect[2]), rect[0].max(rect[2]));
        let (y0, y1) = (rect[1].min(rect[3]), rect[1].max(rect[3]));
        let mut picked = before.clone();
        for item in self.shown_media().take(self.media_shown) {
            if let Some([x, y, w, h]) = self.media_rects.get(&item.rel)
                && *x < x1 && x + w > x0 && *y < y1 && y + h > y0
            {
                picked.insert(item.rel.clone());
            }
        }
        self.media_picked = picked;
    }

    /// Gallery: ticks every shown file, or unticks all when all are ticked.
    pub fn pick_all(&mut self) {
        let shown: Vec<PathBuf> = self.shown_media().map(|i| i.rel.clone()).collect();
        if shown.iter().all(|rel| self.media_picked.contains(rel)) {
            self.media_picked.clear();
        } else {
            self.media_picked = shown.into_iter().collect();
        }
    }

    /// The ticked files that are still in the shown folder, in the shown order.
    pub fn picked(&self) -> Vec<PathBuf> {
        self.shown_media().map(|i| i.rel.clone()).filter(|rel| self.media_picked.contains(rel)).collect()
    }

    /// Gallery: asks for a new name for the one ticked file.
    pub fn ask_media_rename(&mut self) {
        let picked = self.picked();
        if let [rel] = picked.as_slice() {
            self.selected = Some(rel.clone());
            self.ask_rename();
        }
    }

    /// Gallery: asks before deleting the ticked files.
    pub fn ask_media_delete(&mut self) {
        let picked = self.picked();
        if self.prompt.is_some() || picked.is_empty() || picked.iter().any(|rel| self.refuse_locked(rel)) {
            return;
        }
        self.prompt = Some(Prompt::DeleteMany(picked));
    }

    /// Delete prompt of the gallery: deletes each file (to the Trash in the app) and says how
    /// many went. A file that cannot be deleted stays and is named.
    pub fn delete_many_confirm(&mut self) {
        let (Some(Prompt::DeleteMany(files)), Some(root)) = (self.prompt.take(), self.root.clone()) else { return };
        let (mut gone, mut failed) = (0, None);
        for rel in &files {
            match root.delete(rel, self.delete) {
                Ok(()) => {
                    gone += 1;
                    if let Some(store) = &self.store {
                        let _ = store.forget_path(rel);
                    }
                    if self.asset.as_ref().is_some_and(|a| &a.rel == rel) {
                        self.close_asset();
                    }
                    if self.doc.as_ref().is_some_and(|d| &d.rel == rel) {
                        self.doc = None;
                    }
                }
                Err(e) => failed = Some(e.to_string()),
            }
        }
        self.media_picked.clear();
        self.selected = None;
        self.rebuild_rows();
        self.refresh_media();
        let how = if self.delete == Delete::Trash { format!("Moved to {}", crate::paths::TRASH) } else { "Deleted".to_string() };
        match failed {
            Some(e) => self.error(format!("{how}: {gone} of {}. {e}", files.len())),
            None => self.notice = Some(Notice::Info(format!("{how}: {gone} files"))),
        }
    }

    /// Gallery: opens the batch rename dialog for the ticked files.
    pub fn ask_batch_rename(&mut self) {
        let picked = self.picked();
        if self.prompt.is_some() || picked.is_empty() || picked.iter().any(|rel| self.refuse_locked(rel)) {
            return;
        }
        self.batch_rule = TextEdit::new("{name}_{n:02}");
        self.batch_error = None;
        self.prompt = Some(Prompt::BatchRename(picked));
    }

    /// The names the rule in the dialog gives, old and new, or why the rule cannot be used.
    pub fn batch_preview(&self) -> Result<Vec<(String, String)>, String> {
        let Some(Prompt::BatchRename(files)) = &self.prompt else { return Ok(Vec::new()) };
        let old: Vec<String> = files.iter().map(|rel| rel.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
        let new = media::batch_names(&old, &self.batch_rule.text, 1)?;
        for name in &new {
            Root::check_name(name).map_err(|e| e.to_string())?;
        }
        // A new name must be free in the folder, unless it is the name the same file has now.
        let taken: Vec<String> = self.media_folder_names();
        for (was, now) in old.iter().zip(&new) {
            if was != now && taken.iter().any(|t| t.eq_ignore_ascii_case(now)) && !old.iter().any(|o| o == now && o == was) {
                return Err(format!("{now} exists already in this folder."));
            }
        }
        Ok(old.into_iter().zip(new).collect())
    }

    /// Every entry name of the shown folder.
    fn media_folder_names(&self) -> Vec<String> {
        self.root.as_ref().and_then(|root| root.list(&self.media_dir).ok()).map(|entries| entries.into_iter().map(|e| e.name).collect()).unwrap_or_default()
    }

    /// Batch rename dialog: renames the files by the rule. Nothing is renamed when the rule
    /// is refused; links from tasks and blocks follow each rename.
    pub fn batch_rename_confirm(&mut self) {
        let Some(Prompt::BatchRename(files)) = self.prompt.clone() else { return };
        let names = match self.batch_preview() {
            Ok(names) => names,
            Err(e) => {
                self.batch_error = Some(e);
                return;
            }
        };
        let Some(root) = self.root.clone() else { return };
        self.prompt = None;
        let (mut done, mut failed) = (0, None);
        for (rel, (old, new)) in files.iter().zip(names) {
            if old == new {
                continue;
            }
            match root.rename(rel, &new) {
                Ok(to) => {
                    if let Some(Err(e)) = self.store.as_ref().map(|store| store.rename_path(rel, &to)) {
                        failed = Some(e.to_string());
                    }
                    self.moved(rel, &to);
                    done += 1;
                }
                Err(e) => {
                    failed = Some(e.to_string());
                    break;
                }
            }
        }
        self.media_picked.clear();
        self.reload_records();
        self.rebuild_rows();
        self.refresh_media();
        match failed {
            Some(e) => self.error(format!("Renamed {done} files, then stopped: {e}")),
            None => self.notice = Some(Notice::Info(format!("Renamed {done} files"))),
        }
    }

    /// Gallery: asks for the name of a new folder inside the shown one.
    pub fn ask_media_folder(&mut self) {
        self.ask_name(NameOp::NewDir(self.media_dir.clone()), "New folder");
    }

    /// Counts the project's files again for the Statistics screen.
    pub fn scan_files(&mut self) {
        self.files = self.root.as_ref().map(crate::stats::scan);
        self.spending = self.config_dir().map(|dir| crate::spend::load(&dir.join(crate::spend::FILE))).unwrap_or_default();
        self.unity = self.root.as_ref().and_then(crate::unity::read);
    }

    /// Statistics: read the records and count the files again.
    pub fn refresh_stats(&mut self) {
        self.notice = None;
        self.reload_records();
        self.scan_files();
    }

    /// How the exported file of a document relates to it now.
    pub fn export_state(&self, document: &str) -> document::Export {
        self.exports.get(document).copied().unwrap_or(document::Export::Never)
    }

    // ── Inbox: proposals of MCP clients ────────────────────────────────────────────────────

    /// The proposal shown in Inbox.
    pub fn open_proposal(&self) -> Option<&Proposal> {
        self.proposals.iter().find(|p| Some(&p.id) == self.proposal.as_ref())
    }

    /// The block a proposal would change.
    pub fn proposal_block(&self, p: &Proposal) -> Option<&Block> {
        self.blocks.iter().find(|b| Some(&b.id) == p.target.as_ref())
    }

    pub fn select_proposal(&mut self, id: &str) {
        self.proposal = Some(id.to_string());
        self.notice = None;
        self.reload_records();
    }

    /// Reads the proposals again: an MCP client may have added some since.
    pub fn refresh_inbox(&mut self) {
        self.notice = None;
        self.reload_records();
    }

    /// Does what the shown proposal asks. This is the only way a proposal changes the project.
    pub fn apply_proposal(&mut self) {
        let Some(p) = self.open_proposal().cloned() else { return };
        // The block's open editor would otherwise save over the applied text, or lose edits.
        if p.action == Action::EditBlock && self.block_draft.as_ref().is_some_and(|d| Some(&d.id) == p.target.as_ref() && d.dirty()) {
            self.error("This block is open in Blocks with unsaved edits. Save or discard them first.");
            return;
        }
        let Some((kind, id)) = self.db(|store| store.apply_proposal(&p.id)) else {
            self.reload_records();
            return;
        };
        self.reload_records();
        if self.draft(kind).is_some_and(|d| d.id == id) {
            self.open_record(kind, &id);
        }
        let done = match p.action {
            Action::NewTask => "Task added",
            Action::NewBlock => "Block added",
            Action::EditBlock => "Block changed, as a new version",
        };
        self.notice = Some(Notice::Info(format!("{done}: {}", p.title)));
    }

    /// Drops the shown proposal; nothing else changes.
    pub fn reject_proposal(&mut self) {
        let Some(p) = self.open_proposal().cloned() else { return };
        if self.db(|store| store.reject_proposal(&p.id)).is_some() {
            self.notice = Some(Notice::Info(format!("Proposal rejected: {}", p.title)));
        }
        self.reload_records();
    }

    /// Creates a task or block (by the current section) titled as the "new" field says, and
    /// opens it.
    pub fn add_record(&mut self, tx: &mut Tx) {
        let Some(kind) = self.tab.kind() else { return };
        let title = self.new_title.text.clone();
        if let Some(id) = self.create_record(kind, &title) {
            self.new_title = TextEdit::new("");
            self.request(Intent::Record(kind, id), tx);
        }
    }

    // ── Block presets ──────────────────────────────────────────────────────────────────────

    /// Where the user's presets are kept: next to the settings file.
    /// The folder of the settings file, where presets, styles and the spending log live.
    pub(crate) fn config_dir(&self) -> Option<PathBuf> {
        Some(self.settings_path.as_ref()?.parent()?.to_path_buf())
    }

    // ── The game's page ─────────────────────────────────────────────────────────────────────

    /// Whether `rel` is the folder of the game itself (the Unity project).
    pub fn is_game_dir(&self, rel: &Path) -> bool {
        self.game_dirs.iter().any(|dir| dir == rel)
    }

    /// Whether the project's overview is on screen.
    pub fn game_shown(&self) -> bool {
        self.tab == Tab::Overview && self.game_page.is_some()
    }

    /// Opens the game's page: reads the description and the numbers of its dashboard again.
    /// Fields with unsaved edits are kept as they are.
    pub fn open_game_page(&mut self) {
        let Some(root) = self.root.clone() else { return };
        self.reload_records();
        self.unity = crate::unity::read(&root);
        self.spending = self.config_dir().map(|dir| crate::spend::load(&dir.join(crate::spend::FILE))).unwrap_or_default();
        let shots = crate::game::screenshots(&root);
        self.shots.borrow_mut().retain(|rel, _| shots.contains(rel));
        match self.game_page.as_mut() {
            Some(page) => {
                if !page.dirty() {
                    page.saved = crate::game::load(&root);
                    page.fields = page.saved.values.iter().map(|v| TextEdit::new(v.clone())).collect();
                }
                page.shots = shots;
            }
            None => {
                let saved = crate::game::load(&root);
                self.game_page = Some(GamePage { fields: saved.values.iter().map(|v| TextEdit::new(v.clone())).collect(), saved, shots, step: 0 });
            }
        }
    }

    /// Game page: writes the description into `.cedarhub/game.json` of the project.
    pub fn save_game(&mut self) -> bool {
        let (Some(root), Some(page)) = (self.root.clone(), self.game_page.as_mut()) else { return false };
        let game = page.game();
        match crate::game::save(&root, &game) {
            Ok(()) => {
                page.saved = game;
                self.brief_edit = false;
                self.notice = None;
                true
            }
            Err(e) => {
                self.error(e);
                false
            }
        }
    }

    /// Game page: drops the unsaved edits of the description.
    pub fn revert_game(&mut self) {
        if let Some(page) = self.game_page.as_mut() {
            page.fields = page.saved.values.iter().map(|v| TextEdit::new(v.clone())).collect();
        }
        self.brief_edit = false;
    }

    /// Game page: the panels move on to the next pictures.
    pub fn game_step(&mut self) {
        if let Some(page) = self.game_page.as_mut().filter(|p| p.turns()) {
            page.step = (page.step + 1) % page.shots.len();
            self.game_moved = true;
        }
    }

    /// The picture `rel` at the size of a screenshot panel; decoding runs off the UI thread.
    pub fn shot(&self, rel: &Path, scale: f32) -> Option<Image> {
        if let Some(known) = self.shots.borrow().get(rel) {
            return known.clone();
        }
        let image = self.root.as_ref()
            .and_then(|root| root.read_bytes(rel, MAX_IMAGE_BYTES).ok())
            .map(|bytes| self.images.load_scaled(bytes, SHOT, scale));
        self.shots.borrow_mut().insert(rel.to_path_buf(), image.clone());
        image
    }

    /// The open tasks to take first, at most `count`.
    pub fn next_tasks(&self, count: usize) -> Vec<&Task> {
        let mut open: Vec<Task> = self.tasks.iter().filter(|t| t.status != "done").cloned().collect();
        crate::stats::next_order(&mut open, &self.today);
        open.iter().take(count).filter_map(|t| self.tasks.iter().find(|x| x.id == t.id)).collect()
    }

    /// The days from today to `date`; negative when it is past.
    pub fn days_to(&self, date: &str) -> Option<i64> {
        self.store.as_ref().and_then(|s| s.days_between(&self.today, date).ok())
    }

    // ── Style presets: one look for every concept ───────────────────────────────────────────

    /// Reads the styles again; a style that is gone stops being the picked one.
    pub fn load_styles(&mut self) {
        self.styles = self.config_dir().map(|dir| crate::styles::load(&dir.join(crate::styles::DIR))).unwrap_or_default();
        if !self.settings.gen_style.is_empty() && self.game_style().is_none() {
            self.settings.gen_style.clear();
        }
    }

    /// The style picked for the game, when there is one.
    pub fn game_style(&self) -> Option<&crate::styles::Style> {
        self.styles.iter().find(|s| !self.settings.gen_style.is_empty() && s.name == self.settings.gen_style)
    }

    /// Generate form: picks a style (or none, with an empty name). Its text, model and
    /// settings go into the form, where they can still be changed before Send; it also becomes
    /// the style of requests that come through MCP.
    pub fn pick_style(&mut self, name: &str) {
        self.style_delete_armed = false;
        let style = self.styles.iter().find(|s| s.name == name).cloned();
        let picked = style.as_ref().map(|s| s.name.clone()).unwrap_or_default();
        if picked != self.settings.gen_style {
            self.settings.gen_style = picked;
            self.persist_settings();
        }
        self.gen_set(|job| match &style {
            Some(style) => {
                job.via = crate::generate::Via::Leonardo;
                style.apply(&mut job.leonardo);
                job.style_text = TextEdit::new(style.text.clone());
                let (w, h) = job.leonardo.dimensions();
                (job.width, job.height) = (TextEdit::new(w.to_string()), TextEdit::new(h.to_string()));
            }
            None => job.style_text = TextEdit::new(""),
        });
    }

    /// Generate form: keeps the style text and the Leonardo model with its settings as a new style under the name typed. A style is never replaced.
    pub fn save_style(&mut self) {
        let Some(dir) = self.config_dir().map(|dir| dir.join(crate::styles::DIR)) else {
            return self.error("There is no settings folder to keep styles in.");
        };
        let Some(job) = self.gen_job.as_ref().filter(|j| j.what == crate::generate::What::Image) else { return };
        let options = job.request("").leonardo;
        let style = crate::styles::Style::from_options(&job.style_name.text, &job.style_text.text, &options);
        match crate::styles::save(&dir, &style) {
            Ok(()) => {
                self.notice = None;
                self.load_styles();
                self.settings.gen_style = style.name;
                self.persist_settings();
                if let Some(job) = self.gen_job.as_mut() {
                    job.style_name = TextEdit::new("");
                }
            }
            Err(e) => self.error(e),
        }
    }

    /// Generate form: deletes the picked style, on the second press. Pictures made with it stay.
    pub fn delete_style(&mut self) {
        let (Some(dir), Some(name)) = (self.config_dir().map(|dir| dir.join(crate::styles::DIR)), self.game_style().map(|s| s.name.clone())) else { return };
        if !self.style_delete_armed {
            self.style_delete_armed = true;
            return;
        }
        self.style_delete_armed = false;
        match crate::styles::delete(&dir, &name) {
            Ok(()) => self.load_styles(),
            Err(e) => self.error(e),
        }
        self.persist_settings();
    }

    // ── Updating the installed app ──────────────────────────────────────────────────────────

    /// Looks for commits this build does not have (a `git fetch` in the repository the app
    /// was built from). Nothing is built or installed.
    pub fn check_update(&mut self) {
        if matches!(self.update, UpdateState::Checking | UpdateState::Installing) {
            return;
        }
        self.update_repo = crate::update::locate(&self.settings.update_repo);
        let repo = match &self.update_repo {
            Ok(repo) => repo.clone(),
            Err(e) => {
                self.update = UpdateState::Failed(e.clone());
                return;
            }
        };
        self.update = UpdateState::Checking;
        let checker = self.update_checker;
        self.update_check.request(repo, move |repo| checker(&repo));
        self.busy_sync();
    }

    /// Settings: whether the installed app looks for commits when it starts.
    /// Settings: shows the folder dialog for the CedarHub repository.
    pub fn ask_update_repo(&mut self, tx: &mut Tx) {
        let start = self.update_repo.as_ref().ok().cloned().or_else(crate::paths::home);
        let options = FileDialogOptions { title: "Choose the CedarHub repository".into(), directory: start, ..Default::default() };
        tx.open_folder(options, |s: &mut State, result, _| match result {
            Ok(Some(path)) => s.set_update_repo(&path),
            Ok(None) => {}
            Err(e) => s.error(format!("Cannot show the folder dialog: {e}")),
        });
    }

    /// Settings: updates come from the checkout at `path` from now on.
    pub fn set_update_repo(&mut self, path: &Path) {
        if matches!(self.update, UpdateState::Checking | UpdateState::Installing) {
            return;
        }
        if !crate::update::is_checkout(path) {
            self.update = UpdateState::Failed(format!("{} is not the CedarHub repository (its scripts and git data are not there).", path.display()));
            return;
        }
        self.settings.update_repo = path.to_string_lossy().into_owned();
        self.persist_settings();
        self.update_repo = Ok(path.to_path_buf());
        self.update = UpdateState::Idle;
    }

    pub fn toggle_update_check(&mut self) {
        self.settings.update_check = !self.settings.update_check;
        self.persist_settings();
    }

    /// Asks before the app is rebuilt and replaced.
    pub fn ask_update(&mut self) {
        if self.update_dest.is_some() && matches!(self.update, UpdateState::Found(_)) {
            self.prompt = Some(Prompt::Update);
        }
    }

    /// Update prompt: takes the new commits, builds a release and replaces the installed app,
    /// off the UI thread. The running app keeps working until it is opened again.
    pub fn update_confirm(&mut self) {
        let (Some(Prompt::Update), Some(dest)) = (self.prompt.take(), self.update_dest.clone()) else { return };
        if !matches!(self.update, UpdateState::Found(_)) {
            return;
        }
        // The folder the confirmation named is the one that is used.
        let Ok(repo) = self.update_repo.clone() else { return };
        self.update = UpdateState::Installing;
        let installer = self.update_installer;
        self.update_install.request((repo, dest), move |(repo, dest)| installer(&repo, &dest));
        self.busy_sync();
    }

    fn presets_dir(&self) -> Option<PathBuf> {
        Some(self.settings_path.as_ref()?.parent()?.join(crate::presets::DIR))
    }

    fn load_presets(&mut self) {
        let mut all = crate::presets::built_in();
        if let Some(dir) = self.presets_dir() {
            all.extend(crate::presets::load_user(&dir));
        }
        self.presets = all;
        self.preset_at = self.preset_at.min(self.presets.len().saturating_sub(1));
        self.preset_delete_armed = false;
    }

    /// Blocks: opens the presets dialog. Nothing is added before "Add blocks".
    pub fn open_presets(&mut self) {
        if self.prompt.is_some() || self.root.is_none() {
            return;
        }
        self.load_presets();
        self.preset_name = TextEdit::new("");
        self.preset_error = None;
        self.prompt = Some(Prompt::Presets);
    }

    pub fn pick_preset(&mut self, at: usize) {
        if at < self.presets.len() {
            self.preset_at = at;
            self.preset_delete_armed = false;
            self.preset_error = None;
        }
    }

    /// Whether the project has a block with this title already (case does not matter).
    pub fn has_block_titled(&self, title: &str) -> bool {
        self.blocks.iter().any(|b| b.title.trim().eq_ignore_ascii_case(title.trim()))
    }

    /// Adds the blocks of `preset` the project does not have yet: how many were added and how
    /// many were here. `None` when the database refused one; the notice says why.
    fn add_blocks_of(&mut self, preset: &crate::presets::Preset) -> Option<(usize, usize)> {
        let (mut added, mut kept) = (0, 0);
        for b in &preset.blocks {
            if self.has_block_titled(&b.title) {
                kept += 1;
                continue;
            }
            if self.db(|store| store.add_block_with(&b.title, &b.category, &b.body)).is_none() {
                self.reload_records();
                return None;
            }
            added += 1;
        }
        self.reload_records();
        Some((added, kept))
    }

    /// Presets dialog: adds the blocks of the shown preset that the project does not have yet.
    /// An existing block is never changed.
    pub fn preset_apply(&mut self) {
        let Some(preset) = self.presets.get(self.preset_at).cloned() else { return };
        if preset.blocks.iter().all(|b| self.has_block_titled(&b.title)) {
            return;
        }
        let Some((added, kept)) = self.add_blocks_of(&preset) else {
            self.preset_error = match &self.notice { Some(Notice::Error(e)) => Some(e.clone()), _ => None };
            return;
        };
        self.prompt = None;
        let already = if kept > 0 { format!(", {kept} were here already") } else { String::new() };
        self.notice = Some(Notice::Info(format!("{}: added {added} blocks{already}", preset.name)));
    }

    /// Presets dialog: saves the project's blocks (titles, categories and the headings of their
    /// texts) as a preset of the user's own. An existing preset is not replaced.
    pub fn preset_save(&mut self) {
        let Some(dir) = self.presets_dir() else {
            self.preset_error = Some("There is no settings folder to keep presets in.".to_string());
            return;
        };
        let preset = crate::presets::Preset {
            name: self.preset_name.text.trim().to_string(),
            about: format!("Saved from {}.", self.root.as_ref().and_then(|r| r.path().file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| "a project".to_string())),
            blocks: self.blocks.iter().take(crate::presets::MAX_BLOCKS).map(|b| crate::presets::PresetBlock {
                title: b.title.clone(),
                category: b.category.clone(),
                body: crate::presets::headings_of(&b.body_md),
            }).collect(),
            user: true,
        };
        match crate::presets::save_user(&dir, &preset) {
            Ok(()) => {
                self.preset_name = TextEdit::new("");
                self.preset_error = None;
                self.load_presets();
                self.preset_at = self.presets.iter().position(|p| p.user && p.name == preset.name).unwrap_or(0);
            }
            Err(e) => self.preset_error = Some(e),
        }
    }

    /// Presets dialog: deletes the shown preset of the user's; the first press only arms it.
    pub fn preset_delete(&mut self) {
        let Some(preset) = self.presets.get(self.preset_at).filter(|p| p.user).cloned() else { return };
        if !self.preset_delete_armed {
            self.preset_delete_armed = true;
            return;
        }
        let Some(dir) = self.presets_dir() else { return };
        match crate::presets::delete_user(&dir, &preset.name) {
            Ok(()) => {
                self.preset_error = None;
                self.load_presets();
            }
            Err(e) => self.preset_error = Some(e),
        }
        self.preset_delete_armed = false;
    }

    /// Creates a task or block and returns its id; the first one creates the project database.
    pub fn create_record(&mut self, kind: Kind, title: &str) -> Option<String> {
        let id = self.db(|store| match kind {
            Kind::Task => store.add_task(title),
            _ => store.add_block(title),
        })?;
        self.notice = None;
        self.reload_records();
        Some(id)
    }

    /// Opens a task or block for editing, replacing the open one without asking.
    pub fn open_record(&mut self, kind: Kind, id: &str) {
        if let (Kind::Block, Some(name)) = (kind, id.strip_prefix(CATEGORY_PAGE)) {
            // The page of a category: its text in the editor, its name as the title.
            let Some(shown) = self.category_name(name) else { return };
            let body = self.store.as_ref().and_then(|store| store.category_page(name).ok()).unwrap_or_default();
            self.block_draft = Some(Draft::new(id, kind, &shown, &body, ""));
            self.notice = None;
            return;
        }
        let draft = match kind {
            Kind::Task => self.tasks.iter().find(|t| t.id == id).map(|t| Draft::new(id, kind, &t.title, &t.notes_md, t.due_date.as_deref().unwrap_or("")).blocked_by(&t.blocked)),
            Kind::Block => self.blocks.iter().find(|b| b.id == id).map(|b| Draft::new(id, kind, &b.title, &b.body_md, &b.category)),
            Kind::File | Kind::Document => return,
        };
        if draft.is_some() {
            *self.draft_slot(kind) = draft;
            self.notice = None;
            self.reload_records();
        }
    }

    /// Explicit Save of the open task or block. Returns whether it is now saved.
    pub fn save_record(&mut self, kind: Kind) -> bool {
        let Some(draft) = self.draft(kind) else { return false };
        if !draft.dirty() {
            return true;
        }
        let blocked = draft.blocked.text.trim().to_string();
        let (id, texts) = (draft.id.clone(), [draft.title.text.clone(), draft.body.text.clone(), draft.extra.text.clone()]);
        let [title, body, extra] = texts.clone();
        let saved = match kind {
            Kind::Block if id.starts_with(CATEGORY_PAGE) => {
                let name = id[CATEGORY_PAGE.len()..].to_string();
                self.db(|store| store.save_category_page(&name, &body)).is_some()
            }
            Kind::Task => {
                let Some(mut task) = self.tasks.iter().find(|t| t.id == id).cloned() else { return false };
                (task.title, task.notes_md, task.due_date) = (title, body, Some(extra).filter(|d| !d.trim().is_empty()));
                self.db(|store| store.save_task(&task).and_then(|()| store.set_blocked(&id, &blocked))).is_some()
            }
            _ => {
                let Some(mut block) = self.blocks.iter().find(|b| b.id == id).cloned() else { return false };
                (block.title, block.body_md, block.category) = (title, body, extra);
                self.db(|store| store.save_block(&block)).is_some()
            }
        };
        if saved {
            if let Some(draft) = self.draft_slot(kind).as_mut() {
                draft.baseline = texts;
                draft.blocked_kept = blocked;
            }
            self.notice = Some(Notice::Info("Saved".to_string()));
            self.reload_records();
        }
        saved
    }

    /// Writes a new status of a task or block at once; unsaved text edits stay in the editor.
    pub fn set_status(&mut self, kind: Kind, id: &str, status: &str) {
        let done = match kind {
            Kind::Task => self.tasks.iter().find(|t| t.id == id).cloned().and_then(|mut task| {
                task.status = status.to_string();
                self.db(|store| store.save_task(&task))
            }),
            _ => self.blocks.iter().find(|b| b.id == id).cloned().and_then(|mut block| {
                block.status = status.to_string();
                self.db(|store| store.save_block(&block).map(|_| ()))
            }),
        };
        if done.is_some() {
            self.reload_records();
        }
    }

    /// The tasks the board and the list show: all, or those with the picked tag.
    pub fn shown_tasks(&self) -> impl Iterator<Item = &Task> {
        self.tasks.iter().filter(|t| self.tag_filter.as_ref().is_none_or(|f| t.tags.contains(f)))
    }

    /// The tasks that stand under the task `id`, in the order of the list.
    pub fn subtasks<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Task> {
        self.tasks.iter().filter(move |t| t.parent.as_deref() == Some(id))
    }

    /// The cards of the board: the shown tasks that stand under no other task. With a tag
    /// picked, a task is also shown when one of its subtasks carries the tag.
    pub fn board_tasks(&self) -> impl Iterator<Item = &Task> {
        let soon = if self.today.is_empty() { String::new() } else { self.day_of(&self.today, 7).0 };
        let fits = |t: &Task| match self.task_only {
            TaskOnly::All => true,
            TaskOnly::Overdue => self.overdue(t),
            TaskOnly::Soon => t.status != "done" && t.due_date.as_deref().is_some_and(|d| d >= self.today.as_str() && d <= soon.as_str()),
            TaskOnly::High => t.priority >= 3,
        };
        let mut tasks: Vec<&Task> = self.tasks.iter().filter(|t| t.parent.is_none()).filter(|t| {
            self.tag_filter.as_ref().is_none_or(|f| t.tags.contains(f) || self.subtasks(&t.id).any(|sub| sub.tags.contains(f)))
        }).filter(|t| fits(t) || self.subtasks(&t.id).any(fits)).collect();
        match self.task_sort {
            // The order the tasks are read in.
            TaskSort::Priority => {}
            TaskSort::Due => tasks.sort_by_key(|t| (t.due_date.is_none(), t.due_date.clone())),
            TaskSort::Newest => tasks.sort_by_key(|t| std::cmp::Reverse(t.number)),
            TaskSort::Title => tasks.sort_by_key(|t| t.title.to_lowercase()),
        }
        tasks.into_iter()
    }

    /// Adds the title typed into the subtask field under the open task; written at once.
    pub fn add_subtask(&mut self) {
        let Some(parent) = self.task_draft.as_ref().map(|d| d.id.clone()) else { return };
        let title = self.subtask_edit.text.clone();
        if title.trim().is_empty() {
            return;
        }
        if self.db(|store| store.add_subtask(&parent, &title)).is_some() {
            self.subtask_edit = TextEdit::new("");
            self.notice = None;
            self.reload_records();
        }
    }

    /// Opens the calendar of the due date of the open task, or of a new one, on the month of that date (or of today).
    pub fn open_calendar(&mut self) {
        let due = match (&self.prompt, &self.task_draft) {
            (Some(Prompt::NewTask), _) => self.new_task.due.text.trim(),
            (None, Some(draft)) => draft.extra.text.trim(),
            _ => return,
        };
        let from = [due, self.today.as_str()].into_iter().find(|d| crate::store::valid_date(d));
        self.calendar = Some(from.map_or((2026, 1), |d| (d[..4].parse().unwrap_or(2026), d[5..7].parse().unwrap_or(1))));
    }

    /// Calendar: shows the month `by` months away.
    pub fn calendar_step(&mut self, by: i32) {
        if let Some((year, month)) = self.calendar {
            let n = year * 12 + month as i32 - 1 + by;
            self.calendar = Some((n.div_euclid(12).clamp(1, 9999), n.rem_euclid(12) as u32 + 1));
        }
    }

    /// Calendar: puts `date` (or nothing) into the due date field. Like typing there, it is
    /// written by Save.
    pub fn pick_due(&mut self, date: &str) {
        self.calendar = None;
        if self.prompt == Some(Prompt::NewTask) {
            self.new_task.due = TextEdit::new(date);
        } else if let Some(draft) = self.task_draft.as_mut() {
            draft.extra = TextEdit::new(date);
        }
    }

    /// Whether a task that is not done is past its due date.
    pub fn overdue(&self, task: &Task) -> bool {
        task.status != "done" && !self.today.is_empty() && task.due_date.as_deref().is_some_and(|d| d < self.today.as_str())
    }

    /// The colour number of a tag.
    pub fn tag_color(&self, name: &str) -> i64 {
        self.tags.iter().find(|g| g.name == name).map_or(0, |g| g.color)
    }

    /// Moves a task one column of the board left or right; written at once.
    pub fn move_task(&mut self, id: &str, delta: i32) {
        let Some(task) = self.tasks.iter().find(|t| t.id == id) else { return };
        let at = crate::store::TASK_STATUSES.iter().position(|(s, _)| *s == task.status).unwrap_or(0) as i32;
        if let Some((status, _)) = usize::try_from(at + delta).ok().and_then(|i| crate::store::TASK_STATUSES.get(i)) {
            self.set_status(Kind::Task, id, status);
        }
    }

    /// Board: the dragged card was dropped on the column of `status`.
    pub fn drop_task(&mut self, id: &str, status: &'static str) {
        self.drop_status = None;
        self.dragging = None;
        self.drag_at = None;
        if self.tasks.iter().any(|t| t.id == id && t.status != status) {
            self.set_status(Kind::Task, id, status);
        }
    }

    /// Opens the tag editor with the tags as they are now.
    pub fn open_tag_editor(&mut self) {
        if self.prompt.is_some() || self.root.is_none() {
            return;
        }
        self.reload_records();
        self.media_tags = self.store.as_ref().and_then(|store| store.file_tag_counts().ok()).unwrap_or_default();
        (self.tag_rename, self.tag_doomed) = (None, None);
        self.prompt = Some(Prompt::Tags);
    }

    /// Tag editor: shows the field that renames the tag.
    pub fn start_tag_rename(&mut self, files: bool, name: &str) {
        self.tag_rename = Some((files, name.to_string()));
        self.tag_rename_edit = TextEdit::new(name);
        self.tag_doomed = None;
    }

    /// Tag editor: writes the new name of the tag being renamed. A name another tag has joins
    /// the two.
    pub fn apply_tag_rename(&mut self) {
        let Some((files, old)) = self.tag_rename.clone() else { return };
        let new = self.tag_rename_edit.text.split_whitespace().collect::<Vec<_>>().join(if files { "-" } else { " " });
        if new == old {
            self.tag_rename = None;
            return;
        }
        let done = self.db(|store| if files { store.rename_file_tag(&old, &new) } else { store.rename_tag(&old, &new) });
        if done.is_some() {
            self.tag_rename = None;
            self.notice = None;
            if !files && self.tag_filter.as_deref() == Some(old.as_str()) {
                self.tag_filter = None;
            }
            self.tags_changed();
        }
    }

    /// Tag editor: the first press arms Delete for the tag, the second takes the tag off every
    /// task (or file).
    pub fn delete_tag(&mut self, files: bool, name: &str) {
        let key = (files, name.to_string());
        if self.tag_doomed.as_ref() != Some(&key) {
            self.tag_doomed = Some(key);
            self.tag_rename = None;
            return;
        }
        self.tag_doomed = None;
        if self.db(|store| if files { store.delete_file_tag(name) } else { store.delete_tag(name) }).is_some() {
            if !files && self.tag_filter.as_deref() == Some(name) {
                self.tag_filter = None;
            }
            self.tags_changed();
        }
    }

    /// Reads again everything that shows tags.
    fn tags_changed(&mut self) {
        self.reload_records();
        self.media_tags = self.store.as_ref().and_then(|store| store.file_tag_counts().ok()).unwrap_or_default();
        if let Some(rel) = self.asset.as_ref().map(|a| a.rel.clone()) {
            self.asset_tags = self.store.as_ref().and_then(|store| store.file_tags(&rel).ok()).unwrap_or_default();
        }
        if self.media_found.is_some() {
            self.find_media();
        }
    }

    /// Narrows the board and the list to one tag, or shows everything again.
    pub fn set_tag_filter(&mut self, tag: Option<String>) {
        self.tag_filter = if self.tag_filter == tag { None } else { tag };
    }

    /// Puts the tag typed into the tag field on the open task; written at once.
    pub fn add_tag(&mut self) {
        let Some(id) = self.task_draft.as_ref().map(|d| d.id.clone()) else { return };
        let name = self.tag_edit.text.clone();
        if self.db(|store| store.tag_task(&id, &name)).is_some() {
            self.tag_edit = TextEdit::new("");
            self.notice = None;
            self.reload_records();
        }
    }

    /// Open task: the tags to offer next to the tag field. First the tags other tasks have that
    /// this one lacks, narrowed to those holding the typed text (12 at most); then the typed
    /// text as a new tag, when no tag is spelled so.
    pub fn task_tag_choices(&self) -> (Vec<String>, Option<String>) {
        let typed = self.tag_edit.text.trim().to_string();
        let low = typed.to_lowercase();
        let mine: Vec<String> = self.task_draft.as_ref().and_then(|d| self.tasks.iter().find(|t| t.id == d.id)).map(|t| t.tags.iter().map(|n| n.to_lowercase()).collect()).unwrap_or_default();
        let known = self.tags.iter().map(|g| &g.name).filter(|name| !mine.contains(&name.to_lowercase()) && name.to_lowercase().contains(&low)).take(12).cloned().collect();
        let exists = mine.contains(&low) || self.tags.iter().any(|g| g.name.to_lowercase() == low);
        (known, (!typed.is_empty() && !exists).then_some(typed))
    }

    /// Open task: puts the picked tag on it.
    pub fn pick_tag(&mut self, name: &str) {
        self.tag_edit = TextEdit::new(name);
        self.add_tag();
    }

    /// Takes a tag off the open task.
    pub fn remove_tag(&mut self, name: &str) {
        let Some(id) = self.task_draft.as_ref().map(|d| d.id.clone()) else { return };
        if self.db(|store| store.untag_task(&id, name)).is_some() {
            self.reload_records();
        }
    }

    /// Gives a tag its next colour, everywhere it shows.
    pub fn cycle_tag_color(&mut self, name: &str) {
        if self.db(|store| store.cycle_tag_color(name)).is_some() {
            self.reload_records();
        }
    }

    /// Writes a new priority (0 to 3) of a task at once.
    pub fn set_priority(&mut self, id: &str, priority: i64) {
        if let Some(mut task) = self.tasks.iter().find(|t| t.id == id).cloned() {
            task.priority = priority;
            if self.db(|store| store.save_task(&task)).is_some() {
                self.reload_records();
            }
        }
    }

    pub fn ask_delete_record(&mut self, kind: Kind) {
        if let (Some(draft), None) = (self.draft(kind), &self.prompt) {
            self.prompt = Some(Prompt::DeleteRecord(kind, draft.id.clone()));
        }
    }

    /// Delete prompt of a task or block: delete it with its links and versions.
    pub fn delete_record_confirm(&mut self) {
        let Some(Prompt::DeleteRecord(kind, id)) = self.prompt.take() else { return };
        if self.db(|store| store.delete(&id)).is_some() {
            if self.draft(kind).is_some_and(|d| d.id == id) {
                *self.draft_slot(kind) = None;
            }
            self.notice = Some(Notice::Info("Deleted".to_string()));
            self.reload_records();
        }
    }

    /// The project file a link can be made to: the open document or image, else the selected
    /// tree row when it is a file.
    pub fn link_file_candidate(&self) -> Option<PathBuf> {
        self.open_rel().map(Path::to_path_buf).or_else(|| self.selected.clone().filter(|rel| self.rows.iter().any(|r| &r.rel == rel && !r.is_dir)))
    }

    // ── Design documents ───────────────────────────────────────────────────────────────────

    pub fn open_document(&self) -> Option<&Document> {
        self.documents.iter().find(|d| Some(&d.id) == self.document.as_ref())
    }

    /// Creates a design document titled as the "new" field says, and opens it.
    pub fn add_document(&mut self) {
        let title = self.new_title.text.clone();
        if let Some(id) = self.db(|store| store.add_document(&title)) {
            self.new_title = TextEdit::new("");
            self.notice = None;
            self.select_document(&id);
        }
    }

    pub fn select_document(&mut self, id: &str) {
        self.document = Some(id.to_string());
        self.reload_records();
    }

    pub fn ask_rename_document(&mut self) {
        if let Some((id, title)) = self.open_document().map(|d| (d.id.clone(), d.title.clone())) {
            self.ask_name(NameOp::RenameDocument(id), &title);
            self.name_edit.set_selection(0, title.len());
        }
    }

    pub fn ask_delete_document(&mut self) {
        if let (Some(id), None) = (self.document.clone(), &self.prompt) {
            self.prompt = Some(Prompt::DeleteDocument(id));
        }
    }

    pub fn delete_document_confirm(&mut self) {
        let Some(Prompt::DeleteDocument(id)) = self.prompt.take() else { return };
        if self.db(|store| store.delete_document(&id)).is_some() {
            self.reload_records();
        }
    }

    pub fn ask_add_section(&mut self) {
        if self.document.is_some() && self.prompt.is_none() {
            self.prompt = Some(Prompt::AddSection);
        }
    }

    /// Runs a change of the open design document's sections and shows the result.
    fn edit_document(&mut self, f: impl FnOnce(&Store, &str) -> Result<(), crate::store::StoreError>) {
        let Some(id) = self.document.clone() else { return };
        if self.db(|store| f(store, &id)).is_some() {
            self.notice = None;
            self.reload_records();
        }
    }

    /// Add-section prompt: appends the block at its newest version.
    pub fn add_section(&mut self, block: &str) {
        if self.prompt.take() == Some(Prompt::AddSection) {
            self.edit_document(|store, id| store.add_section(id, block));
        }
    }

    pub fn remove_section(&mut self, index: usize) {
        self.edit_document(|store, id| store.remove_section(id, index));
    }

    pub fn move_section(&mut self, index: usize, delta: i32) {
        self.edit_document(|store, id| store.move_section(id, index, delta));
    }

    /// Takes the newest block version into one section, or into all stale ones with `None`.
    pub fn update_sections(&mut self, index: Option<usize>) {
        self.edit_document(|store, id| store.update_sections(id, index));
    }

    /// Where Export writes the open design document.
    pub fn export_path(&self) -> Option<PathBuf> {
        self.open_document().map(|d| Path::new(document::EXPORT_DIR).join(document::file_name(&d.title)))
    }

    /// Writes the assembled document to [`document::EXPORT_DIR`] in the project as a Markdown
    /// file. An existing file is replaced only after the user says so.
    pub fn export_document(&mut self) {
        let (Some(root), Some(rel)) = (self.root.clone(), self.export_path()) else { return };
        if self.prompt.is_some() {
            return;
        }
        if root.read_bytes(&rel, u64::MAX).is_ok() {
            self.prompt = Some(Prompt::ExportOver(rel));
            return;
        }
        let dir = Path::new(document::EXPORT_DIR);
        let made = if root.list(dir).is_err() { root.create_dir(Path::new(""), document::EXPORT_DIR).map(|_| ()) } else { Ok(()) };
        let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match made.and_then(|()| root.create_file(dir, &name)) {
            Ok(_) => self.write_export(&root, &rel),
            Err(e) => self.error(e),
        }
    }

    /// Export prompt: replace the existing file.
    pub fn export_replace(&mut self) {
        let (Some(Prompt::ExportOver(rel)), Some(root)) = (self.prompt.take(), self.root.clone()) else { return };
        self.write_export(&root, &rel);
    }

    fn write_export(&mut self, root: &Root, rel: &Path) {
        match root.write_text(rel, &self.assembled.text) {
            Ok(()) => {
                // What was written is remembered, so a later change of the document or of the
                // file shows as an out-of-date export.
                if let Some(id) = self.document.clone() {
                    let (path, hash) = (rel.to_string_lossy().into_owned(), document::fingerprint(&self.assembled.text));
                    self.db(|store| store.set_exported(&id, &path, &hash));
                    self.reload_records();
                }
                self.rebuild_rows();
                self.notice = Some(Notice::Info(format!("Exported to {}", rel.display())));
            }
            Err(e) => self.error(e),
        }
    }

    /// Opens the version history of the open block.
    pub fn ask_history(&mut self) {
        let Some(id) = self.block_draft.as_ref().map(|d| d.id.clone()) else { return };
        if self.prompt.is_some() {
            return;
        }
        if let Some(versions) = self.db(|store| store.block_history(&id)) {
            self.versions = versions;
            self.version_pick = 0;
            self.prompt = Some(Prompt::History);
        }
    }

    pub fn pick_version(&mut self, index: usize) {
        if index < self.versions.len() {
            self.version_pick = index;
        }
    }

    /// History prompt: puts the title and body of the shown version into the editor. Each is
    /// one undoable edit, and nothing is written until Save, which stores it as a new version.
    pub fn restore_version(&mut self) {
        if self.prompt.take() != Some(Prompt::History) {
            return;
        }
        let versions = std::mem::take(&mut self.versions);
        let (Some(version), Some(draft)) = (versions.get(self.version_pick), self.block_draft.as_mut()) else { return };
        for (edit, text) in [(&mut draft.title, &version.title), (&mut draft.body, &version.body_md)] {
            if &edit.text != text {
                edit.undo_group(|e| {
                    e.set_selection(0, e.text.len());
                    e.insert(text);
                    e.set_selection(0, 0);
                });
            }
        }
    }

    pub fn ask_link(&mut self) {
        if self.tab.kind().and_then(|kind| self.draft(kind)).is_some() && self.prompt.is_none() {
            self.prompt = Some(Prompt::Link);
        }
    }

    /// Link prompt: link the open record of the current section to the entity `other`, or to
    /// the project file `file`.
    pub fn link_to(&mut self, other: Option<String>, file: Option<PathBuf>) {
        if self.prompt.take() != Some(Prompt::Link) {
            return;
        }
        let Some(id) = self.tab.kind().and_then(|kind| self.draft(kind)).map(|d| d.id.clone()) else { return };
        let done = self.db(|store| {
            let other = match (other, file) {
                (Some(other), _) => other,
                (None, Some(rel)) => store.file_ref(&rel)?,
                (None, None) => return Ok(()),
            };
            store.link(&id, &other)
        });
        if done.is_some() {
            self.reload_records();
        }
    }

    // ── The palette, the search and the `[[...]]` links ─────────────────────────────────────

    /// Reads the project's files again and finds the `[[...]]` links of every text: files up
    /// to the search limits, the notes of tasks and the texts of blocks. Only reads.
    pub fn refresh_links(&mut self) {
        use crate::find;
        self.project = self.root.as_ref().map(find::scan).unwrap_or_default();
        self.links_stale = false;
        let game = self.root.as_ref().map(crate::unity::project_dirs).unwrap_or_default();
        let web = crate::mentions::web(&self.project, &self.blocks, &self.tasks, &self.documents, &game);
        self.wiki = web.links;
        self.named.set(web.named, web.names);
        self.chat_stale();
    }

    /// What a `[[name]]` link means now.
    pub fn resolve_link(&self, name: &str) -> Option<crate::find::Ref> {
        crate::find::resolve(name, &self.blocks, &self.tasks, &self.documents, &self.project.paths)
    }

    /// The name a thing goes by: a title, or a file's path. `None` when it is gone.
    pub fn ref_title(&self, at: &crate::find::Ref) -> Option<String> {
        use crate::find::Ref;
        match at {
            Ref::File(rel) => Some(workspace::slashed(rel)),
            Ref::Record(Kind::Task, id) => self.tasks.iter().find(|t| &t.id == id).map(|t| t.title.clone()),
            Ref::Record(_, id) => self.blocks.iter().find(|b| &b.id == id).map(|b| b.title.clone()),
            Ref::Document(id) => self.documents.iter().find(|d| &d.id == id).map(|d| d.title.clone()),
        }
    }

    /// The text on screen as a thing that links: the open file, or the open task or block.
    pub fn here(&self) -> Option<crate::find::Ref> {
        use crate::find::Ref;
        match self.tab.kind() {
            None if self.tab == Tab::Files && self.asset.is_none() => self.doc.as_ref().map(|d| Ref::File(d.rel.clone())),
            None => None,
            Some(kind) => self.draft(kind).map(|d| Ref::Record(kind, d.id.clone())),
        }
    }

    /// The `[[...]]` links of the text on screen, as it is in the editor: each name, and what
    /// it means when something goes by that name.
    pub fn links_here(&self) -> Vec<(String, Option<crate::find::Ref>)> {
        let text = match self.tab.kind() {
            None => self.doc.as_ref().map(|d| d.edit.text.as_str()),
            Some(kind) => self.draft(kind).map(|d| d.body.text.as_str()),
        };
        let here = self.here();
        if here.is_none() {
            return Vec::new();
        }
        crate::find::wiki_links(text.unwrap_or_default()).into_iter().map(|name| { let to = self.resolve_link(&name).filter(|to| Some(to) != here.as_ref()); (name, to) }).collect()
    }

    /// The texts that name the one on screen with a `[[...]]` link, as saved last.
    pub fn backlinks_here(&self) -> Vec<crate::find::Ref> {
        let Some(here) = self.here() else { return Vec::new() };
        let mut out: Vec<crate::find::Ref> = Vec::new();
        for (from, to) in &self.wiki {
            if *to == here && !out.contains(from) {
                out.push(from.clone());
            }
        }
        out
    }

    /// Goes to a file, a task, a block or a design document.
    pub fn go(&mut self, to: &crate::find::Ref, tx: &mut Tx) {
        use crate::find::Ref;
        let link = match to {
            Ref::File(rel) => Linked { id: String::new(), kind: Kind::File, title: workspace::slashed(rel), relation: String::new() },
            Ref::Record(kind, id) => Linked { id: id.clone(), kind: *kind, title: String::new(), relation: String::new() },
            Ref::Document(id) => Linked { id: id.clone(), kind: Kind::Document, title: String::new(), relation: String::new() },
        };
        self.follow(&link, tx);
    }

    /// The link graph as a Mermaid flowchart, and how many links it draws: the `[[...]]`
    /// links of the texts and the links made with "+ Link" and "+ File". At most 80.
    pub fn link_graph(&self) -> (String, usize) {
        let mut edges: Vec<(String, String)> = Vec::new();
        let mut add = |a: String, b: String| if a != b && !edges.contains(&(a.clone(), b.clone())) && !edges.contains(&(b.clone(), a.clone())) { edges.push((a, b)) };
        for (from, to) in &self.wiki {
            if let (Some(a), Some(b)) = (self.ref_title(from), self.ref_title(to)) {
                add(a, b);
            }
        }
        for (a, b) in self.store.as_ref().and_then(|store| store.link_titles().ok()).unwrap_or_default() {
            add(a, b);
        }
        edges.truncate(80);
        (crate::find::graph(&edges), edges.len())
    }

    /// Opens the palette (Cmd+K). With `insert` a pick puts a `[[...]]` link to the picked
    /// thing into the text on screen instead of going there.
    pub fn ask_palette(&mut self, insert: bool) {
        if self.prompt.is_some() || (insert && !self.can_format()) {
            return;
        }
        self.refresh_links();
        self.shelf_load();
        self.palette_query = TextEdit::new("");
        self.palette_at = 0;
        self.palette_insert = insert;
        self.prompt = Some(Prompt::Palette);
    }

    /// The lines of the palette for what is typed. With nothing typed: the commands and the
    /// screens. Else everything whose name holds every word (commands, screens, tasks,
    /// blocks, design documents, files, tags), then the texts that hold the words, each with
    /// the line that matched. In insert mode only things a link can name.
    pub fn palette_results(&self) -> Vec<Found> {
        use crate::find::{self, Ref};
        let words = find::words(&self.palette_query.text);
        let mut out: Vec<Found> = Vec::new();
        if !self.palette_insert {
            for (act, title, more) in ACTS {
                if words.is_empty() || find::in_title(&words, &format!("{title} {more}")) {
                    out.push(Found { go: Go::Act(act), kind: "do", title: title.to_string(), line: String::new() });
                }
            }
            for tab in Tab::ALL {
                let title = tab.label();
                if words.is_empty() || find::in_title(&words, &format!("go to {title} {} screen tab", tab.id())) {
                    out.push(Found { go: Go::Tab(tab), kind: "go", title: format!("Go to {title}"), line: String::new() });
                }
            }
            for tool in crate::bench::Tool::GROUPS.iter().flat_map(|(_, tools)| *tools) {
                if find::in_title(&words, &format!("tool {} {}", tool.label(), tool.words())) {
                    out.push(Found { go: Go::Tool(*tool), kind: "tool", title: tool.label().to_string(), line: String::new() });
                }
            }
            if !words.is_empty() {
                for m in self.shelf.macros.iter().filter(|m| find::in_title(&words, &format!("macro run {}", m.name))) {
                    out.push(Found { go: Go::Macro(m.name.clone()), kind: "macro", title: format!("Run {}", m.name), line: format!("{} steps", m.steps.len()) });
                }
                for name in self.shelf.scripts.iter().filter(|n| find::in_title(&words, &format!("script run {n}"))) {
                    out.push(Found { go: Go::Script(name.clone()), kind: "script", title: format!("Run {name}"), line: String::new() });
                }
            }
        }
        if words.is_empty() {
            if self.palette_insert {
                // Nothing typed yet: the blocks and the tasks, the likeliest things to name.
                out.extend(self.blocks.iter().map(|b| Found { go: Go::Ref(Ref::Record(Kind::Block, b.id.clone())), kind: "block", title: b.title.clone(), line: String::new() }));
                out.extend(self.tasks.iter().map(|t| Found { go: Go::Ref(Ref::Record(Kind::Task, t.id.clone())), kind: "task", title: t.title.clone(), line: String::new() }));
            }
            out.truncate(if self.palette_insert { PALETTE_LINES } else { ACTS.len() + Tab::ALL.len() });
            return out;
        }
        // By name first: these are what the words most likely mean.
        const EACH: usize = 5;
        let named = out.len();
        out.extend(self.tasks.iter().filter(|t| find::in_title(&words, &t.title)).take(EACH).map(|t| Found { go: Go::Ref(Ref::Record(Kind::Task, t.id.clone())), kind: "task", title: t.title.clone(), line: String::new() }));
        out.extend(self.blocks.iter().filter(|b| find::in_title(&words, &b.title)).take(EACH).map(|b| Found { go: Go::Ref(Ref::Record(Kind::Block, b.id.clone())), kind: "block", title: b.title.clone(), line: String::new() }));
        out.extend(self.documents.iter().filter(|d| find::in_title(&words, &d.title)).take(EACH).map(|d| Found { go: Go::Ref(Ref::Document(d.id.clone())), kind: "gdd", title: d.title.clone(), line: String::new() }));
        out.extend(self.project.paths.iter().filter(|p| find::in_title(&words, &workspace::slashed(p))).take(EACH).map(|p| Found { go: Go::Ref(Ref::File(p.clone())), kind: "file", title: workspace::slashed(p), line: String::new() }));
        if !self.palette_insert {
            let bare: Vec<String> = words.iter().map(|w| w.trim_start_matches('#').to_string()).filter(|w| !w.is_empty()).collect();
            out.extend(self.tags.iter().filter(|g| find::in_title(&bare, &g.name)).take(3).map(|g| Found { go: Go::TaskTag(g.name.clone()), kind: "tag", title: format!("Tasks tagged {}", g.name), line: String::new() }));
            let media_tags = self.store.as_ref().and_then(|store| store.file_tag_counts().ok()).unwrap_or_default();
            out.extend(media_tags.iter().filter(|(name, _)| find::in_title(&bare, name)).take(3).map(|(name, n)| Found { go: Go::MediaTag(name.clone()), kind: "tag", title: format!("Media tagged {name}"), line: format!("{n} files") }));
        }
        // Then by what the texts say, best first, each with its best line. A thing found by
        // name already gets the line too.
        let mut hits: Vec<(usize, Found)> = Vec::new();
        let mut look = |go: Ref, kind: &'static str, title: &str, text: &str| {
            if let Some((score, line)) = find::in_text(&words, title, text) {
                match out[named..].iter_mut().find(|f| f.go == Go::Ref(go.clone())) {
                    Some(known) => known.line = line,
                    None => hits.push((score, Found { go: Go::Ref(go), kind, title: title.to_string(), line })),
                }
            }
        };
        for t in &self.tasks {
            look(Ref::Record(Kind::Task, t.id.clone()), "task", &t.title, &t.notes_md);
        }
        for b in &self.blocks {
            look(Ref::Record(Kind::Block, b.id.clone()), "block", &b.title, &b.body_md);
        }
        for (rel, text) in &self.project.texts {
            look(Ref::File(rel.clone()), "file", &workspace::slashed(rel), text);
        }
        hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
        out.extend(hits.into_iter().map(|(_, found)| found));
        out.truncate(PALETTE_LINES);
        out
    }

    /// The palette: the marked line.
    pub fn palette_mark(&self) -> usize {
        if self.palette_for == self.palette_query.text { self.palette_at } else { 0 }
    }

    /// Whether a field says something else than at the last look. A field's `on_edit` runs at
    /// every frame and not only when something is typed, so what typing clears asks this first.
    pub fn typed(&mut self, now: &str) -> bool {
        let other = self.typed != now;
        if other {
            self.typed = now.to_string();
        }
        other
    }

    /// The palette: moves the marked line up or down, going round at the ends.
    pub fn palette_step(&mut self, by: i32) {
        let count = self.palette_results().len() as i32;
        if count > 0 {
            self.palette_at = (self.palette_mark().min(count as usize - 1) as i32 + by).rem_euclid(count) as usize;
            self.palette_for = self.palette_query.text.clone();
        }
    }

    /// The palette: does what line `at` says and closes.
    pub fn palette_run(&mut self, at: usize, tx: &mut Tx) {
        if self.prompt != Some(Prompt::Palette) {
            return;
        }
        let Some(found) = self.palette_results().into_iter().nth(at) else { return };
        self.prompt = None;
        if self.palette_insert {
            if let Go::Ref(to) = &found.go {
                let name = match to {
                    crate::find::Ref::File(rel) => {
                        // A file goes by its name while no other file has it, else by its path.
                        let title = crate::find::file_title(rel);
                        if crate::find::file_named(&self.project.paths, &title) == Some(rel) { title } else { workspace::slashed(rel) }
                    }
                    _ => found.title.clone(),
                };
                self.insert_link(&name);
            }
            return;
        }
        match found.go {
            Go::Tab(tab) => self.set_tab(tab),
            Go::Tool(tool) => {
                self.open_tool(tool);
                tx.scroll_into_view(format!("tool:{}", tool.id()));
            }
            Go::Script(name) => self.run_script(&name),
            Go::Macro(name) => self.run_macro(&name),
            Go::Ref(to) => self.go(&to, tx),
            Go::TaskTag(tag) => {
                self.set_tab(Tab::Tasks);
                self.request(Intent::Board, tx);
                self.tag_filter = Some(tag);
            }
            Go::MediaTag(tag) => {
                self.set_tab(Tab::Media);
                self.search_tag(&tag);
            }
            Go::Act(act) => self.act(act, tx),
        }
    }

    /// Does a command of the palette.
    pub fn act(&mut self, act: Act, tx: &mut Tx) {
        match act {
            Act::Settings => self.open_settings(),
            Act::Chat => self.toggle_chat(),
            Act::Capture => self.ask_capture(),
            Act::Check => self.show_check(true),
            Act::Mirror => self.ask_mirror(),
            Act::NewTask => self.ask_new_task(None, None),
            Act::NewFile => { self.set_tab(Tab::Files); self.ask_new_file() }
            Act::NewFolder => { self.set_tab(Tab::Files); self.ask_new_dir() }
            Act::Overview => { self.set_tab(Tab::Overview) }
            Act::Graph => self.ask_graph(),
            Act::Duck => self.ask_duck(),
            Act::Focus => self.open_focus(),
            Act::Play => {
                self.set_tab(Tab::Music);
                self.music_toggle();
            }
            Act::Devices => {
                self.set_tab(Tab::Music);
                self.ask_devices();
            }
            Act::EndDay => self.ask_day(),
            Act::ChooseFolder => self.request(Intent::ChooseRoot, tx),
            Act::NewProject => self.request(Intent::NewProject, tx),
            Act::CollapseTree => { self.set_tab(Tab::Files); self.collapse_tree() }
            Act::TagEditor => self.open_tag_editor(),
            Act::GenImage | Act::GenModel | Act::GenSound | Act::GenMusic => {
                self.set_tab(Tab::Generate);
                self.ask_generate(match act {
                    Act::GenImage => crate::generate::What::Image,
                    Act::GenModel => crate::generate::What::Model,
                    Act::GenMusic => crate::generate::What::Music,
                    _ => crate::generate::What::Sound,
                });
            }
            Act::Save => { self.save(); }
            Act::InsertPicture => self.ask_picture(),
            Act::InsertLink => self.ask_palette(true),
        }
    }

    /// Puts `[[name]]` into the text on screen at the caret. Like typing, it changes only the
    /// editor text.
    pub fn insert_link(&mut self, name: &str) {
        if !self.can_format() {
            return;
        }
        let link = format!("[[{}]]", name.replace(['[', ']', '|'], " ").trim());
        if let Some(edit) = self.active_edit() {
            let (start, end) = (edit.anchor.min(edit.focus), edit.anchor.max(edit.focus));
            edit.undo_group(|e| {
                e.set_selection(start, end);
                e.insert(&link);
            });
        }
    }

    /// Opens the link graph.
    pub fn ask_graph(&mut self) {
        if self.prompt.is_none() {
            self.refresh_links();
            self.prompt = Some(Prompt::Graph);
        }
    }

    /// Whether a picture can be put into the text on screen: a Markdown file that may be
    /// changed, or the notes of a task or the text of a block.
    pub fn can_insert_picture(&self) -> bool {
        self.can_format() && !(self.tab == Tab::Files && self.doc.as_ref().is_some_and(|d| self.locked(&d.rel)))
    }

    /// Opens the picker of a picture for the text in the editor: the project's pictures,
    /// newest first.
    pub fn ask_picture(&mut self) {
        if self.prompt.is_some() || !self.can_insert_picture() {
            return;
        }
        self.list_pictures();
        self.picture_use = PictureUse::Text;
        self.prompt = Some(Prompt::Picture);
    }

    /// Reads the project's pictures for the picker, newest first.
    fn list_pictures(&mut self) {
        // The folder list is the one the gallery keeps.
        self.refresh_media();
        let Some(root) = self.root.clone() else { return };
        let mut found: Vec<media::Item> = self.media_folders.iter().filter(|f| f.items > 0)
            .flat_map(|f| media::items(&root, &f.rel)).filter(|i| i.kind == media::Kind::Image).collect();
        found.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.rel.cmp(&b.rel)));
        self.pictures = found;
        self.picture_tags = self.tags_by_file();
        self.picture_query = TextEdit::new("");
        self.picture_stars = None;
        self.picture_shown = PICTURE_PAGE;
        // The folder picked last is still the one shown, while it has pictures.
        if !self.pictures.iter().any(|i| i.rel.starts_with(&self.picture_dir)) {
            self.picture_dir = PathBuf::new();
        }
    }

    /// The tags of every tagged file, in small letters.
    fn tags_by_file(&self) -> HashMap<PathBuf, Vec<String>> {
        let mut tags: HashMap<PathBuf, Vec<String>> = HashMap::new();
        for (rel, tag) in self.store.as_ref().and_then(|store| store.tagged_files().ok()).unwrap_or_default() {
            tags.entry(rel).or_default().push(tag.to_lowercase());
        }
        tags
    }

    /// The picture picker: shows the pictures in `dir` and in the folders inside it. A press on
    /// the folder that is shown folds or unfolds it.
    pub fn picture_folder(&mut self, dir: &Path) {
        if self.picture_dir == dir {
            return self.picture_fold(dir);
        }
        self.picture_dir = dir.to_path_buf();
        self.picture_open.insert(dir.to_path_buf());
        self.picture_shown = PICTURE_PAGE;
    }

    /// The picture picker: shows or hides the folders inside `dir`.
    pub fn picture_fold(&mut self, dir: &Path) {
        if !dir.as_os_str().is_empty() && !self.picture_open.remove(dir) {
            self.picture_open.insert(dir.to_path_buf());
        }
    }

    /// The tree of the picture picker: each folder in sight, whether it holds folders, and how
    /// many pictures lie in it and below.
    pub fn picture_tree(&self) -> Vec<(&Path, bool, usize)> {
        let mut counts: HashMap<&Path, usize> = HashMap::new();
        for item in &self.pictures {
            for dir in item.rel.ancestors().skip(1) {
                *counts.entry(dir).or_default() += 1;
            }
        }
        let parents: BTreeSet<&Path> = self.media_folders.iter().filter_map(|f| f.rel.parent()).collect();
        self.media_folders.iter().map(|f| f.rel.as_path())
            .filter(|rel| rel.ancestors().skip(1).all(|up| up.as_os_str().is_empty() || self.picture_open.contains(up)))
            .map(|rel| (rel, parents.contains(rel), counts.get(rel).copied().unwrap_or(0))).collect()
    }

    /// The picture picker: the tags of its pictures with their counts, the most used first.
    pub fn picture_tag_counts(&self) -> Vec<(String, usize)> {
        let mut counts: HashMap<&String, usize> = HashMap::new();
        for tag in self.pictures.iter().filter_map(|i| self.picture_tags.get(&i.rel)).flatten() {
            *counts.entry(tag).or_default() += 1;
        }
        let mut counts: Vec<(String, usize)> = counts.into_iter().map(|(t, n)| (t.clone(), n)).collect();
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        counts
    }

    /// The picture picker: puts `#tag` into the search, or takes it out again.
    pub fn picture_tag(&mut self, tag: &str) {
        let word = format!("#{tag}");
        let mut words: Vec<&str> = self.picture_query.text.split_whitespace().collect();
        match words.iter().position(|w| w.to_lowercase() == word) {
            Some(at) => { words.remove(at); }
            None => words.push(&word),
        }
        self.picture_query = TextEdit::new(words.join(" "));
        self.picture_shown = PICTURE_PAGE;
    }

    /// The picture picker: the pictures of the folder that have the stars and whose path or tags
    /// hold every typed word; `#word` is a tag spelled in full.
    pub fn picture_choices(&self) -> Vec<&media::Item> {
        let words: Vec<String> = self.picture_query.text.split_whitespace().map(str::to_lowercase).collect();
        self.pictures.iter().filter(|i| i.rel.starts_with(&self.picture_dir) && has_stars(self.picture_stars, self.stars(&i.rel))).filter(|i| {
            let path = workspace::slashed(&i.rel).to_lowercase();
            let own = self.picture_tags.get(&i.rel).map_or(&[][..], Vec::as_slice);
            words.iter().all(|w| has_word(w, &path, own))
        }).collect()
    }

    /// Puts the project picture `rel` into the text at the caret, as a Markdown image on a
    /// line of its own. The path is relative to the document's folder (to the project folder
    /// for a task or a block). Like typing, it changes only the editor text.
    /// Paste into a Markdown text (a file, the notes of a task, the text of a block): a picture
    /// on the clipboard (a screenshot) is written as a new PNG into [`ATTACHMENTS`] and put
    /// into the text as an image line, and picture files copied in the file manager go the way
    /// of "From disk...". Returns false when the clipboard holds neither, so that text is
    /// pasted as usual. Nothing is replaced; the text itself changes only in the editor.
    pub fn paste_picture(&mut self, content: &rune::ClipboardContent) -> bool {
        let markdown = match (self.tab, &self.doc) {
            (Tab::Files, Some(doc)) => crate::markdown::is_markdown(&doc.name),
            _ => true,
        };
        if !markdown || !self.can_insert_picture() {
            return false;
        }
        let files: Vec<PathBuf> = content.files().iter().filter(|p| media::is_image(&p.to_string_lossy())).cloned().collect();
        if let Some(image) = content.image() {
            let Some(root) = self.root.clone() else { return false };
            // Named by the local day and time: `pasted-2026-12-09-1432.png`.
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let stamp = crate::store::local_stamp(now).map(|s| s.replace(' ', "-").replace(':', "")).unwrap_or_default();
            let name = if stamp.is_empty() { "pasted.png".to_string() } else { format!("pasted-{stamp}.png") };
            match root.create_bytes(Path::new(ATTACHMENTS), &name, image.png()) {
                Ok(rel) => {
                    self.insert_picture(&rel);
                    self.rebuild_rows();
                    self.notice = Some(Notice::Info(format!("The pasted picture is saved as {}", workspace::slashed(&rel))));
                }
                Err(e) => self.error(e),
            }
            return true;
        }
        if files.is_empty() {
            return false;
        }
        for path in files.iter().take(8) {
            self.picture_path(path);
        }
        true
    }

    pub fn insert_picture(&mut self, rel: &Path) {
        let picking = self.prompt == Some(Prompt::Picture);
        if picking && self.picture_use == PictureUse::Reference {
            // Several can be picked, so the picker stays.
            return self.gen_toggle_ref(rel);
        }
        if picking {
            self.prompt = None;
        }
        match std::mem::take(&mut self.picture_use) {
            PictureUse::Board => return self.board_add_picture(rel),
            PictureUse::Ground => return self.board_add_ground(rel),
            PictureUse::Cell => return self.cell_set(&workspace::slashed(rel)),
            PictureUse::Resource => return self.resource_set_picture(rel),
            _ => {}
        }
        if !self.can_insert_picture() {
            return;
        }
        let from = match (self.tab, &self.doc) {
            (Tab::Files, Some(doc)) => doc.rel.parent().unwrap_or(Path::new("")).to_path_buf(),
            _ => PathBuf::new(),
        };
        let (from, to): (Vec<_>, Vec<_>) = (from.components().collect(), rel.components().collect());
        let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
        let mut parts: Vec<String> = vec!["..".to_string(); from.len() - shared];
        parts.extend(to[shared..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
        let target = parts.join("/").replace(' ', "%20");
        let stem = rel.file_stem().map(|n| n.to_string_lossy().replace(['[', ']'], "")).unwrap_or_default();
        let Some(edit) = self.active_edit() else { return };
        let (start, end) = (edit.anchor.min(edit.focus), edit.anchor.max(edit.focus));
        let before = if start == 0 || edit.text[..start].ends_with('\n') { "" } else { "\n" };
        let after = if edit.text[end..].starts_with('\n') { "" } else { "\n" };
        let line = format!("{before}![{stem}]({target}){after}");
        edit.undo_group(|e| {
            e.set_selection(start, end);
            e.insert(&line);
        });
    }

    /// The picture picker: shows the file dialog for a picture from the disk.
    pub fn ask_picture_file(&mut self, tx: &mut Tx) {
        if self.prompt != Some(Prompt::Picture) {
            return;
        }
        if self.picture_use == PictureUse::Reference {
            return self.gen_ask_ref(tx);
        }
        let options = FileDialogOptions { title: "Insert a picture".into(), ..Default::default() };
        tx.open_file(options, |s: &mut State, result, _| match result {
            Ok(Some(path)) => s.picture_path(&path),
            Ok(None) => {}
            Err(e) => s.error(format!("Cannot show the file dialog: {e}")),
        });
    }

    /// Puts the picture file `path` into the text. A file inside the project is named where
    /// it is; a file from anywhere else is first copied into [`ATTACHMENTS`] in the project
    /// (never over an existing file), and the copy is named.
    pub fn picture_path(&mut self, path: &Path) {
        let Some(root) = self.root.clone() else { return };
        if !media::is_image(&path.to_string_lossy()) {
            return self.error("That file is not a picture CedarHub shows (PNG, JPEG, GIF, WebP, BMP).");
        }
        let (rel, copied) = match root.rel_of(path).filter(|rel| path.is_file() && !rel.as_os_str().is_empty()) {
            Some(rel) => (rel, false),
            None => match root.import(path, Path::new(ATTACHMENTS)) {
                Ok(rel) => (rel, true),
                Err(e) => return self.error(e),
            },
        };
        self.insert_picture(&rel);
        if copied {
            self.rebuild_rows();
            self.notice = Some(Notice::Info(format!("Copied to {}", rel.display())));
        }
    }

    /// Shows the file dialog for [`State::attach_path`].
    pub fn ask_attach(&mut self, tx: &mut Tx) {
        if self.tab.kind().and_then(|kind| self.draft(kind)).is_none() || self.prompt.is_some() {
            return;
        }
        let options = FileDialogOptions {
            title: "Attach a file".into(),
            directory: self.root.as_ref().map(|r| r.path().to_path_buf()),
            ..Default::default()
        };
        tx.open_file(options, |s: &mut State, result, _| match result {
            Ok(Some(path)) => s.attach_path(&path),
            Ok(None) => {}
            Err(e) => s.error(format!("Cannot show the file dialog: {e}")),
        });
    }

    /// Links the open task or block to the file `path`. A file inside the project is linked
    /// where it is; a file from anywhere else is first copied into [`ATTACHMENTS`] in the
    /// project (never over an existing file), and the copy is linked.
    pub fn attach_path(&mut self, path: &Path) {
        let (Some(root), Some(id)) = (self.root.clone(), self.tab.kind().and_then(|kind| self.draft(kind)).map(|d| d.id.clone())) else { return };
        let (rel, copied) = match root.rel_of(path).filter(|rel| path.is_file() && !rel.as_os_str().is_empty()) {
            Some(rel) => (rel, false),
            None => match root.import(path, Path::new(ATTACHMENTS)) {
                Ok(rel) => (rel, true),
                Err(e) => return self.error(e),
            },
        };
        let done = self.db(|store| store.link(&id, &store.file_ref(&rel)?));
        if copied {
            self.rebuild_rows();
        }
        if done.is_some() {
            self.reload_records();
            self.notice = Some(Notice::Info(if copied { format!("Copied to {}", rel.display()) } else { format!("Linked {}", rel.display()) }));
        }
    }

    /// Removes the link between the open record of the current section and `other`.
    pub fn unlink(&mut self, other: &str) {
        let Some(id) = self.tab.kind().and_then(|kind| self.draft(kind)).map(|d| d.id.clone()) else { return };
        if self.db(|store| store.unlink(&id, other)).is_some() {
            self.reload_records();
        }
    }

    /// Goes to a linked task, block or file.
    pub fn follow(&mut self, link: &Linked, tx: &mut Tx) {
        match link.kind {
            Kind::Task | Kind::Block => {
                self.set_tab(match link.kind {
                    Kind::Task => Tab::Tasks,
                    _ => Tab::Blocks,
                });
                self.request(Intent::Record(link.kind, link.id.clone()), tx);
            }
            Kind::Document => {
                self.set_tab(Tab::Documents);
                self.select_document(&link.id);
            }
            Kind::File => {
                self.set_tab(Tab::Files);
                self.selected = Some(PathBuf::from(&link.title));
                self.request(Intent::Open(PathBuf::from(&link.title)), tx);
            }
        }
    }
}

/// AI: settings, API keys and requests.
impl State {
    /// Asks for another look at the state soon.
    pub(crate) fn wake(&self) {
        if let Some(waker) = &self.waker {
            waker();
        }
    }

    /// Background answers wake the window through `waker`.
    pub fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker.clone());
        // Thumbnails finish decoding in the background and then ask for a redraw.
        self.images = ImageCache::new(waker.clone());
        self.ai_reply.set_waker(waker.clone());
        self.gen_reply.set_waker(waker.clone());
        self.to_blender_reply.set_waker(waker.clone());
        for slot in &mut self.media_keys {
            slot.reply.set_waker(waker.clone());
        }
        self.blender_reply.set_waker(waker.clone());
        self.preview_done.set_waker(waker.clone());
        self.git_status.set_waker(waker.clone());
        self.bench.answer.set_waker(waker.clone());
        self.bench.craft.set_waker(waker.clone());
        self.web.answer.set_waker(waker.clone());
        self.chat_reply.set_waker(waker.clone());
        self.models_reply.set_waker(waker.clone());
        self.unity_tools_reply.set_waker(waker.clone());
        self.unity_call_reply.set_waker(waker.clone());
        self.busy_tick.set_waker(waker.clone());
        self.update_check.set_waker(waker.clone());
        self.faces_reply.set_waker(waker.clone());
        self.safety.set_waker(waker.clone());
        self.check.answer.set_waker(waker.clone());
        self.desk.tilt.set_waker(waker.clone());
        self.game_tick.set_waker(waker.clone());
        self.update_install.set_waker(waker.clone());
        self.key_reply.set_waker(waker);
        if self.update_at_start && self.settings.update_check {
            self.check_update();
        }
    }

    /// Lands the answers of background work; true when one arrived.
    pub fn poll(&mut self) -> bool {
        let mut drawn = self.previews_sync() | self.bench_poll() | self.web_poll() | self.check_poll() | self.mentions_poll() | self.tilt_sync();
        if let Some(status) = self.git_status.take() {
            self.commit_desk.status = status.ok();
            drawn = true;
        }
        // A clip that plays moves its time display.
        let mut changed = drawn | self.asset.as_ref().and_then(|a| a.kind.player()).is_some_and(|p| matches!(p.state(), PlayerState::Playing | PlayerState::Loading));
        if self.busy_tick.take().is_some() {
            self.busy_frame = self.busy_frame.wrapping_add(1);
            changed = true;
        }
        if self.game_tick.take().is_some() && self.game_shown() {
            self.game_step();
            changed = true;
        }
        // The pictures take turns only while the page is in sight.
        if self.game_shown() && self.game_page.as_ref().is_some_and(GamePage::turns) && !self.game_tick.is_pending() {
            self.game_tick.request((), |()| std::thread::sleep(std::time::Duration::from_secs(GamePage::TURN_SECONDS)));
        }
        if let Some(faces) = self.faces_reply.take() {
            self.faces = Some(faces);
            changed = true;
        }
        if let Some(found) = self.update_check.take() {
            self.update = match found {
                Ok(found) if found.behind == 0 => UpdateState::UpToDate,
                Ok(found) => UpdateState::Found(found),
                Err(e) => UpdateState::Failed(e),
            };
            changed = true;
        }
        if let Some(done) = self.update_install.take() {
            self.update = match done {
                Ok(lines) => UpdateState::Installed(lines),
                Err(e) => UpdateState::Failed(e),
            };
            changed = true;
        }
        self.busy_sync();
        changed |= self.tab == Tab::Media;
        if let Some(state) = self.key_reply.take() {
            self.key_state = state;
            changed = true;
            // With a key in place the provider can say which models it has; ask once.
            let provider = self.settings.ai_provider;
            if self.settings_open && self.key_state == KeyState::Stored && self.model_lists[provider.index()].is_empty() && self.models_state == ModelsState::Idle {
                self.load_models();
            }
        }
        if let Some(reply) = self.unity_tools_reply.take() {
            if let Some(job) = self.unity_editor.as_mut().filter(|j| j.stage == UnityStage::Listing) {
                match reply {
                    Ok(tools) => {
                        job.tools = tools;
                        job.picked = None;
                        job.stage = UnityStage::Ready;
                    }
                    Err(e) => job.stage = UnityStage::Failed(e),
                }
            }
            changed = true;
        }
        if let Some(reply) = self.unity_call_reply.take() {
            if let Some(job) = self.unity_editor.as_mut().filter(|j| j.stage == UnityStage::Running) {
                match reply {
                    Ok(text) => {
                        job.result = TextEdit::new(if text.trim().is_empty() { "(the tool answered nothing)" } else { text.trim_end() });
                        job.stage = UnityStage::Done;
                    }
                    Err(e) => job.stage = UnityStage::Failed(e),
                }
            }
            changed = true;
        }
        if let Some((provider, reply)) = self.models_reply.take() {
            if provider == self.settings.ai_provider {
                match reply {
                    Ok(list) => {
                        self.models_state = ModelsState::Idle;
                        self.model_lists[provider.index()] = list;
                    }
                    Err(e) => self.models_state = ModelsState::Failed(e),
                }
            }
            changed = true;
        }
        if let Some(reply) = self.ai_reply.take() {
            if let Some(job) = self.ai_job.as_mut().filter(|j| j.stage == AiStage::Waiting) {
                match reply {
                    Ok(text) => {
                        job.result = TextEdit::new(text.trim());
                        job.stage = AiStage::Done;
                    }
                    Err(e) => job.stage = AiStage::Failed(e),
                }
            }
            changed = true;
        }
        if let Some(reply) = self.to_blender_reply.take() {
            self.to_blender_busy = None;
            match reply {
                Ok(said) => self.notice = Some(Notice::Info(said)),
                Err(e) => self.error(format!("Blender: {e}")),
            }
            changed = true;
        }
        for slot in self.media_keys.iter_mut() {
            if let Some(state) = slot.reply.take() {
                slot.state = state;
                changed = true;
            }
        }
        if let Some(reply) = self.gen_reply.take() {
            let pictures = self.gen_job.as_ref().is_some_and(|j| j.what == crate::generate::What::Image);
            // Every picture is decoded before any is shown: a reply that is not a picture fails whole.
            let results: Result<Vec<GenResult>, String> = reply.and_then(|files| {
                if files.is_empty() {
                    return Err("Nothing came back.".to_string());
                }
                files.into_iter().map(|bytes| {
                    if !pictures {
                        return Ok(GenResult { bytes, image: None });
                    }
                    let image = self.images.load(bytes.clone());
                    let size = image.wait().map_err(|e| format!("The reply is not a picture CedarHub can show: {e}"))?;
                    Ok(GenResult { bytes, image: Some((image, size)) })
                }).collect()
            });
            if let Some(job) = self.gen_job.as_mut().filter(|j| j.stage == GenStage::Waiting) {
                match results {
                    Err(e) => job.stage = GenStage::Failed(e),
                    Ok(results) => {
                        job.results = results;
                        job.shown = 0;
                        job.stage = GenStage::Done;
                    }
                }
            }
            changed = true;
        }
        if let Some((rel, reply)) = self.blender_reply.take() {
            // The reply is for the model that is still open; anything else is dropped.
            if self.blender_busy.take().as_ref() == Some(&rel) && self.asset.as_ref().is_some_and(|a| a.rel == rel) {
                // The same run made the picture for the tiles.
                self.thumbs.borrow_mut().remove(&rel);
                match reply {
                    Ok(mesh) => {
                        if let Some(asset) = self.asset.as_mut() {
                            asset.kind = AssetKind::Model(Box::new(ModelView::new(mesh)));
                        }
                        self.notice = Some(Notice::Info("Shown through Blender. The file itself was only read.".to_string()));
                    }
                    Err(e) => self.error(format!("Cannot preview {}: {e}", rel.display())),
                }
            }
            changed = true;
        }
        changed |= self.chat_poll();
        changed
    }

    // ── AI chat: a panel beside the work, shown or hidden ───────────────────────────────────

    /// Shows or hides the diagrams drawn beside a text.
    pub fn toggle_diagrams(&mut self) {
        self.settings.diagrams = !self.settings.diagrams;
        self.persist_settings();
    }

    /// Opens the menu `id`, or closes it when it is open.
    pub fn toggle_menu(&mut self, id: &str) {
        self.menu = if self.menu.as_deref() == Some(id) { None } else { Some(id.to_string()) };
    }

    /// Shows the sidebar with its names, or folds it to its pictures; the choice is kept.
    pub fn set_sidebar(&mut self, open: bool) {
        self.settings.sidebar = Some(open);
        self.persist_settings();
    }

    /// The picture that stands for the project: the newest of its screenshots.
    pub fn cover(&self) -> Option<&PathBuf> {
        self.game_page.as_ref().and_then(|page| page.shots.first())
    }

    pub fn toggle_chat(&mut self) {
        self.settings.chat_open = !self.settings.chat_open;
        self.persist_settings();
    }

    pub fn open_settings(&mut self) {
        self.settings_open = true;
        if !matches!(self.update, UpdateState::Checking | UpdateState::Installing | UpdateState::Found(_)) {
            self.update_repo = crate::update::locate(&self.settings.update_repo);
        }
        self.palette_fill();
        self.load_ai_fields();
        self.load_copies();
        for key in MediaKey::EVERY {
            self.media_keys[key.index()].edit = TextEdit::new("").secure();
            self.media_key_request(key, KeyOp::Check);
        }
    }

    pub fn close_settings(&mut self) {
        self.palette_keep();
        self.palette_armed = None;
        self.mcp_copied = 0;
        self.commit_ai_fields();
        self.key_edit = TextEdit::new("").secure();
        self.settings_open = false;
        self.font_pick = None;
    }

    /// Fills the AI fields of the settings dialog for the chosen provider and looks up its key.
    fn load_ai_fields(&mut self) {
        let provider = self.settings.ai_provider;
        self.model_edit = TextEdit::new(&self.settings.ai_models[provider.index()]);
        self.blender_mcp_edit = TextEdit::new(&self.settings.blender_mcp);
        self.unity_mcp_edit = TextEdit::new(&self.settings.unity_mcp);
        self.key_edit = TextEdit::new("").secure();
        self.key_state = KeyState::Unknown;
        self.models_reply.cancel();
        self.models_state = ModelsState::Idle;
        self.key_request(KeyOp::Check);
    }

    /// Stores the model typed in the settings dialog.
    fn commit_ai_fields(&mut self) {
        let before = self.settings.clone();
        self.settings.ai_models[self.settings.ai_provider.index()] = self.model_edit.text.trim().to_string();
        let command = self.blender_mcp_edit.text.trim();
        self.settings.blender_mcp = if command.is_empty() { crate::blender::MCP_COMMAND.to_string() } else { command.to_string() };
        self.settings.unity_mcp = self.unity_mcp_edit.text.trim().to_string();
        if self.settings != before {
            self.persist_settings();
        }
    }

    pub fn set_provider(&mut self, provider: Provider) {
        self.commit_ai_fields();
        if self.settings.ai_provider != provider {
            self.settings.ai_provider = provider;
            self.persist_settings();
        }
        self.load_ai_fields();
    }

    /// Settings: asks the chosen provider which models it offers. Only the key goes
    /// with the request; no project text does.
    pub fn load_models(&mut self) {
        let provider = self.settings.ai_provider;
        if !provider.lists_models() {
            return;
        }
        self.commit_ai_fields();
        self.models_state = ModelsState::Loading;
        let runner = self.models_runner;
        self.models_reply.request(self.keys.clone(), move |keys| (provider, runner(provider, &keys)));
    }

    /// Settings: takes a listed model as the model of the chosen provider.
    pub fn pick_model(&mut self, model: &str) {
        self.model_edit = TextEdit::new(model);
        self.commit_ai_fields();
    }

    /// Runs a key store call off the UI thread: the store can block and show a system prompt.
    fn key_request(&mut self, op: KeyOp) {
        let provider = self.settings.ai_provider;
        if provider.service().is_none() {
            self.key_reply.cancel();
            self.key_state = KeyState::Unknown;
            return;
        }
        self.key_state = KeyState::Checking;
        self.key_reply.request((op, self.keys.clone()), move |(op, keys)| ai::key_op(provider, op, &keys));
    }

    /// Settings: stores the typed API key of the chosen provider in the Keychain. The field is
    /// cleared at once; the key is not kept anywhere else.
    pub fn save_key(&mut self) {
        let key = self.key_edit.text.trim().to_string();
        if key.is_empty() {
            return;
        }
        self.key_edit = TextEdit::new("").secure();
        self.key_request(KeyOp::Save(key));
    }

    /// Settings: removes the stored API key of the chosen provider.
    pub fn remove_key(&mut self) {
        self.key_edit = TextEdit::new("").secure();
        self.key_request(KeyOp::Remove);
    }

    /// Opens the confirmation of an AI request about the open design document or review.
    /// Nothing is sent before [`State::ai_send`].
    pub fn ask_ai(&mut self, mode: Mode) {
        if self.prompt.is_some() {
            return;
        }
        let (subject, target, text) = match mode {
            // The chat has its own panel and its own Send; a picture prompt starts from the
            // generation form ([`State::ask_prompt`]).
            // The file editor's buttons go through [`State::ask_ai_edit`].
            // The duck has its own dialog ([`State::ask_duck`]).
            // The dev log starts from ticked commits ([`State::ask_devlog`]).
            Mode::Chat | Mode::Prompt | Mode::Edit(_) | Mode::Duck | Mode::Devlog(_) | Mode::Strings(_) => return,
            Mode::Tasks | Mode::Generate(_) if self.tab != Tab::Blocks => {
                let Some(title) = self.open_document().map(|d| d.title.clone()) else { return };
                (format!("the design document \"{title}\""), title, self.assembled.text.clone())
            }
            Mode::Revise | Mode::Tasks | Mode::Generate(_) => {
                let Some((id, title, body)) = self.block_draft.as_ref().map(|d| (d.id.clone(), d.title.text.clone(), d.body.text.clone())) else { return };
                if body.trim().is_empty() {
                    self.error("There is no text to send yet.");
                    return;
                }
                (format!("the design block \"{title}\" as it is in the editor"), id, format!("# {}\n\n{}\n", title.trim(), body.trim()))
            }
            Mode::Format | Mode::Suggest | Mode::Lore => {
                let Some(title) = self.open_document().map(|d| d.title.clone()) else { return };
                (format!("the design document \"{title}\""), title, self.assembled.text.clone())
            }
        };
        if text.trim().is_empty() {
            self.error("There is no text to send yet.");
            return;
        }
        let provider = self.settings.ai_provider;
        let ask = Ask { provider, model: self.settings.ai_models[provider.index()].clone(), mode, text, images: Vec::new() };
        self.ai_job = Some(AiJob { preview: TextEdit::new(ask.preview()), ask, stage: AiStage::Confirm, subject, result: TextEdit::new(""), target, span: None });
        self.prompt = Some(Prompt::Ai);
    }

    /// The text on screen the AI buttons act on, and what it is called in the confirmation:
    /// the open file, the notes of a task or the text of a block.
    /// `None` where there is no text to change (a read-only file, a picture, a list).
    pub fn ai_place(&self) -> Option<(TextPlace, String)> {
        match self.tab.kind() {
            None if self.tab == Tab::Files && self.asset.is_none() => {
                let doc = self.doc.as_ref().filter(|d| !self.locked(&d.rel))?;
                Some((TextPlace::Doc(doc.rel.clone()), doc.name.clone()))
            }
            None => None,
            Some(kind) => {
                let draft = self.draft(kind)?;
                let what = if kind == Kind::Task { "the notes of the task" } else if draft.id.starts_with(CATEGORY_PAGE) { "the page of the category" } else { "the design block" };
                Some((TextPlace::Record(kind, draft.id.clone()), format!("{what} \"{}\"", draft.title.text.trim())))
            }
        }
    }

    /// The editor of `place`, while that text is still the one open.
    fn place_edit(&mut self, place: &TextPlace) -> Option<&mut TextEdit> {
        match place {
            TextPlace::Doc(rel) => self.doc.as_mut().filter(|d| &d.rel == rel).map(|d| &mut d.edit),
            TextPlace::Record(kind, id) => self.draft_slot(*kind).as_mut().filter(|d| &d.id == id).map(|d| &mut d.body),
        }
    }

    /// The AI buttons of a text editor: opens the confirmation of a request about the
    /// selection, or about the whole text when nothing is selected. Nothing is sent before
    /// [`State::ai_send`]. `None` is Translate, into the language the text is not in.
    pub fn ask_ai_edit(&mut self, op: Option<ai::Edit>) {
        if self.prompt.is_some() {
            return;
        }
        let Some((place, name)) = self.ai_place() else { return };
        let Some(edit) = self.place_edit(&place) else { return };
        let (from, to) = (edit.anchor.min(edit.focus), edit.anchor.max(edit.focus));
        let (span, part) = match edit.text.get(from..to).filter(|t| !t.trim().is_empty()) {
            Some(_) => (from..to, "the selected text of"),
            None => (0..edit.text.len(), "the whole text of"),
        };
        let text = edit.text[span.clone()].to_string();
        if text.trim().is_empty() {
            return self.error("There is no text to send yet.");
        }
        if text.len() as u64 > ai::MAX_CONTEXT_BYTES {
            return self.error(format!("That is more than {} KB of text. Select a part of it first.", ai::MAX_CONTEXT_BYTES / 1024));
        }
        let subject = format!("{part} {name}");
        let op = op.unwrap_or_else(|| ai::Edit::translation(&text));
        let provider = self.settings.ai_provider;
        let ask = Ask { provider, model: self.settings.ai_models[provider.index()].clone(), mode: Mode::Edit(op), text, images: Vec::new() };
        self.ai_job = Some(AiJob { preview: TextEdit::new(ask.preview()), ask, stage: AiStage::Confirm, subject, result: TextEdit::new(""), target: String::new(), span: Some((place, span)) });
        self.prompt = Some(Prompt::Ai);
    }

    /// AI translate and the AI dev log, before Send: picks the language. The text to send stays the same.
    pub fn ai_language(&mut self, into: ai::Edit) {
        if let Some(job) = self.ai_job.as_mut().filter(|j| j.stage == AiStage::Confirm && matches!(j.ask.mode, Mode::Edit(ai::Edit::Russian | ai::Edit::English) | Mode::Devlog(_))) {
            job.ask.mode = if matches!(job.ask.mode, Mode::Devlog(_)) { Mode::Devlog(into) } else { Mode::Edit(into) };
            job.preview = TextEdit::new(job.ask.preview());
        }
    }

    // ── Writing to Unity and Blender: always asked first ────────────────────────────────────

    /// The folder of the Unity project that assets are copied into, relative to the root.
    pub fn unity_import_dir(&self) -> Option<PathBuf> {
        self.unity.as_ref().map(|u| u.dir.join("Assets").join(crate::unity::IMPORT_DIR))
    }

    /// Whether the open asset can be copied into the Unity project: there is one, and the
    /// file is not inside its `Assets` already.
    pub fn can_send_to_unity(&self) -> bool {
        match (&self.unity, &self.asset) {
            (Some(u), Some(a)) => !a.rel.starts_with(u.dir.join("Assets")),
            _ => false,
        }
    }

    /// Asks before copying the open asset into the Unity project.
    pub fn ask_to_unity(&mut self) {
        if self.prompt.is_none() && self.can_send_to_unity() {
            self.prompt = self.asset.as_ref().map(|a| Prompt::ToUnity(a.rel.clone()));
        }
    }

    /// Unity prompt: copies the file into `Assets/CedarHub`. Nothing is replaced, and the
    /// source stays where it is. Unity imports the copy the next time its window is active.
    pub fn to_unity_confirm(&mut self) {
        let (Some(Prompt::ToUnity(rel)), Some(root), Some(dir)) = (self.prompt.take(), self.root.clone(), self.unity_import_dir()) else { return };
        match root.file_path(&rel).and_then(|src| root.import(&src, &dir)) {
            Ok(copy) => {
                self.rebuild_rows();
                self.scan_files();
                self.notice = Some(Notice::Info(format!("Copied to {}. Unity imports it when its window is active.", copy.display())));
            }
            Err(e) => self.error(e),
        }
    }

    /// Whether the open model can be imported into a running Blender.
    pub fn can_send_to_blender(&self) -> bool {
        self.asset.as_ref().is_some_and(|a| crate::blender::import_script(Path::new(&a.name)).is_some())
    }

    /// Asks before importing the open model into the running Blender.
    pub fn ask_to_blender(&mut self) {
        if self.prompt.is_none() && self.can_send_to_blender() && self.to_blender_busy.is_none() {
            self.prompt = self.asset.as_ref().map(|a| Prompt::ToBlender(a.rel.clone()));
        }
    }

    /// Blender prompt: imports the file into the scene open in Blender, through its MCP server.
    pub fn to_blender_confirm(&mut self) {
        let (Some(Prompt::ToBlender(rel)), Some(root)) = (self.prompt.take(), self.root.clone()) else { return };
        let src = match root.file_path(&rel) {
            Ok(src) => src,
            Err(e) => return self.error(e),
        };
        self.notice = None;
        self.to_blender_busy = Some(rel);
        let runner = self.to_blender_runner;
        self.to_blender_reply.request((self.settings.blender_mcp.clone(), src), move |(command, src)| runner(&command, &src));
    }

    // ── The Unity editor, through its MCP relay: every run is confirmed ─────────────────────

    /// The Unity project folder of the open root, as a full path.
    pub fn unity_project_path(&self) -> Option<PathBuf> {
        let root = self.root.as_ref()?;
        let (dir, _) = crate::unity::locate(root)?;
        Some(root.path().join(dir))
    }

    /// Opens the Unity editor dialog. Nothing is started before [`State::unity_connect`].
    pub fn open_unity_editor(&mut self) {
        if self.prompt.is_some() || self.game_dirs.is_empty() {
            return;
        }
        self.unity_editor = Some(UnityEditor { stage: UnityStage::Idle, tools: Vec::new(), picked: None, arguments: TextEdit::new("{}"), error: None, result: TextEdit::new("") });
        self.prompt = Some(Prompt::UnityEditor);
    }

    /// Starts the relay and asks the running editor for its tools. Nothing in Unity changes.
    pub fn unity_connect(&mut self) {
        let Some(project) = self.unity_project_path() else { return };
        let Some(job) = self.unity_editor.as_mut().filter(|j| !matches!(j.stage, UnityStage::Listing | UnityStage::Running)) else { return };
        job.stage = UnityStage::Listing;
        job.error = None;
        let lister = self.unity_lister;
        self.unity_tools_reply.request((self.settings.unity_mcp.clone(), project), move |(command, project)| lister(&command, &project));
    }

    /// Picks a tool and fills the arguments field from its schema.
    pub fn unity_pick(&mut self, at: usize) {
        let Some(job) = self.unity_editor.as_mut().filter(|j| matches!(j.stage, UnityStage::Ready | UnityStage::Done | UnityStage::Failed(_))) else { return };
        let Some(tool) = job.tools.get(at) else { return };
        job.arguments = TextEdit::new(crate::unity::arguments_template(&tool.schema));
        job.picked = Some(at);
        job.error = None;
        job.stage = UnityStage::Ready;
    }

    /// Run: checks the arguments and shows what would run. Nothing runs yet.
    pub fn unity_ask_run(&mut self) {
        let Some(job) = self.unity_editor.as_mut().filter(|j| j.stage == UnityStage::Ready && j.picked.is_some()) else { return };
        match crate::unity::parse_arguments(&job.arguments.text) {
            Ok(_) => {
                job.error = None;
                job.stage = UnityStage::Confirm;
            }
            Err(e) => job.error = Some(e),
        }
    }

    /// Back from the confirmation, the answer or an error to the tool list.
    pub fn unity_back(&mut self) {
        if let Some(job) = self.unity_editor.as_mut().filter(|j| matches!(j.stage, UnityStage::Confirm | UnityStage::Done | UnityStage::Failed(_))) {
            job.stage = if job.tools.is_empty() { UnityStage::Idle } else { UnityStage::Ready };
        }
    }

    /// "Run in Unity": runs the confirmed tool in the editor.
    pub fn unity_run(&mut self) {
        let Some(project) = self.unity_project_path() else { return };
        let Some(job) = self.unity_editor.as_mut().filter(|j| j.stage == UnityStage::Confirm) else { return };
        let Some(tool) = job.picked.and_then(|at| job.tools.get(at)).map(|t| t.name.clone()) else { return };
        let arguments = match crate::unity::parse_arguments(&job.arguments.text) {
            Ok(arguments) => arguments,
            Err(e) => {
                job.error = Some(e);
                job.stage = UnityStage::Ready;
                return;
            }
        };
        job.stage = UnityStage::Running;
        let caller = self.unity_caller;
        self.unity_call_reply.request((self.settings.unity_mcp.clone(), project, tool, arguments), move |(command, project, tool, arguments)| caller(&command, &project, &tool, &arguments));
    }

    // ── Media generation: a picture or a sound from a prompt ────────────────────────────────

    /// Opens the generation form in the Generate tab. Nothing is sent before
    /// [`State::gen_send`]. What was typed stays when the kind changes.
    pub fn ask_generate(&mut self, what: crate::generate::What) {
        if self.root.is_none() {
            return self.error("Choose a project folder first.");
        }
        // The form takes the place of a file shown in Generate.
        if self.media_view && self.tab == Tab::Generate {
            self.close_asset();
        }
        match &self.gen_job {
            Some(job) if job.what == what => return,
            Some(job) if matches!(job.stage, GenStage::Waiting | GenStage::Done) => return self.error("Finish or discard the generation on screen first."),
            _ => {}
        }
        // A picture starts where the last one was asked for.
        let via = crate::generate::Via::from_id(&self.settings.image_via).unwrap_or_default();
        let mut leonardo = crate::leonardo::Options { model: crate::leonardo::model_index(&self.settings.leonardo_model).unwrap_or(0), ..Default::default() };
        // A picture starts in the game's style, when one is picked.
        let style = self.game_style().filter(|_| what == crate::generate::What::Image).cloned();
        if let Some(style) = &style {
            style.apply(&mut leonardo);
        }
        let via = if style.is_some() { crate::generate::Via::Leonardo } else { via };
        let style_text = style.map(|s| s.text).unwrap_or_default();
        let prompt = self.gen_job.take().map_or_else(|| TextEdit::new(""), |job| job.prompt);
        self.gen_job = Some(GenJob {
            what, prompt, size: 0, seconds: 0, instrumental: true, via, leonardo,
            width: TextEdit::new(""), height: TextEdit::new(""),
            style_text: TextEdit::new(style_text), style_name: TextEdit::new(""),
            brief: TextEdit::new(""), shot: 0, refs: Vec::new(),
            cards_off: Vec::new(), cards_asked: Vec::new(), cards_written: Vec::new(), cast_text: String::new(), record: Default::default(), parent: None, stem: None,
            stage: GenStage::Edit, results: Vec::new(), shown: 0,
        });
    }

    /// Generation form: Cancel while waiting and Discard after the result return to the
    /// form with the prompt kept (a reply on its way never lands, and what came back and was
    /// not saved is dropped); Close on the form itself puts it away.
    pub fn gen_cancel(&mut self) {
        self.gen_reply.cancel();
        match self.gen_job.as_mut() {
            Some(job) if matches!(job.stage, GenStage::Waiting | GenStage::Done) => {
                job.results.clear();
                job.shown = 0;
                job.stage = GenStage::Edit;
            }
            _ => self.gen_job = None,
        }
    }

    /// Picture form: opens the picker of the project's pictures for its references.
    pub fn gen_pick_refs(&mut self) {
        if self.prompt.is_some() || self.gen_job.is_none() {
            return;
        }
        self.list_pictures();
        self.picture_use = PictureUse::Reference;
        self.prompt = Some(Prompt::Picture);
    }

    /// The picture picker, for references: takes the project picture `rel`, or drops it when
    /// it is taken already.
    fn gen_toggle_ref(&mut self, rel: &Path) {
        if let Some(at) = self.gen_job.as_ref().and_then(|j| j.refs.iter().position(|r| r.rel.as_deref() == Some(rel))) {
            return self.gen_drop_ref(at);
        }
        match self.root.as_ref().map(|root| root.file_path(rel)) {
            Some(Ok(path)) => self.gen_ref_path(&path),
            Some(Err(e)) => self.error(e),
            None => {}
        }
    }

    /// Picture form: shows the file dialog for reference pictures from anywhere on this
    /// computer.
    pub fn gen_ask_ref(&mut self, tx: &mut Tx) {
        if self.gen_job.is_none() {
            return;
        }
        let options = FileDialogOptions { title: "Add reference pictures".into(), ..Default::default() };
        tx.open_files(options, |s: &mut State, result, _| match result {
            Ok(Some(paths)) => paths.iter().for_each(|path| s.gen_ref_path(path)),
            Ok(None) => {}
            Err(e) => s.error(format!("Cannot show the file dialog: {e}")),
        });
    }

    /// Picture form: takes the picture at `path` as a reference. The file is only read, into
    /// memory, and made smaller there when it is too large to be sent. It leaves the Mac with
    /// a prompt request the user confirms, and to Leonardo on Send.
    pub fn gen_ref_path(&mut self, path: &Path) {
        use crate::leonardo::MAX_REFS;
        let Some(job) = self.gen_job.as_ref().filter(|j| j.what == crate::generate::What::Image && matches!(j.stage, GenStage::Edit | GenStage::Failed(_))) else { return };
        if job.refs.len() >= MAX_REFS {
            return self.error(format!("At most {MAX_REFS} reference pictures go with one request."));
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let read = std::fs::metadata(path).map_err(|e| format!("Cannot read {name}: {e}")).and_then(|meta| {
            if !meta.is_file() {
                return Err(format!("{name} is not a file."));
            }
            if meta.len() > MAX_IMAGE_BYTES {
                return Err(format!("{name} is {}; a reference picture can be up to {}.", crate::stats::size(meta.len()), crate::stats::size(MAX_IMAGE_BYTES)));
            }
            std::fs::read(path).map_err(|e| format!("Cannot read {name}: {e}"))
        });
        let picture = read.and_then(|bytes| {
            let bytes = if bytes.len() as u64 > ai::MAX_PICTURE_BYTES { ai::smaller(&bytes).map_err(|e| format!("{name}: {e}"))? } else { bytes };
            let picture = ai::Picture::new(&bytes).ok_or_else(|| format!("{name} is not a PNG, JPEG, WebP or GIF picture."))?;
            Ok((picture, bytes))
        });
        match picture {
            Ok((picture, bytes)) => {
                let rel = self.root.as_ref().and_then(|root| root.rel_of(path));
                let size = bytes.len() as u64;
                let thumb = self.images.load_scaled(bytes, THUMB, 2.0);
                self.gen_set(|job| job.refs.push(GenRef { name, rel, thumb, picture, bytes: size }));
            }
            Err(e) => self.error(e),
        }
    }

    // ── What a picture takes from the project ───────────────────────────────────────────────

    /// Opens the picker of what the picture form takes from the project.
    pub fn ask_sources(&mut self) {
        if self.prompt.is_some() || self.gen_job.is_none() {
            return;
        }
        self.refresh_links();
        self.source_query = TextEdit::new("");
        self.prompt = Some(Prompt::Sources);
    }

    /// The name of a source and what it is; `None` when it is gone.
    pub fn source_name(&self, source: &Source) -> Option<(String, &'static str)> {
        use crate::find::Ref;
        Some(match source {
            Source::Game => ("About the game".to_string(), "overview"),
            Source::Item(Ref::File(rel)) => (workspace::slashed(rel), "file"),
            Source::Item(Ref::Document(id)) => (self.documents.iter().find(|d| d.id == *id)?.title.clone(), "design document"),
            Source::Item(Ref::Record(Kind::Task, id)) => (self.tasks.iter().find(|t| t.id == *id)?.title.clone(), "task"),
            Source::Item(Ref::Record(_, id)) => (self.blocks.iter().find(|b| b.id == *id)?.title.clone(), "design block"),
        })
    }

    /// Everything of the project that has a text and whose name holds the typed words.
    pub fn source_choices(&self) -> Vec<Source> {
        use crate::find::Ref;
        let mut all: Vec<Source> = Vec::new();
        if self.root.as_ref().is_some_and(|root| !crate::game::load(root).is_empty()) {
            all.push(Source::Game);
        }
        let mut blocks: Vec<&Block> = self.blocks.iter().filter(|b| !b.body_md.trim().is_empty()).collect();
        blocks.sort_by_key(|b| (self.category_rank(&b.category), b.title.to_lowercase()));
        all.extend(blocks.iter().map(|b| Source::Item(Ref::Record(Kind::Block, b.id.clone()))));
        all.extend(self.documents.iter().filter(|d| d.sections > 0).map(|d| Source::Item(Ref::Document(d.id.clone()))));
        all.extend(self.tasks.iter().filter(|t| t.status != "done" && !t.notes_md.trim().is_empty()).map(|t| Source::Item(Ref::Record(Kind::Task, t.id.clone()))));
        all.extend(self.project.texts.iter().filter(|(_, text)| !text.trim().is_empty()).map(|(rel, _)| Source::Item(Ref::File(rel.clone()))));
        let words = crate::find::words(&self.source_query.text);
        all.retain(|source| words.is_empty() || self.source_name(source).is_some_and(|(name, kind)| {
            let category = match source {
                Source::Item(Ref::Record(Kind::Block, id)) => self.blocks.iter().find(|b| b.id == *id).map(|b| b.category.as_str()).unwrap_or_default(),
                _ => "",
            };
            crate::find::in_title(&words, &format!("{name} {kind} {category}"))
        }));
        all
    }

    /// What a source says now, at most [`SOURCE_CHARS`] of it. Only reads.
    fn source_text(&self, source: &Source) -> Option<String> {
        use crate::find::Ref;
        let root = self.root.as_ref()?;
        let text = match source {
            Source::Game => crate::game::load(root).text(),
            Source::Item(Ref::File(rel)) => root.read_text(rel).ok()?,
            Source::Item(Ref::Document(id)) => {
                let list = self.store.as_ref()?.sections(id).ok()?;
                list.iter().map(|s| format!("{}\n{}\n", s.title, s.body_md.trim())).collect::<Vec<_>>().join("\n")
            }
            Source::Item(Ref::Record(Kind::Task, id)) => self.tasks.iter().find(|t| t.id == *id)?.notes_md.clone(),
            Source::Item(Ref::Record(_, id)) => self.blocks.iter().find(|b| b.id == *id)?.body_md.clone(),
        };
        Some(text.trim().chars().take(SOURCE_CHARS).collect()).filter(|t: &String| !t.is_empty())
    }

    pub fn toggle_source(&mut self, source: &Source) {
        match self.gen_sources.iter().position(|s| s == source) {
            Some(at) => { self.gen_sources.remove(at); }
            None => self.gen_sources.push(source.clone()),
        }
    }

    /// The picked sources that are not cards: a card goes its own way ([`State::gen_cast`]).
    fn plain_sources(&self) -> Vec<(String, &'static str, String)> {
        use crate::find::Ref;
        self.gen_sources.iter()
            .filter(|s| !matches!(s, Source::Item(Ref::Record(Kind::Block, id)) if self.cards.iter().any(|c| c.id == *id)))
            .filter_map(|s| self.source_name(s).zip(self.source_text(s)).map(|((name, kind), text)| (name, kind, text)))
            .collect()
    }

    /// Picture form: puts what the picked sources say into the prompt as it is, shortened,
    /// without AI. An undoable edit. Cards are left out: they go after the prompt on Send.
    pub fn put_sources(&mut self) {
        let lines: Vec<String> = self.plain_sources().iter().map(|(name, _, text)| format!("{name}: {}", crate::cards::description(text))).collect();
        if lines.is_empty() {
            return self.error("The picked parts of the project have no text to put in (cards go after the prompt on Send by themselves).");
        }
        self.gen_set(|job| job.prompt.undo_group(|e| {
            let start = e.text.trim_end().len();
            e.set_selection(start, e.text.len());
            e.insert(&format!("{}{}", if start == 0 { "" } else { "\n" }, lines.join("\n")));
        }));
    }

    /// From a block or a design document: opens the picture form with that text picked as
    /// what the picture is made from. Nothing is sent.
    pub fn picture_from(&mut self, source: Source) {
        if self.gen_job.as_ref().is_some_and(|job| matches!(job.stage, GenStage::Waiting | GenStage::Done)) {
            return self.error("Finish or discard the generation on screen first.");
        }
        self.set_tab(Tab::Generate);
        self.ask_generate(crate::generate::What::Image);
        self.gen_sources = vec![source];
    }

    /// Leonardo: switches between the listed sizes and a size of the user's own, which starts
    /// from the listed one.
    pub fn gen_custom_size(&mut self) {
        self.gen_set(|job| {
            if job.leonardo.custom.take().is_none() && !job.leonardo.model().fixed_sizes() {
                let (w, h) = job.leonardo.dimensions();
                job.leonardo.custom = Some((w, h));
                if job.width.text.trim().is_empty() || job.height.text.trim().is_empty() {
                    job.width = TextEdit::new(w.to_string());
                    job.height = TextEdit::new(h.to_string());
                }
            }
        });
    }

    /// Picture form: the cards its brief or prompt names or that are picked as sources, each
    /// with whether it is switched on.
    pub fn gen_cast(&self) -> Vec<(&crate::cards::Card, bool)> {
        let Some(job) = self.gen_job.as_ref().filter(|j| j.what == crate::generate::What::Image) else { return Vec::new() };
        let text = format!("{}\n{}", job.brief.text, job.prompt.text);
        let picked = |card: &crate::cards::Card| self.gen_sources.contains(&Source::Item(crate::find::Ref::Record(Kind::Block, card.id.clone())));
        self.cards.iter().filter(|card| card.named_in(&text) || picked(card)).map(|card| (card, !job.cards_off.contains(&card.id))).collect()
    }

    /// Picture form: switches a named card off or on again for this form.
    pub fn gen_toggle_card(&mut self, id: &str) {
        self.gen_set(|job| match job.cards_off.iter().position(|x| x == id) {
            Some(i) => { job.cards_off.remove(i); }
            None => job.cards_off.push(id.to_string()),
        });
    }

    /// Blocks: makes a new card (a block of the category "Character" with the card's
    /// headings) and opens it.
    pub fn new_card(&mut self) {
        if self.block_draft.as_ref().is_some_and(|d| d.dirty()) {
            return self.error("Save or discard the open block first.");
        }
        let mut title = "New character".to_string();
        let mut n = 2;
        while self.blocks.iter().any(|b| b.title.eq_ignore_ascii_case(&title)) {
            title = format!("New character {n}");
            n += 1;
        }
        let Some(id) = self.create_record(Kind::Block, &title) else { return };
        let Some(mut block) = self.blocks.iter().find(|b| b.id == id).cloned() else { return };
        block.category = crate::cards::CATEGORIES[0].to_string();
        block.body_md = crate::cards::TEMPLATE.to_string();
        if self.db(|store| store.save_block(&block)).is_some() {
            self.reload_records();
            self.open_record(Kind::Block, &id);
        }
    }

    /// Prompt writer: drops a reference picture from the form.
    pub fn gen_drop_ref(&mut self, index: usize) {
        self.gen_set(|job| if index < job.refs.len() {
            job.refs.remove(index);
        });
    }

    /// Prompt writer: opens the confirmation of an AI request that writes a prompt for the
    /// picked picture model from the brief and the reference pictures. Nothing is sent before
    /// [`State::ai_send`], and the reply only fills the prompt field after a review.
    pub fn ask_prompt(&mut self) {
        if self.prompt.is_some() {
            return;
        }
        let Some(job) = self.gen_job.as_ref().filter(|j| j.what == crate::generate::What::Image && matches!(j.stage, GenStage::Edit | GenStage::Failed(_))) else { return };
        let brief = job.brief.text.trim().to_string();
        // The cards the brief names, or that are picked, tell the writer who is meant; the other
        // picked sources go as material.
        let cast: Vec<&crate::cards::Card> = self.gen_cast().into_iter().filter(|(_, on)| *on).map(|(card, _)| card).collect();
        let sources = self.plain_sources();
        if brief.is_empty() && job.refs.is_empty() && sources.is_empty() && cast.iter().all(|c| c.text.is_empty()) {
            return self.error("Write a few words on what you want, pick something from the project, or add a reference picture, first.");
        }
        let (mut material, mut cut) = (String::new(), false);
        for (name, kind, text) in &sources {
            let room = SOURCES_CHARS.saturating_sub(material.chars().count());
            cut |= text.chars().count() > room || text.chars().count() >= SOURCE_CHARS;
            if room > 0 {
                material.push_str(&format!("### {name} ({kind})\n{}\n\n", text.chars().take(room).collect::<String>()));
            }
        }
        if !material.is_empty() {
            material = format!("From the game's own notes (material: take from it what can be seen in this picture and keep to what it says; leave out rules, numbers and plans{}):\n{material}", if cut { "; long texts are cut short" } else { "" });
        }
        let request = job.request(&self.settings.blender_mcp);
        let target = crate::generate::prompt_target(&request);
        let provider = self.settings.ai_provider;
        // A request takes fewer pictures than Leonardo does.
        let shown = &job.refs[..job.refs.len().min(ai::MAX_PICTURES)];
        let names = shown.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ");
        // The claude command reads text only, so the pictures stay here and the dialog says so.
        let sent = provider != Provider::ClaudeCode;
        let (pictures, mut subject) = match (shown.len(), sent) {
            (0, _) => ("none".to_string(), "the brief for a picture prompt".to_string()),
            (n, true) => (format!("{n} attached ({names})"), format!("the brief and {n} reference picture(s) ({names})")),
            (n, false) => (format!("{n} picked but not attached"), format!("the brief only; the {n} reference picture(s) are not sent, because the claude command takes no pictures")),
        };
        if !sources.is_empty() {
            subject.push_str(&format!(", with {} text(s) of the project ({})", sources.len(), sources.iter().map(|(name, ..)| name.as_str()).collect::<Vec<_>>().join(", ")));
        }
        let asked: Vec<String> = cast.iter().filter(|c| !c.text.is_empty()).map(|c| c.id.clone()).collect();
        let text = format!(
            "Target model: {}\nHow it reads prompts: {}\nWhat to avoid goes inside the prompt: there is no separate negative prompt\nSettings picked: {}\nKind of picture: {}\nReference pictures: {pictures}\n{}{}\n{material}Brief:\n{}\n",
            target.name, target.how,
            target.settings,
            crate::generate::SHOTS[job.shot.min(crate::generate::SHOTS.len() - 1)].2,
            style_line(&job.style_text.text),
            crate::cards::writer_lines(&cast),
            match (brief.is_empty(), sources.is_empty() && cast.is_empty()) {
                (false, _) => brief.as_str(),
                (true, true) => "(none; work from the reference pictures)",
                (true, false) => "(none; choose one strong picture that shows what the notes and descriptions above are about)",
            },
        );
        let images = if sent { shown.iter().map(|r| r.picture.clone()).collect() } else { Vec::new() };
        if let Some(job) = self.gen_job.as_mut() {
            job.cards_asked = asked;
        }
        let ask = Ask { provider, model: self.settings.ai_models[provider.index()].clone(), mode: Mode::Prompt, text, images };
        self.ai_job = Some(AiJob { preview: TextEdit::new(ask.preview()), ask, stage: AiStage::Confirm, subject, result: TextEdit::new(""), target: String::new(), span: None });
        self.prompt = Some(Prompt::Ai);
    }

    /// Generation dialog: picks where a picture comes from. What was typed is kept.
    pub fn gen_via(&mut self, via: crate::generate::Via) {
        self.gen_set(|job| {
            if job.what == crate::generate::What::Image {
                job.via = via;
            }
        });
    }

    /// Generation dialog, after the result: shows another of the pictures that came back.
    pub fn gen_show(&mut self, index: usize) {
        if let Some(job) = self.gen_job.as_mut().filter(|j| j.stage == GenStage::Done && index < j.results.len()) {
            job.shown = index;
        }
    }

    /// Generation dialog, before Send: changes what is asked for. The prompt stays.
    pub fn gen_set(&mut self, change: impl FnOnce(&mut GenJob)) {
        if let Some(job) = self.gen_job.as_mut().filter(|j| matches!(j.stage, GenStage::Edit | GenStage::Failed(_))) {
            change(job);
            job.leonardo.fit();
            job.stage = GenStage::Edit;
        }
    }

    /// Generation dialog: the user pressed Send, so the prompt goes out, off the UI thread.
    pub fn gen_send(&mut self) {
        let Some(job) = self.gen_job.as_mut().filter(|j| matches!(j.stage, GenStage::Edit | GenStage::Failed(_))) else { return };
        if job.prompt.text.trim().is_empty() {
            job.stage = GenStage::Failed("Write what to generate first.".to_string());
            return;
        }
        // Cards the texts name: their descriptions go after the prompt (unless a written prompt
        // has them already) and their pictures go to Leonardo as references.
        let cast: Vec<crate::cards::Card> = self.gen_cast().into_iter().filter(|(_, on)| *on).map(|(card, _)| card.clone()).collect();
        let Some(job) = self.gen_job.as_mut() else { return };
        job.cast_text = cast.iter().filter(|c| !job.cards_written.contains(&c.id)).map(|c| c.line()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
        job.stage = GenStage::Waiting;
        let runner = self.gen_runner;
        let mut request = job.request(&self.settings.blender_mcp);
        if request.via == crate::generate::Via::Leonardo {
            let (refs, _) = card_refs(self.root.as_ref(), &cast, &request.leonardo);
            request.leonardo.refs.extend(refs);
        }
        let Some(job) = self.gen_job.as_mut() else { return };
        job.record = (request.prompt.clone(), request.summary());
        let picked = (job.what == crate::generate::What::Image).then_some((job.via, job.leonardo.model));
        self.gen_reply.request((request, self.keys.clone()), move |(request, keys)| runner(&request, &keys));
        if let Some((via, model)) = picked {
            let via = if via == Default::default() { String::new() } else { via.id().to_string() };
            let model = if model == 0 { String::new() } else { crate::leonardo::MODELS[model].id.to_string() };
            if (via.as_str(), model.as_str()) != (self.settings.image_via.as_str(), self.settings.leonardo_model.as_str()) {
                self.settings.image_via = via;
                self.settings.leonardo_model = model;
                self.persist_settings();
            }
        }
    }

    /// Generation dialog: saves what came back as new files in `generated/` and opens the
    /// first one. With `all` unset only the picture on show is saved. Nothing is replaced.
    pub fn gen_keep(&mut self, all: bool, tx: &mut Tx) {
        let Some(root) = self.root.clone() else { return };
        let Some(form) = self.gen_job.as_mut().filter(|j| j.stage == GenStage::Done) else { return };
        // The form stays, with its prompt, for the next try.
        let (results, shown, what) = (std::mem::take(&mut form.results), form.shown, form.what);
        (form.stage, form.shown) = (GenStage::Edit, 0);
        let image = what == crate::generate::What::Image;
        let stem = crate::generate::file_stem(&form.prompt.text);
        let record = form.record.clone();
        let stem_of = form.stem.take();
        let parent = form.parent.as_deref().map(workspace::slashed).unwrap_or_default();
        let dir = self.gen_dir();
        let mut saved: Vec<PathBuf> = Vec::new();
        for (_, result) in results.iter().enumerate().filter(|(i, _)| all || *i == shown) {
            let extension = if image { crate::generate::image_extension(&result.bytes) } else { what.extension() };
            // A taken name becomes `name 2.ext`, so several pictures get numbers.
            match root.create_bytes(&dir, &format!("{stem}.{extension}"), &result.bytes) {
                Ok(rel) => saved.push(rel),
                Err(e) => {
                    self.error(e);
                    break;
                }
            }
        }
        // What each file was made from is kept with it, in the project database.
        if !record.0.is_empty() || !parent.is_empty() {
            for rel in &saved {
                self.db(|store| store.set_file_generation(rel, &record.0, &record.1, &parent));
            }
        }
        if let Some(first) = saved.first().cloned() {
            self.rebuild_rows();
            self.refresh_media();
            self.refresh_generated();
            if let Some(cell) = stem_of {
                return self.stem_saved(cell, &first);
            }
            self.open_media(&first, tx);
            self.notice = Some(Notice::Info(if saved.len() == 1 { format!("Saved {}", first.display()) } else { format!("Saved {} pictures in {}", saved.len(), workspace::slashed(&dir)) }));
        }
    }

    // ── Busy indicators ────────────────────────────────────────────────────────────────────

    fn busy_now(&self, kind: Busy) -> bool {
        match kind {
            Busy::Ai => self.ai_job.as_ref().is_some_and(|j| j.stage == AiStage::Waiting),
            Busy::Chat => self.chat_waiting,
            Busy::Generate => self.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Waiting),
            Busy::Models => self.models_state == ModelsState::Loading,
            Busy::Blender => self.blender_busy.is_some() || self.to_blender_busy.is_some(),
            Busy::Unity => self.unity_editor.as_ref().is_some_and(|u| matches!(u.stage, UnityStage::Listing | UnityStage::Running)),
            Busy::Previews => !self.preview_now.is_empty(),
            Busy::Update => matches!(self.update, UpdateState::Checking | UpdateState::Installing),
            Busy::Web => self.web.answer.is_pending(),
        }
    }

    /// Notes when work started or ended, and keeps a tick going while any is running so the
    /// indicator moves. Called from `poll` and by every action that starts work.
    pub(crate) fn busy_sync(&mut self) {
        let mut any = false;
        for (i, kind) in Busy::ALL.into_iter().enumerate() {
            let busy = self.busy_now(kind);
            any |= busy;
            match (busy, self.busy_since[i]) {
                (true, None) => self.busy_since[i] = Some(std::time::Instant::now()),
                (false, Some(_)) => self.busy_since[i] = None,
                _ => {}
            }
        }
        if any && !self.busy_tick.is_pending() {
            self.busy_tick.request((), |()| std::thread::sleep(std::time::Duration::from_millis(Busy::STEP_MS)));
        }
    }

    /// Seconds since `kind` started, while it runs.
    pub fn busy(&self, kind: Busy) -> Option<u64> {
        if !self.busy_now(kind) {
            return None;
        }
        let i = Busy::ALL.iter().position(|k| *k == kind)?;
        // No start noted yet: the action that began it is being drawn right now.
        Some(self.busy_since[i].map_or(0, |since| since.elapsed().as_secs()))
    }

    // ── The MCP server, as Settings manages it ─────────────────────────────────────────────

    /// Settings: the MCP server serves its tools, or none. The server reads the choice itself.
    pub fn toggle_mcp(&mut self) {
        self.settings.mcp = !self.settings.mcp;
        self.persist_settings();
    }

    /// Settings: proposals through MCP without the `--allow-proposals` flag.
    pub fn toggle_mcp_proposals(&mut self) {
        self.settings.mcp_proposals = !self.settings.mcp_proposals;
        self.persist_settings();
    }

    /// Settings: switches one MCP tool off or on again.
    pub fn toggle_mcp_tool(&mut self, name: &str) {
        let mut hidden = self.settings.mcp_hidden();
        match hidden.iter().position(|h| h == name) {
            Some(at) => drop(hidden.remove(at)),
            None => hidden.push(name.to_string()),
        }
        hidden.sort();
        self.settings.mcp_off = hidden.join(",");
        self.persist_settings();
    }

    /// The program and arguments an MCP client starts the server with, for the open project.
    fn mcp_start(&self) -> Option<(String, String)> {
        let root = self.root.as_ref()?;
        let exe = std::env::current_exe().ok()?;
        Some((exe.to_string_lossy().into_owned(), root.path().to_string_lossy().into_owned()))
    }

    /// Settings: the command line that starts the MCP server for the open project.
    pub fn mcp_command(&self) -> Option<String> {
        let quoted = |s: &str| if s.contains([' ', '"', '\'']) { format!("\"{}\"", s.replace('"', "\\\"")) } else { s.to_string() };
        self.mcp_start().map(|(exe, folder)| format!("{} --mcp {}", quoted(&exe), quoted(&folder)))
    }

    /// Settings: the entry for an MCP client's configuration file.
    pub fn mcp_config(&self) -> Option<String> {
        let (exe, folder) = self.mcp_start()?;
        serde_json::to_string_pretty(&serde_json::json!({ "mcpServers": { "cedarhub": { "command": exe, "args": ["--mcp", folder] } } })).ok()
    }

    /// Settings: checks, stores or removes a media provider key in the credential store, off
    /// the UI thread.
    fn media_key_request(&mut self, key: MediaKey, op: KeyOp) {
        let slot = &mut self.media_keys[key.index()];
        slot.state = KeyState::Checking;
        slot.reply.request((op, self.keys.clone()), move |(op, keys)| ai::service_key_op(key.service(), op, &keys));
    }

    pub fn save_media_key(&mut self, key: MediaKey) {
        let slot = &mut self.media_keys[key.index()];
        let secret = slot.edit.text.trim().to_string();
        slot.edit = TextEdit::new("").secure();
        if !secret.is_empty() {
            self.media_key_request(key, KeyOp::Save(secret));
        }
    }

    pub fn remove_media_key(&mut self, key: MediaKey) {
        self.media_keys[key.index()].edit = TextEdit::new("").secure();
        self.media_key_request(key, KeyOp::Remove);
    }

    /// AI generate, before Send: picks what to generate. The text to send stays the same.
    pub fn ai_pick(&mut self, what: ai::Gen) {
        if let Some(job) = self.ai_job.as_mut().filter(|j| j.stage == AiStage::Confirm && matches!(j.ask.mode, Mode::Generate(_))) {
            job.ask.mode = Mode::Generate(what);
        }
    }

    /// AI prompt: the user confirmed, so the request goes out, off the UI thread.
    pub fn ai_send(&mut self) {
        let Some(job) = self.ai_job.as_mut().filter(|j| matches!(j.stage, AiStage::Confirm | AiStage::Failed(_))) else { return };
        job.stage = AiStage::Waiting;
        let runner = self.ai_runner;
        self.ai_reply.request((job.ask.clone(), self.keys.clone()), move |(ask, keys)| runner(&ask, &keys));
    }

    /// AI prompt: keeps the reviewed reply. Questions go into the open review as one undoable
    /// edit, written on Save. A formatted document or suggestions become a new file next to the
    /// exported document. Design blocks are never changed.
    pub fn ai_keep(&mut self) {
        if self.prompt != Some(Prompt::Ai) {
            return;
        }
        // A task reply with no task lines stays in the dialog as a failure, so it can be asked again.
        if let Some(job) = self.ai_job.as_mut().filter(|j| j.stage == AiStage::Done && matches!(j.ask.mode, Mode::Tasks | Mode::Duck) && ai::parse_tasks(&j.result.text).is_empty()) {
            job.stage = AiStage::Failed("The reply holds no task lines (`- Title :: note`). Nothing was added.".to_string());
            return;
        }
        let Some(job) = self.ai_job.take().filter(|j| j.stage == AiStage::Done) else { return };
        self.prompt = None;
        let by = format!("{}, {}", job.ask.provider.label(), job.ask.model_label());
        let reply = job.result.text.trim();
        if matches!(job.ask.mode, Mode::Tasks | Mode::Duck) {
            // Suggested tasks only wait in the Inbox: each becomes a task when it is applied there.
            let tasks = ai::parse_tasks(reply);
            let (source, note) = (format!("CedarHub AI ({by})"), format!("Suggested from {}.", job.subject));
            let mut added = 0;
            for (title, body) in &tasks {
                if self.db(|store| store.add_proposal(&source, crate::store::Action::NewTask, None, title, body, &note)).is_none() {
                    break;
                }
                added += 1;
            }
            self.reload_records();
            if added == tasks.len() {
                self.notice = Some(Notice::Info(format!("{added} task proposals wait in the Inbox")));
            }
            return;
        }
        if let Mode::Generate(what) = job.ask.mode {
            // Generated material only waits in the Inbox, as a proposal for a new block.
            let subject = job.subject.split(", with the context files").next().unwrap_or(&job.subject).to_string();
            let title = subject.split('"').nth(1).map(|t| format!("{}: {t}", what.label())).unwrap_or_else(|| what.label().to_string());
            let body = format!("> Generated by AI ({by}) from {subject}. Not part of the design until you edit and accept it.\n\n{reply}\n");
            let (source, note) = (format!("CedarHub AI ({by})"), format!("{} generated from {subject}.", what.label()));
            if self.db(|store| store.add_proposal(&source, crate::store::Action::NewBlock, None, &title, &body, &note)).is_some() {
                self.reload_records();
                self.notice = Some(Notice::Info("The generated text waits in the Inbox as a block proposal".to_string()));
            }
            return;
        }
        if job.ask.mode == Mode::Prompt {
            // The reply only fills the prompt field of the form, as an edit Undo takes back.
            // Nothing is generated before Send there.
            let prompt = ai::parse_prompt(reply);
            match self.gen_job.as_mut().filter(|j| j.what == crate::generate::What::Image && matches!(j.stage, GenStage::Edit | GenStage::Failed(_))) {
                Some(form) => {
                    let replace = |edit: &mut TextEdit, text: &str| edit.undo_group(|e| {
                        e.set_selection(0, e.text.len());
                        e.insert(text);
                    });
                    replace(&mut form.prompt, &prompt);
                    // The written prompt describes the cards it was told about already.
                    let asked = std::mem::take(&mut form.cards_asked);
                    form.cards_written.extend(asked);
                    form.stage = GenStage::Edit;
                    self.notice = Some(Notice::Info("The prompt is in the form. Nothing is generated before Send.".to_string()));
                }
                None => self.error("The picture form is no longer open."),
            }
            return;
        }
        if let Mode::Strings(into) = job.ask.mode {
            let lang = if into == ai::Edit::Russian { crate::texts::Lang::Ru } else { crate::texts::Lang::En };
            return self.take_translation(lang, &job.ask.text, reply);
        }
        if let (Mode::Edit(_), Some((place, span))) = (job.ask.mode, job.span.clone()) {
            // The proposal replaces what was sent, in the editor only: the text is stored on
            // Save, and Undo brings the old text back. Text that changed meanwhile is left.
            let (sent, reply) = (job.ask.text.clone(), reply.to_string());
            let failed = match self.place_edit(&place) {
                Some(edit) if edit.text.get(span.clone()) == Some(sent.as_str()) => {
                    // The reply stands as the sent text stood: with its line end or without.
                    let reply = if sent.ends_with('\n') { format!("{reply}\n") } else { reply };
                    edit.undo_group(|e| {
                        e.set_selection(span.start, span.end);
                        e.insert(&reply);
                        e.set_selection(span.start, span.start + reply.len());
                    });
                    None
                }
                Some(_) => Some("The text changed while the reply was on its way. Nothing was replaced."),
                None => Some("That text is no longer open. Nothing was replaced."),
            };
            if let Some(e) = failed {
                self.error(e);
            }
            return;
        }
        if matches!(job.ask.mode, Mode::Devlog(_)) {
            let text = format!("<!-- Written by AI ({by}) from commits. Check it before you publish it. -->\n\n{reply}\n");
            if let Some(rel) = self.write_devlog(&job.target, &text) {
                self.notice = Some(Notice::Info(format!("Saved to {}", workspace::slashed(&rel))));
            }
            return;
        }
        if job.ask.mode == Mode::Revise {
            // The proposal replaces the text in the editor, not in the database: the block
            // changes only when the user saves it, as a new version, and Undo brings the old
            // text back.
            match self.block_draft.as_mut().filter(|d| d.id == job.target) {
                Some(draft) => draft.body.undo_group(|e| {
                    e.set_selection(0, e.text.len());
                    e.insert(reply);
                    e.set_selection(0, 0);
                }),
                None => self.error("The block is no longer open."),
            }
            return;
        }
        let Some(root) = self.root.clone() else { return };
        let (kind, text) = match job.ask.mode {
            Mode::Format => ("AI format", format!("<!-- cedarhub:ai format, source-only; {by} -->\n\n{reply}\n")),
            Mode::Lore => ("AI lore check", format!("> An AI check for contradictions ({by}). It can miss some and name ones that are not: read the sections it names before you change a block.\n\n{reply}\n")),
            _ => ("AI ideas", format!("> AI suggestions ({by}). Not part of the design: move what you accept into a block yourself.\n\n{reply}\n")),
        };
        let exported = document::file_name(&job.target);
        let stem = exported.strip_suffix(".md").unwrap_or(&exported);
        let dir = Path::new(document::EXPORT_DIR);
        let made = if root.list(dir).is_err() { root.create_dir(Path::new(""), document::EXPORT_DIR).map(|_| ()) } else { Ok(()) };
        // Never over an existing file: a taken name gets a number.
        let created = made.and_then(|()| {
            let mut n = 1;
            loop {
                let name = if n == 1 { format!("{stem} ({kind}).md") } else { format!("{stem} ({kind} {n}).md") };
                match root.create_file(dir, &name) {
                    Err(_) if n < 99 && root.read_bytes(&dir.join(&name), u64::MAX).is_ok() => n += 1,
                    other => break other,
                }
            }
        });
        match created.and_then(|rel| root.write_text(&rel, &text).map(|()| rel)) {
            Ok(rel) => {
                self.rebuild_rows();
                self.notice = Some(Notice::Info(format!("Saved to {}", rel.display())));
            }
            Err(e) => self.error(e),
        }
    }
}
