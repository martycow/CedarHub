//! The commits of the game's repository, read with the user's own `git`. Only `git log` is
//! run: nothing is fetched, and the repository is never changed.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::workspace::Root;

/// The most commits read at once.
pub const MAX_COMMITS: usize = 400;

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
            tasks: task_numbers(&format!("{subject}\n{body}")),
        })
    }).collect()
}

const FORMAT: &str = "--pretty=format:%h%x1f%ad%x1f%an%x1f%s%x1f%b%x1e";

/// The newest commits of the repository at `repo`, newest first: those of the checked-out
/// branch. `since` (`YYYY-MM-DD`) leaves out older ones.
pub fn read(repo: &Path, since: Option<&str>) -> Result<Vec<Commit>, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(repo).args(["log", FORMAT, "--date=format-local:%Y-%m-%d %H:%M", "-n", &MAX_COMMITS.to_string()]);
    if let Some(day) = since {
        cmd.arg(format!("--since={day} 00:00"));
    }
    let output = cmd.env("PATH", std::env::join_paths(crate::paths::program_dirs(&[])).unwrap_or_default())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .output().map_err(|e| format!("Cannot run git: {e}"))?;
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
}
