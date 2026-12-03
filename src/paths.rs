//! Where things are on this machine: the home folder and installed programs. macOS and Windows.

use std::path::{Path, PathBuf};

/// The user's home folder: `HOME`, or `USERPROFILE` on Windows.
pub fn home() -> Option<PathBuf> {
    ["HOME", "USERPROFILE"].iter().find_map(|name| std::env::var_os(name).filter(|v| !v.is_empty())).map(PathBuf::from)
}

/// `path` as a program that exists: itself, or on Windows with `.exe`, `.cmd` or `.bat` added.
pub fn program_at(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    if cfg!(windows) && path.extension().is_none() {
        return ["exe", "cmd", "bat"].iter().map(|ext| path.with_extension(ext)).find(|p| p.is_file());
    }
    None
}

/// The folders programs are looked for in: `PATH`, then the usual places an app started from
/// the Finder or the Start menu does not have on its `PATH`, then `extra` below the home folder.
pub fn program_dirs(extra: &[&str]) -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    if cfg!(not(windows)) {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    if let Some(home) = home() {
        dirs.extend([".local/bin", ".cargo/bin"].iter().chain(extra).map(|d| home.join(d)));
    }
    dirs
}

/// Finds the program `name` in [`program_dirs`].
pub fn find_program(name: &str, extra: &[&str]) -> Option<PathBuf> {
    program_dirs(extra).into_iter().find_map(|dir| program_at(&dir.join(name)))
}

/// Words for this platform, as the interface says them.
pub const KEY_STORE: &str = if cfg!(windows) { "Windows Credential Manager" } else { "the macOS Keychain" };
pub const KEY_STORE_SHORT: &str = if cfg!(windows) { "Credential Manager" } else { "the Keychain" };
pub const TRASH: &str = if cfg!(windows) { "the Recycle Bin" } else { "the Trash" };
pub const SYSTEM: &str = if cfg!(windows) { "Windows" } else { "macOS" };
