//! Blender as a converter: a model CedarHub cannot read itself (`.blend`, `.fbx`, USD) is
//! exported to GLB by a Blender that runs without a window, and the viewer shows that GLB.
//! The source file is only read, scripts inside a `.blend` are not run, and the GLB lives in
//! the temp folder just long enough to be loaded.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A conversion that takes longer is stopped.
pub const TIMEOUT: Duration = Duration::from_secs(120);

/// Where the Blender application keeps its command on macOS.
const MAC_APP: &str = "/Applications/Blender.app/Contents/MacOS/Blender";

/// What Blender runs. The paths come after `--`, so nothing of them is ever read as code.
const SCRIPT: &str = r#"
import sys
import bpy

src, out = sys.argv[sys.argv.index("--") + 1:][:2]
ext = src.lower().rsplit(".", 1)[-1]
if ext == "blend":
    bpy.ops.wm.open_mainfile(filepath=src, load_ui=False, use_scripts=False)
else:
    bpy.ops.wm.read_factory_settings(use_empty=True)
    if ext == "fbx":
        bpy.ops.import_scene.fbx(filepath=src)
    else:
        bpy.ops.wm.usd_import(filepath=src)
bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", export_apply=True, export_animations=False, export_image_format="NONE")
"#;

/// Formats Blender is asked to convert. Collada and 3DS are not: Blender 5 reads neither
/// without an add-on.
pub fn converts(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".blend", ".fbx", ".usd", ".usda", ".usdc", ".usdz"].iter().any(|ext| lower.ends_with(ext))
}

/// The Blender command: `CEDARHUB_BLENDER` when set, the macOS application, or `blender` on `PATH`.
pub fn find() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("CEDARHUB_BLENDER").map(PathBuf::from) {
        return Some(path).filter(|p| p.is_file());
    }
    let app = PathBuf::from(MAC_APP);
    if app.is_file() {
        return Some(app);
    }
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|dir| dir.join("blender")).find(|p| p.is_file()))
}

/// Blender's arguments for one conversion: no window, no user add-ons or preferences, no
/// scripts from the file.
pub fn arguments(script: &Path, src: &Path, out: &Path) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = ["--background", "--factory-startup", "--disable-autoexec", "--python"].iter().map(Into::into).collect();
    args.extend([script.into(), "--".into(), src.into(), out.into()]);
    args
}

/// Converts `src` to GLB with `blender` and returns the GLB bytes (at most `max`). Blocks
/// until Blender ends or [`TIMEOUT`] passes; call it off the UI thread.
pub fn convert(blender: &Path, src: &Path, max: u64) -> Result<Vec<u8>, String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("cedarhub-blender-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot make a temp folder: {e}"))?;
    let result = run(blender, src, &dir, max);
    let _ = fs::remove_dir_all(&dir);
    result
}

fn run(blender: &Path, src: &Path, dir: &Path, max: u64) -> Result<Vec<u8>, String> {
    let (script, out) = (dir.join("convert.py"), dir.join("preview.glb"));
    fs::write(&script, SCRIPT).map_err(|e| format!("Cannot write the Blender script: {e}"))?;
    let mut child = Command::new(blender).args(arguments(&script, src, &out))
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().map_err(|e| format!("Cannot start Blender: {e}"))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Blender did not finish in {} seconds and was stopped.", TIMEOUT.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(format!("Blender failed: {e}")),
        }
    }
    let size = fs::metadata(&out).map(|m| m.len()).map_err(|_| "Blender could not convert this file.".to_string())?;
    if size > max {
        return Err(format!("The converted model is too large to show ({} MB).", size / (1024 * 1024)));
    }
    fs::read(&out).map_err(|e| format!("Cannot read the converted model: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blender_is_asked_to_run_headless_without_scripts_and_only_for_formats_it_reads() {
        assert!(converts("Russell.BLEND") && converts("a.fbx") && converts("a.usdz"));
        assert!(!converts("a.dae") && !converts("a.3ds") && !converts("a.glb"));
        let args = arguments(Path::new("/t/convert.py"), Path::new("/p/a b.fbx"), Path::new("/t/preview.glb"));
        let args: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ["--background", "--factory-startup", "--disable-autoexec", "--python", "/t/convert.py", "--", "/p/a b.fbx", "/t/preview.glb"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_converter_that_writes_nothing_is_an_error_and_leaves_no_temp_folder() {
        let before = fs::read_dir(std::env::temp_dir()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&format!("cedarhub-blender-{}-", std::process::id()))).count();
        let err = convert(Path::new("/usr/bin/true"), Path::new("/nowhere/a.fbx"), 1024).unwrap_err();
        assert_eq!(err, "Blender could not convert this file.");
        assert!(convert(Path::new("/nowhere/blender"), Path::new("/nowhere/a.fbx"), 1024).unwrap_err().starts_with("Cannot start Blender"));
        let after = fs::read_dir(std::env::temp_dir()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&format!("cedarhub-blender-{}-", std::process::id()))).count();
        assert_eq!(before, after);
    }

    /// The real thing, by hand: `CEDARHUB_BLENDER_SAMPLE=<model> cargo test real_blender -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs Blender and a model file"]
    fn real_blender_converts_the_sample_into_a_mesh_the_viewer_reads() {
        let sample = PathBuf::from(std::env::var_os("CEDARHUB_BLENDER_SAMPLE").expect("CEDARHUB_BLENDER_SAMPLE names a model"));
        let before = fs::read(&sample).unwrap();
        let glb = convert(&find().expect("Blender is installed"), &sample, crate::workspace::MAX_MODEL_BYTES).unwrap();
        let mesh = crate::model::parse("preview.glb", &glb, &|_| None).unwrap();
        println!("{} bytes of GLB, {} triangles, size {:?}", glb.len(), mesh.triangles.len(), mesh.size());
        assert!(!mesh.triangles.is_empty());
        assert_eq!(fs::read(&sample).unwrap(), before, "the source is not changed");
    }
}
