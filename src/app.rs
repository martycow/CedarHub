//! Application state and actions. Views only read this state and call these actions.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use rune::{FileDialogOptions, FontSmoothing, TextEdit, Tx};

use crate::markdown::{self, Format};
use crate::settings::{H1_STEPS, H2_STEPS, Settings, Smoothing, TREE_WIDTH};
use crate::workspace::Root;

/// One visible line of the project tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub rel: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub open: bool,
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

    fn output(&self) -> String {
        if self.crlf { self.edit.text.replace('\n', "\r\n") } else { self.edit.text.clone() }
    }
}

/// Something the user asked for that would drop unsaved changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    Open(PathBuf),
    ChooseRoot,
    Close,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prompt {
    /// The document is dirty and `Intent` waits for Save, Discard or Cancel.
    Unsaved(Intent),
    /// The file changed on disk since it was loaded; Save waits for Overwrite, Reload or Cancel.
    Conflict,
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
    pub notice: Option<Notice>,
    pub prompt: Option<Prompt>,
    /// The settings dialog is open.
    pub settings_open: bool,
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
            notice: None,
            prompt: None,
            settings_open: false,
            scratch: TextEdit::new(""),
        };
        if let Some(path) = root.or_else(|| s.settings.last_root.clone()) {
            s.set_root(&path);
        }
        s
    }

    pub fn dirty(&self) -> bool {
        self.doc.as_ref().is_some_and(Doc::dirty)
    }

    fn error(&mut self, e: impl ToString) {
        self.notice = Some(Notice::Error(e.to_string()));
    }

    fn persist_settings(&mut self) {
        if let Some(path) = self.settings_path.clone()
            && let Err(e) = self.settings.save(&path)
        {
            self.error(format!("Cannot save settings to {}: {e}", path.display()));
        }
    }

    /// Opens `path` as the project root, closing the current document.
    pub fn set_root(&mut self, path: &Path) {
        match Root::open(path) {
            Ok(root) => {
                self.settings.last_root = Some(root.path().to_path_buf());
                self.root = Some(root);
                self.expanded.clear();
                self.doc = None;
                self.notice = None;
                self.rebuild_rows();
                self.persist_settings();
            }
            Err(e) => self.error(e),
        }
    }

    /// Re-reads the visible part of the tree from disk.
    pub fn rebuild_rows(&mut self) {
        self.rows.clear();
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
        for entry in entries {
            let open = entry.is_dir && self.expanded.contains(&entry.rel);
            self.rows.push(Row { rel: entry.rel.clone(), name: entry.name, depth, is_dir: entry.is_dir, open });
            if open {
                self.push_rows(root, &entry.rel, depth + 1, failed);
            }
        }
    }

    pub fn set_dir_open(&mut self, rel: &Path, open: bool) {
        if open {
            self.expanded.insert(rel.to_path_buf());
        } else {
            self.expanded.remove(rel);
        }
        self.rebuild_rows();
    }

    pub fn toggle_dir(&mut self, rel: &Path) {
        self.set_dir_open(rel, !self.expanded.contains(rel));
    }

    /// Runs `intent`, first asking what to do with unsaved changes when there are any.
    pub fn request(&mut self, intent: Intent, tx: &mut Tx) {
        if matches!(&intent, Intent::Open(rel) if self.doc.as_ref().is_some_and(|d| &d.rel == rel)) {
            return;
        }
        if self.dirty() {
            self.prompt = Some(Prompt::Unsaved(intent));
        } else {
            self.perform(intent, tx);
        }
    }

    fn perform(&mut self, intent: Intent, tx: &mut Tx) {
        match intent {
            Intent::Open(rel) => self.load(&rel),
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
            Intent::Close => tx.close_window(),
            Intent::Quit => tx.quit(),
        }
    }

    /// Loads `rel` into the editor, replacing the current document without asking.
    pub fn open(&mut self, rel: &Path) {
        self.load(rel);
    }

    fn load(&mut self, rel: &Path) {
        let Some(root) = &self.root else { return };
        match root.read_text(rel) {
            Ok(disk) => {
                let crlf = disk.contains("\r\n");
                let mut edit = TextEdit::new(disk.replace("\r\n", "\n"));
                // A new document starts with the caret at its top.
                (edit.anchor, edit.focus) = (0, 0);
                let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.doc = Some(Doc { rel: rel.to_path_buf(), name, baseline: edit.text.clone(), edit, disk, crlf });
                self.notice = None;
            }
            Err(e) => self.error(e),
        }
    }

    /// Explicit Save. Returns whether the document is now saved; asks first when the file
    /// changed on disk since it was loaded.
    pub fn save(&mut self) -> bool {
        let (Some(root), Some(doc)) = (&self.root, &self.doc) else { return false };
        if !doc.dirty() {
            return true;
        }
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
        if self.save() {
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

    /// Whether the open document takes Markdown formatting commands.
    pub fn can_format(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| markdown::is_markdown(&d.name))
    }

    /// Applies a toolbar command to the editor's selection as one edit. Like typing, it only
    /// changes the editor text; nothing is written until Save.
    pub fn format(&mut self, format: Format) {
        if !self.can_format() {
            return;
        }
        let Some(doc) = self.doc.as_mut() else { return };
        let (a, b) = doc.edit.range();
        let change = markdown::format(&doc.edit.text, a..b, format);
        // One history step, so a single Undo takes the whole command back.
        doc.edit.undo_group(|e| {
            e.set_selection(change.range.start, change.range.end);
            e.insert(&change.text);
            e.set_selection(change.select.start, change.select.end);
        });
    }

    /// How many steps the open document can undo and redo.
    pub fn history(&self) -> (usize, usize) {
        self.doc.as_ref().map_or((0, 0), |d| d.edit.history_len())
    }

    /// Takes back the last typing group or command in the editor. Like typing, it only changes
    /// the editor text; undoing back to the saved text makes the document clean again.
    pub fn undo(&mut self) {
        if let Some(doc) = self.doc.as_mut() {
            doc.edit.undo();
        }
    }

    pub fn redo(&mut self) {
        if let Some(doc) = self.doc.as_mut() {
            doc.edit.redo();
        }
    }
}
