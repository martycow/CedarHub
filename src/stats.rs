//! Numbers for the Statistics screen: the task tracker, design blocks and the project's files.
//! Everything here only reads.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::store::{BLOCK_STATUSES, Block, Tag, Task, TASK_STATUSES};
use crate::workspace::Root;

/// The scan stops after this many entries, so a huge folder cannot stall the window.
pub const MAX_ENTRIES: usize = 50_000;

/// The kinds files are counted by, with the extensions of each. Anything else is "Other".
pub const FILE_KINDS: [(&str, &[&str]); 7] = [
    ("Images", &["png", "jpg", "jpeg", "gif", "webp", "bmp", "tga", "psd", "svg", "exr", "tif", "tiff", "aseprite", "ase"]),
    ("Audio", &["wav", "mp3", "ogg", "flac", "aif", "aiff", "m4a"]),
    ("3D models", &["fbx", "obj", "blend", "gltf", "glb", "dae"]),
    ("Video", &["mp4", "mov", "webm", "avi"]),
    ("Text and data", &["md", "txt", "json", "toml", "yaml", "yml", "csv", "xml", "drawio"]),
    ("Code", &["cs", "rs", "py", "js", "ts", "shader", "hlsl", "glsl", "lua", "gd"]),
    ("Unity", &["unity", "prefab", "asset", "mat", "meta", "anim", "controller", "asmdef"]),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files {
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
    /// Kind name, files, bytes; in the order of [`FILE_KINDS`], then "Other". Empty kinds are left out.
    pub kinds: Vec<(&'static str, u64, u64)>,
    /// The largest files, largest first.
    pub heaviest: Vec<(PathBuf, u64)>,
    /// The top-level folder with the most bytes inside.
    pub largest_folder: Option<(PathBuf, u64)>,
    /// Files of zero bytes.
    pub empty: u64,
    /// The scan stopped at [`MAX_ENTRIES`]; the numbers cover what was seen.
    pub partial: bool,
}

fn kind_of(path: &Path) -> usize {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    FILE_KINDS.iter().position(|(_, exts)| exts.contains(&ext.as_str())).unwrap_or(FILE_KINDS.len())
}

/// Counts the files of the project. Dot-entries (`.git`, `.cedarhub`) and symlinks are skipped,
/// so nothing outside the root is ever measured. The folders Unity generates (`Library`, `Temp`)
/// are skipped too: they are not project content.
pub fn scan(root: &Root) -> Files {
    let mut out = Files::default();
    let mut kinds = vec![(0u64, 0u64); FILE_KINDS.len() + 1];
    let mut top: BTreeMap<PathBuf, u64> = BTreeMap::new();
    let mut stack = vec![PathBuf::new()];
    let mut seen = 0usize;
    let generated = crate::unity::generated(root);
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(root.path().join(&dir)) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') || generated.contains(&dir.join(&name)) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            seen += 1;
            if seen > MAX_ENTRIES {
                out.partial = true;
                stack.clear();
                break;
            }
            let rel = dir.join(&name);
            if meta.is_dir() {
                out.folders += 1;
                stack.push(rel);
            } else {
                let bytes = meta.len();
                out.files += 1;
                out.bytes += bytes;
                out.empty += u64::from(bytes == 0);
                let k = kind_of(&rel);
                kinds[k].0 += 1;
                kinds[k].1 += bytes;
                if let Some(first) = rel.components().next().filter(|_| rel.components().count() > 1) {
                    *top.entry(PathBuf::from(first.as_os_str())).or_default() += bytes;
                }
                out.heaviest.push((rel, bytes));
                if out.heaviest.len() > 64 {
                    out.heaviest.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                    out.heaviest.truncate(5);
                }
            }
        }
    }
    out.heaviest.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out.heaviest.truncate(5);
    out.largest_folder = top.into_iter().max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)));
    let names = FILE_KINDS.iter().map(|(name, _)| *name).chain(["Other"]);
    out.kinds = names.zip(kinds).filter(|(_, (n, _))| *n > 0).map(|(name, (n, bytes))| (name, n, bytes)).collect();
    out
}

/// A size for people: `512 B`, `1.4 KB`, `12 MB`.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let (mut value, mut unit) = (bytes as f64 / 1024.0, 0);
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value < 10.0 { format!("{value:.1} {}", UNITS[unit]) } else { format!("{value:.0} {}", UNITS[unit]) }
}

/// `date` (`YYYY-MM-DD`) moved by `days`; `None` when it is not a date.
pub fn add_days(date: &str, days: i64) -> Option<String> {
    let mut parts = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days from the civil date and back (the proleptic Gregorian calendar).
    let (yy, mm) = (if m <= 2 { y - 1 } else { y }, (m + 9) % 12);
    let era = yy.div_euclid(400);
    let yoe = yy.rem_euclid(400);
    let n = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * mm + 2) / 5 + d - 1 + days;
    let (era, doe) = (n.div_euclid(146_097), n.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, (mp + 2) % 12 + 1);
    Some(format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2)))
}

/// The week of `date`: its ISO name (`2026-W50`, weeks start on Monday) and its first and last
/// day; `None` when it is not a date.
pub fn week(date: &str) -> Option<(String, String, String)> {
    let date = add_days(date, 0)?;
    // Days since 1970-01-01.
    let index = |date: &str| -> Option<i64> {
        let (y, rest) = date.split_once('-')?;
        let y: i64 = y.parse().ok()?;
        let (m, d) = rest.split_once('-')?;
        let (m, d): (i64, i64) = (m.parse().ok()?, d.parse().ok()?);
        let (yy, mm) = (if m <= 2 { y - 1 } else { y }, (m + 9) % 12);
        // 719_468 days lie between 0000-03-01 and 1970-01-01, a Thursday.
        Some(yy * 365 + yy.div_euclid(4) - yy.div_euclid(100) + yy.div_euclid(400) + (153 * mm + 2) / 5 + d - 1 - 719_468)
    };
    let monday = add_days(&date, -(index(&date)? + 3).rem_euclid(7))?;
    // The week belongs to the year its Thursday is in.
    let thursday = add_days(&monday, 3)?;
    let year = &thursday[..4];
    let number = (index(&thursday)? - index(&format!("{year}-01-01"))?) / 7 + 1;
    Some((format!("{year}-W{number:02}"), monday.clone(), add_days(&monday, 6)?))
}

/// The month of `date`: its name (`2026-12`) and its first and last day.
pub fn month(date: &str) -> Option<(String, String, String)> {
    let date = add_days(date, 0)?;
    let name = date[..7].to_string();
    let first = format!("{name}-01");
    let next = format!("{}-01", &add_days(&first, 31)?[..7]);
    Some((name, first, add_days(&next, -1)?))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tracker {
    pub total: usize,
    /// Status name and count, in board order.
    pub by_status: Vec<(&'static str, usize)>,
    pub open: usize,
    pub overdue: usize,
    /// Open tasks due today or in the next seven days.
    pub due_soon: usize,
    pub no_due_date: usize,
    pub high_priority: usize,
    pub done_7_days: usize,
    pub done_30_days: usize,
    pub created_7_days: usize,
    /// Tag, its colour, open tasks, all tasks.
    pub by_tag: Vec<(String, i64, usize, usize)>,
    pub untagged: usize,
    /// The open task that has waited longest: its title and the day it was created.
    pub oldest_open: Option<(String, String)>,
}

/// The tracker's numbers on `today` (`YYYY-MM-DD`, the user's local date).
/// Puts open tasks in the order to take them: overdue first, then what is being done, then
/// priority, then the nearest due date.
pub fn next_order(open: &mut [Task], today: &str) {
    let overdue = |t: &Task| t.due_date.as_deref().is_some_and(|d| d < today);
    open.sort_by_key(|t| (!overdue(t), t.status != "doing", -t.priority, t.due_date.clone().unwrap_or_else(|| "9999".to_string()), t.status != "todo", t.created_at.clone()));
}

pub fn tracker(tasks: &[Task], tags: &[Tag], today: &str) -> Tracker {
    let open = |t: &&Task| t.status != "done";
    let day = |stamp: &str| stamp.get(..10).unwrap_or_default().to_string();
    let (week_ago, month_ago, week_on) = (add_days(today, -7).unwrap_or_default(), add_days(today, -30).unwrap_or_default(), add_days(today, 7).unwrap_or_default());
    let since = |stamp: Option<&str>, from: &str| !from.is_empty() && stamp.is_some_and(|s| day(s).as_str() > from);
    Tracker {
        total: tasks.len(),
        by_status: TASK_STATUSES.iter().map(|(id, name)| (*name, tasks.iter().filter(|t| t.status == *id).count())).collect(),
        open: tasks.iter().filter(open).count(),
        overdue: tasks.iter().filter(open).filter(|t| !today.is_empty() && t.due_date.as_deref().is_some_and(|d| d < today)).count(),
        due_soon: tasks.iter().filter(open).filter(|t| !week_on.is_empty() && t.due_date.as_deref().is_some_and(|d| d >= today && d <= week_on.as_str())).count(),
        no_due_date: tasks.iter().filter(open).filter(|t| t.due_date.is_none()).count(),
        high_priority: tasks.iter().filter(open).filter(|t| t.priority == 3).count(),
        done_7_days: tasks.iter().filter(|t| since(t.done_at.as_deref(), &week_ago)).count(),
        done_30_days: tasks.iter().filter(|t| since(t.done_at.as_deref(), &month_ago)).count(),
        created_7_days: tasks.iter().filter(|t| since(Some(&t.created_at), &week_ago)).count(),
        by_tag: tags.iter().map(|g| (g.name.clone(), g.color, tasks.iter().filter(open).filter(|t| t.tags.contains(&g.name)).count(), tasks.iter().filter(|t| t.tags.contains(&g.name)).count())).collect(),
        untagged: tasks.iter().filter(|t| t.tags.is_empty()).count(),
        oldest_open: tasks.iter().filter(open).min_by(|a, b| a.created_at.cmp(&b.created_at)).map(|t| (t.title.clone(), day(&t.created_at))),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Blocks {
    pub total: usize,
    /// How many have each of [`BLOCK_STATUSES`], in that order.
    pub by_status: [usize; 5],
    /// Versions stored across all blocks.
    pub versions: i64,
    /// Words in the current text of all blocks.
    pub words: usize,
    pub empty: usize,
    /// The block with the most versions: its title and the count.
    pub most_revised: Option<(String, i64)>,
}

pub fn blocks(blocks: &[Block]) -> Blocks {
    let with = |status: &str| blocks.iter().filter(|b| b.status == status).count();
    Blocks {
        total: blocks.len(),
        by_status: BLOCK_STATUSES.map(|(status, _)| with(status)),
        versions: blocks.iter().map(|b| b.version).sum(),
        words: blocks.iter().map(|b| b.body_md.split_whitespace().count()).sum(),
        empty: blocks.iter().filter(|b| b.body_md.trim().is_empty()).count(),
        most_revised: blocks.iter().filter(|b| b.version > 1).max_by_key(|b| b.version).map(|b| (b.title.clone(), b.version)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(title: &str, status: &str, due: Option<&str>, created: &str, done: Option<&str>, tags: &[&str]) -> Task {
        Task { id: title.to_string(), title: title.to_string(), status: status.to_string(), notes_md: String::new(), priority: if title == "a" { 3 } else { 0 }, due_date: due.map(str::to_string), created_at: format!("{created}T10:00:00Z"), done_at: done.map(|d| format!("{d}T10:00:00Z")), tags: tags.iter().map(|t| t.to_string()).collect() , parent: None, number: 0, milestone: false, goal: None, blocked: String::new() }
    }

    #[test]
    fn weeks_start_on_monday_and_months_end_on_their_last_day() {
        let of = |r: Option<(String, String, String)>| r.map(|(a, b, c)| format!("{a} {b} {c}")).unwrap_or_default();
        assert_eq!(of(week("2026-12-12")), "2026-W50 2026-12-07 2026-12-13");
        assert_eq!(of(week("2026-12-07")), "2026-W50 2026-12-07 2026-12-13");
        assert_eq!(of(week("2027-01-01")), "2026-W53 2026-12-28 2027-01-03");
        assert_eq!(of(week("2024-12-30")), "2025-W01 2024-12-30 2025-01-05");
        assert_eq!(of(month("2028-02-10")), "2028-02 2028-02-01 2028-02-29");
        assert_eq!(of(month("2026-12-31")), "2026-12 2026-12-01 2026-12-31");
        assert!(week("soon").is_none() && month("").is_none());
    }

    #[test]
    fn dates_move_across_months_years_and_leap_days() {
        assert_eq!(add_days("2026-12-03", 7).unwrap(), "2026-12-10");
        assert_eq!(add_days("2026-12-03", -7).unwrap(), "2026-11-26");
        assert_eq!(add_days("2026-12-28", 7).unwrap(), "2027-01-04");
        assert_eq!(add_days("2028-02-28", 1).unwrap(), "2028-02-29");
        assert_eq!(add_days("2027-03-01", -1).unwrap(), "2027-02-28");
        assert!(add_days("soon", 1).is_none() && add_days("2026-13-01", 1).is_none());
    }

    #[test]
    fn the_tracker_counts_what_is_open_late_and_recently_done() {
        let tasks = [
            task("a", "todo", Some("2026-12-01"), "2026-11-01", None, &["audio"]),
            task("b", "doing", Some("2026-12-08"), "2026-12-01", None, &["audio", "art"]),
            task("c", "backlog", None, "2026-12-02", None, &[]),
            task("d", "done", Some("2026-11-20"), "2026-11-10", Some("2026-12-02"), &["art"]),
            task("e", "done", None, "2026-10-01", Some("2026-11-10"), &[]),
        ];
        let tags = [Tag { name: "art".to_string(), color: 1, tasks: 2 }, Tag { name: "audio".to_string(), color: 0, tasks: 2 }];
        let t = tracker(&tasks, &tags, "2026-12-03");
        assert_eq!((t.total, t.open, t.overdue, t.due_soon, t.no_due_date, t.high_priority), (5, 3, 1, 1, 1, 1));
        assert_eq!(t.by_status, [("Backlog", 1), ("To do", 1), ("Doing", 1), ("Done", 2)]);
        assert_eq!((t.done_7_days, t.done_30_days, t.created_7_days, t.untagged), (1, 2, 2, 2));
        assert_eq!(t.by_tag, [("art".to_string(), 1, 1, 2), ("audio".to_string(), 0, 2, 2)]);
        assert_eq!(t.oldest_open, Some(("a".to_string(), "2026-11-01".to_string())));
        assert_eq!(tracker(&[], &[], ""), Tracker { by_status: vec![("Backlog", 0), ("To do", 0), ("Doing", 0), ("Done", 0)], ..Tracker::default() });
    }

    #[test]
    fn the_scan_counts_files_by_kind_and_stays_inside_the_root() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("project");
        fs::create_dir_all(dir.join("art/big")).unwrap();
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::write(dir.join("art/big/tower.png"), vec![0u8; 3000]).unwrap();
        fs::write(dir.join("art/gate.PNG"), vec![0u8; 10]).unwrap();
        fs::write(dir.join("wind.wav"), vec![0u8; 2000]).unwrap();
        fs::write(dir.join("notes.md"), "hi").unwrap();
        fs::write(dir.join("empty.bin"), "").unwrap();
        fs::write(dir.join(".git/pack"), vec![0u8; 9000]).unwrap();
        fs::write(tmp.path().join("outside.png"), vec![0u8; 9000]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(tmp.path().join("outside.png"), dir.join("link.png")).unwrap();
        let f = scan(&Root::open(&dir).unwrap());
        assert_eq!((f.files, f.folders, f.bytes, f.empty, f.partial), (5, 2, 5012, 1, false));
        assert_eq!(f.kinds, [("Images", 2, 3010), ("Audio", 1, 2000), ("Text and data", 1, 2), ("Other", 1, 0)]);
        assert_eq!(f.heaviest[..2], [(PathBuf::from("art/big/tower.png"), 3000), (PathBuf::from("wind.wav"), 2000)]);
        assert_eq!(f.largest_folder, Some((PathBuf::from("art"), 3010)));
        assert_eq!((size(512), size(1500), size(12 * 1024 * 1024)), ("512 B".to_string(), "1.5 KB".to_string(), "12 MB".to_string()));
    }
}
