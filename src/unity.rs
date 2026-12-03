//! A read-only look at a Unity project inside the project folder: the editor version, what is
//! in `Assets` and which packages it uses. Nothing here writes, and Unity is never started.

use std::fs;
use std::path::{Path, PathBuf};

use crate::workspace::Root;

/// The walk through `Assets` stops after this many entries.
pub const MAX_ENTRIES: usize = 50_000;

/// The folder inside `Assets` that CedarHub copies files into, on the user's confirmation.
pub const IMPORT_DIR: &str = "CedarHub";

/// Folders Unity builds itself. They are not project content, so counts leave them out.
pub const GENERATED: [&str; 6] = ["Library", "Temp", "Logs", "obj", "UserSettings", "Build"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Project {
    /// The Unity project folder relative to the root; empty when the root is the Unity project.
    pub dir: PathBuf,
    /// The editor version from `ProjectSettings/ProjectVersion.txt`, such as `6000.6.4f1`.
    pub version: String,
    pub scenes: u64,
    pub prefabs: u64,
    pub scripts: u64,
    pub materials: u64,
    pub shaders: u64,
    pub animations: u64,
    /// Every file in `Assets` but the `.meta` files, and their bytes.
    pub assets: u64,
    pub bytes: u64,
    /// Packages of `Packages/manifest.json` with their versions; built-in modules are left out.
    pub packages: Vec<(String, String)>,
    /// Scenes of the build list (`EditorBuildSettings.asset`), in build order.
    pub build_scenes: Vec<String>,
    /// The walk stopped at [`MAX_ENTRIES`].
    pub partial: bool,
}

const VERSION_FILE: &str = "ProjectSettings/ProjectVersion.txt";

fn version(root: &Root, dir: &Path) -> Option<String> {
    let text = root.read_text(&dir.join(VERSION_FILE)).ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix("m_EditorVersion:"))?;
    Some(line.trim().to_string()).filter(|v| !v.is_empty())
}

/// The Unity project folder: the root itself, or else the first folder directly inside it (by
/// name) that holds `ProjectSettings/ProjectVersion.txt`. Dot-folders and links are not looked into.
pub fn locate(root: &Root) -> Option<(PathBuf, String)> {
    if let Some(v) = version(root, Path::new("")) {
        return Some((PathBuf::new(), v));
    }
    let mut dirs: Vec<PathBuf> = root.list(Path::new("")).ok()?.into_iter().filter(|e| e.is_dir).map(|e| e.rel).collect();
    dirs.sort();
    dirs.into_iter().find_map(|dir| version(root, &dir).map(|v| (dir, v)))
}

/// The folders of the root that Unity generates, relative to the root. Empty with no Unity project.
pub fn generated(root: &Root) -> Vec<PathBuf> {
    locate(root).map(|(dir, _)| GENERATED.iter().map(|name| dir.join(name)).collect()).unwrap_or_default()
}

fn packages(root: &Root, dir: &Path) -> Vec<(String, String)> {
    let Ok(text) = root.read_text(&dir.join("Packages/manifest.json")) else { return Vec::new() };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
    let Some(deps) = value.get("dependencies").and_then(|d| d.as_object()) else { return Vec::new() };
    let mut out: Vec<(String, String)> = deps.iter()
        .filter(|(name, _)| !name.starts_with("com.unity.modules."))
        .map(|(name, v)| (name.clone(), v.as_str().unwrap_or_default().to_string()))
        .collect();
    out.sort();
    out
}

fn build_scenes(root: &Root, dir: &Path) -> Vec<String> {
    let Ok(text) = root.read_text(&dir.join("ProjectSettings/EditorBuildSettings.asset")) else { return Vec::new() };
    let mut out = Vec::new();
    let mut enabled = true;
    for line in text.lines().map(str::trim) {
        if let Some(v) = line.strip_prefix("- enabled:") {
            enabled = v.trim() == "1";
        } else if let Some(path) = line.strip_prefix("path:").map(str::trim).filter(|p| enabled && !p.is_empty()) {
            out.push(path.to_string());
        }
    }
    out
}

/// The folders that are the Unity project, relative to the root: the project folder itself,
/// or its `Assets`, `Packages` and `ProjectSettings` when the root is the Unity project (so
/// the rest of the root stays the user's own). CedarHub only reads inside them.
pub fn project_dirs(root: &Root) -> Vec<PathBuf> {
    match locate(root) {
        Some((dir, _)) if dir.as_os_str().is_empty() => ["Assets", "Packages", "ProjectSettings"].iter().map(PathBuf::from).collect(),
        Some((dir, _)) => vec![dir],
        None => Vec::new(),
    }
}

/// Reads the Unity project of the root, when it has one.
pub fn read(root: &Root) -> Option<Project> {
    let (dir, version) = locate(root)?;
    let mut p = Project { packages: packages(root, &dir), build_scenes: build_scenes(root, &dir), dir, version, ..Project::default() };
    let mut stack = vec![p.dir.join("Assets")];
    let mut seen = 0usize;
    while let Some(at) = stack.pop() {
        let Ok(entries) = fs::read_dir(root.path().join(&at)) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            seen += 1;
            if seen > MAX_ENTRIES {
                p.partial = true;
                stack.clear();
                break;
            }
            let rel = at.join(&name);
            if meta.is_dir() {
                stack.push(rel);
                continue;
            }
            let ext = rel.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if ext == "meta" {
                continue;
            }
            p.assets += 1;
            p.bytes += meta.len();
            match ext.as_str() {
                "unity" => p.scenes += 1,
                "prefab" => p.prefabs += 1,
                "cs" => p.scripts += 1,
                "mat" => p.materials += 1,
                "shader" | "shadergraph" | "hlsl" => p.shaders += 1,
                "anim" | "controller" => p.animations += 1,
                _ => {}
            }
        }
    }
    Some(p)
}

/// The project as plain text, for the MCP overview.
pub fn summary(p: &Project) -> String {
    let at = if p.dir.as_os_str().is_empty() { "the project root".to_string() } else { p.dir.to_string_lossy().into_owned() };
    let mut out = format!("Unity project: {at}, editor {}\n", p.version);
    out.push_str(&format!(
        "Assets: {} files ({} scenes, {} prefabs, {} scripts, {} materials, {} shaders, {} animations){}\n",
        p.assets, p.scenes, p.prefabs, p.scripts, p.materials, p.shaders, p.animations,
        if p.partial { ", counted in part" } else { "" }
    ));
    if !p.build_scenes.is_empty() {
        out.push_str(&format!("Build scenes: {}\n", p.build_scenes.join(", ")));
    }
    if !p.packages.is_empty() {
        let list: Vec<String> = p.packages.iter().map(|(name, v)| format!("{name} {v}")).collect();
        out.push_str(&format!("Packages: {}\n", list.join(", ")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(at: &str) -> (tempfile::TempDir, Root) {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().join(at);
        for dir in ["ProjectSettings", "Packages", "Assets/Scenes", "Assets/Scripts", "Library/Cache"] {
            fs::create_dir_all(base.join(dir)).unwrap();
        }
        fs::write(base.join(VERSION_FILE), "m_EditorVersion: 6000.6.4f1\nm_EditorVersionWithRevision: 6000.6.4f1 (abc)\n").unwrap();
        fs::write(base.join("Packages/manifest.json"), r#"{"dependencies":{"com.unity.inputsystem":"1.20.0","com.unity.modules.audio":"1.0.0"}}"#).unwrap();
        fs::write(base.join("ProjectSettings/EditorBuildSettings.asset"), "EditorBuildSettings:\n  m_Scenes:\n  - enabled: 1\n    path: Assets/Scenes/Dock.unity\n    guid: 1\n  - enabled: 0\n    path: Assets/Scenes/Old.unity\n").unwrap();
        for file in ["Assets/Scenes/Dock.unity", "Assets/Scenes/Dock.unity.meta", "Assets/Scripts/Door.cs", "Assets/Crate.prefab", "Library/Cache/big.bin"] {
            fs::write(base.join(file), "x").unwrap();
        }
        let root = Root::open(tmp.path()).unwrap();
        (tmp, root)
    }

    #[test]
    fn a_unity_project_is_found_in_the_root_or_one_folder_down_and_only_read() {
        for at in ["", "Game"] {
            let (_tmp, root) = project(at);
            let p = read(&root).expect("a Unity project");
            assert_eq!((p.dir.as_path(), p.version.as_str()), (Path::new(at), "6000.6.4f1"));
            assert_eq!((p.scenes, p.prefabs, p.scripts, p.assets, p.bytes), (1, 1, 1, 3, 3), "meta files and Library are not counted");
            assert_eq!(p.packages, [("com.unity.inputsystem".to_string(), "1.20.0".to_string())]);
            assert_eq!(p.build_scenes, ["Assets/Scenes/Dock.unity"]);
            assert!(generated(&root).contains(&Path::new(at).join("Library")));
            assert_eq!(project_dirs(&root).len(), if at.is_empty() { 3 } else { 1 });
            assert!(summary(&p).contains("editor 6000.6.4f1"));
        }
    }

    #[test]
    fn a_folder_without_project_settings_is_not_a_unity_project() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("Assets")).unwrap();
        let root = Root::open(tmp.path()).unwrap();
        assert_eq!(read(&root), None);
        assert!(generated(&root).is_empty());
    }
}
