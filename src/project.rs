//! A new, empty project: its folder and the folders every project has. No UI.

use std::fs;
use std::path::{Path, PathBuf};

use crate::workspace::{REQUIRED_DIRS, Root};

/// The folder a project called `name` would get inside `parent`, or why it cannot be made.
/// Only looks; nothing is written.
pub fn target(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    Root::check_name(name).map_err(|e| e.to_string())?;
    if !parent.is_dir() {
        return Err(format!("{} is not a folder.", parent.display()));
    }
    let path = parent.join(name);
    if fs::symlink_metadata(&path).is_ok() {
        return Err(format!("{} exists already. Pick another name, or open that folder as a project.", path.display()));
    }
    Ok(path)
}

/// Makes the folder `name` inside `parent` with [`REQUIRED_DIRS`] in it. A folder that exists
/// is never used or changed.
pub fn create(parent: &Path, name: &str) -> Result<Root, String> {
    let path = target(parent, name)?;
    // Not `create_dir_all`: a folder that appeared meanwhile is an error, not a target.
    fs::create_dir(&path).map_err(|e| format!("Cannot create {}: {e}", path.display()))?;
    let root = Root::open(&path).map_err(|e| e.to_string())?;
    let made = root.ensure_required().map_err(|e| e.to_string())?;
    debug_assert_eq!(made.len(), REQUIRED_DIRS.len());
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_project_is_a_new_folder_with_the_required_ones_and_never_an_existing_one() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("Taken")).unwrap();
        for bad in ["", "  ", ".hidden", "a/b", "..", "Taken"] {
            assert!(create(tmp.path(), bad).is_err(), "{bad:?}");
        }
        assert!(create(&tmp.path().join("missing"), "New").is_err());
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1, "a refusal makes nothing");
        assert_eq!(fs::read_dir(tmp.path().join("Taken")).unwrap().count(), 0);

        let root = create(tmp.path(), " Night Line ").unwrap();
        assert_eq!(root.name(), "Night Line");
        let names: Vec<String> = root.list(Path::new("")).unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["Art", "Docs", "Game", "PreProduction", "Screenshots"]);
        assert!(REQUIRED_DIRS.iter().all(|dir| root.path().join(dir).is_dir()));
        assert!(create(tmp.path(), "Night Line").is_err());
    }
}
