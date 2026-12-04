//! Pictures from Figma: a frame of a Figma file, named by its link, is rendered by Figma's
//! REST API and downloaded. Figma has no public API that draws a picture from a prompt (its
//! image generator is reachable only from Figma itself and from the MCP clients Figma lists),
//! so this path brings concept art made in Figma into the project; it changes nothing there.

use rune::credentials::Credentials;
use serde_json::Value;

use crate::ai::Http;

/// The credential store service of the Figma personal access token.
pub const SERVICE: &str = "app.cedarhub.figma.token";
/// The scales a frame can be rendered at.
pub const SCALES: [u32; 3] = [1, 2, 4];
const MAX_JSON_BYTES: u64 = 1024 * 1024;

/// A frame of a Figma file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub file: String,
    /// The node id as the API writes it, `12:34`.
    pub node: String,
    /// The file's name from the link, for the name of the saved picture.
    pub name: String,
}

fn is_key(text: &str) -> bool {
    (10..=128).contains(&text.len()) && text.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Reads a link copied in Figma ("Copy link to selection"):
/// `https://www.figma.com/design/<file>/<name>?node-id=12-34`. Nothing else is accepted, so
/// the request can only go to a Figma file.
pub fn parse_link(link: &str) -> Result<Frame, String> {
    const HELP: &str = "Paste a link to a frame: in Figma, select the frame and use Copy link to selection.";
    let link = link.trim();
    let rest = link.strip_prefix("https://www.figma.com/").or_else(|| link.strip_prefix("https://figma.com/")).ok_or(HELP)?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let query = query.split('#').next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    if !matches!(parts.first(), Some(&("design" | "file" | "board"))) {
        return Err(HELP.to_string());
    }
    // A branch has a key of its own after `/branch/`.
    let (file, name) = match parts.as_slice() {
        [_, _, "branch", branch, tail @ ..] => (*branch, tail.first().copied().unwrap_or_default()),
        [_, file, tail @ ..] => (*file, tail.first().copied().unwrap_or_default()),
        _ => return Err(HELP.to_string()),
    };
    if !is_key(file) {
        return Err(HELP.to_string());
    }
    let node = query.split('&').find_map(|pair| pair.strip_prefix("node-id=")).unwrap_or_default().replace("%3A", ":").replace("%3a", ":");
    let node = node.replace('-', ":");
    let numbers: Vec<&str> = node.split(':').collect();
    if numbers.len() != 2 || numbers.iter().any(|n| n.is_empty() || n.len() > 12 || !n.chars().all(|c| c.is_ascii_digit())) {
        return Err(format!("The link names no frame (it has no node-id). {HELP}"));
    }
    let name: String = name.chars().filter(|c| c.is_alphanumeric() || *c == '-').take(40).collect();
    Ok(Frame { file: file.to_string(), node, name })
}

impl Frame {
    /// A file name for the picture: the Figma file's name and the frame's id.
    pub fn stem(&self) -> String {
        let name = crate::generate::file_stem(&self.name);
        format!("figma-{}-{}", if name == "generated" { "frame" } else { &name }, self.node.replace(':', "-"))
    }
}

/// The request that asks Figma to render `frame` as a PNG.
pub fn export(frame: &Frame, scale: u32, token: &str) -> Http {
    let scale = if SCALES.contains(&scale) { scale } else { 1 };
    Http {
        url: format!("https://api.figma.com/v1/images/{}?ids={}&format=png&scale={scale}", frame.file, frame.node.replace(':', "%3A")),
        headers: vec![("X-Figma-Token", token.to_string())],
        body: String::new(),
    }
}

/// The address of the rendered picture in an export reply.
pub fn exported(frame: &Frame, status: u16, body: &[u8]) -> Result<String, String> {
    let value: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let said: String = value["err"].as_str().or_else(|| value["message"].as_str()).unwrap_or_default().chars().take(400).collect();
    if !(200..300).contains(&status) || !said.is_empty() {
        return Err(if said.is_empty() { format!("Figma answered {status}.") } else { format!("Figma answered {status}: {said}") });
    }
    match value["images"][&frame.node].as_str() {
        Some(url) if url.starts_with("https://") => Ok(url.to_string()),
        _ => Err("Figma rendered nothing for this frame. Check that the link points to a frame you can open.".to_string()),
    }
}

/// Renders the frame `link` names and downloads the PNG. Blocks; call it off the UI thread.
pub fn run(link: &str, scale: u32, keys: &Credentials) -> Result<Vec<Vec<u8>>, String> {
    let frame = parse_link(link)?;
    let token = crate::generate::key(keys, SERVICE, "Figma")?;
    let call = export(&frame, scale, &token);
    let (status, body) = crate::generate::get("Figma", &call.url, &call.headers, MAX_JSON_BYTES)?;
    let url = exported(&frame, status, &body)?;
    // The picture address is a signed link; the token is not sent with it.
    let (status, bytes) = crate::generate::get("Figma", &url, &[], crate::workspace::MAX_IMAGE_BYTES)?;
    if !(200..300).contains(&status) || bytes.is_empty() {
        return Err(format!("Cannot download the picture from Figma ({status})."));
    }
    Ok(vec![bytes])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_read_and_anything_else_is_refused() {
        let frame = parse_link(" https://www.figma.com/design/AbCdEf0123456789abcdEF/Cedar-Station-Concepts?node-id=12-345&t=xyz-1 ").unwrap();
        assert_eq!(frame, Frame { file: "AbCdEf0123456789abcdEF".to_string(), node: "12:345".to_string(), name: "Cedar-Station-Concepts".to_string() });
        assert_eq!(frame.stem(), "figma-cedar-station-concepts-12-345");
        let branch = parse_link("https://www.figma.com/design/AbCdEf0123456789abcdEF/branch/ZyXwVu9876543210zyxwVU/Art?node-id=1%3A2").unwrap();
        assert_eq!((branch.file.as_str(), branch.node.as_str()), ("ZyXwVu9876543210zyxwVU", "1:2"));
        assert_eq!(parse_link("https://figma.com/file/AbCdEf0123456789abcdEF?node-id=0-1").unwrap().stem(), "figma-frame-0-1");
        for bad in [
            "", "A lamp in fog", "http://www.figma.com/design/AbCdEf0123456789abcdEF/x?node-id=1-2",
            "https://www.figma.com.evil.example/design/AbCdEf0123456789abcdEF/x?node-id=1-2",
            "https://www.figma.com/design/../x?node-id=1-2", "https://www.figma.com/proto/AbCdEf0123456789abcdEF/x?node-id=1-2",
            "https://www.figma.com/design/AbCdEf0123456789abcdEF/x", "https://www.figma.com/design/AbCdEf0123456789abcdEF/x?node-id=1-2-3",
            "https://www.figma.com/design/AbCdEf0123456789abcdEF/x?node-id=1-2%26ids%3D9",
        ] {
            assert!(parse_link(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_export_request_and_its_replies() {
        let frame = parse_link("https://www.figma.com/design/AbCdEf0123456789abcdEF/Art?node-id=12-345").unwrap();
        let call = export(&frame, 2, "figd_test");
        assert_eq!(call.url, "https://api.figma.com/v1/images/AbCdEf0123456789abcdEF?ids=12%3A345&format=png&scale=2");
        assert_eq!(call.headers, [("X-Figma-Token", "figd_test".to_string())]);
        assert!(export(&frame, 7, "t").url.ends_with("scale=1"));
        assert_eq!(exported(&frame, 200, br#"{"err":null,"images":{"12:345":"https://figma-alpha-api.s3.us-west-2.amazonaws.com/images/a"}}"#).unwrap(), "https://figma-alpha-api.s3.us-west-2.amazonaws.com/images/a");
        assert!(exported(&frame, 200, br#"{"err":null,"images":{"12:345":null}}"#).unwrap_err().starts_with("Figma rendered nothing"));
        assert_eq!(exported(&frame, 403, br#"{"status":403,"err":"Invalid token"}"#).unwrap_err(), "Figma answered 403: Invalid token");
        assert_eq!(exported(&frame, 404, b"").unwrap_err(), "Figma answered 404.");
        assert!(run("https://www.figma.com/design/AbCdEf0123456789abcdEF/Art?node-id=12-345", 1, &Credentials::memory()).unwrap_err().starts_with("No API key for Figma"));
        assert!(run("not a link", 1, &Credentials::memory()).unwrap_err().starts_with("Paste a link"));
    }
}
