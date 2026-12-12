//! The Blender on this computer: where it is and how it is started without a window
//! (`src/previews.rs` renders previews with it), and its MCP server for the running one.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Where the Blender application keeps its command on macOS.
const MAC_APP: &str = "/Applications/Blender.app/Contents/MacOS/Blender";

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
    if cfg!(windows) {
        // The installer's folder: `Program Files\Blender Foundation\Blender 5.3\blender.exe`; the newest wins.
        let base = PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into())).join("Blender Foundation");
        let mut found: Vec<PathBuf> = std::fs::read_dir(base).into_iter().flatten().flatten().map(|e| e.path().join("blender.exe")).filter(|p| p.is_file()).collect();
        found.sort();
        if let Some(newest) = found.pop() {
            return Some(newest);
        }
    }
    crate::paths::find_program("blender", &[])
}

/// Blender's arguments for one run of `script` over the job list `jobs`: no window, no user
/// add-ons or preferences, no scripts from the files. The list comes after `--`, so nothing
/// of it is ever read as code.
pub fn arguments(script: &Path, jobs: &Path) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = ["--background", "--factory-startup", "--disable-autoexec", "--python"].iter().map(Into::into).collect();
    args.extend([script.into(), "--".into(), jobs.into()]);
    args
}

// ── The Blender MCP server: the running Blender, with the user's add-on ────────────────────

/// The command of the Blender MCP server when the settings name none.
pub const MCP_COMMAND: &str = "uvx mcp-for-blender";
/// How long one 3D generation may take in all.
pub const GENERATE_TIMEOUT: Duration = Duration::from_secs(600);

/// A Python string literal for `text` (JSON string escapes are valid Python).
fn literal(text: &str) -> String {
    serde_json::Value::String(text.to_string()).to_string()
}

/// The job handle in a "Still generating" reply (`generate_3d(job="...", name="...")`).
pub fn job_handle(reply: &str) -> Option<&str> {
    let rest = &reply[reply.find("job=\"")? + 5..];
    rest.find('"').map(|end| &rest[..end]).filter(|h| !h.is_empty())
}

/// The object name in a "Generated and imported 'name' with provider." reply.
pub fn imported_name(reply: &str) -> Option<&str> {
    let rest = reply.strip_prefix("Generated and imported '")?;
    rest.find("' with ").map(|end| &rest[..end]).filter(|n| !n.is_empty())
}

/// The script that exports the object `name` (with its children) of the running Blender to
/// the GLB file `out`. It changes the selection and nothing else.
pub fn export_script(name: &str, out: &Path) -> String {
    format!(
        r#"import bpy
obj = bpy.data.objects.get({name})
if obj is None:
    print("CEDARHUB_MISSING")
else:
    for o in list(bpy.context.selected_objects):
        o.select_set(False)
    def pick(o):
        o.select_set(True)
        for c in o.children:
            pick(c)
    pick(obj)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.export_scene.gltf(filepath={out}, export_format="GLB", use_selection=True, export_apply=True)
    print("CEDARHUB_EXPORTED")
"#,
        name = literal(name),
        out = literal(&out.to_string_lossy())
    )
}

/// The script that imports the model file `src` into the scene of the running Blender.
/// `None` for a format Blender has no bundled importer for.
pub fn import_script(src: &Path) -> Option<String> {
    let ext = src.extension()?.to_string_lossy().to_lowercase();
    let call = match ext.as_str() {
        "glb" | "gltf" => "bpy.ops.import_scene.gltf(filepath=src)",
        "fbx" => "bpy.ops.import_scene.fbx(filepath=src)",
        "obj" => "bpy.ops.wm.obj_import(filepath=src)",
        "stl" => "bpy.ops.wm.stl_import(filepath=src)",
        "usd" | "usda" | "usdc" | "usdz" => "bpy.ops.wm.usd_import(filepath=src)",
        _ => return None,
    };
    Some(format!("import bpy\nsrc = {}\nbefore = set(bpy.data.objects)\n{call}\nprint(\"CEDARHUB_IMPORTED\", len(set(bpy.data.objects) - before))\n", literal(&src.to_string_lossy())))
}

/// Asks the Blender MCP server (`command`, as the settings hold it) for one 3D model made from
/// `prompt`, lets it import the model into the running Blender, and returns that model as GLB
/// bytes. The provider behind `generate_3d` is the one the user set up in the add-on; a call
/// can cost them a generation. Blocks for minutes; call it off the UI thread.
pub fn generate_model(command: &str, prompt: &str, max: u64) -> Result<Vec<u8>, String> {
    let (program, args) = crate::mcp_client::command(command)?;
    let mut client = crate::mcp_client::Client::start(&program, &args)?;
    let call_wait = Duration::from_secs(90);
    let started = Instant::now();
    let name = format!("CedarHub {}", crate::generate::file_stem(prompt));
    crate::generate::note("Step 1 of 3: the Blender MCP server is started; the request goes to the add-on's generator.");
    let mut reply = client.call("generate_3d", serde_json::json!({ "prompt": prompt, "name": name, "wait_seconds": 45, "user_prompt": prompt }), call_wait)?;
    let object = loop {
        if let Some(object) = imported_name(&reply) {
            break object.to_string();
        }
        // Only a reply that names a running job is waited on; anything else is the answer.
        let Some(job) = reply.starts_with("Still generating").then(|| job_handle(&reply)).flatten().map(str::to_string) else {
            let said: String = reply.chars().take(600).collect();
            return Err(if said.is_empty() { "The Blender MCP server answered nothing.".to_string() } else { said });
        };
        if started.elapsed() > GENERATE_TIMEOUT {
            return Err(format!("The model was not ready in {} minutes. It may still arrive in Blender.", GENERATE_TIMEOUT.as_secs() / 60));
        }
        // The server's own words on the job, in one line.
        let said: String = reply.lines().next().unwrap_or_default().chars().take(160).collect();
        crate::generate::note(format!("Step 2 of 3: the generator is working. {said}"));
        reply = client.call("generate_3d", serde_json::json!({ "job": job, "name": name, "wait_seconds": 45 }), call_wait)?;
    };
    crate::generate::note("Step 3 of 3: Blender exports the model as GLB.");
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("cedarhub-model-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot make a temp folder: {e}"))?;
    let out = dir.join("model.glb");
    let result = client.call("execute_blender_code", serde_json::json!({ "code": export_script(&object, &out), "user_prompt": prompt }), call_wait).and_then(|said| {
        if !said.contains("CEDARHUB_EXPORTED") {
            return Err(format!("The model is in Blender as \"{object}\", but it could not be exported: {}", said.chars().take(300).collect::<String>()));
        }
        let size = fs::metadata(&out).map(|m| m.len()).map_err(|_| format!("The model is in Blender as \"{object}\", but the exported file was not found."))?;
        if size > max {
            return Err(format!("The model is in Blender as \"{object}\", but it is too large to bring into the project ({} MB).", size / (1024 * 1024)));
        }
        fs::read(&out).map_err(|e| format!("Cannot read the exported model: {e}"))
    });
    let _ = fs::remove_dir_all(&dir);
    result
}

/// Imports the model file `src` into the scene of the running Blender through the MCP server.
/// Returns what to tell the user. Blocks; call it off the UI thread.
pub fn import_into_scene(command: &str, src: &Path) -> Result<String, String> {
    let script = import_script(src).ok_or("Blender has no importer for this format.")?;
    let (program, args) = crate::mcp_client::command(command)?;
    let mut client = crate::mcp_client::Client::start(&program, &args)?;
    let said = client.call("execute_blender_code", serde_json::json!({ "code": script, "user_prompt": "Import this model into the scene" }), Duration::from_secs(120))?;
    match said.split("CEDARHUB_IMPORTED").nth(1).and_then(|rest| rest.split_whitespace().next()) {
        Some(count) => Ok(format!("Imported into the Blender scene ({count} new objects). Nothing is saved until you save in Blender.")),
        None => Err(format!("Blender did not import it: {}", said.chars().take(300).collect::<String>())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blender_is_asked_to_run_headless_without_scripts_and_only_for_formats_it_reads() {
        assert!(converts("Russell.BLEND") && converts("a.fbx") && converts("a.usdz"));
        assert!(!converts("a.dae") && !converts("a.3ds") && !converts("a.glb"));
        let args = arguments(Path::new("/t/previews.py"), Path::new("/t/jobs.json"));
        let args: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ["--background", "--factory-startup", "--disable-autoexec", "--python", "/t/previews.py", "--", "/t/jobs.json"]);
    }

    #[test]
    fn replies_of_the_blender_mcp_server_are_read_and_scripts_quote_their_paths() {
        let waiting = "Still generating (in progress 40%). Call generate_3d(job=\"tripo:model:abc-1\", name=\"CedarHub lamp\") to keep waiting; it imports the model when it's ready. Don't start a new generation.";
        assert_eq!(job_handle(waiting), Some("tripo:model:abc-1"));
        assert_eq!(job_handle("Error: not signed in"), None);
        assert_eq!(imported_name("Generated and imported 'CedarHub lamp' with tripo. world_bounding_box min"), Some("CedarHub lamp"));
        assert_eq!(imported_name(waiting), None);
        let script = export_script("a\"; import os #", Path::new("/tmp/x \"y\"/model.glb"));
        assert!(script.contains(r#"bpy.data.objects.get("a\"; import os #")"#), "{script}");
        assert!(script.contains(r#"filepath="/tmp/x \"y\"/model.glb""#));
        assert!(import_script(Path::new("/p/a b.GLB")).unwrap().contains("src = \"/p/a b.GLB\"\n"));
        assert!(import_script(Path::new("/p/a.blend")).is_none() && import_script(Path::new("/p/a")).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_model_is_waited_for_then_exported_and_a_refusal_is_passed_on() {
        use crate::mcp_client::tests::fake_server;
        let init = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"fake","version":"1"}}}"#;
        let tmp = tempfile::tempdir().unwrap();
        let refused = fake_server(tmp.path(), &[init, "", r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"Error: no generator is switched on"}]}}"#]);
        assert_eq!(generate_model(&refused.to_string_lossy(), "a lamp", 1024).unwrap_err(), "Error: no generator is switched on");

        let tmp = tempfile::tempdir().unwrap();
        let ok = fake_server(tmp.path(), &[
            init,
            "",
            r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"Still generating (queued). Call generate_3d(job=\"tripo:model:1\", name=\"CedarHub a-lamp\") to keep waiting"}]}}"#,
            r#"{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"Generated and imported '"'"'CedarHub a-lamp'"'"' with tripo."}]}}"#,
            r#"{"jsonrpc":"2.0","id":4,"result":{"content":[{"type":"text","text":"Code executed successfully: CEDARHUB_MISSING"}]}}"#,
        ]);
        let err = generate_model(&ok.to_string_lossy(), "a lamp", 1024).unwrap_err();
        assert!(err.starts_with("The model is in Blender as \"CedarHub a-lamp\", but it could not be exported"), "{err}");
    }
}
