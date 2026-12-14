//! Text that was typed and not saved, kept beside the settings every few seconds, so that a
//! crash or a power cut does not take it. The project itself is not touched.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::workspace::Root;

/// The folder beside the settings file: one file per project with something unsaved.
pub const DIR: &str = "unsaved";

/// Where an unsaved text belongs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    /// A file of the project; the id is its path.
    File,
    Task,
    Block,
    /// The overview of the game.
    Game,
}

/// One unsaved text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unsaved {
    pub place: Place,
    pub id: String,
    /// What the user knows it by.
    pub name: String,
    /// Every field, in the order of its editor.
    pub texts: Vec<String>,
    /// The same fields as they were saved last.
    pub saved: Vec<String>,
    /// Seconds since 1970.
    pub at: u64,
}

impl Unsaved {
    /// The longest text: what is put into a file when its own place is gone.
    pub fn main(&self) -> &str {
        match self.place {
            Place::Task | Place::Block => self.texts.get(1),
            _ => self.texts.iter().max_by_key(|t| t.len()),
        }.map_or("", String::as_str)
    }

    /// How much was typed, in words for the list.
    pub fn size(&self) -> String {
        let count = |texts: &[String]| texts.iter().map(|t| t.split_whitespace().count()).sum::<usize>();
        let (now, before) = (count(&self.texts), count(&self.saved));
        format!("{now} words, {before} when it was saved last")
    }
}

/// The file that keeps the unsaved texts of `root` under the settings folder `config`.
pub fn path(config: &Path, root: &Root) -> PathBuf {
    config.join(DIR).join(format!("{}.json", crate::backup::project_key(root)))
}

/// What was kept; nothing when there is no file or it cannot be read.
pub fn load(path: &Path) -> Vec<Unsaved> {
    fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// Keeps `texts`, or removes the file when there are none.
pub fn save(path: &Path, texts: &[Unsaved]) -> io::Result<()> {
    if texts.is_empty() {
        return match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("part");
    fs::write(&part, serde_json::to_vec(texts)?)?;
    fs::rename(part, path)
}
