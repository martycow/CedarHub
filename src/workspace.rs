//! Project root access. Every path the app reads or writes goes through [`Root`], which
//! refuses anything that resolves outside the chosen root (`..`, absolute paths, symlinks).

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

/// Largest text file the editor opens.
pub const MAX_TEXT_BYTES: u64 = 2 * 1024 * 1024;
/// Largest image file the viewer and the live preview decode.
pub const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
/// The largest 3D model file the viewer reads.
pub const MAX_MODEL_BYTES: u64 = 128 * 1024 * 1024;

/// How [`Root::delete`] removes an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delete {
    /// Moves it to the system Trash, where it can be put back.
    Trash,
    /// Removes it for good. Used by tests, which must not touch the real Trash.
    Permanent,
}

/// Where concepts are kept, and where generated files go unless another folder is picked.
pub const CONCEPT_DIR: &str = "PreProduction/Concept";
/// The folder of the Unity project. Not made when the project has its Unity project elsewhere.
pub const GAME_DIR: &str = "Game";

/// The folders every project has (user decisions 2026-12-12 and 2026-12-13), by their path in
/// the project. They are made when missing and cannot be renamed or deleted here; what is in
/// them is free. Case does not matter, so a project's own `docs` counts as `Docs`.
pub const REQUIRED_DIRS: [&str; 6] = ["Art", "Docs", GAME_DIR, CONCEPT_DIR, "PreProduction/References", "Screenshots"];

/// The folders that moved into `PreProduction` on 2026-12-13: old place, new place.
pub const MOVED_DIRS: [(&str, &str); 2] = [("Concept", CONCEPT_DIR), ("References", "PreProduction/References")];

/// Whether `rel` is one of [`REQUIRED_DIRS`], or a folder one of them stands in.
pub fn is_required(rel: &Path) -> bool {
    let rel = slashed(rel);
    !rel.is_empty() && REQUIRED_DIRS.iter().any(|dir| {
        dir.eq_ignore_ascii_case(&rel) || dir.split_once('/').is_some_and(|(parent, _)| parent.eq_ignore_ascii_case(&rel))
    })
}

#[derive(Debug)]
pub enum FsError {
    /// The path resolves outside the project root.
    Outside(PathBuf),
    NotADirectory(PathBuf),
    NotText(PathBuf),
    TooLarge(PathBuf, u64),
    /// Not usable as a file or folder name; the string says why.
    BadName(String),
    Exists(PathBuf),
    Io { op: &'static str, path: PathBuf, source: io::Error },
}

impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FsError::Outside(p) => write!(f, "{} is outside the project root", p.display()),
            FsError::NotADirectory(p) => write!(f, "{} is not a folder", p.display()),
            FsError::NotText(p) => write!(f, "{} is not UTF-8 text", p.display()),
            FsError::TooLarge(p, n) => write!(f, "{} is too large to open ({} KB)", p.display(), n / 1024),
            FsError::BadName(why) => write!(f, "{why}"),
            FsError::Exists(p) => write!(f, "{} already exists", p.display()),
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

    /// The path of the entry `rel` itself, with its folder resolved inside the root. Unlike
    /// [`Root::resolve`] it does not follow a symlink at `rel`, so renaming or deleting a link
    /// acts on the link. The root itself has no entry path.
    fn entry(&self, rel: &Path) -> Result<PathBuf, FsError> {
        let (Some(name), Some(parent)) = (rel.file_name(), rel.parent()) else {
            return Err(FsError::Outside(rel.to_path_buf()));
        };
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err(FsError::Outside(rel.to_path_buf()));
        }
        Ok(self.resolve(parent)?.join(name))
    }

    /// Checks a name typed by the user for a new or renamed entry.
    pub fn check_name(name: &str) -> Result<(), FsError> {
        let bad = |why: &str| Err(FsError::BadName(why.to_string()));
        if name.is_empty() {
            bad("Enter a name")
        } else if name.starts_with('.') {
            bad("A name cannot start with a dot (such entries are hidden)")
        } else if name.contains(['/', '\\', ':', '\0']) || name.chars().any(char::is_control) {
            bad("A name cannot contain / \\ : or control characters")
        } else if name.len() > 255 {
            bad("The name is too long")
        } else {
            Ok(())
        }
    }

    /// The path for a new entry `name` in the folder `dir`, which must not exist yet.
    fn vacant(&self, dir: &Path, name: &str) -> Result<(PathBuf, PathBuf), FsError> {
        Root::check_name(name)?;
        let rel = dir.join(name);
        let full = self.resolve(dir)?.join(name);
        if fs::symlink_metadata(&full).is_ok() {
            return Err(FsError::Exists(rel));
        }
        Ok((rel, full))
    }

    /// Creates the empty file `name` in the folder `dir`; never replaces an existing entry.
    pub fn create_file(&self, dir: &Path, name: &str) -> Result<PathBuf, FsError> {
        let (rel, full) = self.vacant(dir, name)?;
        fs::OpenOptions::new().write(true).create_new(true).open(&full).map_err(io_err("create", &rel))?;
        Ok(rel)
    }

    /// Creates the folder `name` in the folder `dir`.
    pub fn create_dir(&self, dir: &Path, name: &str) -> Result<PathBuf, FsError> {
        let (rel, full) = self.vacant(dir, name)?;
        fs::create_dir(&full).map_err(io_err("create", &rel))?;
        Ok(rel)
    }

    /// The project's folder for one of [`REQUIRED_DIRS`], spelled as it is on disk.
    pub fn required_dir(&self, name: &str) -> Option<PathBuf> {
        name.split('/').try_fold(PathBuf::new(), |at, part| self.dir_in(&at, part))
    }

    /// The folder `name` inside `dir`, spelled as it is on disk; the exact spelling wins.
    fn dir_in(&self, dir: &Path, name: &str) -> Option<PathBuf> {
        let entries = self.list(dir).ok()?;
        entries.iter().find(|e| e.is_dir && e.name == name)
            .or_else(|| entries.iter().find(|e| e.is_dir && e.name.eq_ignore_ascii_case(name)))
            .map(|e| dir.join(&e.name))
    }

    /// Makes the folders of [`REQUIRED_DIRS`] the project does not have, and names them.
    /// Nothing existing is changed; a file that holds such a name is an error.
    pub fn ensure_required(&self) -> Result<Vec<&'static str>, FsError> {
        let mut made = Vec::new();
        for name in REQUIRED_DIRS {
            if self.required_dir(name).is_some() || (name == GAME_DIR && crate::unity::locate(self).is_some()) {
                continue;
            }
            let mut at = PathBuf::new();
            for part in name.split('/') {
                at = match self.dir_in(&at, part) {
                    Some(dir) => dir,
                    None => self.create_dir(&at, part)?,
                };
            }
            made.push(name);
        }
        Ok(made)
    }

    /// Where `rel` of an old top folder stands now, after [`MOVED_DIRS`]: only when nothing is
    /// at `rel` any more and the same path is there in the new folder. Only looks.
    pub fn moved_to(&self, rel: &Path, dir: bool) -> Option<PathBuf> {
        let (rest, new) = MOVED_DIRS.iter().find_map(|(old, new)| Some((rel.strip_prefix(old).ok()?, new)))?;
        if rest.as_os_str().is_empty() || fs::symlink_metadata(self.path.join(rel)).is_ok() {
            return None;
        }
        let to = self.required_dir(new)?.join(rest);
        let full = self.resolve(&to).ok()?;
        (if dir { full.is_dir() } else { full.is_file() }).then_some(to)
    }

    /// The path inside the root of the existing file or folder `path`, or `None` when it is
    /// not in the root (after resolving links).
    pub fn rel_of(&self, path: &Path) -> Option<PathBuf> {
        let full = fs::canonicalize(path).ok()?;
        full.strip_prefix(&self.path).ok().map(Path::to_path_buf)
    }

    /// Copies the file `src` (anywhere on disk) into the folder `dir` of the root, creating
    /// `dir` (one level) when it is missing. Nothing is replaced: when the name is taken the
    /// copy is called `name 2.ext`, `name 3.ext` and so on. `src` itself is not changed.
    pub fn import(&self, src: &Path, dir: &Path) -> Result<PathBuf, FsError> {
        let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Root::check_name(&name)?;
        if !fs::metadata(src).map_err(io_err("read", src))?.is_file() {
            return Err(FsError::BadName("Only a file can be attached".to_string()));
        }
        if self.resolve(dir).is_err()
            && let (Some(parent), Some(dir_name)) = (dir.parent(), dir.file_name())
        {
            self.create_dir(parent, &dir_name.to_string_lossy())?;
        }
        let (stem, ext) = match name.rfind('.').filter(|i| *i > 0) {
            Some(dot) => (&name[..dot], &name[dot..]),
            None => (name.as_str(), ""),
        };
        for n in 1..1000 {
            let candidate = if n == 1 { name.clone() } else { format!("{stem} {n}{ext}") };
            let (rel, full) = match self.vacant(dir, &candidate) {
                Err(FsError::Exists(_)) => continue,
                other => other?,
            };
            let mut from = fs::File::open(src).map_err(io_err("read", src))?;
            let mut to = fs::OpenOptions::new().write(true).create_new(true).open(&full).map_err(io_err("create", &rel))?;
            if let Err(e) = std::io::copy(&mut from, &mut to) {
                // Leave no half-written copy behind; it is the file this call just created.
                drop(to);
                let _ = fs::remove_file(&full);
                return Err(io_err("copy", &rel)(e));
            }
            return Ok(rel);
        }
        Err(FsError::Exists(dir.join(name)))
    }

    /// Writes `bytes` as a new file called `name` in the folder `dir`, creating `dir` (one
    /// level) when it is missing. Nothing is replaced: a taken name becomes `name 2.ext`.
    pub fn create_bytes(&self, dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, FsError> {
        Root::check_name(name)?;
        if self.resolve(dir).is_err()
            && let (Some(parent), Some(dir_name)) = (dir.parent(), dir.file_name())
        {
            self.create_dir(parent, &dir_name.to_string_lossy())?;
        }
        let (stem, ext) = match name.rfind('.').filter(|i| *i > 0) {
            Some(dot) => (&name[..dot], &name[dot..]),
            None => (name, ""),
        };
        for n in 1..1000 {
            let candidate = if n == 1 { name.to_string() } else { format!("{stem} {n}{ext}") };
            let (rel, full) = match self.vacant(dir, &candidate) {
                Err(FsError::Exists(_)) => continue,
                other => other?,
            };
            let mut to = fs::OpenOptions::new().write(true).create_new(true).open(&full).map_err(io_err("create", &rel))?;
            if let Err(e) = std::io::Write::write_all(&mut to, bytes) {
                drop(to);
                let _ = fs::remove_file(&full);
                return Err(io_err("write", &rel)(e));
            }
            return Ok(rel);
        }
        Err(FsError::Exists(dir.join(name)))
    }

    /// Renames the entry `rel` to `name` in the same folder; never replaces an existing entry.
    pub fn rename(&self, rel: &Path, name: &str) -> Result<PathBuf, FsError> {
        Root::check_name(name)?;
        let from = self.entry(rel)?;
        fs::symlink_metadata(&from).map_err(io_err("rename", rel))?;
        let new_rel = rel.with_file_name(name);
        let to = from.with_file_name(name);
        // On a case-insensitive volume a change of case only finds the entry itself.
        let same = rel.file_name().is_some_and(|old| old.to_string_lossy().to_lowercase() == name.to_lowercase());
        if !same && fs::symlink_metadata(&to).is_ok() {
            return Err(FsError::Exists(new_rel));
        }
        fs::rename(&from, &to).map_err(io_err("rename", rel))?;
        Ok(new_rel)
    }

    /// Moves the file `rel` into the folder `dir` under the same name; never replaces an
    /// existing entry. Moving a file to the folder it is in changes nothing.
    pub fn move_to(&self, rel: &Path, dir: &Path) -> Result<PathBuf, FsError> {
        let from = self.entry(rel)?;
        let meta = fs::symlink_metadata(&from).map_err(io_err("move", rel))?;
        if meta.is_dir() {
            return Err(FsError::NotADirectory(rel.to_path_buf()));
        }
        let folder = self.resolve(dir)?;
        if !folder.is_dir() {
            return Err(FsError::NotADirectory(dir.to_path_buf()));
        }
        let Some(name) = rel.file_name() else { return Err(FsError::Outside(rel.to_path_buf())) };
        let new_rel = dir.join(name);
        if new_rel == rel {
            return Ok(new_rel);
        }
        let to = folder.join(name);
        if fs::symlink_metadata(&to).is_ok() {
            return Err(FsError::Exists(new_rel));
        }
        fs::rename(&from, &to).map_err(io_err("move", rel))?;
        Ok(new_rel)
    }

    /// Deletes the entry `rel` (a folder with everything in it). A symlink is removed itself,
    /// never what it points to. The root cannot be deleted.
    pub fn delete(&self, rel: &Path, how: Delete) -> Result<(), FsError> {
        let full = self.entry(rel)?;
        let meta = fs::symlink_metadata(&full).map_err(io_err("delete", rel))?;
        match how {
            Delete::Trash => to_trash(&full).map_err(io_err("move to Trash", rel)),
            Delete::Permanent if meta.is_dir() => fs::remove_dir_all(&full).map_err(io_err("delete", rel)),
            Delete::Permanent => fs::remove_file(&full).map_err(io_err("delete", rel)),
        }
    }

    /// The full path of the file `rel`, checked to be inside the root, for a reader that needs a
    /// path (the media player, another application).
    pub fn file_path(&self, rel: &Path) -> Result<PathBuf, FsError> {
        self.resolve(rel)
    }

    /// The size of the file `rel`; `None` when it is not a file inside the root.
    pub fn size(&self, rel: &Path) -> Option<u64> {
        let full = self.resolve(rel).ok()?;
        fs::metadata(full).ok().filter(|m| m.is_file()).map(|m| m.len())
    }

    /// The bytes of the file `rel`, up to `max` bytes long.
    pub fn read_bytes(&self, rel: &Path, max: u64) -> Result<Vec<u8>, FsError> {
        let full = self.resolve(rel)?;
        let len = fs::metadata(&full).map_err(io_err("read", rel))?.len();
        if len > max {
            return Err(FsError::TooLarge(rel.to_path_buf(), len));
        }
        fs::read(&full).map_err(io_err("read", rel))
    }

    /// Entries of the folder `rel`: folders first, then files, by name. Dot-entries are hidden.
    /// The size of the file `rel` and its first bytes (up to `limit`), read through the root
    /// boundary: enough to tell text from a format CedarHub cannot show.
    pub fn sniff(&self, rel: &Path, limit: usize) -> Result<(u64, Vec<u8>), FsError> {
        use std::io::Read;
        let path = self.resolve(rel)?;
        let file = fs::File::open(&path).map_err(io_err("read", rel))?;
        let size = file.metadata().map_err(io_err("read", rel))?.len();
        let mut head = Vec::new();
        file.take(limit as u64).read_to_end(&mut head).map_err(io_err("read", rel))?;
        Ok((size, head))
    }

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
        self.write_bytes(rel, text.as_bytes())
    }

    /// The same for a file that is not text.
    pub fn write_bytes(&self, rel: &Path, bytes: &[u8]) -> Result<(), FsError> {
        let full = self.resolve(rel)?;
        let mut file = fs::OpenOptions::new().write(true).truncate(true).open(&full).map_err(io_err("save", rel))?;
        file.write_all(bytes).map_err(io_err("save", rel))?;
        file.sync_all().map_err(io_err("save", rel))
    }
}

fn to_trash(path: &Path) -> io::Result<()> {
    #[allow(unused_mut)]
    let mut ctx = trash::TrashContext::default();
    // Ask the file manager API, not Finder: no automation permission prompt.
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        ctx.set_delete_method(DeleteMethod::NsFileManager);
    }
    ctx.delete(path).map_err(io::Error::other)
}

/// `rel` as text with `/` between its parts on every platform: how a project path is stored
/// and shown, so a project database reads the same on macOS and Windows.
pub fn slashed(rel: &Path) -> String {
    rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// `rel` with `.` and `..` folded away, or `None` when it climbs above the root.
pub fn normalize(rel: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in rel.components() {
        match c {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    Some(out)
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
    fn the_required_folders_are_made_once_and_an_own_spelling_counts() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("docs")).unwrap();
        let root = Root::open(tmp.path()).unwrap();
        assert_eq!(root.ensure_required().unwrap(), ["Art", "Game", "PreProduction/Concept", "PreProduction/References", "Screenshots"]);
        assert!(root.ensure_required().unwrap().is_empty());
        assert_eq!(root.required_dir("Docs"), Some(PathBuf::from("docs")));
        assert!(is_required(Path::new("docs")) && is_required(Path::new("Art")));
        assert!(!is_required(Path::new("Art/Logo")) && !is_required(Path::new("notes/Art")) && !is_required(Path::new("")));

        assert!(is_required(Path::new("PreProduction")) && is_required(Path::new("preproduction/concept")));
        assert!(!is_required(Path::new("Concept")) && !is_required(Path::new("PreProduction/Concept/AI")));

        // A folder that is there in another spelling gets only what it lacks.
        let part = tempfile::tempdir().unwrap();
        fs::create_dir_all(part.path().join("preproduction/References")).unwrap();
        // A Unity project under another name stands in for `Game`.
        fs::create_dir_all(part.path().join("Station/ProjectSettings")).unwrap();
        fs::write(part.path().join("Station/ProjectSettings/ProjectVersion.txt"), "m_EditorVersion: 6000.6.4f1\n").unwrap();
        let root = Root::open(part.path()).unwrap();
        assert_eq!(root.ensure_required().unwrap(), ["Art", "Docs", "PreProduction/Concept", "Screenshots"]);
        assert_eq!(root.required_dir(CONCEPT_DIR), Some(PathBuf::from("preproduction/Concept")));
        assert!(root.required_dir("Game").is_none());

        // A file in the way is left alone and named.
        let other = tempfile::tempdir().unwrap();
        fs::write(other.path().join("Art"), "a file").unwrap();
        assert!(Root::open(other.path()).unwrap().ensure_required().unwrap_err().to_string().contains("Art"));
        assert_eq!(fs::read_to_string(other.path().join("Art")).unwrap(), "a file");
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

    #[test]
    fn creates_renames_and_deletes_inside_root() {
        let (_tmp, root) = fixture();
        let file = root.create_file(Path::new("notes"), "new.md").unwrap();
        assert_eq!(file, Path::new("notes/new.md"));
        assert_eq!(root.read_text(&file).unwrap(), "");
        assert!(matches!(root.create_file(Path::new("notes"), "new.md"), Err(FsError::Exists(_))));
        assert!(matches!(root.create_dir(Path::new(""), "notes"), Err(FsError::Exists(_))));
        let dir = root.create_dir(Path::new(""), "art").unwrap();
        assert!(root.path().join(&dir).is_dir());

        assert!(matches!(root.rename(&file, "relay.md"), Err(FsError::Exists(_))));
        assert_eq!(root.read_text(Path::new("notes/relay.md")).unwrap(), "# Relay\n", "rename never replaces");
        let renamed = root.rename(&file, "plan.md").unwrap();
        assert_eq!(renamed, Path::new("notes/plan.md"));
        assert!(!root.path().join(&file).exists() && root.path().join(&renamed).exists());

        root.delete(&renamed, Delete::Permanent).unwrap();
        root.delete(Path::new("notes"), Delete::Permanent).unwrap();
        assert!(!root.path().join("notes").exists());
        assert!(root.delete(Path::new(""), Delete::Permanent).is_err(), "the root is never deleted");
        assert!(root.path().is_dir());
    }

    #[test]
    fn refuses_bad_names_and_paths_out_of_the_root() {
        let (tmp, root) = fixture();
        for name in ["", ".env", "a/b", "..", "a\\b", "a:b", "a\nb"] {
            assert!(matches!(root.create_file(Path::new(""), name), Err(FsError::BadName(_))), "{name:?}");
            assert!(matches!(root.create_dir(Path::new(""), name), Err(FsError::BadName(_))), "{name:?}");
            assert!(matches!(root.rename(Path::new("b.txt"), name), Err(FsError::BadName(_))), "{name:?}");
        }
        assert!(matches!(root.create_file(Path::new(".."), "x.txt"), Err(FsError::Outside(_))));
        assert!(matches!(root.rename(Path::new("../secret.txt"), "x.txt"), Err(FsError::Outside(_))));
        assert!(matches!(root.delete(Path::new("../secret.txt"), Delete::Permanent), Err(FsError::Outside(_))));
        assert!(matches!(root.delete(Path::new("notes/../.."), Delete::Permanent), Err(FsError::Outside(_))));
        assert_eq!(fs::read_to_string(tmp.path().join("secret.txt")).unwrap(), "secret");
        assert!(!tmp.path().join("x.txt").exists());
    }

    #[cfg(unix)]
    #[test]
    fn deleting_or_renaming_a_symlink_leaves_its_target() {
        let (tmp, root) = fixture();
        let secret = tmp.path().join("secret.txt");
        std::os::unix::fs::symlink(&secret, root.path().join("link.txt")).unwrap();
        std::os::unix::fs::symlink(tmp.path(), root.path().join("up")).unwrap();
        assert!(matches!(root.create_file(Path::new("up"), "x.txt"), Err(FsError::Outside(_))));
        assert!(matches!(root.delete(Path::new("up/secret.txt"), Delete::Permanent), Err(FsError::Outside(_))));
        let moved = root.rename(Path::new("link.txt"), "moved.txt").unwrap();
        root.delete(&moved, Delete::Permanent).unwrap();
        root.delete(Path::new("up"), Delete::Permanent).unwrap();
        assert_eq!(fs::read_to_string(&secret).unwrap(), "secret");
        assert!(tmp.path().join("project").is_dir());
    }

    #[test]
    fn normalizes_relative_paths() {
        assert_eq!(normalize(Path::new("notes/../art/./a.png")), Some(PathBuf::from("art/a.png")));
        assert_eq!(normalize(Path::new("notes/../../a.png")), None);
        assert_eq!(normalize(Path::new("/etc/passwd")), None);
    }
}
