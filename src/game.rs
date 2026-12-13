//! The game's own page: a short description of the game in a few fields, and the pictures its
//! screenshot panels show. The description is one file of the project,
//! `.cedarhub/game.json`, next to the project database. No UI.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::workspace::Root;

pub const FILE: &str = "game.json";
pub const MAX_FIELD_CHARS: usize = 2000;
const MAX_FILE_BYTES: u64 = 256 * 1024;
/// At most this many pictures take turns in the panels.
pub const MAX_SHOTS: usize = 48;
/// The folders pictures are taken from, in this order; the first that has any wins.
pub const SHOT_DIRS: [&str; 5] = ["screenshots", "Screenshots", crate::app::GENERATED_DIR, crate::workspace::CONCEPT_DIR, "Concept"];

/// The fields of the description: id (the key in the file), label, and what to write.
pub const FIELDS: [(&str, &str, &str); 8] = [
    ("pitch", "Pitch", "the game in one sentence"),
    ("genre", "Genre", "genre and the games it stands next to"),
    ("platforms", "Platforms", "where it runs, and how it is played"),
    ("audience", "Audience", "who it is for"),
    ("setting", "Setting", "the place and the time"),
    ("story", "Story", "what happens, in a few sentences"),
    ("core_loop", "Core loop", "what the player does again and again"),
    ("art_style", "Art style", "how it looks and sounds"),
];

/// The description: one text per entry of [`FIELDS`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Game {
    pub values: [String; FIELDS.len()],
}

impl Game {
    pub fn is_empty(&self) -> bool {
        self.values.iter().all(|v| v.trim().is_empty())
    }

    /// The filled fields as lines `Label: text`, for a reader that is not the page.
    pub fn text(&self) -> String {
        FIELDS.iter().zip(&self.values).filter(|(_, v)| !v.trim().is_empty()).map(|((_, label, _), v)| format!("{label}: {}\n", v.trim())).collect()
    }

    fn parse(text: &str) -> Game {
        let mut game = Game::default();
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text) {
            for (i, (id, ..)) in FIELDS.iter().enumerate() {
                game.values[i] = map.get(*id).and_then(Value::as_str).unwrap_or_default().chars().take(MAX_FIELD_CHARS).collect();
            }
        }
        game
    }
}

fn path(root: &Root) -> PathBuf {
    root.path().join(crate::store::DIR).join(FILE)
}

/// The description of the game in `root`; a missing or unreadable file gives empty fields.
pub fn load(root: &Root) -> Game {
    let path = path(root);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_FILE_BYTES => {}
        _ => return Game::default(),
    }
    // A `.cedarhub` that is a link out of the project is not read.
    match fs::canonicalize(&path) {
        Ok(real) if real.starts_with(root.path()) => Game::parse(&fs::read_to_string(real).unwrap_or_default()),
        _ => Game::default(),
    }
}

/// Writes the description into `.cedarhub/game.json`, keeping keys of the file this version
/// does not know. Refused when `.cedarhub` is a link out of the project.
pub fn save(root: &Root, game: &Game) -> Result<(), String> {
    let dir = root.path().join(crate::store::DIR);
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", crate::store::DIR))?;
    let real = fs::canonicalize(&dir).map_err(|e| format!("Cannot open {}: {e}", crate::store::DIR))?;
    if !real.starts_with(root.path()) {
        return Err(format!("{} leads out of the project, so the description is not written there.", crate::store::DIR));
    }
    let file = real.join(FILE);
    if fs::symlink_metadata(&file).is_ok_and(|meta| !meta.is_file()) {
        return Err(format!("{}/{FILE} is not a plain file.", crate::store::DIR));
    }
    let mut map = match fs::read_to_string(&file).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()) {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    for ((id, ..), value) in FIELDS.iter().zip(&game.values) {
        map.insert(id.to_string(), Value::String(value.trim().chars().take(MAX_FIELD_CHARS).collect()));
    }
    let text = serde_json::to_string_pretty(&Value::Object(map)).map_err(|e| e.to_string())? + "\n";
    // Written beside and renamed, so a failed write leaves the earlier description whole.
    let part = real.join(format!("{FILE}.part"));
    fs::write(&part, text).and_then(|()| fs::rename(&part, &file)).map_err(|e| format!("Cannot save the description: {e}"))
}

/// The pictures the screenshot panels show: those of the first of [`SHOT_DIRS`] that has any,
/// newest first. Only read.
pub fn screenshots(root: &Root) -> Vec<PathBuf> {
    let mut seen: Vec<PathBuf> = Vec::new();
    for dir in SHOT_DIRS {
        // On a file system that ignores case two names are one folder.
        let Ok(real) = fs::canonicalize(root.path().join(dir)) else { continue };
        if seen.contains(&real) {
            continue;
        }
        seen.push(real);
        let mut items: Vec<_> = crate::media::items(root, Path::new(dir)).into_iter().filter(|i| i.kind == crate::media::Kind::Image).collect();
        if !items.is_empty() {
            items.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
            return items.into_iter().take(MAX_SHOTS).map(|i| i.rel).collect();
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_description_is_one_file_of_the_project_and_keeps_what_it_does_not_know() {
        let tmp = tempfile::tempdir().unwrap();
        let root = Root::open(tmp.path()).unwrap();
        assert!(load(&root).is_empty());
        let mut game = Game::default();
        game.values[0] = "  A station keeper holds the line through one long winter.  ".to_string();
        game.values[1] = "x".repeat(MAX_FIELD_CHARS + 50);
        save(&root, &game).unwrap();
        let back = load(&root);
        assert_eq!(back.values[0], "A station keeper holds the line through one long winter.");
        assert_eq!(back.values[1].chars().count(), MAX_FIELD_CHARS);
        assert!(back.text().starts_with("Pitch: A station keeper"));

        // A key of a later version stays in the file.
        let file = root.path().join(".cedarhub/game.json");
        let text = fs::read_to_string(&file).unwrap().replacen('{', "{\n  \"later\": 7,", 1);
        fs::write(&file, text).unwrap();
        save(&root, &back).unwrap();
        assert!(fs::read_to_string(&file).unwrap().contains("\"later\": 7"));
        fs::write(&file, "not json").unwrap();
        assert!(load(&root).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_data_folder_that_leads_out_of_the_project_is_not_written() {
        let tmp = tempfile::tempdir().unwrap();
        let (project, outside) = (tmp.path().join("project"), tmp.path().join("outside"));
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, project.join(".cedarhub")).unwrap();
        let root = Root::open(&project).unwrap();
        assert!(save(&root, &Game::default()).unwrap_err().contains("out of the project"));
        assert!(!outside.join(FILE).exists());
        fs::write(outside.join(FILE), "{\"pitch\":\"x\"}").unwrap();
        assert!(load(&root).is_empty());
    }

    #[test]
    fn screenshots_come_from_their_folder_and_else_from_the_generated_pictures() {
        let tmp = tempfile::tempdir().unwrap();
        let root = Root::open(tmp.path()).unwrap();
        assert!(screenshots(&root).is_empty());
        fs::create_dir_all(tmp.path().join("generated")).unwrap();
        fs::write(tmp.path().join("generated/gate.png"), b"png").unwrap();
        fs::write(tmp.path().join("generated/wind.mp3"), b"mp3").unwrap();
        assert_eq!(screenshots(&root), vec![PathBuf::from("generated/gate.png")]);
        fs::create_dir_all(tmp.path().join("screenshots")).unwrap();
        fs::write(tmp.path().join("screenshots/a.png"), b"png").unwrap();
        fs::write(tmp.path().join("screenshots/b.jpg"), b"jpg").unwrap();
        let shots = screenshots(&root);
        assert_eq!(shots.len(), 2);
        assert!(shots.iter().all(|s| s.starts_with("screenshots")));
    }
}
