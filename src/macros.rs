//! The user's own scripts and macros. Both lie next to `settings.toml`, not in a project: the
//! scripts as files in `scripts/`, the macros in one list. A macro is a row of things the
//! palette can do, and scripts. No UI.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::app::{ACTS, Act, Tab};
use crate::bench::Tool;

pub const SCRIPTS: &str = "scripts";
pub const FILE: &str = "macros.json";
pub const MAX_SCRIPTS: usize = 200;
pub const MAX_MACROS: usize = 100;
pub const MAX_STEPS: usize = 50;
const MAX_BYTES: u64 = 512 * 1024;
const MAX_NAME: usize = 48;

/// What runs a script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    /// JavaScript, in the sandbox of the playground.
    Js,
    /// The shell of the system, in a terminal, with everything the user may do.
    Shell,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::Js, Lang::Shell];

    pub fn of(name: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|l| name.to_lowercase().ends_with(&format!(".{}", l.ext())))
    }

    pub fn ext(self) -> &'static str {
        match self {
            Lang::Js => "js",
            Lang::Shell => if cfg!(windows) { "ps1" } else { "sh" },
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Lang::Js => "JavaScript",
            Lang::Shell => if cfg!(windows) { "PowerShell" } else { "Shell" },
        }
    }

    /// What a new script begins with.
    pub fn first(self) -> &'static str {
        match self {
            Lang::Js => "const cedar = require(\"cedar\");\n\nconsole.log(`${cedar.files().length} files in the project`);\n",
            Lang::Shell => if cfg!(windows) { "# Runs in the project folder.\ngit status --short\n" } else { "#!/bin/sh\n# Runs in the project folder, which is also in $CEDARHUB_PROJECT.\nset -e\ngit status --short\n" },
        }
    }
}

/// One thing a macro does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Act(Act),
    Tab(Tab),
    Tool(Tool),
    Script(String),
}

impl Step {
    /// How it stands in the file. Commands go by their names in the code, which a new version
    /// keeps; a step this version does not know is dropped when the list is read.
    fn word(&self) -> String {
        match self {
            Step::Act(act) => format!("do:{act:?}"),
            Step::Tab(tab) => format!("go:{}", tab.id()),
            Step::Tool(tool) => format!("tool:{}", tool.id()),
            Step::Script(name) => format!("script:{name}"),
        }
    }

    fn read(word: &str) -> Option<Step> {
        let (kind, rest) = word.split_once(':')?;
        match kind {
            "do" => ACTS.iter().map(|(act, _, _)| *act).find(|a| format!("{a:?}") == rest).map(Step::Act),
            "go" => Tab::ALL.into_iter().find(|t| t.id() == rest).map(Step::Tab),
            "tool" => Tool::all().find(|t| t.id() == rest).map(Step::Tool),
            "script" => (check_name(rest).is_ok() && Lang::of(rest).is_some()).then(|| Step::Script(rest.to_string())),
            _ => None,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Step::Act(act) => ACTS.iter().find(|(a, _, _)| a == act).map_or_else(String::new, |(_, name, _)| name.to_string()),
            Step::Tab(tab) => format!("Go to {}", tab.label()),
            Step::Tool(tool) => format!("Open the tool {}", tool.label()),
            Step::Script(name) => format!("Run {name}"),
        }
    }

    /// The words it is found by besides its label.
    pub fn words(&self) -> &'static str {
        match self {
            Step::Act(act) => ACTS.iter().find(|(a, _, _)| a == act).map_or("", |(_, _, words)| words),
            Step::Tool(tool) => tool.words(),
            _ => "",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Macro {
    pub name: String,
    pub steps: Vec<Step>,
}

/// A name as a file name, or why it cannot be one.
pub fn check_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() { return Err("Give it a name.".to_string()); }
    if name.chars().count() > MAX_NAME { return Err(format!("A name is at most {MAX_NAME} characters.")); }
    if name.starts_with(['.', '-']) || name.ends_with('.') || name.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c)) {
        return Err("A name cannot start with a dot or a dash, or hold / \\ : * ? \" < > |.".to_string());
    }
    Ok(name.to_string())
}

/// Writes a file of CedarHub's own folder whole: beside it first, then in its place.
pub fn put(path: &Path, text: &str) -> Result<(), String> {
    let cannot = |e: std::io::Error| format!("Cannot write {}: {e}", path.display());
    if let Some(dir) = path.parent() { fs::create_dir_all(dir).map_err(cannot)?; }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let part = path.with_file_name(format!("{name}.part"));
    fs::write(&part, text).map_err(cannot)?;
    fs::rename(&part, path).map_err(cannot)
}

/// The scripts in the folder, by name.
pub fn scripts(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir.join(SCRIPTS)) else { return Vec::new() };
    let mut out: Vec<String> = entries.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| Lang::of(name).is_some() && check_name(name).is_ok()).collect();
    out.sort_by_key(|n| n.to_lowercase());
    out.truncate(MAX_SCRIPTS);
    out
}

pub fn script_path(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let name = check_name(name)?;
    if Lang::of(&name).is_none() { return Err("This is no script CedarHub runs.".to_string()); }
    Ok(dir.join(SCRIPTS).join(name))
}

pub fn read_script(dir: &Path, name: &str) -> Result<String, String> {
    let path = script_path(dir, name)?;
    let cannot = |e: std::io::Error| format!("Cannot read {name}: {e}");
    if fs::metadata(&path).map_err(cannot)?.len() > MAX_BYTES { return Err(format!("{name} is too long for a script.")); }
    fs::read_to_string(&path).map_err(cannot)
}

/// Saves a script; `new` refuses a name that is taken.
pub fn save_script(dir: &Path, name: &str, text: &str, new: bool) -> Result<(), String> {
    let path = script_path(dir, name)?;
    if new && path.exists() { return Err(format!("There is a script {name} already.")); }
    if text.len() as u64 > MAX_BYTES { return Err("This is too long for a script.".to_string()); }
    put(&path, text)
}

pub fn delete_script(dir: &Path, name: &str) -> Result<(), String> {
    fs::remove_file(script_path(dir, name)?).map_err(|e| format!("Cannot delete {name}: {e}"))
}

/// The macros. A missing file gives none; a broken one says so, so that it is not written over.
pub fn load(dir: &Path) -> Result<Vec<Macro>, String> {
    let path = dir.join(FILE);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
    };
    let list: Value = serde_json::from_str(&text).map_err(|e| format!("{} cannot be read: {e}", path.display()))?;
    Ok(list.as_array().into_iter().flatten().take(MAX_MACROS).filter_map(|v| Some(Macro {
        name: check_name(v.get("name")?.as_str()?).ok()?,
        steps: v.get("steps")?.as_array()?.iter().filter_map(|s| Step::read(s.as_str()?)).take(MAX_STEPS).collect(),
    })).collect())
}

pub fn store(dir: &Path, macros: &[Macro]) -> Result<(), String> {
    let list: Vec<Value> = macros.iter().map(|m| json!({ "name": m.name, "steps": m.steps.iter().map(Step::word).collect::<Vec<_>>() })).collect();
    put(&dir.join(FILE), &serde_json::to_string_pretty(&list).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_is_written_and_read() {
        let steps: Vec<Step> = ACTS.iter().map(|(a, _, _)| Step::Act(*a)).chain(Tab::ALL.map(Step::Tab)).chain(Tool::all().map(Step::Tool)).chain([Step::Script("a b.sh".into()), Step::Script("x.js".into())]).collect();
        for step in &steps {
            if matches!(step, Step::Script(n) if cfg!(windows) && n.ends_with(".sh")) { continue; }
            assert_eq!(Step::read(&step.word()).as_ref(), Some(step));
            assert!(!step.label().is_empty());
        }
        assert_eq!(Step::read("script:../x.sh"), None);
        assert_eq!(Step::read("do:Explode"), None);
    }

    #[test]
    fn scripts_and_macros_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert!(scripts(dir).is_empty() && load(dir).unwrap().is_empty());
        save_script(dir, "count.js", "1", true).unwrap();
        assert!(save_script(dir, "count.js", "2", true).is_err(), "a new one takes no name that is there");
        save_script(dir, "count.js", "3", false).unwrap();
        assert_eq!(read_script(dir, "count.js").unwrap(), "3");
        for name in ["../x.js", "a/b.js", "x.exe", "", ".x.js", "-rf.js"] { assert!(save_script(dir, name, "", true).is_err(), "{name}"); }
        fs::write(dir.join(SCRIPTS).join("notes.txt"), "").unwrap();
        assert_eq!(scripts(dir), ["count.js"]);
        let macros = vec![Macro { name: "Morning".into(), steps: vec![Step::Tab(Tab::Tasks), Step::Script("count.js".into())] }];
        store(dir, &macros).unwrap();
        assert_eq!(load(dir).unwrap(), macros);
        fs::write(dir.join(FILE), "[{").unwrap();
        assert!(load(dir).is_err());
        delete_script(dir, "count.js").unwrap();
        assert!(scripts(dir).is_empty());
    }
}
