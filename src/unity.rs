//! A read-only look at a Unity project inside the project folder: the editor version, what is
//! in `Assets` and which packages it uses. Nothing here writes, and Unity is never started.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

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

// ── The Unity Editor, through its own MCP relay ─────────────────────────────────────────────

/// Where Unity installs its relays, below the home folder.
const RELAY_DIR: &str = ".unity/relay";
/// How long the relay may take to get the editor's tools after it starts.
const TOOLS_WAIT: Duration = Duration::from_secs(8);
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
/// A tool answer longer than this is cut for showing.
pub const MAX_ANSWER_CHARS: usize = 64 * 1024;

/// The relay command when the settings hold none: the installed relay, in MCP mode.
pub fn relay_command() -> Option<String> {
    let dir = crate::paths::home()?.join(RELAY_DIR);
    // macOS: `relay_mac_arm64.app/Contents/MacOS/relay_mac_arm64`; Windows: a `relay_win*.exe`.
    let mut found: Vec<PathBuf> = fs::read_dir(&dir).ok()?.flatten().filter_map(|e| {
        let (path, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
        let stem = name.strip_suffix(".app").or_else(|| name.strip_suffix(".exe")).unwrap_or(&name).to_string();
        let wanted = if cfg!(windows) { stem.starts_with("relay_win") } else { stem.starts_with("relay_mac") || stem.starts_with("relay_linux") };
        let program = if name.ends_with(".app") { path.join("Contents/MacOS").join(&stem) } else { path };
        (wanted && program.is_file()).then_some(program)
    }).collect();
    found.sort();
    let relay = found.into_iter().next()?;
    // A path with a space cannot be one word of a command line; the user sets the command then.
    (!relay.display().to_string().contains(char::is_whitespace)).then(|| format!("{} --mcp", relay.display()))
}

/// The program and arguments that start the relay for the Unity project at `project`.
/// `command` is the user's setting; empty means the installed relay.
fn relay(command: &str, project: &Path) -> Result<(PathBuf, Vec<String>), String> {
    let line = match command.trim() {
        "" => relay_command().ok_or("The Unity MCP relay was not found in ~/.unity/relay. Install the Unity AI Assistant package and start MCP in the editor, or set the relay command in Settings.")?,
        line => line.to_string(),
    };
    let (program, mut args) = crate::mcp_client::command(&line)?;
    if !args.iter().any(|a| a == "--project-path") {
        // Its own argument, so a path with spaces stays one word.
        args.extend(["--project-path".to_string(), project.display().to_string()]);
    }
    Ok((program, args))
}

const NO_EDITOR: &str = "The Unity editor offers no tools. Open this project in Unity, start its MCP server (the AI Assistant package) and approve CedarHub there, then try again.";

/// Asks the running Unity editor which tools it offers. Blocks; nothing in Unity changes.
pub fn editor_tools(command: &str, project: &Path) -> Result<Vec<crate::mcp_client::Tool>, String> {
    let (program, args) = relay(command, project)?;
    let mut client = crate::mcp_client::Client::start(&program, &args)?;
    let tools = client.tools(TOOLS_WAIT)?;
    if tools.is_empty() { Err(NO_EDITOR.to_string()) } else { Ok(tools) }
}

/// Runs one tool of the running Unity editor with `arguments` and returns what it answered.
/// Blocks. The answer is text to show, never something to run.
pub fn editor_call(command: &str, project: &Path, tool: &str, arguments: &serde_json::Value) -> Result<String, String> {
    let (program, args) = relay(command, project)?;
    let mut client = crate::mcp_client::Client::start(&program, &args)?;
    // The relay knows the tool only once the editor has handed its list over.
    if !client.tools(TOOLS_WAIT)?.iter().any(|t| t.name == tool) {
        return Err(format!("The Unity editor does not offer the tool {tool} now. Connect again."));
    }
    let cut = |text: String| match text.char_indices().nth(MAX_ANSWER_CHARS) {
        Some((at, _)) => format!("{}\n(cut: the answer is longer)", &text[..at]),
        None => text,
    };
    client.call(tool, arguments.clone(), CALL_TIMEOUT).map(cut).map_err(cut)
}

/// The arguments a user typed for a tool: they must be one JSON object.
pub fn parse_arguments(text: &str) -> Result<serde_json::Value, String> {
    let text = if text.trim().is_empty() { "{}" } else { text };
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(v) if v.is_object() => Ok(v),
        Ok(_) => Err("The arguments must be one JSON object: { ... }".to_string()),
        Err(e) => Err(format!("The arguments are not JSON: {e}")),
    }
}

/// A starting text for a tool's arguments: its required properties with empty values of
/// their types, and the other properties named below as a reminder.
pub fn arguments_template(schema: &serde_json::Value) -> String {
    use serde_json::{Map, Value, json};
    let props = schema["properties"].as_object().cloned().unwrap_or_default();
    let required: Vec<&str> = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut out = Map::new();
    for name in &required {
        let p = &props.get(*name).cloned().unwrap_or(Value::Null);
        let kind = p["type"].as_str().or_else(|| p["type"][0].as_str()).unwrap_or("string");
        let value = p.get("default").cloned().or_else(|| p["enum"].get(0).cloned()).unwrap_or(match kind {
            "number" | "integer" => json!(0),
            "boolean" => json!(false),
            "array" => json!([]),
            "object" => json!({}),
            _ => json!(""),
        });
        out.insert(name.to_string(), value);
    }
    serde_json::to_string_pretty(&Value::Object(out)).unwrap_or_else(|_| "{}".to_string())
}

/// The properties of a tool's arguments that are not required, for the hint under the field.
pub fn optional_arguments(schema: &serde_json::Value) -> Vec<String> {
    let required: Vec<&str> = schema["required"].as_array().into_iter().flatten().filter_map(serde_json::Value::as_str).collect();
    schema["properties"].as_object().into_iter().flat_map(|p| p.keys()).filter(|k| !required.contains(&k.as_str())).take(24).cloned().collect()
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

    #[test]
    fn tool_arguments_start_from_the_schema_and_must_be_an_object() {
        let schema = serde_json::json!({
            "type": "object",
            "properties": { "name": { "type": "string" }, "count": { "type": "integer" }, "mode": { "enum": ["add", "replace"] }, "deep": { "type": "boolean" } },
            "required": ["name", "count", "mode"],
        });
        let template: serde_json::Value = serde_json::from_str(&arguments_template(&schema)).unwrap();
        assert_eq!(template, serde_json::json!({ "name": "", "count": 0, "mode": "add" }));
        assert_eq!(optional_arguments(&schema), ["deep"]);
        assert_eq!(arguments_template(&serde_json::Value::Null), "{}");
        assert_eq!(parse_arguments("  ").unwrap(), serde_json::json!({}));
        assert!(parse_arguments("[1]").unwrap_err().contains("one JSON object"));
        assert!(parse_arguments("{name: 1}").unwrap_err().contains("not JSON"));
    }

    #[cfg(unix)]
    #[test]
    fn the_editor_is_reached_through_the_relay_command_with_the_project_path() {
        let tmp = tempfile::tempdir().unwrap();
        let server = crate::mcp_client::tests::fake_server(tmp.path(), &[
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"fake","version":"1"}}}"#,
            "",
            r#"{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"scene_info","annotations":{"readOnlyHint":true}}]}}"#,
            r#"{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"Dock, 12 objects"}]}}"#,
        ]);
        let command = server.display().to_string();
        let project = tmp.path().join("My Game");
        let (_, args) = relay(&command, &project).unwrap();
        assert_eq!(args, ["--project-path".to_string(), project.display().to_string()], "the path is one argument");
        assert_eq!(editor_call(&command, &project, "scene_info", &serde_json::json!({})).unwrap(), "Dock, 12 objects");
        assert!(editor_call(&command, &project, "delete_all", &serde_json::json!({})).unwrap_err().contains("does not offer"));
    }
}
