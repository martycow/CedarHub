//! The HTTP client of the Tools section: a request as it is typed, the answer, and the
//! requests that are kept. Nothing is sent but by [`send`], and what looks like a secret is
//! left out of what is kept. No UI.

use std::io::Read as _;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::formats::{self, Form};

pub const METHODS: [&str; 6] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"];
/// The longest answer that is read; the rest is left out.
pub const MAX_ANSWER: u64 = 8 * 1024 * 1024;
/// The longest answer that is shown.
pub const MAX_SHOWN: usize = 256 * 1024;
const TIMEOUT: Duration = Duration::from_secs(60);
/// The file next to `settings.toml` with the requests that are kept.
pub const FILE: &str = "requests.json";
pub const MAX_KEPT: usize = 100;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ask {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// The answer was longer than what is read.
    pub cut: bool,
    pub millis: u64,
}

/// How the app sends; tests put a function of their own here.
pub type Sender = fn(&Ask) -> Result<Reply, String>;

/// Whether the method goes with a body.
pub fn has_body(method: &str) -> bool {
    matches!(method, "POST" | "PUT" | "PATCH" | "DELETE")
}

impl Ask {
    /// A request from the fields. Headers are lines `Name: value`; an empty line and one that
    /// starts with `#` are passed over.
    pub fn read(method: &str, url: &str, headers: &str, body: &str) -> Result<Ask, String> {
        let url = url.trim();
        if url.is_empty() { return Err("Type an address.".to_string()); }
        let url = if url.contains("://") { url.to_string() } else if is_local(url) { format!("http://{url}") } else { format!("https://{url}") };
        if !["http://", "https://"].iter().any(|s| url.to_lowercase().starts_with(s)) { return Err("Only http and https addresses.".to_string()); }
        if url.chars().any(|c| c.is_whitespace() || c.is_control()) { return Err("An address holds no spaces; a space in it is written %20.".to_string()); }
        let mut read = Vec::new();
        for (i, line) in headers.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') { continue; }
            match line.split_once(':') {
                Some((name, value)) if !name.trim().is_empty() && !name.trim().contains(char::is_whitespace) => read.push((name.trim().to_string(), value.trim().to_string())),
                _ => return Err(format!("Line {} of the headers is no \"Name: value\".", i + 1)),
            }
        }
        Ok(Ask { method: method.to_string(), url, headers: read, body: if has_body(method) { body.to_string() } else { String::new() } })
    }

    /// What it is called in the list: the method, the host and the path.
    pub fn title(&self) -> String {
        let rest = self.url.split_once("://").map_or(self.url.as_str(), |(_, r)| r);
        format!("{} {}", self.method, rest.split(['?', '#']).next().unwrap_or(rest).trim_end_matches('/'))
    }

    /// The headers as they are typed.
    pub fn header_lines(&self) -> String {
        self.headers.iter().map(|(n, v)| format!("{n}: {v}\n")).collect()
    }

    /// The request without what looks like a secret, and how many of those there were.
    pub fn bare(&self) -> (Ask, usize) {
        let mut left = 0;
        let mut out = self.clone();
        for (name, value) in &mut out.headers {
            if is_secret(name) && !value.is_empty() { value.clear(); left += 1; }
        }
        // user:password@host
        if let Some((scheme, rest)) = out.url.clone().split_once("://") {
            let host = rest.split(['/', '?', '#']).next().unwrap_or("");
            if let Some(at) = host.rfind('@') {
                out.url = format!("{scheme}://{}", &rest[at + 1..]);
                left += 1;
            }
        }
        if let Some((path, query)) = out.url.clone().split_once('?') {
            let parts: Vec<String> = query.split('&').map(|part| match part.split_once('=') {
                Some((name, value)) if is_secret(name) && !value.is_empty() => { left += 1; format!("{name}=") }
                _ => part.to_string(),
            }).collect();
            out.url = format!("{path}?{}", parts.join("&"));
        }
        if let Ok(mut v) = serde_json::from_str::<Value>(&out.body) {
            let found = hide(&mut v);
            if found > 0 { (out.body, left) = (serde_json::to_string_pretty(&v).unwrap_or_default(), left + found); }
        } else if out.body.contains('=') && !out.body.contains(char::is_whitespace) {
            out.body = out.body.split('&').map(|part| match part.split_once('=') {
                Some((name, value)) if is_secret(name) && !value.is_empty() => { left += 1; format!("{name}=") }
                _ => part.to_string(),
            }).collect::<Vec<_>>().join("&");
        }
        (out, left)
    }

    /// The request as a line for a terminal.
    pub fn curl(&self) -> String {
        let quote = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
        let mut out = if self.method == "HEAD" { format!("curl -I {}", quote(&self.url)) } else { format!("curl -X {} {}", self.method, quote(&self.url)) };
        for (name, value) in &self.headers { out.push_str(&format!(" \\\n  -H {}", quote(&format!("{name}: {value}")))); }
        if !self.body.is_empty() { out.push_str(&format!(" \\\n  --data-raw {}", quote(&self.body))); }
        out
    }

    /// The request as a coroutine for Unity.
    pub fn csharp(&self) -> String {
        let quote = |s: &str| Value::String(s.to_string()).to_string();
        let mut out = String::from("// using System.Collections; using System.Text; using UnityEngine; using UnityEngine.Networking;\nIEnumerator Send()\n{\n");
        out.push_str(&format!("    using var request = new UnityWebRequest({}, {});\n", quote(&self.url), quote(&self.method)));
        if !self.body.is_empty() { out.push_str(&format!("    request.uploadHandler = new UploadHandlerRaw(Encoding.UTF8.GetBytes({}));\n", quote(&self.body))); }
        out.push_str("    request.downloadHandler = new DownloadHandlerBuffer();\n");
        for (name, value) in &self.headers { out.push_str(&format!("    request.SetRequestHeader({}, {});\n", quote(name), quote(value))); }
        out.push_str("    yield return request.SendWebRequest();\n    if (request.result != UnityWebRequest.Result.Success) Debug.LogError(request.error);\n    else Debug.Log(request.downloadHandler.text);\n}\n");
        out
    }
}

/// An address of this computer or the home network, which seldom speaks https.
fn is_local(url: &str) -> bool {
    let host = url.split(['/', ':', '?']).next().unwrap_or("");
    host == "localhost" || host.ends_with(".local") || host.starts_with("127.") || host.starts_with("192.168.") || host.starts_with("10.")
}

/// Whether a name of a header, of a part of an address or of a key in a body is one that
/// usually holds a secret.
pub fn is_secret(name: &str) -> bool {
    let name: String = name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    ["authorization", "cookie", "token", "secret", "password", "passwd", "apikey", "accesskey", "privatekey", "signature", "credential", "session"].iter().any(|w| name.contains(w)) || matches!(name.as_str(), "key" | "auth" | "sig" | "pwd" | "pass")
}

fn hide(v: &mut Value) -> usize {
    match v {
        Value::Object(map) => map.iter_mut().map(|(name, v)| match v {
            Value::String(s) if is_secret(name) && !s.is_empty() => { s.clear(); 1 }
            v => hide(v),
        }).sum(),
        Value::Array(list) => list.iter_mut().map(hide).sum(),
        _ => 0,
    }
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    pub fn is_json(&self) -> bool {
        self.header("content-type").is_some_and(|t| t.contains("json"))
    }

    /// The ending a file of this answer gets.
    pub fn ext(&self) -> &'static str {
        let kind = self.header("content-type").unwrap_or("").to_lowercase();
        [("json", "json"), ("html", "html"), ("svg", "svg"), ("xml", "xml"), ("yaml", "yaml"), ("csv", "csv"), ("markdown", "md"), ("png", "png"), ("jpeg", "jpg"), ("webp", "webp"), ("gif", "gif"), ("mpeg", "mp3"), ("wav", "wav"), ("zip", "zip"), ("text/", "txt")]
            .into_iter().find(|(word, _)| kind.contains(word)).map_or(if std::str::from_utf8(&self.body).is_ok() { "txt" } else { "bin" }, |(_, ext)| ext)
    }

    /// The body as it is read: JSON laid out, other text as it came; `None` when it is no text.
    pub fn text(&self) -> Option<String> {
        let text = std::str::from_utf8(&self.body).ok().or_else(|| {
            // A cut may go through the middle of a character.
            let e = std::str::from_utf8(&self.body).err()?;
            (self.cut && e.error_len().is_none()).then(|| std::str::from_utf8(&self.body[..e.valid_up_to()]).ok())?
        })?;
        if text.contains('\0') { return None; }
        let mut text = if self.is_json() || text.trim_start().starts_with(['{', '[']) { formats::tidy(text, Form::Json).map_or_else(|_| text.to_string(), |(t, _)| t) } else { text.to_string() };
        if text.len() > MAX_SHOWN {
            let at = (0..=MAX_SHOWN).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
            text.truncate(at);
            text.push_str("\n... the rest is not shown. Save it to see all.");
        }
        Some(text)
    }

    /// Where the answer sends on to, as a whole address.
    pub fn leads_to(&self, from: &str) -> Option<String> {
        if !(300..400).contains(&self.status) { return None; }
        let to = self.header("location")?;
        if to.contains("://") { return Some(to.to_string()); }
        let (scheme, rest) = from.split_once("://")?;
        if let Some(to) = to.strip_prefix("//") { return Some(format!("{scheme}://{to}")); }
        let host = rest.split(['/', '?', '#']).next()?;
        if to.starts_with('/') { return Some(format!("{scheme}://{host}{to}")); }
        let path = rest[host.len()..].split(['?', '#']).next()?;
        Some(format!("{scheme}://{host}{}/{to}", path.rsplit_once('/').map_or("", |(dir, _)| dir)))
    }
}

/// Sends the request and reads the answer. Blocks; call it off the UI thread. An answer that
/// sends on to another address is shown as it is: where the headers go is for the user to say.
pub fn send(ask: &Ask) -> Result<Reply, String> {
    let from = Instant::now();
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(TIMEOUT)).http_status_as_error(false).max_redirects(0).max_redirects_will_error(false).allow_non_standard_methods(true).build().into();
    let mut request = ureq::http::Request::builder().method(ask.method.as_str()).uri(&ask.url);
    for (name, value) in &ask.headers { request = request.header(name, value); }
    let wrong = |e: ureq::http::Error| format!("This request cannot be sent: {e}");
    let unreachable = |e: ureq::Error| format!("No answer: {e}");
    let mut answer = if ask.body.is_empty() { agent.run(request.body(()).map_err(wrong)?) } else { agent.run(request.body(ask.body.clone()).map_err(wrong)?) }.map_err(unreachable)?;
    let mut body = Vec::new();
    answer.body_mut().as_reader().take(MAX_ANSWER + 1).read_to_end(&mut body).map_err(|e| format!("The answer broke off: {e}"))?;
    let cut = body.len() as u64 > MAX_ANSWER;
    body.truncate(MAX_ANSWER as usize);
    Ok(Reply {
        status: answer.status().as_u16(),
        reason: answer.status().canonical_reason().unwrap_or("").to_string(),
        headers: answer.headers().iter().map(|(n, v)| (n.to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect(),
        body, cut, millis: from.elapsed().as_millis() as u64,
    })
}

// ── Kept requests ───────────────────────────────────────────────────────────────────────────

/// The kept requests. A missing or broken file gives none.
pub fn load(dir: &Path) -> Vec<Ask> {
    let read = std::fs::read_to_string(dir.join(FILE)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let word = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    read.as_ref().and_then(Value::as_array).into_iter().flatten().take(MAX_KEPT).map(|v| Ask {
        method: Some(word(v, "method")).filter(|m| METHODS.contains(&m.as_str())).unwrap_or_else(|| "GET".to_string()),
        url: word(v, "url"),
        headers: v.get("headers").and_then(Value::as_array).into_iter().flatten().filter_map(|h| Some((h.get(0)?.as_str()?.to_string(), h.get(1)?.as_str()?.to_string()))).collect(),
        body: word(v, "body"),
    }).filter(|a| !a.url.is_empty()).collect()
}

/// Writes the list anew. The caller gives requests without their secrets ([`Ask::bare`]).
pub fn store(dir: &Path, kept: &[Ask]) -> Result<(), String> {
    let list: Vec<Value> = kept.iter().map(|a| json!({ "method": a.method, "url": a.url, "headers": a.headers, "body": a.body })).collect();
    crate::macros::put(&dir.join(FILE), &serde_json::to_string_pretty(&list).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn a_request_is_read_from_its_fields() {
        let ask = Ask::read("POST", " api.example.com/v1/items ", "Accept: application/json\n# off: x\n\nX-Api-Key:  abc:d\n", "{}").unwrap();
        assert_eq!(ask.url, "https://api.example.com/v1/items");
        assert_eq!(ask.headers, [("Accept".to_string(), "application/json".to_string()), ("X-Api-Key".to_string(), "abc:d".to_string())]);
        assert_eq!(ask.title(), "POST api.example.com/v1/items");
        assert_eq!(Ask::read("GET", "localhost:8080/a", "", "left out").unwrap(), Ask { method: "GET".into(), url: "http://localhost:8080/a".into(), ..Default::default() });
        for (url, headers) in [("", ""), ("file:///etc/passwd", ""), ("https://a b", ""), ("a.com", "no colon")] { assert!(Ask::read("GET", url, headers, "").is_err(), "{url} {headers}"); }
    }

    #[test]
    fn secrets_are_not_kept() {
        let ask = Ask {
            method: "POST".into(), url: "https://me:pw@a.com/x?page=2&api_key=abc".into(),
            headers: vec![("Authorization".into(), "Bearer 123".into()), ("Accept".into(), "*/*".into())],
            body: r#"{"user":"ann","login":{"password":"qwe"}}"#.into(),
        };
        let (bare, left) = ask.bare();
        assert_eq!(left, 4);
        assert_eq!(bare.url, "https://a.com/x?page=2&api_key=");
        assert_eq!(bare.headers[0].1, "");
        assert_eq!(bare.headers[1].1, "*/*");
        assert!(bare.body.contains("ann") && !bare.body.contains("qwe"));
        let dir = tempfile::tempdir().unwrap();
        store(dir.path(), std::slice::from_ref(&bare)).unwrap();
        assert_eq!(load(dir.path()), [bare]);
        assert!(!std::fs::read_to_string(dir.path().join(FILE)).unwrap().contains("123"));
        let form = Ask { method: "POST".into(), url: "https://a.com".into(), body: "name=ann&token=abc".into(), ..Default::default() };
        assert_eq!(form.bare().0.body, "name=ann&token=");
    }

    #[test]
    fn a_request_is_written_for_others() {
        let ask = Ask { method: "POST".into(), url: "https://a.com/x".into(), headers: vec![("Accept".into(), "*/*".into())], body: "it's \"1\"".into() };
        assert_eq!(ask.curl(), "curl -X POST 'https://a.com/x' \\\n  -H 'Accept: */*' \\\n  --data-raw 'it'\\''s \"1\"'");
        assert!(ask.csharp().contains(r#"Encoding.UTF8.GetBytes("it's \"1\"")"#));
        assert!(ask.csharp().contains(r#"new UnityWebRequest("https://a.com/x", "POST")"#));
    }

    #[test]
    fn an_answer_is_read_and_followed_by_hand() {
        let with = |status, name: &str, value: &str, body: &[u8]| Reply { status, headers: vec![(name.into(), value.into())], body: body.to_vec(), ..Default::default() };
        assert_eq!(with(200, "content-type", "application/json", b"{\"a\":1}").text().unwrap().trim(), "{\n  \"a\": 1\n}");
        assert_eq!(with(200, "content-type", "image/png", b"\x89PNG\0").text(), None);
        assert_eq!(with(200, "content-type", "image/png", b"\x89PNG\0").ext(), "png");
        let to = |location: &str| with(302, "Location", location, b"").leads_to("https://a.com/b/c?d=1").unwrap();
        assert_eq!(to("/x"), "https://a.com/x");
        assert_eq!(to("y"), "https://a.com/b/y");
        assert_eq!(to("//z.com/q"), "https://z.com/q");
        assert_eq!(to("http://z.com"), "http://z.com");
        assert_eq!(with(200, "Location", "/x", b"").leads_to("https://a.com"), None);
    }

    /// A server on this computer that answers one request; gives back what it was sent.
    fn serve(answer: &'static [u8]) -> (String, std::thread::JoinHandle<String>) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", server.local_addr().unwrap());
        (at, std::thread::spawn(move || {
            let (mut to, _) = server.accept().unwrap();
            let (mut got, mut buffer) = (Vec::new(), [0u8; 4096]);
            loop {
                let n = to.read(&mut buffer).unwrap();
                got.extend(&buffer[..n]);
                let text = String::from_utf8_lossy(&got).into_owned();
                let long = text.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ").and_then(|n| n.trim().parse::<usize>().ok())).unwrap_or(0);
                if n == 0 || text.split_once("\r\n\r\n").is_some_and(|(_, body)| body.len() >= long) { break; }
            }
            to.write_all(answer).unwrap();
            String::from_utf8_lossy(&got).into_owned()
        }))
    }

    #[test]
    fn it_goes_out_and_comes_back() {
        let (at, server) = serve(b"HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: 9\r\nConnection: close\r\n\r\n{\"no\":1}\n");
        let reply = send(&Ask { method: "DELETE".into(), url: format!("{at}/item/7"), headers: vec![("X-Lamp".into(), "lit".into())], body: "{}".into() }).unwrap();
        let sent = server.join().unwrap();
        assert!(sent.starts_with("DELETE /item/7 HTTP/1.1\r\n") && sent.to_lowercase().contains("x-lamp: lit") && sent.ends_with("{}"), "{sent}");
        assert_eq!((reply.status, reply.reason.as_str(), reply.cut), (404, "Not Found", false));
        assert!(reply.text().unwrap().contains("\"no\": 1"));
        let (at, server) = serve(b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let reply = send(&Ask { method: "GET".into(), url: at.clone(), ..Default::default() }).unwrap();
        server.join().unwrap();
        assert_eq!(reply.leads_to(&at), Some(format!("{at}/next")), "it does not go on by itself");
        assert!(send(&Ask { method: "GET".into(), url: "http://127.0.0.1:1/".into(), ..Default::default() }).is_err());
    }
}
