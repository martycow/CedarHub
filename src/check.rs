//! The project check: loose ends found by plain rules, without AI. The same report is shown in
//! Stats and answered to MCP clients. It only reads; what the user waves off stays away.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::document::{self, Export};
use crate::find::{self, Files, Ref};
use crate::store::{Kind, Store, StoreError};
use crate::workspace::{self, Root};

/// How long a task may be in progress without a change.
pub const IDLE_DAYS: i64 = 14;
/// Files with the same content are looked for among files from this size on, and at most this
/// many bytes are read for it.
const TWIN_BYTES: u64 = 4 * 1024;
const TWIN_READ: u64 = 512 * 1024 * 1024;
const TWIN_FILE: u64 = 128 * 1024 * 1024;

/// What a finding is about, the most pressing first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    LostPicture,
    BrokenPicture,
    BrokenLink,
    UnityMissing,
    Overdue,
    StaleDocument,
    OldExport,
    Twin,
    Idle,
    EmptyMilestone,
    Bare,
    Loose,
    SameFile,
    UnityUnused,
    Leftover,
}

impl Rule {
    pub const ALL: [Rule; 15] = [Rule::LostPicture, Rule::BrokenPicture, Rule::BrokenLink, Rule::UnityMissing, Rule::Overdue, Rule::StaleDocument, Rule::OldExport, Rule::Twin, Rule::Idle, Rule::EmptyMilestone, Rule::Bare, Rule::Loose, Rule::SameFile, Rule::UnityUnused, Rule::Leftover];

    pub fn id(self) -> &'static str {
        match self {
            Rule::LostPicture => "lost_picture",
            Rule::BrokenPicture => "broken_picture",
            Rule::BrokenLink => "broken_link",
            Rule::UnityMissing => "unity_missing_reference",
            Rule::Overdue => "overdue",
            Rule::StaleDocument => "stale_document",
            Rule::OldExport => "old_export",
            Rule::Twin => "two_texts",
            Rule::Idle => "idle_task",
            Rule::EmptyMilestone => "empty_milestone",
            Rule::Bare => "empty_block",
            Rule::Loose => "block_in_no_document",
            Rule::SameFile => "same_file",
            Rule::UnityUnused => "unity_unused_asset",
            Rule::Leftover => "leftover_file",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Rule::LostPicture => "Pictures gone from boards",
            Rule::BrokenPicture => "Pictures a text cannot find",
            Rule::BrokenLink => "Links to nothing",
            Rule::UnityMissing => "Unity: references to something gone",
            Rule::Overdue => "Overdue tasks",
            Rule::StaleDocument => "Design documents behind their blocks",
            Rule::OldExport => "Exported files out of date",
            Rule::Twin => "One name, two different texts",
            Rule::Idle => "In progress, but untouched",
            Rule::EmptyMilestone => "Milestones without tasks",
            Rule::Bare => "Blocks with nothing written",
            Rule::Loose => "Blocks in no design document",
            Rule::SameFile => "The same file more than once",
            Rule::UnityUnused => "Unity: assets nothing uses",
            Rule::Leftover => "Leftover files",
        }
    }

    pub fn advice(self) -> &'static str {
        match self {
            Rule::LostPicture => "The file was renamed, moved or deleted outside CedarHub. Put it back, or take the picture off.",
            Rule::BrokenPicture => "The path in the text leads to no file of the project.",
            Rule::BrokenLink => "No block, task, document or file goes by this name.",
            Rule::UnityMissing => "A script, a picture or another asset was deleted, or its .meta file was lost. Unity shows it as Missing.",
            Rule::Overdue => "Do it, move the date, or let it go.",
            Rule::StaleDocument => "Open it and press \"Update all\" to take the newest versions.",
            Rule::OldExport => "Write them again, so the files say what the documents and blocks say.",
            Rule::Twin => "A block and a file with the same name say different things. Keep one, or make one link to the other.",
            Rule::Idle => "Go on with it, or put it back into To do.",
            Rule::EmptyMilestone => "Put tasks under it, or it says nothing about how far it is.",
            Rule::Bare => "Only headings, or nothing at all. Write a line, or delete it until it matters.",
            Rule::Loose => "Written, but not part of any GDD.",
            Rule::SameFile => "The same bytes under several names take space and drift apart later.",
            Rule::UnityUnused => "No scene, setting or Resources folder leads to them. Code that loads an asset by its path is not seen, so look before you delete, and delete in Unity.",
            Rule::Leftover => "Copies an application left behind. Delete them when you do not need them.",
        }
    }

    /// Whether something is wrong, and not only worth a look.
    pub fn wrong(self) -> bool {
        self <= Rule::OldExport
    }
}

/// Where a finding is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    Ref(Ref),
    /// The blocks written as Markdown files.
    Mirror,
    /// A thing on a board or (`map`) a world map.
    Board { map: bool, board: String, item: i64 },
}

/// One loose end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub rule: Rule,
    /// The same for the same finding from run to run, so the user can wave it off.
    pub key: String,
    /// What it is about: a title or a path.
    pub what: String,
    pub detail: String,
    pub at: At,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub findings: Vec<Finding>,
    /// How many were waved off by the user and are not in `findings`.
    pub skipped: usize,
    /// Parts that were not looked at, and why.
    pub notes: Vec<String>,
    /// Who uses whom in the Unity project, when there is one.
    pub unity: Option<crate::refs::Refs>,
}

impl Report {
    pub fn of(&self, rule: Rule) -> impl Iterator<Item = &Finding> {
        self.findings.iter().filter(move |f| f.rule == rule)
    }

    pub fn wrong(&self) -> usize {
        self.findings.iter().filter(|f| f.rule.wrong()).count()
    }
}

/// Whether a Markdown text says nothing: headings, marks and empty fields only.
pub fn is_bare(text: &str) -> bool {
    let mut fenced = false;
    !text.lines().any(|line| {
        let line = line.trim();
        if line.starts_with("```") {
            fenced = !fenced;
            return false;
        }
        if fenced {
            return !line.is_empty();
        }
        !line.starts_with('#') && line.trim_start_matches(['-', '*', '>', '+', '[', ']', ' ', '|', ':']).chars().any(char::is_alphanumeric)
            // `Type:` and the like wait to be filled in.
            && !line.ends_with(':')
    })
}

/// The pictures a Markdown text shows, as they are written, outside of code.
pub fn pictures(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        if fenced {
            continue;
        }
        let mut rest = line;
        while let Some(at) = rest.find("![") {
            rest = &rest[at + 2..];
            let Some(open) = rest.find("](") else { break };
            let after = &rest[open + 2..];
            let Some(end) = after.find(')') else { break };
            // A title may stand after the path.
            let src = after[..end].split(" \"").next().unwrap_or_default().trim().trim_start_matches('<').trim_end_matches('>').to_string();
            if !src.is_empty() && !out.contains(&src) {
                out.push(src);
            }
            rest = &after[end..];
        }
    }
    out
}

/// A text without what does not change its meaning, to tell whether two say the same.
fn plain(title: &str, text: &str) -> String {
    let title = title.to_lowercase();
    text.lines().map(|l| l.trim_matches(|c: char| c.is_whitespace() || "#*_->".contains(c)).to_lowercase())
        .filter(|l| !l.is_empty() && *l != title).collect::<Vec<_>>().join("\n")
}

fn is_leftover(rel: &Path) -> bool {
    let name = rel.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let end = name.rsplit('.').next().unwrap_or_default();
    name.ends_with('~') || ["bak", "orig", "tmp", "swp", "part"].contains(&end) || end.strip_prefix("blend").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Looks through the project. `store` is its database, when it has one.
pub fn run(root: &Root, store: Option<&Store>) -> Result<Report, StoreError> {
    let files = find::scan(root);
    let mut out = Report::default();
    if files.paths.len() >= find::LISTED_FILES {
        out.notes.push(format!("The project has more than {} files; only the first ones were looked at.", find::LISTED_FILES));
    }
    let game = crate::unity::project_dirs(root);
    let outside_game = |rel: &Path| !game.iter().any(|dir| rel.starts_with(dir));
    let mut skips = Vec::new();
    if let Some(store) = store {
        records(root, store, &files, &mut out.findings)?;
        skips = store.check_skips()?;
    } else {
        texts(root, &files, &[], &[], &[], &mut out.findings);
    }
    for rel in files.paths.iter().filter(|p| is_leftover(p) && outside_game(p)) {
        let detail = root.size(rel).map(crate::stats::size).unwrap_or_default();
        out.findings.push(of_file(Rule::Leftover, rel, "", detail));
    }
    if !twins(root, &files, outside_game, &mut out.findings) {
        out.notes.push("Not every file was compared with the others: the large ones would take too long.".to_string());
    }
    if let Some(refs) = crate::refs::read(root) {
        for a in refs.assets.iter().filter(|a| !a.missing.is_empty()) {
            let ids: Vec<&str> = a.missing.iter().map(|(id, _)| id.as_str()).collect();
            let mut places: Vec<&str> = a.missing.iter().map(|(id, place)| if place.is_empty() { id.as_str() } else { place.as_str() }).collect();
            places.dedup();
            let more = places.len().saturating_sub(5);
            places.truncate(5);
            out.findings.push(of_file(Rule::UnityMissing, &a.path, &ids.join("|"), format!("{}{}", places.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() })));
        }
        let mut unused: Vec<_> = refs.unused().collect();
        unused.sort_by_key(|a| std::cmp::Reverse(a.bytes));
        for a in unused {
            out.findings.push(of_file(Rule::UnityUnused, &a.path, "", crate::stats::size(a.bytes)));
        }
        out.notes.extend(refs.notes.iter().map(|n| format!("Unity: {n}")));
        out.unity = Some(refs);
    }
    let before = out.findings.len();
    out.findings.retain(|f| !skips.contains(&f.key));
    out.skipped = before - out.findings.len();
    out.findings.sort_by_key(|f| f.rule);
    Ok(out)
}

fn of_file(rule: Rule, rel: &Path, more: &str, detail: String) -> Finding {
    let what = workspace::slashed(rel);
    Finding { rule, key: format!("{}:{what}:{more}", rule.id()), what, detail, at: At::Ref(Ref::File(rel.to_path_buf())) }
}

fn records(root: &Root, store: &Store, files: &Files, out: &mut Vec<Finding>) -> Result<(), StoreError> {
    let (tasks, blocks, documents, today) = (store.tasks()?, store.blocks()?, store.documents()?, store.today()?);
    texts(root, files, &blocks, &tasks, &documents, out);
    let record = |rule: Rule, kind: Kind, id: &str, title: &str, detail: String| Finding { rule, key: format!("{}:{id}", rule.id()), what: title.to_string(), detail, at: At::Ref(Ref::Record(kind, id.to_string())) };

    let idle: HashMap<String, i64> = store.days_untouched()?.into_iter().collect();
    for t in tasks.iter().filter(|t| t.status != "done") {
        if let Some(due) = t.due_date.as_deref().filter(|d| *d < today.as_str()) {
            // A new date is a new finding.
            let mut f = record(Rule::Overdue, Kind::Task, &t.id, &t.title, format!("Due {due}"));
            f.key.push_str(&format!(":{due}"));
            out.push(f);
        }
        if let Some(days) = idle.get(&t.id).filter(|d| t.status == "doing" && **d >= IDLE_DAYS) {
            out.push(record(Rule::Idle, Kind::Task, &t.id, &t.title, format!("No change for {days} days")));
        }
        if t.milestone && !tasks.iter().any(|u| u.goal.as_ref() == Some(&t.id) || u.parent.as_ref() == Some(&t.id)) {
            out.push(record(Rule::EmptyMilestone, Kind::Task, &t.id, &t.title, t.due_date.as_deref().map_or("No date either".to_string(), |d| format!("Due {d}"))));
        }
    }

    let mut used: Vec<String> = Vec::new();
    for d in &documents {
        let at = At::Ref(Ref::Document(d.id.clone()));
        let finding = |rule: Rule, more: &str, detail: String| Finding { rule, key: format!("{}:{}:{more}", rule.id(), d.id), what: d.title.clone(), detail, at: at.clone() };
        let sections = store.sections(&d.id)?;
        used.extend(sections.iter().map(|s| s.block_id.clone()));
        let old: Vec<&str> = sections.iter().filter(|s| s.stale()).map(|s| s.title.as_str()).collect();
        if !old.is_empty() {
            out.push(finding(Rule::StaleDocument, &old.join("|"), format!("{} of {} sections: {}", old.len(), sections.len(), old.join(", "))));
        }
        if let Some((path, hash)) = &d.exported {
            let now = document::assemble(&d.title, &sections);
            let on_disk = root.read_text(Path::new(path)).ok();
            let why = match document::export_state(Some(hash), on_disk.as_deref(), &now) {
                Export::Never | Export::Current => continue,
                Export::Behind => "The document changed after the export",
                Export::Edited => "The file was changed after the export",
                Export::Missing => "The file is gone",
            };
            out.push(finding(Rule::OldExport, why, format!("{why}: {path}")));
        }
    }
    let (mirror, _) = crate::mirror::plan(root, store, None, &Default::default())?;
    if let Some(behind) = mirror.behind().filter(|_| mirror.used) {
        // Other blocks, or other versions of them, are another finding.
        let mut state: Vec<String> = blocks.iter().map(|b| format!("{}{}", b.id, b.version)).collect();
        state.sort();
        let what = workspace::slashed(&mirror.dir);
        out.push(Finding { rule: Rule::OldExport, key: format!("{}:{what}:{}", Rule::OldExport.id(), document::fingerprint(&format!("{state:?}{behind}"))), what, detail: format!("Blocks: {behind}"), at: At::Mirror });
    }
    let exports: Vec<&str> = documents.iter().filter_map(|d| Some(d.exported.as_ref()?.0.as_str())).collect();
    for b in &blocks {
        let bare = is_bare(&b.body_md);
        let quiet = ["ideas", "decisions", "palette", "resource"].contains(&b.category.trim().to_lowercase().as_str());
        if bare && !quiet {
            out.push(record(Rule::Bare, Kind::Block, &b.id, &b.title, b.category.clone()));
        } else if !documents.is_empty() && !used.contains(&b.id) && !quiet {
            out.push(record(Rule::Loose, Kind::Block, &b.id, &b.title, b.category.clone()));
        }
        let twin = files.texts.iter().find(|(rel, _)| find::file_title(rel).trim().to_lowercase().replace(['_', '-'], " ") == b.title.trim().to_lowercase().replace(['_', '-'], " ") && !exports.contains(&workspace::slashed(rel).as_str()));
        if let Some((rel, text)) = twin.filter(|(_, text)| !bare && plain(&b.title, text) != plain(&b.title, &b.body_md)) {
            let words = |text: &str| text.split_whitespace().count();
            let mut f = record(Rule::Twin, Kind::Block, &b.id, &b.title, format!("The block has {} words, {} has {}", words(&b.body_md), workspace::slashed(rel), words(text)));
            f.key.push_str(&format!(":{}", workspace::slashed(rel)));
            out.push(f);
        }
    }

    for kind in ["board", "map"] {
        for board in store.boards(kind)? {
            for item in store.board_items(&board.id)?.into_iter().filter(|i| i.kind == "image") {
                if !root.path().join(&item.target).is_file() {
                    out.push(Finding { rule: Rule::LostPicture, key: format!("{}:{}:{}", Rule::LostPicture.id(), board.id, item.target), what: item.target.clone(), detail: format!("On {}", board.title), at: At::Board { map: kind == "map", board: board.id.clone(), item: item.id } });
                }
            }
        }
    }
    Ok(())
}

/// The links and pictures of every text.
fn texts(root: &Root, files: &Files, blocks: &[crate::store::Block], tasks: &[crate::store::Task], documents: &[crate::store::Document], out: &mut Vec<Finding>) {
    let all = files.texts.iter().map(|(rel, text)| (Ref::File(rel.clone()), workspace::slashed(rel), rel.parent().unwrap_or(Path::new("")).to_path_buf(), text.as_str()))
        .chain(tasks.iter().map(|t| (Ref::Record(Kind::Task, t.id.clone()), t.title.clone(), PathBuf::new(), t.notes_md.as_str())))
        .chain(blocks.iter().map(|b| (Ref::Record(Kind::Block, b.id.clone()), b.title.clone(), PathBuf::new(), b.body_md.as_str())));
    for (at, what, dir, text) in all {
        let id = match &at {
            Ref::File(rel) => workspace::slashed(rel),
            Ref::Record(_, id) | Ref::Document(id) => id.clone(),
        };
        let mut push = |rule: Rule, name: &str| out.push(Finding { rule, key: format!("{}:{id}:{name}", rule.id()), what: what.clone(), detail: name.to_string(), at: At::Ref(at.clone()) });
        for name in find::wiki_links(text) {
            if find::resolve(&name, blocks, tasks, documents, &files.paths).is_none() {
                push(Rule::BrokenLink, &name);
            }
        }
        for src in pictures(text) {
            if src.contains("://") || src.starts_with("data:") || src.starts_with('/') {
                continue;
            }
            let path = src.replace("%20", " ");
            let there = [workspace::normalize(&dir.join(&path)), workspace::normalize(Path::new(&path))].into_iter().flatten().any(|rel| root.path().join(rel).is_file());
            if !there {
                push(Rule::BrokenPicture, &src);
            }
        }
    }
}

/// Files with the same bytes, outside the game's folder, where copies are made on purpose.
/// `false` when not all could be read.
fn twins(root: &Root, files: &Files, outside_game: impl Fn(&Path) -> bool, out: &mut Vec<Finding>) -> bool {
    let mut sizes: BTreeMap<u64, Vec<&PathBuf>> = BTreeMap::new();
    for rel in files.paths.iter().filter(|p| outside_game(p) && !is_leftover(p)) {
        if let Some(size) = root.size(rel).filter(|n| *n >= TWIN_BYTES) {
            sizes.entry(size).or_default().push(rel);
        }
    }
    let (mut left, mut whole) = (TWIN_READ, true);
    for (size, same) in sizes.into_iter().filter(|(_, same)| same.len() > 1) {
        let need = size * same.len() as u64;
        if size > TWIN_FILE || need > left {
            whole = false;
            continue;
        }
        left -= need;
        let mut groups: BTreeMap<String, Vec<&PathBuf>> = BTreeMap::new();
        for rel in same {
            if let Ok(bytes) = root.read_bytes(rel, TWIN_FILE) {
                groups.entry(document::fingerprint_of(&bytes)).or_default().push(rel);
            }
        }
        for same in groups.into_values().filter(|g| g.len() > 1) {
            let others: Vec<String> = same[1..].iter().map(|p| workspace::slashed(p)).collect();
            out.push(of_file(Rule::SameFile, same[0], &others.join("|"), format!("{} each, also as {}", crate::stats::size(size), others.join(", "))));
        }
    }
    whole
}

/// The check as the window holds it.
#[derive(Default)]
pub struct Checking {
    pub report: Option<Report>,
    pub error: Option<String>,
    /// Stats shows the check and not the numbers.
    pub shown: bool,
    /// The rules whose findings are all shown.
    pub whole: std::collections::BTreeSet<Rule>,
    pub answer: rune::Latest<Result<Report, String>>,
    /// When the last look began.
    begun: Option<std::time::Instant>,
}

impl Checking {
    /// How many findings of one rule show before "more".
    pub const FIRST: usize = 6;

    /// Whether the report is old enough to look again unasked. Walking the packages of Unity
    /// takes seconds on a cold disk, so it is not done at every visit of the Overview.
    pub fn old(&self) -> bool {
        self.begun.is_none_or(|at| at.elapsed().as_secs() > 300)
    }

    /// Another project: nothing is known of it.
    pub fn forget(&mut self) {
        self.answer.cancel();
        (self.report, self.error, self.begun) = (None, None, None);
    }
}

impl crate::app::State {
    /// Looks through the project in the background. The last report stays until the new one.
    pub fn check_start(&mut self) {
        let Some(root) = self.root.clone() else { return };
        self.check.begun = Some(std::time::Instant::now());
        self.check.answer.request((), move |()| {
            let e = |e: StoreError| e.to_string();
            let store = Store::open_read_only(&root).map_err(e)?;
            run(&root, store.as_ref()).map_err(e)
        });
    }

    /// Lands the report; true when there is one.
    pub(crate) fn check_poll(&mut self) -> bool {
        let Some(answer) = self.check.answer.take() else { return false };
        match answer {
            Ok(report) => (self.check.report, self.check.error) = (Some(report), None),
            Err(e) => self.check.error = Some(e),
        }
        true
    }

    /// What uses the file `rel` of the Unity project and what it uses, as the last check read
    /// it. `None` for a file the project's assets do not include.
    pub fn unity_ties(&self, rel: &Path) -> Option<(Vec<&Path>, Vec<&Path>)> {
        let refs = self.check.report.as_ref()?.unity.as_ref()?;
        refs.knows(rel).then(|| (refs.used_by(rel), refs.uses(rel)))
    }

    /// Stats: the numbers or the check.
    pub fn show_check(&mut self, on: bool) {
        if self.tab != crate::app::Tab::Stats {
            self.set_tab(crate::app::Tab::Stats);
        }
        self.check.shown = on;
        if on {
            self.check_start();
        }
    }

    /// Goes to what a finding is about.
    pub fn check_open(&mut self, at: &At, tx: &mut rune::Tx) {
        match at {
            At::Ref(to) => self.go(to, tx),
            At::Mirror => self.ask_mirror(),
            At::Board { map, board, item } => {
                self.set_tab(if *map { crate::app::Tab::Maps } else { crate::app::Tab::Boards });
                self.open_board(board);
                self.board_pick_only(Some(*item));
            }
        }
    }

    /// "Not a problem": the finding stays away until the user asks for all of them again.
    pub fn check_skip(&mut self, key: &str) {
        if self.db(|store| store.skip_check(key)).is_some()
            && let Some(report) = &mut self.check.report
        {
            let before = report.findings.len();
            report.findings.retain(|f| f.key != key);
            report.skipped += before - report.findings.len();
        }
    }

    pub fn check_unskip(&mut self) {
        if self.db(Store::clear_check_skips).is_some() {
            self.check_start();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn bare_texts_and_pictures_are_told() {
        assert!(is_bare("") && is_bare("# Title\n\n## Look\n\n- \n- [ ] \nType:\n```\n```"));
        assert!(!is_bare("## Look\n\nTall.") && !is_bare("```\ncode\n```") && !is_bare("- oil"));
        assert_eq!(pictures("![a](x.png) and ![b](<my y.png> \"T\")\n```\n![no](z.png)\n```\n[link](q.png)"), ["x.png", "my y.png"]);
        assert!(is_leftover(Path::new("a/ship.blend1")) && is_leftover(Path::new("x.bak")) && !is_leftover(Path::new("ship.blend")));
    }

    #[test]
    fn loose_ends_are_found_once_and_can_be_waved_off() {
        let tmp = tempfile::tempdir().unwrap();
        let root = Root::open(tmp.path()).unwrap();
        let write = |rel: &str, bytes: &[u8]| {
            let at = tmp.path().join(rel);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(at, bytes).unwrap();
        };
        write("Docs/Night_watch.md", b"# Night watch\n\nThe keeper sleeps. See [[Lamp]] and [[Nobody]].\n\n![Map](../Art/map.png)\n![Gone](gone.png)\n![Web](https://example.com/a.png)\n");
        write("Art/map.png", &[7; 5000]);
        write("Art/copy of map.png", &[7; 5000]);
        write("Art/other.png", &[8; 5000]);
        write("Art/ship.blend1", b"old");
        // Copies inside the game are made on purpose.
        write("Game/ProjectSettings/ProjectVersion.txt", b"m_EditorVersion: 6000.6.4f1\n");
        write("Game/Assets/map.png", &[7; 5000]);

        let alone = run(&root, None).unwrap();
        assert_eq!(alone.of(Rule::BrokenLink).count(), 2, "without a database no block is known");
        crate::refs::tests::sample(tmp.path());

        let store = Store::create(&root).unwrap();
        store.add_block_with("Lamp", "Object", "It burns oil.").unwrap();
        store.add_block_with("Night watch", "Story", "The keeper is awake.").unwrap();
        store.add_block_with("Gate", "Place", "## Look\n").unwrap();
        let doc = store.add_document("GDD").unwrap();
        let lamp = store.blocks().unwrap().into_iter().find(|b| b.title == "Lamp").unwrap();
        store.add_section(&doc, &lamp.id).unwrap();
        store.save_block(&crate::store::Block { body_md: "It burns whale oil.".into(), ..lamp }).unwrap();
        store.set_exported(&doc, "documents/GDD.md", "0").unwrap();
        let late = store.add_task("Draw the gate").unwrap();
        let mut task = store.tasks().unwrap().remove(0);
        (task.due_date, task.status) = (Some("2020-01-02".into()), "doing".into());
        store.save_task(&task).unwrap();
        store.conn.execute("UPDATE entity SET updated_at = '2020-01-01 00:00:00' WHERE id = ?1", [&late]).unwrap();
        let goal = store.add_task("Demo").unwrap();
        store.set_milestone(&goal, true).unwrap();
        let board = store.add_board("map", "World").unwrap();
        store.add_board_item(&board, "image", "Art/lost.png", "", 0.0, 0.0).unwrap();
        store.add_board_item(&board, "image", "Art/map.png", "", 0.0, 0.0).unwrap();

        let report = run(&root, Some(&store)).unwrap();
        let said: Vec<(Rule, &str)> = report.findings.iter().map(|f| (f.rule, f.what.as_str())).collect();
        assert_eq!(said, [
            (Rule::LostPicture, "Art/lost.png"), (Rule::BrokenPicture, "Docs/Night_watch.md"), (Rule::BrokenLink, "Docs/Night_watch.md"), (Rule::UnityMissing, "Game/Assets/Main.unity"),
            (Rule::Overdue, "Draw the gate"), (Rule::StaleDocument, "GDD"), (Rule::OldExport, "GDD"), (Rule::Twin, "Night watch"),
            (Rule::Idle, "Draw the gate"), (Rule::EmptyMilestone, "Demo"), (Rule::Bare, "Gate"), (Rule::Loose, "Night watch"),
            (Rule::SameFile, "Art/copy of map.png"), (Rule::UnityUnused, "Game/Assets/Glow.shadergraph"), (Rule::UnityUnused, "Game/Assets/Old.mat"), (Rule::Leftover, "Art/ship.blend1"),
        ]);
        assert_eq!(report.wrong(), 7);
        // A key is never given twice, and one waved off stays away until it is asked for.
        let mut keys: Vec<&String> = report.findings.iter().map(|f| &f.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 16);
        store.skip_check(&report.findings[0].key).unwrap();
        let again = run(&root, Some(&store)).unwrap();
        assert_eq!((again.findings.len(), again.skipped), (15, 1));
        store.clear_check_skips().unwrap();
        assert_eq!(run(&root, Some(&store)).unwrap().findings.len(), 16);
    }
}
