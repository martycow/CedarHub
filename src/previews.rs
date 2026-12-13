//! Pictures of 3D models, rendered once by a Blender without a window and kept.
//!
//! A picture (and, for a format the viewer cannot read, a GLB copy) is kept in `previews/` next
//! to `settings.toml`, never in the project. Its name is made from what the file is (kind,
//! size, time of the last change, its first and last bytes) and not from where it is: a moved
//! or renamed model keeps its picture, a changed one gets a new one.

use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, UNIX_EPOCH};

/// The folder of the kept pictures, next to the settings file.
pub const DIR: &str = "previews";
/// Goes up when the pictures should be made anew (the script draws them otherwise).
const VERSION: u32 = 1;
/// A model that takes longer is given up.
pub const TIMEOUT: Duration = Duration::from_secs(120);
/// How many models one start of Blender draws at most.
pub const BATCH: usize = 8;
/// The kept files take at most this much; the oldest go first.
const MAX_KEPT: u64 = 2 * 1024 * 1024 * 1024;
/// How many models one start of Blender draws from all sides: fewer, so that a model that has no
/// picture yet does not wait long for its turn.
pub const TURN_BATCH: usize = 3;
/// A turntable is one picture: the frames of a whole turn in this many columns and rows, each
/// frame 4 wide and 3 high (`previews.py` knows the same numbers).
pub const TURN: (usize, usize) = (6, 6);
/// How long a frame of a turntable stands, in milliseconds: a turn takes four seconds.
pub const TURN_MS: u64 = 110;
/// What Blender runs.
const SCRIPT: &str = include_str!("previews.py");

/// The models Blender draws: what the viewer reads and what Blender converts for it.
pub fn draws(name: &str) -> bool {
    crate::model::is_model(name) || crate::blender::converts(name)
}

/// The name under which the picture of the model at `path` is kept.
pub fn key(path: &Path) -> Option<String> {
    const END: u64 = 64 * 1024;
    let mut file = fs::File::open(path).ok()?;
    let meta = file.metadata().ok().filter(fs::Metadata::is_file)?;
    let changed = meta.modified().ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    let kind = path.extension()?.to_string_lossy().to_lowercase();
    let mut bytes = format!("{VERSION} {kind} {} {changed} ", meta.len()).into_bytes();
    file.by_ref().take(END).read_to_end(&mut bytes).ok()?;
    if meta.len() > END {
        file.seek(SeekFrom::Start(END.max(meta.len() - END))).ok()?;
        file.take(END).read_to_end(&mut bytes).ok()?;
    }
    let hash = |seed: u64| bytes.iter().fold(seed, |h, byte| (h ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3));
    Some(format!("{:016x}{:016x}", hash(0xcbf2_9ce4_8422_2325), hash(0x6c62_272e_07bb_0142)))
}

pub fn picture(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.png"))
}

pub fn model(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.glb"))
}

/// The model seen from all sides: the frames of a turntable in one picture ([`TURN`]).
pub fn turntable(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.turn.png"))
}

/// Why this model has no picture, when an earlier run failed on it.
pub fn failed(dir: &Path, key: &str) -> Option<String> {
    fs::read_to_string(dir.join(format!("{key}.txt"))).ok()
}

/// Whether an earlier run failed on the turntable of this model.
pub fn turn_failed(dir: &Path, key: &str) -> bool {
    dir.join(format!("{key}.turn.txt")).is_file()
}

/// Where in a turntable the frame `n` stands: its column and row.
pub fn turn_frame(n: usize) -> (usize, usize) {
    let n = n % (TURN.0 * TURN.1);
    (n % TURN.0, n / TURN.0)
}

/// One model to draw.
#[derive(Clone, Debug)]
pub struct Job {
    pub key: String,
    pub src: PathBuf,
    /// The turntable is drawn, not the picture.
    pub turn: bool,
}

impl Job {
    /// The file this job makes.
    fn makes(&self, dir: &Path) -> PathBuf {
        if self.turn { turntable(dir, &self.key) } else { picture(dir, &self.key) }
    }

    /// Whether the viewer needs a GLB copy of this model.
    fn converts(&self) -> bool {
        !self.turn && self.src.file_name().is_some_and(|name| crate::blender::converts(&name.to_string_lossy()))
    }
}

/// Draws the models of `jobs` with `blender` into the folder `dir` and calls `done` for each
/// one as it is ready or has failed. A model Blender crashes or hangs on is marked as failed,
/// and the rest goes on in a new Blender. Blocks; call it off the UI thread.
pub fn run(blender: &Path, dir: &Path, jobs: &[Job], timeout: Duration, done: &mut dyn FnMut(usize, Result<(), String>)) {
    let mut finish = |n: usize, why: Option<String>| {
        let job = &jobs[n];
        let note = dir.join(format!("{}{}.txt", job.key, if job.turn { ".turn" } else { "" }));
        let result = match why {
            None if job.makes(dir).is_file() => {
                let _ = fs::remove_file(note);
                Ok(())
            }
            why => {
                let why = why.filter(|w| !w.is_empty()).unwrap_or_else(|| "Blender could not draw this file.".to_string());
                let _ = fs::write(note, &why);
                Err(why)
            }
        };
        done(n, result);
    };
    let tmp = match fs::create_dir_all(dir).and_then(|()| temp_dir()) {
        Ok(tmp) => tmp,
        Err(e) => return (0..jobs.len()).for_each(|n| finish(n, Some(format!("Cannot make a folder for previews: {e}")))),
    };
    trim(dir, MAX_KEPT);
    let mut next = 0;
    while next < jobs.len() {
        let before = next;
        let why = round(blender, dir, &tmp, &jobs[next..], timeout, &mut |n, why| {
            finish(before + n, why);
            next = before + n + 1;
        });
        // Blender ended before the list did: the model it was at is the one it fell over.
        if next < jobs.len() && let Some(why) = why {
            finish(next, Some(why));
            next += 1;
        }
    }
    let _ = fs::remove_dir_all(tmp);
}

fn temp_dir() -> std::io::Result<PathBuf> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("cedarhub-blender-{}-{n}", std::process::id()));
    fs::create_dir_all(&tmp).map(|()| tmp)
}

/// One start of Blender. Returns why it stopped before the end of `jobs`, if it did.
fn round(blender: &Path, dir: &Path, tmp: &Path, jobs: &[Job], timeout: Duration, done: &mut dyn FnMut(usize, Option<String>)) -> Option<String> {
    let (script, list) = (tmp.join("previews.py"), tmp.join("jobs.json"));
    let jobs_json: Vec<_> = jobs.iter().map(|job| {
        let glb = job.converts().then(|| model(dir, &job.key));
        serde_json::json!({ "src": job.src, "png": (!job.turn).then(|| picture(dir, &job.key)), "turn": job.turn.then(|| turntable(dir, &job.key)), "glb": glb })
    }).collect();
    if let Err(e) = fs::write(&script, SCRIPT).and_then(|()| fs::write(&list, serde_json::Value::from(jobs_json).to_string())) {
        return Some(format!("Cannot write the Blender script: {e}"));
    }
    let mut child = match Command::new(blender).args(crate::blender::arguments(&script, &list)).current_dir(tmp)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
        Ok(child) => child,
        Err(e) => return Some(format!("Cannot start Blender: {e}")),
    };
    let (tx, rx) = channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(out).split(b'\n').map_while(Result::ok) {
                if let Some(said) = String::from_utf8_lossy(&line).trim_end().strip_prefix("CEDARHUB ") && tx.send(said.to_string()).is_err() {
                    break;
                }
            }
        });
    }
    let mut count = 0;
    let why = loop {
        match rx.recv_timeout(timeout) {
            Ok(said) => {
                let mut words = said.splitn(3, ' ');
                if words.next() == Some("done") && words.next().and_then(|n| n.parse().ok()) == Some(count) {
                    done(count, words.next().map(str::trim).filter(|w| !w.is_empty()).map(str::to_string));
                    count += 1;
                    if count == jobs.len() {
                        break None;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => break Some(format!("Blender did not finish in {} seconds and was stopped.", timeout.as_secs())),
            Err(RecvTimeoutError::Disconnected) => break Some("Blender stopped while it was reading this file.".to_string()),
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    why
}

/// Removes the oldest kept files until the rest takes at most `max` bytes. Only files this
/// module names are touched.
fn trim(dir: &Path, max: u64) {
    let mut kept: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|entry| {
        let path = entry.path();
        let ours = path.file_name()?.to_string_lossy().split('.').next().is_some_and(|k| k.len() == 32 && k.bytes().all(|c| c.is_ascii_hexdigit()));
        let meta = entry.metadata().ok().filter(|m| ours && m.is_file())?;
        Some((meta.modified().ok()?, meta.len(), path))
    }).collect();
    let mut total: u64 = kept.iter().map(|(_, bytes, _)| bytes).sum();
    // Turntables go before pictures and copies: a model without one stands still.
    kept.sort_by_key(|(at, _, path)| (!path.to_string_lossy().contains(".turn."), *at));
    for (_, bytes, path) in kept {
        if total <= max {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= bytes;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_follows_the_content_and_not_the_place() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a.fbx"), tmp.path().join("b.fbx"));
        fs::write(&a, vec![7u8; 200_000]).unwrap();
        let first = key(&a).unwrap();
        assert_eq!(first.len(), 32);
        fs::rename(&a, &b).unwrap();
        assert_eq!(key(&b).unwrap(), first, "a renamed file keeps its picture");
        let mut changed = vec![7u8; 200_000];
        changed[199_999] = 8;
        fs::write(&b, changed).unwrap();
        assert_ne!(key(&b).unwrap(), first);
        assert_eq!(key(&tmp.path().join("none.fbx")), None);
        assert!(draws("a.GLB") && draws("a.blend") && !draws("a.dae") && !draws("a.png"));
    }

    #[test]
    fn the_oldest_kept_files_go_first_and_nothing_else() {
        let tmp = tempfile::tempdir().unwrap();
        for (n, name) in [format!("{:032x}.png", 1), format!("{:032x}.glb", 2), "notes.txt".to_string()].iter().enumerate() {
            let path = tmp.path().join(name);
            fs::write(&path, [0u8; 100]).unwrap();
            fs::File::options().write(true).open(&path).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(n as u64 * 10 + 1000)).unwrap();
        }
        trim(tmp.path(), 150);
        assert!(!tmp.path().join(format!("{:032x}.png", 1)).exists());
        assert!(tmp.path().join(format!("{:032x}.glb", 2)).exists() && tmp.path().join("notes.txt").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_crash_or_a_hang_costs_one_model_and_the_rest_goes_on() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let (dir, fake) = (tmp.path().join("kept"), tmp.path().join("blender"));
        // It draws the first model of its list, unless that is "bad" (it ends) or "slow" (it hangs).
        fs::write(&fake, "#!/bin/sh\nfor a; do list=$a; done\nsrc=$(grep -o '\"src\":\"[^\"]*' \"$list\" | head -1)\npng=$(grep -o '\"png\":\"[^\"]*' \"$list\" | head -1 | cut -c8-)\necho 'CEDARHUB start 0'\ncase $src in *bad*) exit 1;; *slow*) exec sleep 30;; esac\necho PNG > \"$png\"\necho 'CEDARHUB done 0'\n").unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        let jobs: Vec<Job> = ["bad", "slow", "good"].iter().enumerate().map(|(n, name)| Job { key: format!("{n:032x}"), src: tmp.path().join(format!("{name}.glb")), turn: false }).collect();
        let mut said = Vec::new();
        run(&fake, &dir, &jobs, Duration::from_secs(1), &mut |n, result| said.push((n, result)));
        assert_eq!(said.iter().map(|(n, r)| (*n, r.is_ok())).collect::<Vec<_>>(), [(0, false), (1, false), (2, true)], "{said:?}");
        assert!(failed(&dir, &jobs[1].key).unwrap().contains("did not finish"));
        assert!(picture(&dir, &jobs[2].key).is_file() && failed(&dir, &jobs[2].key).is_none());

        let mut said = Vec::new();
        run(Path::new("/nowhere/blender"), &dir, &jobs[2..], Duration::from_secs(1), &mut |_, result| said.push(result));
        assert!(said[0].as_ref().unwrap_err().starts_with("Cannot start Blender"));
    }

    /// The real thing, by hand: `CEDARHUB_BLENDER_SAMPLE=<model> cargo test real_blender -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs Blender and a model file"]
    fn real_blender_draws_the_sample_and_converts_it_for_the_viewer() {
        let src = PathBuf::from(std::env::var_os("CEDARHUB_BLENDER_SAMPLE").expect("CEDARHUB_BLENDER_SAMPLE names a model"));
        let before = fs::read(&src).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let job = Job { key: key(&src).unwrap(), src: src.clone(), turn: false };
        run(&crate::blender::find().expect("Blender is installed"), tmp.path(), std::slice::from_ref(&job), TIMEOUT, &mut |_, result| result.unwrap());
        let png = image::open(picture(tmp.path(), &job.key)).unwrap().to_rgba8();
        assert!(png.pixels().any(|p| p.0[3] == 255) && png.pixels().any(|p| p.0[3] == 0), "a model on a clear ground");
        if job.converts() {
            let mesh = crate::model::parse("preview.glb", &fs::read(model(tmp.path(), &job.key)).unwrap(), &|_| None).unwrap();
            println!("{} triangles, size {:?}", mesh.triangles.len(), mesh.size());
        }
        assert_eq!(fs::read(&src).unwrap(), before, "the source is not changed");
    }
}
