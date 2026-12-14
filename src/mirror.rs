//! Design blocks as Markdown files in the project, `Docs/Blocks/<category>/<block>.md`, so git
//! and agents that see only the repository can read them. It goes one way: the block in the
//! database is the source. A file that was edited is never written over on its own; its text
//! can go into the Inbox as a proposal for the block.
//!
//! Nothing about these files is stored anywhere else: each names its block and version in its
//! first line, and the page `README.md` beside them names the categories left out.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use crate::app::{Notice, Prompt, State};
use crate::check::is_bare;
use crate::document::fingerprint_of;
use crate::exports::Body;
use crate::store::{Action, Block, Store, StoreError, block_status};
use crate::workspace::{Root, slashed};

/// The folder inside `Docs`.
const DIR: &str = "Blocks";
const INDEX: &str = "README.md";
const MARK: &str = "<!-- cedarhub:block ";
const INDEX_MARK: &str = "<!-- cedarhub:blocks ";
/// Categories that are not written until the user ticks them.
const QUIET: [&str; 2] = ["ideas", "palette"];
/// The name of the folder of blocks without a category.
const NO_CATEGORY: &str = "No category";
/// The most files that are looked at.
const MAX_FILES: usize = 4_000;

/// Whether a text is one of these files: what it says is in a block already.
pub fn is_mirror(text: &str) -> bool {
    text.starts_with(MARK) || text.starts_with(INDEX_MARK)
}

/// What writing would do with a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fate {
    /// Somebody edited it: it stays, until the edit is taken in or given up.
    Edited,
    /// A file that is not from a block stands at this name: it stays.
    Taken,
    New,
    Update,
    /// Its block was renamed, deleted, emptied or left out: it goes to the Trash.
    Gone,
    Same,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    /// The block; empty for the page of contents.
    pub id: String,
    pub fate: Fate,
    /// What would be written.
    text: String,
    /// For an edited file: the title and text it holds, and the version it was made from.
    pub edit: Option<(String, String, i64)>,
}

/// A category of the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    /// Blocks with something written, and without.
    pub full: usize,
    pub bare: usize,
    pub on: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub dir: PathBuf,
    pub groups: Vec<Group>,
    pub rows: Vec<Row>,
    /// The folder holds files of blocks already.
    pub used: bool,
}

impl Plan {
    pub fn count(&self, fate: Fate) -> usize {
        self.rows.iter().filter(|r| r.fate == fate).count()
    }
    /// Whether Write has anything to do.
    pub fn changes(&self) -> bool {
        self.rows.iter().any(|r| matches!(r.fate, Fate::New | Fate::Update | Fate::Gone))
    }
    /// What is out of date, in words; `None` when the files say what the blocks say.
    pub fn behind(&self) -> Option<String> {
        let blocks = |fate: Fate| self.rows.iter().filter(|r| r.fate == fate && !r.id.is_empty()).count();
        let parts: Vec<String> = [(Fate::Edited, "edited in the repository"), (Fate::Update, "changed"), (Fate::New, "not written yet"), (Fate::Gone, "no longer needed")].into_iter()
            .filter(|(fate, _)| blocks(*fate) > 0).map(|(fate, said)| format!("{} {said}", blocks(fate))).collect();
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

/// The dialog while it is open.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub plan: Plan,
    /// Categories left out, in lower case.
    pub left_out: BTreeSet<String>,
    /// Edited files the user gives up for the text of the block.
    pub over: BTreeSet<PathBuf>,
}

fn lower(name: &str) -> String {
    name.trim().to_lowercase()
}

/// `name` as the name of a file or folder on every system.
pub(crate) fn clean(name: &str) -> String {
    let name: String = name.trim().chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).take(80).collect();
    let name = name.trim_start_matches('.').trim_end_matches(['.', ' ']).trim().to_string();
    if name.is_empty() { "Untitled".to_string() } else { name }
}

/// A path as one may compare it where `A.md` and `a.md` are the same file.
fn folded(path: &Path) -> String {
    slashed(path).to_lowercase()
}

fn render(b: &Block) -> String {
    let category = if b.category.trim().is_empty() { NO_CATEGORY } else { b.category.trim() };
    let about = format!("{category}, {}", block_status(&b.status)).replace(['<', '>'], " ").replace("--", "-");
    let body = b.body_md.trim_matches('\n').trim_end();
    format!("{MARK}{} v{} -->\n<!-- {about}. Made by CedarHub from a design block, which is the source. -->\n# {}\n\n{body}\n", b.id, b.version, b.title.trim())
}

/// The block id, version, title and text a file names; `None` when it is not from a block.
fn parse(text: &str) -> Option<(String, i64, String, String)> {
    let (first, rest) = text.strip_prefix(MARK)?.split_once('\n')?;
    let (id, version) = first.trim_end().strip_suffix("-->")?.trim().rsplit_once(" v")?;
    // The second comment may be gone after an edit; the title too.
    let rest = match rest.trim_start_matches('\n') {
        r if r.starts_with("<!--") => r.split_once("-->").map_or(r, |(_, r)| r),
        r => r,
    }.trim_start_matches('\n');
    let (title, body) = match rest.strip_prefix("# ") {
        Some(r) => r.split_once('\n').unwrap_or((r, "")),
        None => ("", rest),
    };
    Some((id.to_string(), version.parse().ok()?, title.trim().to_string(), body.trim_matches('\n').trim_end().to_string()))
}

fn says(title: &str, body: &str, t: &str, b: &str) -> bool {
    title.trim() == t.trim() && body == b.replace('\r', "").trim_matches('\n').trim_end()
}

/// The first line of a text that says something, for the page of contents.
fn gist(body: &str) -> String {
    let line = body.lines().map(str::trim).find(|l| !l.starts_with(['#', '|', '`', '!', '<']) && !l.ends_with(':') && l.chars().any(char::is_alphanumeric)).unwrap_or_default();
    let line = line.trim_start_matches(['-', '*', '>', ' ']);
    let short: String = line.chars().take(140).collect();
    if short.len() < line.len() { format!("{}...", short.trim_end()) } else { short }
}

/// A category of the page of contents: its name, the blocks with their files, the empty ones.
type Page<'a> = (String, Vec<(&'a Block, PathBuf)>, Vec<&'a Block>);

fn index(groups: &[Page], left_out: &BTreeSet<String>) -> String {
    // `>` is escaped, so no name can end the comment.
    let names = serde_json::to_string(left_out).unwrap_or_default().replace('>', "\\u003e");
    let mut out = format!("{INDEX_MARK}{names} -->\n# Design blocks\n\nWritten by CedarHub from the design blocks of the project, one file for each. The block is the source: CedarHub writes this page anew every time, and takes an edit of a block's file in as a proposal.\n");
    for (name, full, bare) in groups {
        out.push_str(&format!("\n## {name}\n\n"));
        for (b, path) in full {
            let link = slashed(path).replace('%', "%25").replace(' ', "%20").replace('(', "%28").replace(')', "%29").replace('#', "%23");
            let said = gist(&b.body_md);
            let status = if b.status == "none" { String::new() } else { format!(" ({})", block_status(&b.status)) };
            out.push_str(&format!("- [{}]({link}){status}{}{said}\n", b.title.trim().replace(['[', ']'], " "), if said.is_empty() { "" } else { ": " }));
        }
        if !bare.is_empty() {
            out.push_str(&format!("{}Nothing written yet: {}.\n", if full.is_empty() { "" } else { "\n" }, bare.iter().map(|b| b.title.trim()).collect::<Vec<_>>().join(", ")));
        }
    }
    out
}

/// The Markdown files in `dir` and below it.
fn files(root: &Root, dir: &Path) -> Vec<(PathBuf, String)> {
    let (mut out, mut folders) = (Vec::new(), vec![dir.to_path_buf()]);
    while let Some(dir) = folders.pop() {
        for e in root.list(&dir).unwrap_or_default() {
            if e.is_dir {
                folders.push(e.rel);
            } else if out.len() < MAX_FILES && e.rel.extension().is_some_and(|x| x.eq_ignore_ascii_case("md")) {
                // One that cannot be read still holds its name.
                let text = root.read_text(&e.rel).map(|t| t.replace('\r', "")).unwrap_or_default();
                out.push((e.rel, text));
            }
        }
    }
    out
}

/// Compares the files with the blocks. `left_out` is what the user picked; without it, what the
/// page of contents says. Nothing is written here.
pub fn plan(root: &Root, store: &Store, left_out: Option<&BTreeSet<String>>, over: &BTreeSet<PathBuf>) -> Result<(Plan, BTreeSet<String>), StoreError> {
    let dir = root.required_dir("Docs").unwrap_or_else(|| PathBuf::from("Docs")).join(DIR);
    let there = files(root, &dir);
    let index_path = there.iter().map(|(p, _)| p.clone()).find(|p| folded(p) == folded(&dir.join(INDEX))).unwrap_or_else(|| dir.join(INDEX));
    let old_index = there.iter().find(|(p, _)| *p == index_path).map(|(_, t)| t.as_str());
    let left_out = left_out.cloned().unwrap_or_else(|| {
        old_index.and_then(|t| t.strip_prefix(INDEX_MARK)?.split_once(" -->")).and_then(|(names, _)| serde_json::from_str(names).ok())
            .unwrap_or_else(|| QUIET.map(str::to_string).into())
    });
    let blocks = store.blocks()?;

    // The blocks by category, in the order of the list.
    let mut groups: Vec<(String, Vec<&Block>)> = Vec::new();
    for b in &blocks {
        match groups.iter_mut().find(|(name, _)| lower(name) == lower(&b.category)) {
            Some((_, list)) => list.push(b),
            None => groups.push((b.category.trim().to_string(), vec![b])),
        }
    }
    // A folder that is there keeps its spelling.
    let folders: Vec<String> = root.list(&dir).unwrap_or_default().into_iter().filter(|e| e.is_dir).map(|e| e.name).collect();
    let mut want: BTreeMap<String, (PathBuf, &Block)> = BTreeMap::new();
    let (mut shown, mut pages) = (Vec::new(), Vec::new());
    for (name, list) in &groups {
        let on = !left_out.contains(&lower(name));
        let said = if name.is_empty() { NO_CATEGORY } else { name };
        let (mut full, mut bare) = (Vec::new(), Vec::new());
        let folder = dir.join(folders.iter().find(|f| lower(f) == lower(&clean(said))).cloned().unwrap_or_else(|| clean(said)));
        for b in list {
            if is_bare(&b.body_md) {
                bare.push(*b);
                continue;
            }
            let mut path = folder.join(format!("{}.md", clean(&b.title)));
            if want.contains_key(&folded(&path)) {
                path = folder.join(format!("{} ({}).md", clean(&b.title), b.id));
            }
            if on {
                // A name that differs only in case is the same file on most computers.
                let path = there.iter().map(|(p, _)| p).find(|p| folded(p) == folded(&path)).cloned().unwrap_or(path);
                full.push((*b, path.strip_prefix(&dir).unwrap_or(&path).to_path_buf()));
                want.insert(folded(&path), (path, *b));
            } else {
                full.push((*b, path));
            }
        }
        shown.push(Group { name: said.to_string(), full: full.len(), bare: bare.len(), on });
        if on {
            pages.push((said.to_string(), full, bare));
        }
    }

    let by_id: HashMap<&str, &Block> = blocks.iter().map(|b| (b.id.as_str(), b)).collect();
    let mut rows: Vec<Row> = Vec::new();
    let mut held: BTreeSet<String> = BTreeSet::new();
    for (path, text) in &there {
        if *path == index_path {
            continue;
        }
        let wanted = want.get(&folded(path)).map(|(_, b)| *b);
        let Some((id, version, title, body)) = parse(text) else {
            if let Some(b) = wanted {
                held.insert(b.id.clone());
                rows.push(Row { path: path.clone(), id: b.id.clone(), fate: Fate::Taken, text: String::new(), edit: None });
            }
            continue;
        };
        let untouched = over.contains(path)
            || store.exported_hash(&slashed(path))?.is_some_and(|hash| hash == fingerprint_of(text.as_bytes()))
            || by_id.get(id.as_str()).is_some_and(|b| says(&title, &body, &b.title, &b.body_md))
            || store.block_history(&id)?.iter().any(|v| v.version == version && says(&title, &body, &v.title, &v.body_md));
        if !untouched {
            held.insert(id.clone());
            // Another block may want this very name.
            held.extend(wanted.map(|b| b.id.clone()));
            rows.push(Row { path: path.clone(), id, fate: Fate::Edited, text: String::new(), edit: Some((title, body, version)) });
        } else if wanted.is_none() {
            rows.push(Row { path: path.clone(), id, fate: Fate::Gone, text: String::new(), edit: None });
        }
    }
    let used = old_index.is_some_and(|t| t.starts_with(INDEX_MARK)) || there.iter().any(|(_, t)| t.starts_with(MARK));
    for (path, b) in want.into_values().filter(|(_, b)| !held.contains(&b.id)) {
        let text = render(b);
        let fate = match there.iter().find(|(p, _)| *p == path) {
            None => Fate::New,
            Some((_, old)) if *old == text => Fate::Same,
            Some(_) => Fate::Update,
        };
        rows.push(Row { path, id: b.id.clone(), fate, text, edit: None });
    }
    let text = index(&pages, &left_out);
    let fate = match old_index {
        None => Fate::New,
        Some(old) if old == text => Fate::Same,
        Some(old) if old.starts_with(INDEX_MARK) => Fate::Update,
        Some(_) => Fate::Taken,
    };
    if used || !pages.is_empty() {
        rows.push(Row { path: index_path, id: String::new(), fate, text, edit: None });
    }
    rows.sort_by_key(|r| (r.fate, folded(&r.path)));
    Ok((Plan { dir, groups: shown, rows, used }, left_out))
}

impl State {
    /// Opens the dialog that writes the blocks as files.
    pub fn ask_mirror(&mut self) {
        if self.prompt.is_some() || self.root.is_none() {
            return;
        }
        self.mirror = Shown::default();
        if self.mirror_look(None) {
            self.prompt = Some(Prompt::Mirror);
        }
    }

    fn mirror_look(&mut self, left_out: Option<BTreeSet<String>>) -> bool {
        let (Some(root), Some(store)) = (&self.root, &self.store) else {
            self.notice = Some(Notice::Info("There are no design blocks yet.".to_string()));
            return false;
        };
        match plan(root, store, left_out.as_ref(), &self.mirror.over) {
            Ok((plan, left_out)) => {
                (self.mirror.plan, self.mirror.left_out) = (plan, left_out);
                true
            }
            Err(e) => {
                self.error(e);
                false
            }
        }
    }

    /// Takes a category in or leaves it out.
    pub fn mirror_group(&mut self, name: &str) {
        let name = if name == NO_CATEGORY { String::new() } else { lower(name) };
        let mut left_out = self.mirror.left_out.clone();
        if !left_out.remove(&name) {
            left_out.insert(name);
        }
        self.mirror_look(Some(left_out));
    }

    /// Gives up the edit of a file for the text of the block, or keeps it after all.
    pub fn mirror_over(&mut self, path: &Path) {
        if !self.mirror.over.remove(path) {
            self.mirror.over.insert(path.to_path_buf());
        }
        self.mirror_look(Some(self.mirror.left_out.clone()));
    }

    /// Whether the edit of this file waits in the Inbox.
    pub fn mirror_waits(&self, row: &Row) -> bool {
        row.edit.as_ref().is_some_and(|(_, body, _)| self.proposals.iter().any(|p| p.target.as_ref() == Some(&row.id) && p.body_md == *body))
    }

    /// Puts the text of an edited file into the Inbox, as a proposal for its block.
    pub fn mirror_take(&mut self, path: &Path) {
        let Some(row) = self.mirror.plan.rows.iter().find(|r| r.path == path).cloned() else { return };
        let (Some((title, body, version)), Some(b)) = (&row.edit, self.blocks.iter().find(|b| b.id == row.id)) else {
            return self.error("The block of this file is gone. Its text stays in the file.");
        };
        if self.mirror_waits(&row) {
            return;
        }
        let title = if title.is_empty() { b.title.clone() } else { title.clone() };
        let mut note = format!("The text of {}, edited in the repository.", slashed(path));
        if *version != b.version {
            note.push_str(&format!(" The file was made from version {version}, the block is at version {} now: look at what changed since.", b.version));
        }
        if self.db(|store| store.add_proposal("Repository file", Action::EditBlock, Some(&row.id), &title, body, &note)).is_some() {
            self.reload_records();
            self.notice = Some(Notice::Info(format!("The edit of \"{title}\" waits in the Inbox")));
        }
    }

    /// Writes the files of the plan shown.
    pub fn mirror_write(&mut self) {
        if self.prompt != Some(Prompt::Mirror) {
            return;
        }
        let before = self.mirror.plan.clone();
        if !self.mirror_look(Some(self.mirror.left_out.clone())) {
            return;
        }
        if self.mirror.plan != before {
            return self.error("The files changed since this list was made. Look at it again, then press Write.");
        }
        let Some(root) = self.root.clone() else { return };
        let (mut written, mut gone) = (0, 0);
        // New places first, then the old ones go: a stop in between loses nothing.
        let order = |r: &&Row| r.fate == Fate::Gone;
        for row in before.rows.iter().filter(|r| !order(r)).chain(before.rows.iter().filter(order)) {
            let done = match row.fate {
                Fate::New | Fate::Update => crate::exports::write(&root, &row.path, &Body::Text(row.text.clone())).map(|()| written += 1),
                Fate::Gone => root.delete(&row.path, self.delete).map(|()| gone += 1),
                _ => continue,
            };
            if let Err(e) = done {
                self.rebuild_rows();
                self.mirror_look(Some(self.mirror.left_out.clone()));
                return self.error(format!("{e}. {written} files were written before that."));
            }
            if row.fate != Fate::Gone {
                self.db(|store| store.set_exported_hash(&slashed(&row.path), &fingerprint_of(row.text.as_bytes())));
            }
        }
        self.prompt = None;
        self.rebuild_rows();
        let moved = if gone > 0 { format!(", {gone} old ones moved to {}", crate::paths::TRASH) } else { String::new() };
        self.notice = Some(Notice::Info(format!("Blocks written to {}: {written} files{moved}", slashed(&before.dir))));
        if self.check.report.is_some() {
            self.check_start();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn rows(plan: &Plan) -> Vec<(String, Fate)> {
        plan.rows.iter().map(|r| (slashed(r.path.strip_prefix(&plan.dir).unwrap()), r.fate)).collect()
    }
    fn write(root: &Root, plan: &Plan) {
        for r in plan.rows.iter().filter(|r| matches!(r.fate, Fate::New | Fate::Update)) {
            crate::exports::write(root, &r.path, &Body::Text(r.text.clone())).unwrap();
        }
        for r in plan.rows.iter().filter(|r| r.fate == Fate::Gone) {
            root.delete(&r.path, crate::workspace::Delete::Permanent).unwrap();
        }
    }

    #[test]
    fn a_file_says_what_its_block_says() {
        let b = Block { id: "a-1".into(), title: "Night watch".into(), category: "Mech --> x".into(), status: "draft".into(), body_md: "\n## Rules\n\nEight hours.\n\n".into(), version: 3 };
        let text = render(&b);
        assert!(is_mirror(&text) && text.matches("-->").count() == 2, "{text}");
        assert_eq!(parse(&text).unwrap(), ("a-1".to_string(), 3, "Night watch".to_string(), "## Rules\n\nEight hours.".to_string()));
        assert_eq!(parse("# Night watch\n"), None);
        assert_eq!((clean("a/b: c?. "), clean(".."), gist("# H\nType:\n- The [[lamp]]\n")), ("a-b- c-".to_string(), "Untitled".to_string(), "The [[lamp]]".to_string()));
    }

    #[test]
    fn files_follow_their_blocks_and_edits_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("docs")).unwrap();
        let root = Root::open(dir.path()).unwrap();
        let store = Store::create(&root).unwrap();
        let save = |id: &str, title: &str, body: &str| {
            let b = store.blocks().unwrap().into_iter().find(|b| b.id == id).unwrap();
            store.save_block(&Block { title: title.into(), body_md: body.into(), ..b }).unwrap();
        };
        let watch = store.add_block_with("Night watch", "Mechanics", "Eight hours.").unwrap();
        let russell = store.add_block_with("Russell", "Characters", "An opossum.").unwrap();
        store.add_block_with("russell", "characters", "Another one.").unwrap();
        store.add_block_with("Gate", "Places", "## What it is\n").unwrap();
        store.add_block_with("Fog", "Ideas", "It comes back.").unwrap();
        let look = || plan(&root, &store, None, &BTreeSet::new()).unwrap().0;

        let first = look();
        assert!(!first.used && first.dir == Path::new("docs/Blocks"));
        assert_eq!(first.rows.len(), 4, "{:?}", rows(&first));
        assert!(first.rows.iter().all(|r| r.fate == Fate::New));
        assert_eq!(first.groups.iter().filter(|g| !g.on).map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Ideas"]);
        write(&root, &first);
        let page = fs::read_to_string(dir.path().join("docs/Blocks/README.md")).unwrap();
        assert!(page.contains("[Night watch](Mechanics/Night%20watch.md): Eight hours.") && page.contains("Nothing written yet: Gate.") && !page.contains("Fog"), "{page}");
        assert!(look().rows.iter().all(|r| r.fate == Fate::Same) && look().behind().is_none());

        // A new text and a new name: the file is written at its new place, the old one goes.
        save(&watch, "Night watch", "Nine hours.");
        save(&russell, "Russell the opossum", "An opossum.");
        let next = look();
        assert!(rows(&next).contains(&("Mechanics/Night watch.md".to_string(), Fate::Update)) && rows(&next).contains(&("Characters/Russell the opossum.md".to_string(), Fate::New)), "{:?}", rows(&next));
        write(&root, &next);
        assert!(look().rows.iter().all(|r| r.fate == Fate::Same), "{:?}", rows(&look()));

        // An edit in the repository is held, also when the block moves on or is renamed.
        let file = dir.path().join("docs/Blocks/Mechanics/Night watch.md");
        fs::write(&file, fs::read_to_string(&file).unwrap().replace("Nine", "Ten")).unwrap();
        save(&watch, "The watch", "Nine hours and a half.");
        let held = look();
        let row = held.rows.iter().find(|r| r.fate == Fate::Edited).unwrap();
        assert_eq!(row.edit, Some(("Night watch".to_string(), "Ten hours.".to_string(), 2)));
        assert!(!rows(&held).iter().any(|(p, _)| p.contains("The watch")), "{:?}", rows(&held));
        assert!(held.behind().unwrap().starts_with("1 edited in the repository"));
        // Given up, it goes the usual way.
        let given = plan(&root, &store, None, &[row.path.clone()].into()).unwrap().0;
        assert!(rows(&given).contains(&("Mechanics/Night watch.md".to_string(), Fate::Gone)) && rows(&given).contains(&("Mechanics/The watch.md".to_string(), Fate::New)));
        // Taken in, the file is no edit any more.
        save(&watch, "Night watch", "Ten hours.");
        assert!(rows(&look()).contains(&("Mechanics/Night watch.md".to_string(), Fate::Update)));

        // A file of the user's own at the name of a block stays.
        fs::write(&file, "# My notes\n").unwrap();
        assert!(rows(&look()).contains(&("Mechanics/Night watch.md".to_string(), Fate::Taken)));
        // A category left out is remembered by the page, and its files go.
        let left: BTreeSet<String> = ["characters".to_string()].into();
        let (less, _) = plan(&root, &store, Some(&left), &BTreeSet::new()).unwrap();
        assert_eq!(less.count(Fate::Gone), 2, "{:?}", rows(&less));
        write(&root, &less);
        assert_eq!(plan(&root, &store, None, &BTreeSet::new()).unwrap().1, left);
    }
}
