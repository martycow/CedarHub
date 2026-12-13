//! The commits of the game's repository, read with the user's own `git` (`log`, `show` and
//! `status`): nothing is fetched, and an existing repository is never changed. The one thing
//! written is a new, empty repository ([`init`]), after the user has confirmed it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::workspace::Root;

/// The most commits read at once.
pub const MAX_COMMITS: usize = 2000;

/// One commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    /// The short hash.
    pub hash: String,
    /// The author's local day and time: `YYYY-MM-DD` and `HH:MM`.
    pub day: String,
    pub time: String,
    pub author: String,
    /// The first line of the message.
    pub subject: String,
    /// The rest of the message.
    pub body: String,
    /// The numbers of the tasks the whole message names as `#12`.
    pub tasks: Vec<i64>,
}

/// The repository whose commits belong to the project: the project folder when it is (or is
/// inside) a repository of its own, else the first folder directly inside it that is one, the
/// Unity project before the others. Hidden folders are not looked at.
pub fn locate(root: &Root) -> Option<PathBuf> {
    let has = |dir: &Path| dir.join(".git").exists();
    if has(root.path()) {
        return Some(root.path().to_path_buf());
    }
    let mut inside: Vec<PathBuf> = crate::unity::project_dirs(root).into_iter().filter(|d| d.components().count() == 1).collect();
    inside.extend(root.list(Path::new("")).unwrap_or_default().into_iter().filter(|e| e.is_dir).map(|e| e.rel));
    inside.into_iter().map(|rel| root.path().join(rel)).find(|dir| has(dir))
}

/// The task numbers a message names: `#12`, not a part of a longer word or number (`a#1`,
/// `#12ab`), each once, in order.
pub fn task_numbers(message: &str) -> Vec<i64> {
    let chars: Vec<char> = message.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '#' && (i == 0 || !chars[i - 1].is_alphanumeric()) {
            let digits: String = chars[i + 1..].iter().take_while(|c| c.is_ascii_digit()).collect();
            let after = chars.get(i + 1 + digits.len());
            if !digits.is_empty() && digits.len() <= 9 && !after.is_some_and(|c| c.is_alphanumeric()) {
                let n: i64 = digits.parse().unwrap_or(0);
                if n > 0 && !out.contains(&n) {
                    out.push(n);
                }
            }
            i += digits.len();
        }
        i += 1;
    }
    out
}

/// Reads the output of `git log` made with [`FORMAT`]: records end with 0x1e, fields with 0x1f.
pub fn parse(output: &str) -> Vec<Commit> {
    output.split('\u{1e}').filter_map(|record| {
        let mut fields = record.trim_matches(['\n', '\r']).split('\u{1f}');
        let (hash, when, author, subject, body) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?, fields.next().unwrap_or_default());
        let (day, time) = when.split_once(' ')?;
        (!hash.is_empty()).then(|| Commit {
            hash: hash.to_string(),
            day: day.to_string(),
            time: time.to_string(),
            author: author.to_string(),
            subject: subject.trim().to_string(),
            body: body.trim().to_string(),
            tasks: task_numbers(&format!("{subject}\n{body}")),
        })
    }).collect()
}

const FORMAT: &str = "--pretty=format:%h%x1f%ad%x1f%an%x1f%s%x1f%b%x1e";

/// `git` in the repository at `repo`: it asks nothing and takes no lock it can do without.
fn git(repo: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(repo)
        .env("PATH", std::env::join_paths(crate::paths::program_dirs(&[])).unwrap_or_default())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null());
    cmd
}

fn said(mut cmd: Command, what: &str) -> Result<String, String> {
    let output = cmd.output().map_err(|e| format!("Cannot run git: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!("git {what} failed: {}", crate::update::tail(&String::from_utf8_lossy(&output.stderr), 2)))
    }
}

/// A file a commit or the working folder changed: what happened to it (`A` added, `M` changed,
/// `D` deleted, `R` renamed, `?` not in git yet, ...) and its path in the repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub what: char,
    pub path: String,
}

/// How the working folder stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub branch: String,
    /// What is not committed yet.
    pub changes: Vec<Change>,
}

/// The branch and the changes that are not committed yet.
pub fn status(repo: &Path) -> Result<Status, String> {
    let mut cmd = git(repo);
    cmd.args(["status", "--porcelain=v1", "--branch", "-z"]);
    said(cmd, "status").map(|out| parse_status(&out))
}

/// The most files listed as not committed.
const MAX_CHANGES: usize = 1000;

/// What is not committed yet, with every new file by its own name and not by its folder.
pub fn changes(repo: &Path) -> Result<Vec<Change>, String> {
    let mut cmd = git(repo);
    cmd.args(["status", "--porcelain=v1", "--untracked-files=all", "-z"]);
    let mut changes = said(cmd, "status").map(|out| parse_status(&out).changes)?;
    changes.truncate(MAX_CHANGES);
    Ok(changes)
}

fn parse_status(out: &str) -> Status {
    let mut status = Status::default();
    let mut parts = out.split('\0').filter(|p| !p.is_empty());
    while let Some(part) = parts.next() {
        if let Some(head) = part.strip_prefix("## ") {
            let head = head.strip_prefix("No commits yet on ").unwrap_or(head);
            status.branch = head.split("...").next().unwrap_or(head).to_string();
        } else if let (Some(code), Some(path)) = (part.get(..2), part.get(3..)) {
            let what = code.chars().find(|c| *c != ' ').unwrap_or('M');
            // The old name of a renamed file follows as a part of its own.
            if matches!(what, 'R' | 'C') {
                parts.next();
            }
            status.changes.push(Change { what, path: path.to_string() });
        }
    }
    status
}

/// The files the commits `hashes` changed, in the order asked for. A merge names none.
pub fn files(repo: &Path, hashes: &[String]) -> Result<Vec<Vec<Change>>, String> {
    if hashes.is_empty() || !hashes.iter().all(|h| !h.is_empty() && h.bytes().all(|c| c.is_ascii_hexdigit())) {
        return Ok(Vec::new());
    }
    let mut cmd = git(repo);
    cmd.args(["show", "--name-status", "--format=%x1e", "-z"]).args(hashes);
    said(cmd, "show").map(|out| parse_files(&out))
}

fn parse_files(out: &str) -> Vec<Vec<Change>> {
    out.split('\u{1e}').skip(1).map(|record| {
        let mut changes = Vec::new();
        let mut parts = record.split('\0').map(|p| p.trim_start_matches('\n')).filter(|p| !p.is_empty());
        while let (Some(code), Some(mut path)) = (parts.next(), parts.next()) {
            let what = code.chars().next().unwrap_or('M');
            if matches!(what, 'R' | 'C') {
                path = parts.next().unwrap_or(path);
            }
            changes.push(Change { what, path: path.to_string() });
        }
        changes
    }).collect()
}

/// What changed in the file `path` of the repository: in the commit `hash`, or (with none) what
/// is not committed yet. Programs a repository may name for its diffs are not run.
pub fn diff(repo: &Path, hash: Option<&str>, path: &str, fresh: bool) -> Result<String, String> {
    if fresh {
        // Not in git yet: the whole file is new.
        let file = Root::open(repo).map_err(|e| e.to_string())?;
        let text = file.read_text(Path::new(path)).map_err(|e| e.to_string())?;
        let count = text.lines().count();
        return Ok(format!("new file\n@@ -0,0 +1,{count} @@\n{}", text.lines().map(|l| format!("+{l}\n")).collect::<String>()));
    }
    const PLAIN: [&str; 4] = ["--no-color", "--no-ext-diff", "--no-textconv", "-M"];
    let mut cmd = git(repo);
    match hash {
        Some(hash) if hash.is_empty() || !hash.bytes().all(|c| c.is_ascii_hexdigit()) => return Err(format!("{hash} is not a commit.")),
        Some(hash) => cmd.args(["--literal-pathspecs", "show", "--format="]).args(PLAIN).args([hash, "--", path]),
        None => cmd.args(["--literal-pathspecs", "diff"]).args(PLAIN).args(["HEAD", "--", path]),
    };
    said(cmd, "diff").or_else(|e| {
        if hash.is_some() { return Err(e); }
        // A repository without a commit has no HEAD.
        let mut cmd = git(repo);
        cmd.args(["--literal-pathspecs", "diff", "--cached"]).args(PLAIN).args(["--", path]);
        said(cmd, "diff").map_err(|_| e)
    })
}

/// Makes the folder `dir` a git repository and, when it has none, gives it a `.gitignore` that
/// leaves out what Unity and the system make anew. Nothing is added or committed.
pub fn init(dir: &Path, unity: &[PathBuf]) -> Result<(), String> {
    let mut cmd = git(dir);
    cmd.args(["init", "--quiet"]);
    said(cmd, "init")?;
    let mut ignore = String::from(".DS_Store\nThumbs.db\n.cedarhub/*-wal\n.cedarhub/*-shm\n.cedarhub/*-journal\n");
    for project in unity {
        let at = crate::workspace::slashed(project);
        let at = if at.is_empty() { String::new() } else { format!("/{at}") };
        for made in ["Library", "Temp", "Logs", "obj", "UserSettings", "Build", "Builds"] {
            ignore.push_str(&format!("{at}/{made}/\n"));
        }
    }
    use std::io::Write;
    match std::fs::File::options().write(true).create_new(true).open(dir.join(".gitignore")) {
        Ok(mut file) => file.write_all(ignore.as_bytes()).map_err(|e| format!("Cannot write .gitignore: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(format!("Cannot write .gitignore: {e}")),
    }
}

/// The commits `picked` (newest first, each with the files it changed) as the material of a
/// dev log: oldest first, under their days.
pub fn material(picked: &[(&Commit, Vec<Change>)]) -> String {
    const SHOWN: usize = 12;
    let (mut out, mut day) = (String::new(), "");
    for (commit, files) in picked.iter().rev() {
        if commit.day != day {
            day = &commit.day;
            out.push_str(&format!("{}## {day}\n\n", if out.is_empty() { "" } else { "\n" }));
        }
        out.push_str(&format!("- {}\n", commit.subject));
        for line in commit.body.lines().filter(|l| !l.trim().is_empty() && !l.starts_with("Co-Authored-By:")) {
            out.push_str(&format!("  {}\n", line.trim()));
        }
        // A `.meta` file only follows the asset it belongs to.
        let names: Vec<&Change> = files.iter().filter(|c| !c.path.ends_with(".meta")).collect();
        if !names.is_empty() {
            let list: Vec<String> = names.iter().take(SHOWN).map(|c| format!("{} {}", c.what, c.path)).collect();
            let rest = if names.len() > SHOWN { format!(", and {} more", names.len() - SHOWN) } else { String::new() };
            out.push_str(&format!("  Files: {}{rest}\n", list.join(", ")));
        }
    }
    out
}

/// The newest commits of the repository at `repo`, newest first: those of the checked-out
/// branch. `since` (`YYYY-MM-DD`) leaves out older ones.
pub fn read(repo: &Path, since: Option<&str>) -> Result<Vec<Commit>, String> {
    let mut cmd = git(repo);
    cmd.args(["log", FORMAT, "--date=format-local:%Y-%m-%d %H:%M", "-n", &MAX_COMMITS.to_string()]);
    if let Some(day) = since {
        cmd.arg(format!("--since={day} 00:00"));
    }
    let output = cmd.output().map_err(|e| format!("Cannot run git: {e}"))?;
    if output.status.success() {
        Ok(parse(&String::from_utf8_lossy(&output.stdout)))
    } else {
        let said = String::from_utf8_lossy(&output.stderr);
        // A repository with no commit yet is not an error.
        if said.contains("does not have any commits yet") {
            return Ok(Vec::new());
        }
        Err(format!("git log failed: {}", crate::update::tail(&said, 2)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_names_tasks_by_number() {
        assert_eq!(task_numbers("Fix the gate collider #12, see #3 and #12"), [12, 3]);
        assert_eq!(task_numbers("#7: lamp"), [7]);
        assert!(task_numbers("issue#4, #5th, #, # 6, #0, colour #ff00aa").is_empty());
        assert_eq!(task_numbers("Merge (#8)\n\nCloses #9."), [8, 9]);
    }

    #[test]
    fn the_log_is_read_by_its_separators() {
        let out = "abc1234\u{1f}2026-12-09 14:05\u{1f}Dana\u{1f}Fix the gate #2\u{1f}Also #5.\n\u{1e}\ndef5678\u{1f}2026-12-08 09:00\u{1f}Dana\u{1f}Lamp oil\u{1f}\u{1e}";
        let commits = parse(out);
        assert_eq!(commits.len(), 2);
        assert_eq!((commits[0].hash.as_str(), commits[0].day.as_str(), commits[0].time.as_str(), commits[0].subject.as_str(), commits[0].tasks.clone()), ("abc1234", "2026-12-09", "14:05", "Fix the gate #2", vec![2, 5]));
        assert!(commits[1].tasks.is_empty());
        assert!(parse("").is_empty() && parse("garbage").is_empty());
    }
    #[test]
    fn a_new_repository_tells_its_changes_and_the_files_of_its_commits() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        std::fs::create_dir_all(dir.join("Game")).unwrap();
        init(dir, &[PathBuf::from("Game")]).unwrap();
        assert!(std::fs::read_to_string(dir.join(".gitignore")).unwrap().contains("\n/Game/Library/\n"));
        std::fs::write(dir.join("a b.txt"), "one two three four five six").unwrap();
        assert_eq!(read(dir, None).unwrap(), [], "no commit yet");
        let now = status(dir).unwrap();
        assert!(!now.branch.is_empty() && !now.branch.contains(' '), "{now:?}");
        assert!(now.changes.contains(&Change { what: '?', path: "a b.txt".to_string() }));
        let commit = |message: &str| {
            for args in [&["add", "-A"][..], &["-c", "user.name=Dana", "-c", "user.email=d@example.com", "-c", "commit.gpgsign=false", "commit", "-qm", message]] {
                let mut cmd = git(dir);
                cmd.args(args);
                said(cmd, "commit").unwrap();
            }
        };
        commit("Add a note #1\n\nIt says numbers.");
        std::fs::rename(dir.join("a b.txt"), dir.join("c.txt")).unwrap();
        assert_eq!(status(dir).unwrap().changes.len(), 2);
        commit("Rename it");
        let log = read(dir, None).unwrap();
        assert_eq!((log.len(), log[1].body.as_str(), log[1].tasks.clone()), (2, "It says numbers.", vec![1]));
        let changed = files(dir, &[log[0].hash.clone(), log[1].hash.clone()]).unwrap();
        assert_eq!(changed[0], [Change { what: 'R', path: "c.txt".to_string() }]);
        assert_eq!(changed[1].iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), [".gitignore", "a b.txt"]);
        assert!(files(dir, &["--output=x".to_string()]).unwrap().is_empty(), "only hashes are passed on");
        let text = material(&[(&log[0], changed[0].clone()), (&log[1], changed[1].clone())]);
        assert!(text.contains("- Add a note #1\n  It says numbers.\n  Files: A .gitignore, A a b.txt\n- Rename it\n  Files: R c.txt\n"), "{text}");
        // A second press changes nothing that is there.
        std::fs::write(dir.join(".gitignore"), "mine").unwrap();
        init(dir, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(".gitignore")).unwrap(), "mine");
    }
}
