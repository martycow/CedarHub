//! Files made for the game from what the project holds: data tables, texts in two languages,
//! dialogues. A plan names every file and what would happen to it; nothing is written before
//! the user has seen the plan and pressed Write.

use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, params};

use crate::app::{Notice, Prompt, State};
use crate::document::fingerprint;
use crate::store::{Store, StoreError};
use crate::workspace::{FsError, Root, slashed};

/// What writing a file of a plan would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    New,
    /// It holds the same text already.
    Same,
    /// CedarHub wrote what is there, and nobody changed it since.
    Update,
    /// What is there is not what CedarHub wrote last: a change by hand would be lost.
    Foreign,
}

impl Fate {
    pub fn label(self) -> &'static str {
        match self {
            Fate::New => "new",
            Fate::Same => "no change",
            Fate::Update => "updated",
            Fate::Foreign => "changed by hand",
        }
    }
}

/// The files of one export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// What is exported, as a sentence of the confirmation.
    pub about: String,
    pub files: Vec<(PathBuf, String, Fate)>,
    /// Whether the files go into the Unity project.
    pub unity: bool,
}

impl Plan {
    /// Whether there is anything to write.
    pub fn changes(&self) -> bool {
        self.files.iter().any(|(_, _, fate)| *fate != Fate::Same)
    }
    /// The files whose change by hand would be lost.
    pub fn foreign(&self) -> usize {
        self.files.iter().filter(|(_, _, fate)| *fate == Fate::Foreign).count()
    }
}

impl Store {
    /// The fingerprint of what was last written to `path`.
    pub fn exported_hash(&self, path: &str) -> Result<Option<String>, StoreError> {
        Ok(self.conn.query_row("SELECT hash FROM export WHERE path = ?1", params![path], |r| r.get(0)).optional()?)
    }
    pub fn set_exported_hash(&self, path: &str, hash: &str) -> Result<(), StoreError> {
        self.conn.execute("INSERT INTO export (path, hash) VALUES (?1, ?2) ON CONFLICT (path) DO UPDATE SET hash = ?2", params![path, hash])?;
        Ok(())
    }
}

/// Makes the folder `dir` and those above it where they are missing.
fn ensure_dir(root: &Root, dir: &Path) -> Result<(), FsError> {
    let mut at = PathBuf::new();
    for part in dir.components() {
        let next = at.join(part);
        if root.list(&next).is_err() {
            root.create_dir(&at, &part.as_os_str().to_string_lossy())?;
        }
        at = next;
    }
    Ok(())
}

fn write(root: &Root, rel: &Path, text: &str) -> Result<(), FsError> {
    let dir = rel.parent().unwrap_or(Path::new(""));
    ensure_dir(root, dir)?;
    if root.size(rel).is_none() {
        root.create_file(dir, &rel.file_name().unwrap_or_default().to_string_lossy())?;
    }
    root.write_text(rel, text)
}

impl State {
    /// Where files for the game go: `Assets/CedarHub/<name>` of the Unity project, or the
    /// folder `<other>` of the project when there is none. The flag says which.
    pub fn export_dir(&self, name: &str, other: &str) -> (PathBuf, bool) {
        match self.root.as_ref().and_then(crate::unity::locate) {
            Some((dir, _)) => (dir.join("Assets").join(crate::unity::IMPORT_DIR).join(name), true),
            None => (PathBuf::from(other), false),
        }
    }

    /// Shows what an export would write. Nothing is written here.
    pub fn ask_export(&mut self, about: String, unity: bool, files: Vec<(PathBuf, String)>) {
        let Some(root) = self.root.clone() else { return };
        if self.prompt.is_some() || files.is_empty() {
            return;
        }
        let files = files.into_iter().map(|(rel, text)| {
            let fate = match root.size(&rel) {
                None => Fate::New,
                Some(_) => match root.read_text(&rel) {
                    Ok(there) if there == text => Fate::Same,
                    Ok(there) if self.store.as_ref().and_then(|s| s.exported_hash(&slashed(&rel)).ok().flatten()).is_some_and(|hash| hash == fingerprint(&there)) => Fate::Update,
                    _ => Fate::Foreign,
                },
            };
            (rel, text, fate)
        }).collect();
        self.export = Some(Plan { about, files, unity });
        self.prompt = Some(Prompt::Export);
    }

    /// Writes the files of the plan shown.
    pub fn export_write(&mut self) {
        let (Some(Prompt::Export), Some(plan), Some(root)) = (&self.prompt, self.export.take(), self.root.clone()) else { return };
        self.prompt = None;
        let mut written = 0;
        for (rel, text, fate) in &plan.files {
            if *fate != Fate::Same {
                if let Err(e) = write(&root, rel, text) {
                    self.error(format!("{e}. {written} of {} files were written.", plan.files.len()));
                    break;
                }
                written += 1;
            }
            self.db(|store| store.set_exported_hash(&slashed(rel), &fingerprint(text)));
        }
        self.rebuild_rows();
        if written > 0 && !matches!(self.notice, Some(Notice::Error(_))) {
            let dir = plan.files[0].0.parent().map(slashed).unwrap_or_default();
            self.notice = Some(Notice::Info(format!("Files written to {dir}: {written}.{}", if plan.unity { " Unity imports them when its window is active." } else { "" })));
        }
    }
}
