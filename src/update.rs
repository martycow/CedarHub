//! Updating the installed app from its own repository: looks for commits the build does not
//! have, and runs `scripts/install-app.sh --pull`. The app is built on this machine from the
//! checkout it was built from, wherever that folder is now; nothing is downloaded but the commits git fetches. No UI.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where the checkout stood when this build was made. It may have been moved since: see
/// [`locate`].
pub const REPO: &str = env!("CARGO_MANIFEST_DIR");
/// The commit of this build, as `build.rs` recorded it (`<commit>[+] [date]`).
pub const BUILD: &str = env!("CEDARHUB_BUILD");
const SCRIPT: &str = "scripts/install-app.sh";

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Commits on the remote branch that this build does not have.
    pub behind: u32,
    /// Their first lines, newest first (at most [`MAX_SUBJECTS`]).
    pub subjects: Vec<String>,
}

pub const MAX_SUBJECTS: usize = 8;

/// Both take the checkout first; the installer then takes the folder the app sits in.
pub type Checker = fn(&Path) -> Result<Found, String>;
pub type Installer = fn(&Path, &Path) -> Result<String, String>;

/// The commit in a build line: its first word without the `+` of uncommitted changes.
pub fn commit_of(build: &str) -> Option<&str> {
    let commit = build.split_whitespace().next()?.trim_end_matches('+');
    (!commit.is_empty() && commit != "unknown" && commit.chars().all(|c| c.is_ascii_hexdigit())).then_some(commit)
}

/// The folder an installed app sits in, from the path of its program:
/// `<folder>/CedarHub.app/Contents/MacOS/CedarHub`. `None` for a program outside a bundle
/// (`cargo run`), which the script does not replace.
pub fn destination_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    (macos.file_name()? == "MacOS" && contents.file_name()? == "Contents" && app.extension()? == "app").then(|| app.parent().map(Path::to_path_buf)).flatten()
}

/// Where the running app is installed, when it runs from a bundle on macOS.
pub fn destination() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    destination_of(&std::env::current_exe().ok()?.canonicalize().ok()?)
}

/// Whether `path` is a checkout of CedarHub: its script, its git data and its own name.
pub fn is_checkout(path: &Path) -> bool {
    path.join(SCRIPT).is_file() && path.join(".git").exists()
        && std::fs::read_to_string(path.join("Cargo.toml")).is_ok_and(|text| text.lines().any(|line| line.trim() == "name = \"cedarhub\""))
}

/// The folders below the home folder a checkout is looked for in. Desktop, Documents and
/// Downloads are left out: macOS asks the user before an app may look there.
const PLACES: [&str; 9] = ["", "Developer", "Projects", "Code", "dev", "src", "repos", "git", "workspace"];

/// The checkout to update from: the one the user picked, else the one the build was made in,
/// else a folder called CedarHub in one of the usual places (the checkout was moved). Only
/// looks; the folder found is shown before anything runs in it.
pub fn locate(picked: &str) -> Result<PathBuf, String> {
    locate_in(picked, Path::new(REPO), crate::paths::home().as_deref())
}

fn locate_in(picked: &str, built: &Path, home: Option<&Path>) -> Result<PathBuf, String> {
    let picked = Some(PathBuf::from(picked)).filter(|p| p.is_absolute());
    let name = built.file_name().unwrap_or(std::ffi::OsStr::new("CedarHub"));
    let near = home.into_iter().flat_map(|home| PLACES.iter().flat_map(move |place| [home.join(place).join(name), home.join(place).join("CedarHub")]));
    picked.into_iter().chain([built.to_path_buf()]).chain(near).find(|path| is_checkout(path))
        .ok_or_else(|| format!("The CedarHub repository is not at {} any more. Choose where it is now.", built.display()))
}

/// `PATH` for the tools the update needs: an app started from the Finder does not have
/// `~/.cargo/bin` or Homebrew on it.
fn path_env() -> std::ffi::OsString {
    std::env::join_paths(crate::paths::program_dirs(&[])).unwrap_or_default()
}

fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git").arg("-C").arg(repo).args(args)
        .env("PATH", path_env())
        // A fetch that needs a password fails instead of waiting for one nobody can type.
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output().map_err(|e| format!("Cannot run git: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(format!("git {} failed: {}", args.first().unwrap_or(&""), tail(&String::from_utf8_lossy(&output.stderr), 3)))
    }
}

/// The last `lines` lines of `text` that say something.
pub fn tail(text: &str, lines: usize) -> String {
    let kept: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    kept[kept.len().saturating_sub(lines)..].join("\n")
}

/// Fetches the remote branch and counts the commits this build does not have. Reads the
/// network; changes only the remote-tracking refs of the repository.
pub fn check(repo: &Path) -> Result<Found, String> {
    let commit = commit_of(BUILD).ok_or("This build does not know its commit, so it cannot be compared.")?;
    git(repo, &["fetch", "--quiet"])?;
    git(repo, &["cat-file", "-e", &format!("{commit}^{{commit}}")]).map_err(|_| format!("{} does not have the commit {commit} this build was made from, so it is another repository or a fresh history.", repo.display()))?;
    let range = format!("{commit}..@{{upstream}}");
    let behind = git(repo, &["rev-list", "--count", &range])?.parse().map_err(|_| "git gave no count.".to_string())?;
    let subjects = git(repo, &["log", "--format=%s", "-n", &MAX_SUBJECTS.to_string(), &range])?.lines().map(str::to_string).collect();
    Ok(Found { behind, subjects })
}

/// Takes the newest commits, builds a release and replaces `<dest>/CedarHub.app`. Blocks for
/// minutes; call it off the UI thread. Returns the script's last lines.
pub fn install(repo: &Path, dest: &Path) -> Result<String, String> {
    let output = Command::new("sh").arg(SCRIPT).arg("--pull").arg(dest)
        .current_dir(repo)
        .env("PATH", path_env())
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output().map_err(|e| format!("Cannot run {SCRIPT}: {e}"))?;
    let (out, err) = (String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    if output.status.success() {
        Ok(tail(&out, 2))
    } else {
        Err(format!("The update stopped: {}", tail(&format!("{out}\n{err}"), 6)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_line_and_the_bundle_path_are_read() {
        assert_eq!((commit_of("d3b1860 2026-12-05"), commit_of("d3b1860+ 2026-12-05"), commit_of("unknown"), commit_of(""), commit_of("--upload-pack=x")), (Some("d3b1860"), Some("d3b1860"), None, None, None));
        assert_eq!(destination_of(Path::new("/Applications/CedarHub.app/Contents/MacOS/CedarHub")), Some(PathBuf::from("/Applications")));
        assert_eq!(destination_of(Path::new("/Users/x/CedarHub/target/debug/cedarhub")), None);
        assert_eq!(tail("a\n\nb\nc\n \n", 2), "b\nc");
        assert!(commit_of(BUILD).is_some() || BUILD.starts_with("unknown"));
    }

    #[test]
    fn a_moved_checkout_is_found_again_and_a_folder_of_the_same_name_is_not_taken_for_it() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let make = |rel: &str, name: &str| {
            let dir = home.join(rel);
            std::fs::create_dir_all(dir.join("scripts")).unwrap();
            std::fs::create_dir_all(dir.join(".git")).unwrap();
            std::fs::write(dir.join(SCRIPT), "").unwrap();
            std::fs::write(dir.join("Cargo.toml"), format!("[package]\nname = \"{name}\"\n")).unwrap();
            dir
        };
        let built = home.join("CedarHub");
        assert!(locate_in("", &built, Some(home)).unwrap_err().contains("Choose where it is now"));
        make("Projects/CedarHub", "something-else");
        assert!(locate_in("", &built, Some(home)).is_err(), "another program's folder");
        let moved = make("Developer/CedarHub", "cedarhub");
        assert_eq!(locate_in("", &built, Some(home)).unwrap(), moved);
        // The folder the user picked comes first, while it is a checkout.
        let picked = make("elsewhere/hub", "cedarhub");
        assert_eq!(locate_in(&picked.to_string_lossy(), &built, Some(home)).unwrap(), picked);
        assert_eq!(locate_in("/nowhere/at/all", &built, Some(home)).unwrap(), moved);
        assert!(is_checkout(Path::new(REPO)));
    }

    /// Fetches from the real remote of this checkout: `cargo test real_update_check -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_update_check() {
        println!("{:?}", check(Path::new(REPO)));
    }
}
