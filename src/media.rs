//! The media of a project for the gallery: which files are pictures, sounds, videos or models,
//! which folders hold them, and their order. Reads only; no UI.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::model;
use crate::workspace::Root;

/// The most folders the gallery lists.
pub const MAX_FOLDERS: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Image,
    Sound,
    Video,
    Model,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Image, Kind::Sound, Kind::Video, Kind::Model];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Image => "Images",
            Kind::Sound => "Sounds",
            Kind::Video => "Videos",
            Kind::Model => "Models",
        }
    }
}

fn has_ext(name: &str, exts: &[&str]) -> bool {
    let lower = name.to_ascii_lowercase();
    exts.iter().any(|ext| lower.ends_with(ext))
}

/// Whether `name` is an image the viewer and the live preview can show, by its extension.
pub fn is_image(name: &str) -> bool {
    has_ext(name, &[".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"])
}

/// Sounds the player takes, by extension.
pub fn is_sound(name: &str) -> bool {
    has_ext(name, &[".mp3", ".wav", ".ogg", ".flac", ".aif", ".aiff", ".m4a"])
}

/// Videos the player takes, by extension.
pub fn is_video(name: &str) -> bool {
    has_ext(name, &[".mp4", ".mov", ".m4v"])
}

/// What the gallery shows `name` as; `None` for anything it does not show.
pub fn kind(name: &str) -> Option<Kind> {
    if is_image(name) {
        Some(Kind::Image)
    } else if is_sound(name) {
        Some(Kind::Sound)
    } else if is_video(name) {
        Some(Kind::Video)
    } else if model::is_model(name) || model::is_foreign_model(name) {
        Some(Kind::Model)
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub rel: PathBuf,
    pub name: String,
    pub kind: Kind,
    pub bytes: u64,
    /// When the file last changed, in seconds since 1970.
    pub modified: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// Path relative to the root; empty for the root itself.
    pub rel: PathBuf,
    /// Media files directly in it.
    pub items: usize,
}

/// Every folder of the project (dot-entries and links are skipped), by path, with the count of
/// media files directly inside. The second value is true when the list stopped at
/// [`MAX_FOLDERS`].
pub fn folders(root: &Root) -> (Vec<Folder>, bool) {
    let (mut out, mut stack, mut partial) = (Vec::new(), vec![PathBuf::new()], false);
    let generated = crate::unity::generated(root);
    while let Some(dir) = stack.pop() {
        if out.len() >= MAX_FOLDERS {
            partial = true;
            break;
        }
        let mut items = 0;
        if let Ok(entries) = fs::read_dir(root.path().join(&dir)) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
                if name.starts_with('.') || meta.file_type().is_symlink() || generated.contains(&dir.join(&name)) {
                    continue;
                }
                if meta.is_dir() {
                    stack.push(dir.join(&name));
                } else if kind(&name).is_some() {
                    items += 1;
                }
            }
        }
        out.push(Folder { rel: dir, items });
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    (out, partial)
}

/// What files saved from one prompt share: the name without its extension and without the
/// number a taken name gets (`a-lamp 3.png` is `a-lamp` and 3). Dashes read as spaces.
pub fn series(name: &str) -> (String, Option<u32>) {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let (base, number) = match stem.rsplit_once(' ') {
        Some((base, n)) if !base.is_empty() && !n.is_empty() && n.len() <= 6 && n.bytes().all(|b| b.is_ascii_digit()) => (base, n.parse().ok()),
        _ => (stem, None),
    };
    (base.replace(['-', '_'], " ").trim().to_string(), number)
}

/// The media files directly in the folder `dir`, by name.
pub fn items(root: &Root, dir: &Path) -> Vec<Item> {
    let mut out = Vec::new();
    let Ok(entries) = root.list(dir) else { return out };
    for entry in entries.into_iter().filter(|e| !e.is_dir) {
        let Some(kind) = kind(&entry.name) else { continue };
        let Ok(meta) = fs::symlink_metadata(root.path().join(&entry.rel)) else { continue };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        out.push(Item { rel: entry.rel, name: entry.name, kind, bytes: meta.len(), modified });
    }
    sort(&mut out, Sort::Name, false);
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Name,
    Size,
    Date,
    Kind,
}

impl Sort {
    pub const ALL: [Sort; 4] = [Sort::Name, Sort::Size, Sort::Date, Sort::Kind];

    pub fn label(self) -> &'static str {
        match self {
            Sort::Name => "Name",
            Sort::Size => "Size",
            Sort::Date => "Date",
            Sort::Kind => "Kind",
        }
    }
}

/// Orders `items`; ties fall back to the name, so the order never jumps.
pub fn sort(items: &mut [Item], by: Sort, descending: bool) {
    let name = |i: &Item| i.name.to_lowercase();
    items.sort_by(|a, b| {
        let order = match by {
            Sort::Name => name(a).cmp(&name(b)),
            Sort::Size => a.bytes.cmp(&b.bytes),
            Sort::Date => a.modified.cmp(&b.modified),
            Sort::Kind => a.kind.cmp(&b.kind),
        };
        let order = if descending { order.reverse() } else { order };
        order.then_with(|| name(a).cmp(&name(b)))
    });
}

/// New names for `names` (files of one folder, in order) from a rule: `{name}` is the old
/// name without its extension, `{n}` a counter from `start` (`{n:03}` pads it with zeros).
/// Each file keeps its extension. An error when the rule gives an empty or a repeated name.
pub fn batch_names(names: &[String], rule: &str, start: u32) -> Result<Vec<String>, String> {
    let rule = rule.trim();
    if rule.is_empty() {
        return Err("Write a rule, such as ref_{n:03} or {name}_old.".to_string());
    }
    let mut out = Vec::with_capacity(names.len());
    for (i, old) in names.iter().enumerate() {
        let (stem, ext) = match old.rfind('.').filter(|dot| *dot > 0) {
            Some(dot) => (&old[..dot], &old[dot..]),
            None => (old.as_str(), ""),
        };
        let n = start as usize + i;
        let (mut new, mut rest) = (String::new(), rule);
        while let Some(open) = rest.find('{') {
            new.push_str(&rest[..open]);
            let Some(close) = rest[open..].find('}') else { return Err("A { in the rule has no }.".to_string()) };
            let token = &rest[open + 1..open + close];
            match token {
                "name" => new.push_str(stem),
                "n" => new.push_str(&n.to_string()),
                _ => match token.strip_prefix("n:").and_then(|w| w.parse::<usize>().ok()).filter(|w| *w <= 9) {
                    Some(width) => new.push_str(&format!("{n:0width$}")),
                    None => return Err(format!("{{{token}}} is not known. Use {{name}}, {{n}} or {{n:03}}.")),
                },
            }
            rest = &rest[open + close + 1..];
        }
        new.push_str(rest);
        if new.trim().is_empty() {
            return Err("The rule gives an empty name.".to_string());
        }
        out.push(format!("{}{ext}", new.trim()));
    }
    let mut seen = std::collections::BTreeSet::new();
    if let Some(twice) = out.iter().find(|name| !seen.insert(name.to_lowercase())) {
        return Err(format!("The rule gives the name {twice} more than once. Add {{n}} or {{name}}."));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_and_items_show_only_media_and_skip_hidden_entries() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        for d in ["refs/forest", ".cedarhub", "empty"] {
            fs::create_dir_all(dir.join(d)).unwrap();
        }
        for (f, n) in [("refs/b.PNG", 3), ("refs/a.jpg", 9), ("refs/tap.wav", 1), ("refs/tower.fbx", 5), ("refs/notes.md", 2), ("refs/forest/fog.webp", 4), (".cedarhub/x.png", 1), ("refs/.hidden.png", 1)] {
            fs::write(dir.join(f), vec![0u8; n]).unwrap();
        }
        let root = Root::open(dir).unwrap();
        let (list, partial) = folders(&root);
        let seen: Vec<(String, usize)> = list.iter().map(|f| (crate::workspace::slashed(&f.rel), f.items)).collect();
        assert_eq!(seen, [(String::new(), 0), ("empty".to_string(), 0), ("refs".to_string(), 4), ("refs/forest".to_string(), 1)]);
        assert!(!partial);

        let mut got = items(&root, Path::new("refs"));
        let names = |got: &[Item]| got.iter().map(|i| i.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&got), ["a.jpg", "b.PNG", "tap.wav", "tower.fbx"]);
        assert_eq!(got[3].kind, Kind::Model);
        sort(&mut got, Sort::Size, true);
        assert_eq!(names(&got), ["a.jpg", "tower.fbx", "b.PNG", "tap.wav"]);
        sort(&mut got, Sort::Kind, false);
        assert_eq!(names(&got), ["a.jpg", "b.PNG", "tap.wav", "tower.fbx"]);
        assert!(items(&root, Path::new("../outside")).is_empty());
    }

    #[test]
    fn batch_names_follow_the_rule_and_keep_extensions() {
        let names: Vec<String> = ["a.jpg", "b.PNG", "noext"].iter().map(|n| n.to_string()).collect();
        assert_eq!(batch_names(&names, "ref_{n:03}", 9).unwrap(), ["ref_009.jpg", "ref_010.PNG", "ref_011"]);
        assert_eq!(batch_names(&names, " {name}-{n} ", 1).unwrap(), ["a-1.jpg", "b-2.PNG", "noext-3"]);
        assert_eq!(batch_names(&names[..1], "tower", 1).unwrap(), ["tower.jpg"]);
        assert_eq!(batch_names(&names, "same", 1).unwrap(), ["same.jpg", "same.PNG", "same"]);
        let twins: Vec<String> = ["a.jpg", "b.JPG"].iter().map(|n| n.to_string()).collect();
        assert!(batch_names(&twins, "same", 1).unwrap_err().contains("more than once"));
        assert!(batch_names(&names, "x{n", 1).is_err() && batch_names(&names, "{date}", 1).is_err() && batch_names(&names, "  ", 1).is_err());
    }
}
