//! What keeps the user's work from being lost: copies of the project database, and the text
//! that was typed and not saved yet. [`crate::backup`] and [`crate::drafts`] do the work.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rune::{Latest, Waker};

use crate::app::{Notice, Prompt, RECORD_KINDS, State, Tab};
use crate::backup::{self, Backup, Why};
use crate::drafts::{self, Place, Unsaved};
use crate::store::{self, Kind};

/// How often unsaved text is kept while there is some.
const KEEP: Duration = Duration::from_secs(2);
/// How often the database is looked at while CedarHub is in use, and how old the newest copy
/// has to be before a changed database gets another one.
const LOOK: Duration = Duration::from_secs(10 * 60);
const APART: u64 = 4 * 3600;

/// A copy of the database, with what it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    pub backup: Backup,
    /// When it was made, in local time.
    pub when: String,
    pub holds: Result<String, String>,
}

#[derive(Default)]
pub struct Safety {
    /// The copies of the open project, the newest first, as Settings last read them.
    pub copies: Vec<Copy>,
    /// What an earlier run left unsaved and the user has not decided about.
    pub found: Vec<Unsaved>,
    /// What stands in the file of unsaved texts now.
    kept: Vec<Unsaved>,
    looked: Option<Instant>,
    typed: Option<Instant>,
    done: Latest<Result<Backup, String>>,
    /// The user asked for the copy that is being made.
    asked: bool,
    /// The window is closing: nothing is kept any more.
    closing: bool,
}

impl Safety {
    pub fn set_waker(&mut self, waker: Waker) {
        self.done.set_waker(waker);
    }

    pub fn working(&self) -> bool {
        self.done.is_pending()
    }
}

impl State {
    fn backup_dir(&self) -> Option<PathBuf> {
        Some(backup::dir(&self.config_dir()?, self.root.as_ref()?))
    }

    fn drafts_path(&self) -> Option<PathBuf> {
        Some(drafts::path(&self.config_dir()?, self.root.as_ref()?))
    }

    /// Before the database of the project is opened: one of an older CedarHub is copied
    /// first. `Err` says why it could not be, and then the database must not be upgraded.
    pub(crate) fn backup_before_upgrade(&mut self) -> Result<(), String> {
        let (Some(root), Some(dir)) = (self.root.as_ref(), self.backup_dir()) else { return Ok(()) };
        if !backup::schema_of(root).is_some_and(|v| v < store::SCHEMA_VERSION) {
            return Ok(());
        }
        backup::make(root, &dir, Why::Upgrade, backup::now()).map(|_| ())
            .map_err(|e| format!("This project is from an older CedarHub and was not opened, because its database could not be copied before the upgrade. {e}"))
    }

    // ── Copies ─────────────────────────────────────────────────────────────────────────────

    fn start_backup(&mut self, why: Why) {
        let (Some(root), Some(dir)) = (self.root.clone(), self.backup_dir()) else { return };
        self.safety.done.request((), move |()| {
            let at = backup::now();
            let made = backup::make(&root, &dir, why, at);
            if made.is_ok() {
                backup::prune(&dir, at);
            }
            made
        });
    }

    /// "Back up now".
    pub fn backup_now(&mut self) {
        if self.store.is_none() {
            return self.error("This project has no database yet: it is made with the first task or block");
        }
        self.safety.asked = true;
        self.start_backup(Why::Manual);
    }

    /// The same at once, for the headless pictures.
    pub(crate) fn back_up_here(&mut self) {
        if let (Some(root), Some(dir)) = (self.root.clone(), self.backup_dir())
            && let Err(e) = backup::make(&root, &dir, Why::Manual, backup::now())
        {
            self.error(e);
        }
        self.load_copies();
    }

    /// Reads the copies for Settings.
    pub fn load_copies(&mut self) {
        let dir = self.backup_dir();
        self.safety.copies = dir.map(|dir| backup::list(&dir)).unwrap_or_default().into_iter().map(|backup| Copy {
            when: store::local_stamp(backup.at).unwrap_or_default(),
            holds: backup::holds(&backup),
            backup,
        }).collect();
    }

    /// The folder of the copies, as Settings names it.
    pub fn copies_place(&self) -> Option<PathBuf> {
        self.backup_dir()
    }

    pub fn ask_restore(&mut self, path: &Path) {
        if self.dirty() {
            return self.error("Save or revert what is open first: a restore closes it");
        }
        self.prompt = Some(Prompt::RestoreCopy(path.to_path_buf()));
    }

    /// Puts the copy the prompt names in the place of the database, and opens the project anew.
    pub fn restore_confirm(&mut self) {
        let Some(Prompt::RestoreCopy(path)) = self.prompt.take() else { return };
        let (Some(root), Some(dir)) = (self.root.clone(), self.backup_dir()) else { return };
        let Some(copy) = self.safety.copies.iter().find(|c| c.backup.path == path).cloned() else { return };
        self.settle();
        self.safety.done.cancel();
        // Closes the file before it is replaced.
        self.store = None;
        let done = backup::restore(&root, &dir, &copy.backup, backup::now());
        self.set_root(root.path());
        self.load_copies();
        match done {
            // What went wrong while the project opened stays in sight.
            Ok(()) if matches!(self.notice, Some(Notice::Error(_))) => {}
            Ok(()) => self.notice = Some(Notice::Info(format!("The project is as it was on {}. What was there before is kept as a copy too.", copy.when))),
            Err(e) => self.error(e),
        }
    }

    // ── Unsaved text ───────────────────────────────────────────────────────────────────────

    fn typed_now(&self) -> Vec<Unsaved> {
        let at = backup::now();
        let mut out = Vec::new();
        if let Some(doc) = self.doc.as_ref().filter(|d| d.dirty()) {
            out.push(Unsaved { place: Place::File, id: crate::workspace::slashed(&doc.rel), name: doc.name.clone(), texts: vec![doc.edit.text.clone()], saved: vec![doc.baseline().to_string()], at });
        }
        for kind in RECORD_KINDS {
            if let Some(d) = self.draft(kind).filter(|d| d.dirty()) {
                let place = if kind == Kind::Task { Place::Task } else { Place::Block };
                out.push(Unsaved { place, id: d.id.clone(), name: d.title.text.clone(), texts: d.texts(), saved: d.saved_texts(), at });
            }
        }
        if let Some(page) = self.game_page.as_ref().filter(|p| p.dirty()) {
            out.push(Unsaved { place: Place::Game, id: String::new(), name: "Project brief".to_string(), texts: page.fields.iter().map(|f| f.text.clone()).collect(), saved: page.saved.values.to_vec(), at });
        }
        out
    }

    /// Keeps the unsaved text now. What an earlier run left stays until it is decided about.
    pub fn keep_unsaved(&mut self) {
        let Some(path) = self.drafts_path() else { return };
        let mut now = self.typed_now();
        // The time alone is no change.
        for u in &mut now {
            if let Some(before) = self.safety.kept.iter().find(|k| k.place == u.place && k.id == u.id && k.texts == u.texts) {
                u.at = before.at;
            }
        }
        let waits: Vec<Unsaved> = self.safety.found.iter().filter(|f| !now.iter().any(|u| u.place == f.place && u.id == f.id && u.texts == f.texts)).cloned().collect();
        now.extend(waits);
        if now == self.safety.kept {
            return;
        }
        match drafts::save(&path, &now) {
            Ok(()) => self.safety.kept = now,
            Err(e) => self.error(format!("Unsaved text could not be kept in {}: {e}", path.display())),
        }
    }

    /// The window closes, and the user has answered about what is unsaved.
    pub fn let_go(&mut self) {
        self.drop_unsaved();
        self.safety.closing = true;
    }

    /// What is typed was saved or given up: only what waits from an earlier run stays.
    pub(crate) fn drop_unsaved(&mut self) {
        if let Some(path) = self.drafts_path()
            && self.safety.kept != self.safety.found
        {
            let _ = drafts::save(&path, &self.safety.found);
        }
        self.safety.kept.clear();
        self.safety.found.clear();
    }

    /// A project was opened: what a crash left unsaved is offered.
    pub(crate) fn find_unsaved(&mut self) {
        let Some(path) = self.drafts_path() else { return };
        self.safety.found = drafts::load(&path);
        self.safety.kept = self.safety.found.clone();
        if !self.safety.found.is_empty() {
            self.prompt = Some(Prompt::Recover);
        }
    }

    /// Puts text `i` of the list back into its editor, unsaved as it was. When its place is
    /// gone, the text becomes a new file in Docs.
    pub fn recover(&mut self, i: usize) {
        let Some(u) = self.safety.found.get(i).cloned() else { return };
        let busy = match u.place {
            Place::File => self.doc_dirty(),
            Place::Task => self.draft(Kind::Task).is_some_and(|d| d.dirty()),
            Place::Block => self.draft(Kind::Block).is_some_and(|d| d.dirty()),
            Place::Game => self.game_page.as_ref().is_some_and(|p| p.dirty()),
        };
        if busy {
            return self.error("Save what is open first: this text goes into the same editor");
        }
        let there = match u.place {
            Place::File => {
                self.set_tab(Tab::Files);
                self.load(Path::new(&u.id));
                self.doc.as_mut().filter(|d| crate::workspace::slashed(&d.rel) == u.id).map(|d| vec![&mut d.edit])
            }
            Place::Task | Place::Block => {
                let kind = if u.place == Place::Task { Kind::Task } else { Kind::Block };
                self.set_tab(if kind == Kind::Task { Tab::Tasks } else { Tab::Blocks });
                self.open_record(kind, &u.id);
                self.draft_slot(kind).as_mut().filter(|d| d.id == u.id).map(|d| vec![&mut d.title, &mut d.body, &mut d.extra, &mut d.blocked])
            }
            Place::Game => {
                self.set_tab(Tab::Overview);
                self.open_game_page();
                self.brief_edit = true;
                self.game_page.as_mut().map(|p| p.fields.iter_mut().collect())
            }
        };
        let said = match there {
            Some(edits) => {
                for (edit, text) in edits.into_iter().zip(&u.texts) {
                    if &edit.text != text {
                        edit.undo_group(|e| {
                            e.set_selection(0, e.text.len());
                            e.insert(text);
                            e.set_selection(0, 0);
                        });
                    }
                }
                format!("\"{}\" is back in its editor. Save keeps it, Undo shows what was saved.", u.name)
            }
            None => {
                let Some(root) = self.root.clone() else { return };
                let stem: String = Path::new(&u.name).file_stem().map(|s| s.to_string_lossy().chars().map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect()).unwrap_or_default();
                let dir = root.required_dir("Docs").unwrap_or_default();
                match root.create_bytes(&dir, &format!("{} (recovered).md", stem.trim()), u.main().as_bytes()) {
                    Ok(rel) => {
                        self.rebuild_rows();
                        format!("\"{}\" is not in the project any more, so its text is in {}", u.name, rel.display())
                    }
                    Err(e) => return self.error(e),
                }
            }
        };
        self.found_decided(i);
        self.notice = Some(Notice::Info(said));
    }

    /// Lets text `i` of the list go, on the second press.
    pub fn forget_unsaved(&mut self, i: usize) {
        let key = format!("unsaved:{i}");
        if self.armed != key {
            self.armed = key;
        } else if i < self.safety.found.len() {
            self.found_decided(i);
        }
    }

    /// Shows the texts that wait, from Settings.
    pub fn ask_recover(&mut self) {
        self.close_settings();
        self.prompt = Some(Prompt::Recover);
    }

    fn found_decided(&mut self, i: usize) {
        self.armed.clear();
        self.safety.found.remove(i);
        self.keep_unsaved();
        if self.safety.found.is_empty() && self.prompt == Some(Prompt::Recover) {
            self.prompt = None;
        }
    }

    /// Looks after both; returns whether the window has to be drawn anew and when to look again.
    pub fn safety_tick(&mut self) -> (bool, Option<Duration>) {
        let mut drawn = false;
        if let Some(made) = self.safety.done.take() {
            let asked = std::mem::take(&mut self.safety.asked);
            drawn = true;
            match made {
                Ok(_) if asked => self.notice = Some(Notice::Info("The project database is backed up".to_string())),
                Ok(_) => {}
                Err(e) => self.error(format!("The project database could not be backed up. {e}")),
            }
            if self.settings_open {
                self.load_copies();
            }
        }
        if self.store.is_some() && self.safety.looked.is_none_or(|at| at.elapsed() >= LOOK) {
            self.safety.looked = Some(Instant::now());
            if let (Some(root), Some(dir)) = (self.root.as_ref(), self.backup_dir()) {
                let copies = backup::list(&dir);
                if backup::behind(root, &copies) && copies.first().is_none_or(|b| backup::now().saturating_sub(b.at) >= APART) && !self.safety.working() {
                    self.start_backup(Why::Daily);
                }
            }
        }
        if self.safety.closing {
            return (drawn, None);
        }
        let dirty = self.dirty();
        if !dirty && self.safety.kept == self.safety.found {
            self.safety.typed = None;
            return (drawn, None);
        }
        if !dirty || self.safety.typed.is_none_or(|at| at.elapsed() >= KEEP) {
            self.safety.typed = Some(Instant::now());
            self.keep_unsaved();
        }
        (drawn, dirty.then_some(KEEP))
    }

    /// Another project opened: its copies are looked at anew.
    pub(crate) fn safety_reset(&mut self) {
        self.safety.looked = None;
        self.safety.copies.clear();
    }
}
