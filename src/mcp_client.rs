//! A small MCP client over stdio, for calling the tools of a server the user has installed
//! (the Blender MCP server). CedarHub starts the server, makes the calls a user action asked
//! for and stops it. What a tool returns is text to show or parse, never something to run.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const PROTOCOL: &str = "2025-06-18";
/// How long the server may take to start and answer `initialize` (a first `uvx` run downloads it).
const START_TIMEOUT: Duration = Duration::from_secs(120);

/// Folders looked at besides `PATH`: an app started from the Finder has a short `PATH`.
fn search_dirs() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.extend([home.join(".local/bin"), home.join(".cargo/bin")]);
    }
    dirs
}

/// Splits a command line as the settings hold it (`uvx mcp-for-blender --port 9877`) and finds
/// its program. No shell is involved: the words are passed as they are.
pub fn command(line: &str) -> Result<(PathBuf, Vec<String>), String> {
    let mut words = line.split_whitespace().map(str::to_string);
    let program = words.next().ok_or("No MCP server command is set.")?;
    let found = if program.contains('/') {
        Some(PathBuf::from(&program)).filter(|p| p.is_file())
    } else {
        search_dirs().into_iter().map(|d| d.join(&program)).find(|p| p.is_file())
    };
    Ok((found.ok_or(format!("The command {program} was not found."))?, words.collect()))
}

/// A tool as the server lists it. All of it is the server's own words: text to show.
#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub name: String,
    pub description: String,
    /// The JSON Schema of its arguments.
    pub schema: Value,
    /// The server says the tool changes nothing (`readOnlyHint`). A hint, not a promise.
    pub read_only: bool,
}

pub struct Client {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    next_id: u64,
}

impl Client {
    /// Starts the server and does the MCP handshake. Blocks; call it off the UI thread.
    pub fn start(program: &Path, args: &[String]) -> Result<Client, String> {
        let path = std::env::join_paths(search_dirs()).unwrap_or_default();
        let mut child = Command::new(program).args(args).env("PATH", path).current_dir(std::env::temp_dir())
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
            .spawn().map_err(|e| format!("Cannot start {}: {e}", program.display()))?;
        let (stdin, stdout) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut client = Client { child, stdin, lines, next_id: 0 };
        let hello = json!({ "protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": { "name": "CedarHub", "version": env!("CARGO_PKG_VERSION") } });
        client.request("initialize", hello, START_TIMEOUT)?;
        client.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
        Ok(client)
    }

    fn send(&mut self, message: &Value) -> Result<(), String> {
        writeln!(self.stdin, "{message}").and_then(|()| self.stdin.flush()).map_err(|e| format!("The MCP server stopped: {e}"))
    }

    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = match self.lines.recv_timeout(left) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => return Err(format!("The MCP server did not answer {method} in {} seconds.", timeout.as_secs())),
                Err(RecvTimeoutError::Disconnected) => return Err("The MCP server stopped before it answered.".to_string()),
            };
            // Anything that is not JSON is a stray log line.
            let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
            if message.get("method").is_some() {
                // A request of the server's own: only `ping` is answered, the rest is refused.
                if let Some(their_id) = message.get("id") {
                    let reply = if message["method"] == "ping" {
                        json!({ "jsonrpc": "2.0", "id": their_id, "result": {} })
                    } else {
                        json!({ "jsonrpc": "2.0", "id": their_id, "error": { "code": -32601, "message": "Method not found" } })
                    };
                    self.send(&reply)?;
                }
                continue;
            }
            if message.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if let Some(error) = message.get("error") {
                return Err(format!("The MCP server refused {method}: {}", error["message"].as_str().unwrap_or("no reason given")));
            }
            return Ok(message.get("result").cloned().unwrap_or(Value::Null));
        }
    }

    /// The tools the server offers. A server that gets its tools from another program (the Unity
    /// relay gets them from the editor) can list none at first, so an empty list is asked for
    /// again until `wait` has passed.
    pub fn tools(&mut self, wait: Duration) -> Result<Vec<Tool>, String> {
        let deadline = Instant::now() + wait;
        loop {
            let result = self.request("tools/list", json!({}), Duration::from_secs(30))?;
            let tools: Vec<Tool> = result["tools"].as_array().into_iter().flatten()
                .filter_map(|t| Some(Tool {
                    name: t["name"].as_str().filter(|n| !n.is_empty())?.to_string(),
                    description: t["description"].as_str().unwrap_or_default().to_string(),
                    schema: t.get("inputSchema").cloned().unwrap_or(Value::Null),
                    read_only: t["annotations"]["readOnlyHint"] == true,
                }))
                .take(500)
                .collect();
            if !tools.is_empty() || Instant::now() >= deadline {
                return Ok(tools);
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    }

    /// Calls one tool and returns the text it answered. A tool error is an `Err` with its text.
    pub fn call(&mut self, tool: &str, arguments: Value, timeout: Duration) -> Result<String, String> {
        let result = self.request("tools/call", json!({ "name": tool, "arguments": arguments }), timeout)?;
        let text: Vec<&str> = result["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect();
        let text = text.join("\n");
        if result["isError"] == true { Err(text) } else { Ok(text) }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in server: it answers the n-th line it reads with the n-th of `replies`
    /// (`initialize` is line 1, the `initialized` notification line 2).
    pub(crate) fn fake_server(dir: &Path, replies: &[&str]) -> PathBuf {
        let mut script = "#!/bin/sh\nn=0\nwhile read -r line; do\n  n=$((n+1))\n  case $n in\n".to_string();
        for (i, reply) in replies.iter().enumerate() {
            script.push_str(&format!("    {}) printf '%s\\n' '{}' ;;\n", i + 1, reply));
        }
        script.push_str("  esac\ndone\n");
        let path = dir.join("fake-mcp");
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn a_tool_call_returns_its_text_and_a_tool_error_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let server = fake_server(tmp.path(), &[
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"fake","version":"1"}}}"#,
            "",
            "starting up, not json\n{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\",\"params\":{}}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"one\"},{\"type\":\"text\",\"text\":\"two\"}]}}",
            r#"{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"no Blender"}],"isError":true}}"#,
            r#"{"jsonrpc":"2.0","id":4,"error":{"code":-32602,"message":"Unknown tool"}}"#,
        ]);
        let mut client = Client::start(&server, &[]).unwrap();
        let wait = Duration::from_secs(5);
        assert_eq!(client.call("a", json!({}), wait).unwrap(), "one\ntwo");
        assert_eq!(client.call("b", json!({}), wait).unwrap_err(), "no Blender");
        assert_eq!(client.call("c", json!({}), wait).unwrap_err(), "The MCP server refused tools/call: Unknown tool");
        assert!(client.call("d", json!({}), Duration::from_millis(200)).unwrap_err().contains("did not answer"));
    }

    #[test]
    fn tools_are_listed_again_while_the_server_has_none_yet() {
        let tmp = tempfile::tempdir().unwrap();
        let server = fake_server(tmp.path(), &[
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"fake","version":"1"}}}"#,
            "",
            r#"{"jsonrpc":"2.0","id":2,"result":{"tools":[]}}"#,
            r#"{"jsonrpc":"2.0","id":3,"result":{"tools":[{"name":"scene_info","description":"Reads the scene","inputSchema":{"type":"object"},"annotations":{"readOnlyHint":true}},{"name":"create_object"},{"description":"no name"}]}}"#,
        ]);
        let mut client = Client::start(&server, &[]).unwrap();
        let tools = client.tools(Duration::from_secs(5)).unwrap();
        assert_eq!(tools.iter().map(|t| (t.name.as_str(), t.read_only)).collect::<Vec<_>>(), [("scene_info", true), ("create_object", false)]);
        assert_eq!(tools[0].description, "Reads the scene");
    }

    #[test]
    fn the_command_line_is_split_without_a_shell() {
        assert_eq!(command("  ").unwrap_err(), "No MCP server command is set.");
        assert_eq!(command("no-such-cedarhub-command x").unwrap_err(), "The command no-such-cedarhub-command was not found.");
        let (program, args) = command("sh -c $(rm)").unwrap();
        assert!(program.ends_with("sh"));
        assert_eq!(args, ["-c", "$(rm)"]);
    }

    /// The real server, by hand: `cargo test real_blender_mcp -- --ignored --nocapture`.
    /// It only asks for the add-on's status; nothing in Blender changes.
    #[test]
    #[ignore = "needs uvx and the Blender MCP server"]
    fn real_blender_mcp_server_answers_a_read_only_call() {
        let (program, args) = command(crate::blender::MCP_COMMAND).unwrap();
        let mut client = Client::start(&program, &args).unwrap();
        // With Blender closed this is the server's own "cannot connect" text, which still
        // shows that the handshake and the call went through.
        println!("{:?}", client.call("get_addon_status", json!({}), Duration::from_secs(30)));
    }
}
