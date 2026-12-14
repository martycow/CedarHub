//! Copies of the project database, kept beside the settings and not in the project, so they
//! outlive the project folder. A copy is made by SQLite itself, checked, and only then counts.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags, params};

use crate::store::{self, Store};
use crate::workspace::Root;

/// The folder beside the settings file that holds the copies of every project.
pub const DIR: &str = "backups";
/// The overview of the game, which lives beside the database.
const GAME: &str = crate::game::FILE;

/// Why a copy was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The first change of a day, and every few hours of work.
    Daily,
    /// Before a newer CedarHub rewrites the database.
    Upgrade,
    /// Before an older copy takes its place.
    Restore,
    Manual,
}

impl Why {
    const ALL: [Why; 4] = [Why::Daily, Why::Upgrade, Why::Restore, Why::Manual];

    fn id(self) -> &'static str {
        match self {
            Why::Daily => "daily",
            Why::Upgrade => "upgrade",
            Why::Restore => "restore",
            Why::Manual => "manual",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Why::Daily => "Made by itself",
            Why::Upgrade => "Before an upgrade",
            Why::Restore => "Before a restore",
            Why::Manual => "Made by you",
        }
    }
}

/// One copy: a folder with the database and the overview as they were.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    pub path: PathBuf,
    /// Seconds since 1970.
    pub at: u64,
    pub schema: i64,
    pub why: Why,
    pub bytes: u64,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A short name for the folder of `root` that stays the same from run to run: its name and a
/// number made from its whole path (FNV-1a, which no version of Rust changes).
pub fn project_key(root: &Root) -> String {
    let hash = root.path().to_string_lossy().bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    let name: String = root.name().chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).take(40).collect();
    format!("{name}-{hash:016x}")
}

/// Where the copies of `root` are kept under the settings folder `config`.
pub fn dir(config: &Path, root: &Root) -> PathBuf {
    config.join(DIR).join(project_key(root))
}

fn clock(sql: &str, value: &dyn rusqlite::ToSql) -> Option<String> {
    Connection::open_in_memory().ok()?.query_row(sql, params![value], |r| r.get::<_, Option<String>>(0)).ok()?
}

/// The name of a copy's folder: `2026-12-13T21-58-06Z v17 upgrade`.
fn name(at: u64, schema: i64, why: Why) -> Option<String> {
    Some(format!("{} v{schema} {}", clock("SELECT strftime('%Y-%m-%dT%H-%M-%SZ', ?1, 'unixepoch')", &(at as i64))?, why.id()))
}

fn parse(name: &str) -> Option<(u64, i64, Why)> {
    let mut parts = name.split(' ');
    let (day, time) = parts.next()?.trim_end_matches('Z').split_once('T')?;
    let at = clock("SELECT strftime('%s', ?1)", &format!("{day} {}", time.replace('-', ":")))?.parse().ok()?;
    let schema = parts.next()?.strip_prefix('v')?.parse().ok()?;
    // A second copy in the same second has a number after its reason.
    let why = parts.next()?;
    Some((at, schema, Why::ALL.into_iter().find(|w| w.id() == why)?))
}

/// The copies in `dir`, the newest first. Anything else in the folder is passed over.
pub fn list(dir: &Path) -> Vec<Backup> {
    let mut found: Vec<Backup> = fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let (at, schema, why) = parse(e.file_name().to_str()?)?;
        let bytes = fs::metadata(e.path().join(store::FILE)).ok()?.len();
        Some(Backup { path: e.path(), at, schema, why, bytes })
    }).collect();
    found.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.path.cmp(&a.path)));
    found
}

/// Opens the database file at `path` for reading and says whether it is whole.
fn checked(path: &Path) -> Result<(Connection, i64), String> {
    let wrong = |e: rusqlite::Error| format!("{} cannot be read: {e}", path.display());
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(wrong)?;
    conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(wrong)?;
    let said: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0)).map_err(wrong)?;
    if said != "ok" {
        return Err(format!("{} is damaged: {said}", path.display()));
    }
    let schema = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(wrong)?;
    Ok((conn, schema))
}

/// The schema version of the database of `root`, when it has one that can be read.
pub fn schema_of(root: &Root) -> Option<i64> {
    let path = Store::path(root);
    if !path.is_file() {
        return None;
    }
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?.query_row("PRAGMA user_version", [], |r| r.get(0)).ok()
}

/// Makes a copy of the database of `root` in `dir`. The copy is written beside its place and
/// takes its name only when it has been read back whole.
pub fn make(root: &Root, dir: &Path, why: Why, at: u64) -> Result<Backup, String> {
    let source = Store::dir(root).map_err(|e| e.to_string())?;
    let (conn, schema) = checked(&source.join(store::FILE))?;
    let name = name(at, schema, why).ok_or("The time of this computer cannot be read")?;
    let fail = |what: &str, e: &dyn std::fmt::Display| format!("{what} {}: {e}", dir.display());
    fs::create_dir_all(dir).map_err(|e| fail("Cannot make the folder", &e))?;
    let part = dir.join(format!("{}.part", uuid::Uuid::new_v4()));
    fs::create_dir(&part).map_err(|e| fail("Cannot write into", &e))?;
    let done = (|| {
        let copy = part.join(store::FILE);
        conn.execute("VACUUM INTO ?1", params![copy.to_string_lossy()]).map_err(|e| fail("The copy could not be written into", &e))?;
        checked(&copy)?;
        let game = source.join(GAME);
        if game.is_file() {
            fs::copy(&game, part.join(GAME)).map_err(|e| fail("The overview could not be copied into", &e))?;
        }
        let mut to = dir.join(&name);
        for n in 2.. {
            if !to.exists() {
                break;
            }
            to = dir.join(format!("{name} {n}"));
        }
        fs::rename(&part, &to).map_err(|e| fail("The copy could not be named in", &e))?;
        let bytes = fs::metadata(to.join(store::FILE)).map_or(0, |m| m.len());
        Ok(Backup { path: to, at, schema, why, bytes })
    })();
    if done.is_err() {
        let _ = fs::remove_dir_all(&part);
    }
    done
}

/// The copies that may go: all but the ten newest, the newest of each day for two weeks, of
/// each week for half a year, and those not made by themselves for a quarter of a year.
pub fn old(copies: &[Backup], now: u64) -> Vec<&Backup> {
    const DAY: u64 = 86_400;
    let (mut days, mut weeks) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    copies.iter().enumerate().filter(|(i, b)| {
        let age = now.saturating_sub(b.at);
        let day = age < 14 * DAY && days.insert(b.at / DAY);
        let week = age < 183 * DAY && weeks.insert(b.at / (7 * DAY));
        !(*i < 10 || day || week || (b.why != Why::Daily && age < 92 * DAY))
    }).map(|(_, b)| b).collect()
}

/// Deletes the copies [`old`] names. Only folders this module named are touched.
pub fn prune(dir: &Path, now: u64) {
    let copies = list(dir);
    for b in old(&copies, now) {
        let _ = fs::remove_dir_all(&b.path);
    }
}

/// Whether the database of `root` changed after the newest of `copies`.
pub fn behind(root: &Root, copies: &[Backup]) -> bool {
    let changed = |name: &str| fs::metadata(root.path().join(store::DIR).join(name)).and_then(|m| m.modified()).ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let last = changed(store::FILE).max(changed(GAME));
    last > 0 && copies.first().is_none_or(|b| last > b.at)
}

/// What a copy holds, in a few words, to tell one from another.
pub fn holds(backup: &Backup) -> Result<String, String> {
    let (conn, _) = checked(&backup.path.join(store::FILE))?;
    let count = |table: &str, one: &str, many: &str| conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get::<_, i64>(0)).ok()
        .filter(|n| *n > 0).map(|n| format!("{n} {}", if n == 1 { one } else { many }));
    let parts: Vec<String> = [("block", "block", "blocks"), ("task", "task", "tasks"), ("document", "document", "documents"), ("board", "board", "boards"), ("dialogue", "dialogue", "dialogues"), ("sheet", "table", "tables"), ("music", "piece", "pieces")]
        .into_iter().filter_map(|(table, one, many)| count(table, one, many)).collect();
    Ok(if parts.is_empty() { "Nothing yet".to_string() } else { parts.join(", ") })
}

/// Puts `backup` in the place of the database of `root`. What is there now is copied to `dir`
/// first; a damaged database, which SQLite cannot copy, is copied as a plain file. The caller
/// has closed the database.
pub fn restore(root: &Root, dir: &Path, backup: &Backup, at: u64) -> Result<(), String> {
    let copy = backup.path.join(store::FILE);
    let (_, schema) = checked(&copy)?;
    if schema > store::SCHEMA_VERSION {
        return Err(format!("This copy was made by a newer CedarHub (schema {schema})"));
    }
    let home = Store::dir(root).map_err(|e| e.to_string())?;
    let (db, game) = (home.join(store::FILE), home.join(GAME));
    if db.is_file() && let Err(e) = make(root, dir, Why::Restore, at) {
        let aside = dir.join(format!("damaged-{at}"));
        fs::create_dir_all(&aside).and_then(|()| fs::copy(&db, aside.join(store::FILE))).map_err(|e2| format!("Nothing was changed, because what is there could not be copied first: {e}; {e2}"))?;
    }
    let put = |from: &Path, to: &Path| {
        let part = to.with_extension("part");
        fs::copy(from, &part).and_then(|_| fs::rename(&part, to)).map_err(|e| format!("{} could not be written: {e}", to.display()))
    };
    // A journal left by a crash belongs to the old file and would spoil the new one.
    for end in ["-journal", "-wal", "-shm"] {
        let left = home.join(format!("{}{end}", store::FILE));
        if left.exists() {
            fs::remove_file(&left).map_err(|e| format!("{} is in the way: {e}", left.display()))?;
        }
    }
    put(&copy, &db)?;
    let kept = backup.path.join(GAME);
    if kept.is_file() { put(&kept, &game) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> (tempfile::TempDir, Root, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("game")).unwrap();
        let root = Root::open(&tmp.path().join("game")).unwrap();
        let dir = dir(&tmp.path().join("config"), &root);
        (tmp, root, dir)
    }

    #[test]
    fn a_copy_is_whole_and_takes_its_place_back() {
        let (_tmp, root, dir) = project();
        assert!(make(&root, &dir, Why::Manual, 1_000).is_err(), "no database yet");
        let store = Store::create(&root).unwrap();
        store.add_block("Lamp").unwrap();
        fs::write(root.path().join(".cedarhub").join(GAME), r#"{"pitch":"one"}"#).unwrap();
        assert!(behind(&root, &[]));
        let first = make(&root, &dir, Why::Manual, 1_797_199_086).unwrap();
        assert_eq!(first.path.file_name().unwrap().to_str().unwrap(), format!("2026-12-13T21-58-06Z v{} manual", store::SCHEMA_VERSION));
        assert_eq!(list(&dir), std::slice::from_ref(&first));
        assert_eq!(holds(&first).unwrap(), "1 block");
        // Two in one second stand beside each other.
        assert_eq!(make(&root, &dir, Why::Manual, 1_797_199_086).unwrap().at, first.at);
        assert_eq!(list(&dir).len(), 2);

        store.add_block("Gate").unwrap();
        fs::write(root.path().join(".cedarhub").join(GAME), r#"{"pitch":"two"}"#).unwrap();
        drop(store);
        restore(&root, &dir, &first, 1_797_199_100).unwrap();
        let titles = |root: &Root| Store::open(root).unwrap().unwrap().blocks().unwrap().into_iter().map(|b| b.title).collect::<Vec<_>>();
        assert_eq!(titles(&root), ["Lamp"]);
        assert!(fs::read_to_string(root.path().join(".cedarhub").join(GAME)).unwrap().contains("one"));
        // What was there can be had back the same way.
        let before = list(&dir)[0].clone();
        assert_eq!((before.why, holds(&before).unwrap().as_str()), (Why::Restore, "2 blocks"));
        restore(&root, &dir, &before, 1_797_199_200).unwrap();
        assert_eq!(titles(&root).len(), 2);
        assert!(!fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".part")));
    }

    #[test]
    fn a_damaged_database_is_not_copied_as_a_good_one_but_can_be_replaced() {
        let (_tmp, root, dir) = project();
        Store::create(&root).unwrap().add_block("Lamp").unwrap();
        let good = make(&root, &dir, Why::Daily, 1_000_000).unwrap();
        fs::write(Store::path(&root), b"not a database at all, only some words that are long enough").unwrap();
        assert!(make(&root, &dir, Why::Daily, 1_000_100).is_err());
        assert_eq!(list(&dir).len(), 1);
        restore(&root, &dir, &good, 1_000_200).unwrap();
        assert_eq!(Store::open(&root).unwrap().unwrap().blocks().unwrap().len(), 1);
        assert!(dir.join("damaged-1000200").join(store::FILE).is_file(), "the damaged file is kept too");
        // A damaged copy never takes the place of a good database.
        fs::write(good.path.join(store::FILE), b"broken").unwrap();
        assert!(restore(&root, &dir, &good, 1_000_300).is_err());
        assert_eq!(Store::open(&root).unwrap().unwrap().blocks().unwrap().len(), 1);
    }

    #[test]
    fn old_copies_thin_out() {
        const DAY: u64 = 86_400;
        let now = 1_797_199_086;
        let copy = |age: u64, why: Why| Backup { path: PathBuf::from(format!("{age}")), at: now - age, schema: 1, why, bytes: 1 };
        // Four a day for a year, and one made by hand long ago.
        let mut all: Vec<Backup> = (0..365 * 4).map(|i| copy(i * DAY / 4, Why::Daily)).collect();
        all.push(copy(80 * DAY + 5, Why::Manual));
        all.sort_by_key(|b| std::cmp::Reverse(b.at));
        let gone = old(&all, now);
        let kept: Vec<&Backup> = all.iter().filter(|b| !gone.contains(b)).collect();
        assert!((10 + 10..=10 + 14 + 28).contains(&kept.len()), "{}", kept.len());
        assert!(kept.iter().any(|b| b.why == Why::Manual));
        assert!(all[..10].iter().all(|b| kept.contains(&b)));
        assert!(kept.iter().all(|b| now - b.at < 183 * DAY));
    }
}
