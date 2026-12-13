//! The typefaces a window can be set in: the two that come with CedarHub and the families
//! installed on this computer, found through the system's own list. Nothing is fetched or copied.

use std::collections::HashSet;
use std::sync::Mutex;

use fontique::{Collection, CollectionOptions, SourceCache};

/// A family that can be picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub name: String,
    /// It has Cyrillic letters; without them they are drawn in Inter.
    pub cyrillic: bool,
}

/// The longest name of a family the settings keep.
pub const MAX_NAME: usize = 100;

/// The installed families that have Latin letters, by name. Opens every font once, so it is
/// asked off the UI thread.
pub fn installed() -> Vec<Face> {
    let mut all = Collection::new(CollectionOptions { shared: false, system_fonts: true });
    let mut files = SourceCache::default();
    let names: Vec<String> = all.family_names().map(str::to_string).collect();
    let mut faces: Vec<Face> = names.into_iter().filter(|n| usable(n)).filter_map(|name| {
        let family = all.family_by_name(&name)?;
        let font = family.default_font()?;
        let data = font.load(Some(&mut files))?;
        let letters = font.charmap_index().charmap(data.as_ref())?;
        let has = |text: &str| text.chars().all(|c| letters.map(c).is_some_and(|glyph| glyph != 0));
        let face = has("AZaz09").then(|| Face { cyrillic: has("АЯаяЁё"), name });
        files.prune(0, false);
        face
    }).collect();
    faces.sort_by_key(|f| f.name.to_lowercase());
    faces.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    faces
}

/// Whether a family can be named in the settings: a leading dot hides the system's own ones,
/// and a comma would be read as a list of families.
pub fn usable(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name.chars().count() <= MAX_NAME && !name.starts_with('.') && !name.contains([',', '"', '\\']) && !name.chars().any(char::is_control)
}

/// `name` for a text style, which names its family by a string that lives as long as the app.
/// Each name is kept once, so picking fonts does not grow the memory.
pub fn lasting(name: &str) -> &'static str {
    static NAMES: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    let names = names.get_or_insert_default();
    if let Some(known) = names.get(name) {
        return known;
    }
    let kept: &'static str = Box::leak(name.to_string().into_boxed_str());
    names.insert(kept);
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_families_can_be_named() {
        let faces = installed();
        assert!(faces.iter().all(|f| usable(&f.name)));
        if cfg!(target_os = "macos") {
            let face = |name: &str| faces.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("{name} comes with macOS"));
            assert!(face("Helvetica Neue").cyrillic && face("Menlo").cyrillic);
        }
        assert!(!usable(".SF NS") && !usable("A, B") && !usable(" ") && usable("PT Serif"));
        assert!(std::ptr::eq(lasting("PT Serif"), lasting(&String::from("PT Serif"))));
    }
}
