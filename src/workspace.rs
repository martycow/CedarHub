//! Project root access. Every path the app reads or writes goes through [`Root`], which
//! refuses anything that resolves outside the chosen root (`..`, absolute paths, symlinks).

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

/// Largest text file the editor opens.
pub const MAX_TEXT_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug)]
pub enum FsError {
    /// The path resolves outside the project root.
    Outside(PathBuf),
    NotADirectory(PathBuf),
    NotText(PathBuf),
    TooLarge(PathBuf, u64),
    Io { op: &'static str, path: PathBuf, source: io::Error },
}

impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FsError::Outside(p) => write!(f, "{} is outside the project root", p.display()),
            FsError::NotADirectory(p) => write!(f, "{} is not a folder", p.display()),
            FsError::NotText(p) => write!(f, "{} is not UTF-8 text", p.display()),
            FsError::TooLarge(p, n) => write!(f, "{} is too large to edit ({} KB)", p.display(), n / 1024),
            FsError::Io { op, path, source } => write!(f, "Cannot {op} {}: {source}", path.display()),
        }
    }
}

impl std::error::Error for FsError {}

fn io_err(op: &'static str, path: &Path) -> impl FnOnce(io::Error) -> FsError {
    let path = path.to_path_buf();
    move |source| FsError::Io { op, path, source }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// Path relative to the root.
    pub rel: PathBuf,
    pub is_dir: bool,
}

/// A chosen project root, stored canonical.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Root {
    path: PathBuf,
}

impl Root {
    pub fn open(path: &Path) -> Result<Root, FsError> {
        let path = fs::canonicalize(path).map_err(io_err("open", path))?;
        if !path.is_dir() {
            return Err(FsError::NotADirectory(path));
        }
        Ok(Root { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.path.display().to_string())
    }

    /// The canonical path of an existing `rel` inside the root, or an error when it escapes.
    fn resolve(&self, rel: &Path) -> Result<PathBuf, FsError> {
        if rel.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
            return Err(FsError::Outside(rel.to_path_buf()));
        }
        let full = fs::canonicalize(self.path.join(rel)).map_err(io_err("open", rel))?;
        if !full.starts_with(&self.path) {
            return Err(FsError::Outside(rel.to_path_buf()));
        }
        Ok(full)
    }

    /// Entries of the folder `rel`: folders first, then files, by name. Dot-entries are hidden.
    pub fn list(&self, rel: &Path) -> Result<Vec<Entry>, FsError> {
        let dir = self.resolve(rel)?;
        let mut out = Vec::new();
        for entry in fs::read_dir(&dir).map_err(io_err("list", rel))? {
            let entry = entry.map_err(io_err("list", rel))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            // Follows symlinks, so a link to a folder lists as a folder; opening it is still
            // checked by `resolve`.
            let is_dir = fs::metadata(entry.path()).map(|m| m.is_dir()).unwrap_or(false);
            out.push(Entry { rel: rel.join(&name), name, is_dir });
        }
        out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        Ok(out)
    }

    pub fn read_text(&self, rel: &Path) -> Result<String, FsError> {
        let full = self.resolve(rel)?;
        let len = fs::metadata(&full).map_err(io_err("read", rel))?.len();
        if len > MAX_TEXT_BYTES {
            return Err(FsError::TooLarge(rel.to_path_buf(), len));
        }
        let bytes = fs::read(&full).map_err(io_err("read", rel))?;
        String::from_utf8(bytes).map_err(|_| FsError::NotText(rel.to_path_buf()))
    }

    /// Overwrites the existing file `rel` in place (keeps its inode, permissions and extended
    /// attributes). Never creates a file.
    pub fn write_text(&self, rel: &Path, text: &str) -> Result<(), FsError> {
        let full = self.resolve(rel)?;
        let mut file = fs::OpenOptions::new().write(true).truncate(true).open(&full).map_err(io_err("save", rel))?;
        file.write_all(text.as_bytes()).map_err(io_err("save", rel))?;
        file.sync_all().map_err(io_err("save", rel))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, Root) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("project");
        fs::create_dir_all(root.join("notes")).unwrap();
        fs::write(root.join("notes/relay.md"), "# Relay\n").unwrap();
        fs::write(root.join("b.txt"), "b").unwrap();
        fs::write(root.join(".hidden"), "x").unwrap();
        fs::write(tmp.path().join("secret.txt"), "secret").unwrap();
        let root = Root::open(&root).unwrap();
        (tmp, root)
    }

    #[test]
    fn lists_folders_first_and_hides_dot_entries() {
        let (_tmp, root) = fixture();
        let names: Vec<_> = root.list(Path::new("")).unwrap().into_iter().map(|e| (e.name, e.is_dir)).collect();
        assert_eq!(names, vec![("notes".to_string(), true), ("b.txt".to_string(), false)]);
    }

    #[test]
    fn reads_and_writes_inside_root() {
        let (_tmp, root) = fixture();
        let rel = Path::new("notes/relay.md");
        assert_eq!(root.read_text(rel).unwrap(), "# Relay\n");
        root.write_text(rel, "changed").unwrap();
        assert_eq!(root.read_text(rel).unwrap(), "changed");
    }

    #[test]
    fn refuses_parent_and_absolute_paths() {
        let (tmp, root) = fixture();
        let secret = tmp.path().join("secret.txt");
        for rel in [Path::new("../secret.txt"), Path::new("notes/../../secret.txt"), secret.as_path()] {
            assert!(matches!(root.read_text(rel), Err(FsError::Outside(_))), "{rel:?}");
            assert!(matches!(root.write_text(rel, "pwned"), Err(FsError::Outside(_))), "{rel:?}");
        }
        assert_eq!(fs::read_to_string(secret).unwrap(), "secret");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks_that_leave_the_root() {
        let (tmp, root) = fixture();
        let secret = tmp.path().join("secret.txt");
        std::os::unix::fs::symlink(&secret, root.path().join("link.txt")).unwrap();
        std::os::unix::fs::symlink(tmp.path(), root.path().join("up")).unwrap();
        assert!(matches!(root.read_text(Path::new("link.txt")), Err(FsError::Outside(_))));
        assert!(matches!(root.write_text(Path::new("link.txt"), "pwned"), Err(FsError::Outside(_))));
        assert!(matches!(root.write_text(Path::new("up/secret.txt"), "pwned"), Err(FsError::Outside(_))));
        assert!(matches!(root.list(Path::new("up")), Err(FsError::Outside(_))));
        assert_eq!(fs::read_to_string(secret).unwrap(), "secret");
    }

    #[test]
    fn never_creates_files_and_reports_errors() {
        let (_tmp, root) = fixture();
        assert!(matches!(root.write_text(Path::new("new.txt"), "x"), Err(FsError::Io { .. })));
        assert!(!root.path().join("new.txt").exists());
        fs::write(root.path().join("bin.dat"), [0xff, 0xfe, 0x00]).unwrap();
        assert!(matches!(root.read_text(Path::new("bin.dat")), Err(FsError::NotText(_))));
    }
}
