//! The Telegram bot: requests to the Bot API and what an incoming message means. No UI.
//!
//! CedarHub is the bot's only program: it long-polls `getUpdates` while it runs, so there is
//! no server and no webhook. The token is read from the credential store for one request and
//! is part of the request address only; it is never logged, stored in a file or put into an
//! error message.

use rune::credentials::Credentials;
use serde_json::{Value, json};

use crate::ai::Http;

/// The credential store service of the bot token.
pub const SERVICE: &str = "app.cedarhub.telegram.bot-token";
/// How long one `getUpdates` request waits for a message, in seconds.
pub const POLL_SECONDS: u64 = 10;
/// The longest message Telegram takes.
pub const MAX_MESSAGE_CHARS: usize = 4096;

/// One request to the Bot API.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    /// Who the bot is; checks the token.
    Me,
    /// Waits up to [`POLL_SECONDS`] for messages after `offset`. `wait` seconds pass before the
    /// request, so a failed poll is not repeated at once.
    Updates { offset: i64, wait: u64 },
    Send { chat: i64, text: String },
    /// A message with buttons under it; a press comes back as an [`Update`] with `pressed`.
    Ask { chat: i64, text: String, buttons: Vec<Button> },
    /// A file the user asked for (a generated picture or sound), with buttons under it.
    File { chat: i64, name: String, bytes: Vec<u8>, caption: String, buttons: Vec<Button> },
    /// Tells Telegram a button press was taken, so the button stops spinning.
    Pressed { press: String },
}

/// A button under a message: what it says, and the text a press sends back (up to 64 bytes).
pub type Button = (String, String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// The bot's user name, without `@`.
    Me(String),
    Updates(Vec<Update>),
    Sent,
}

/// A text message somebody sent to the bot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub id: i64,
    pub chat: i64,
    /// A chat with one person, not a group or a channel.
    pub private: bool,
    /// The sender's first name, for the proposal's source line. Not verified by CedarHub.
    pub from: String,
    /// The message text, or what the pressed button sends back.
    pub text: String,
    /// The id of a button press, to answer with [`Call::Pressed`]; `None` for a message.
    pub pressed: Option<String>,
}

/// How the app reaches Telegram; tests put a function of their own here.
pub type Runner = fn(&Call, &Credentials) -> Result<Reply, String>;

/// The HTTP request of `call`. Only `Send` carries text of the user's.
pub fn request(call: &Call, token: &str) -> Http {
    let (method, body) = match call {
        Call::Me => ("getMe", json!({})),
        Call::Updates { offset, .. } => ("getUpdates", json!({ "offset": offset, "timeout": POLL_SECONDS, "allowed_updates": ["message", "callback_query"] })),
        Call::Ask { chat, text, buttons } => {
            let text: String = text.chars().take(MAX_MESSAGE_CHARS).collect();
            ("sendMessage", json!({ "chat_id": chat, "text": text, "disable_web_page_preview": true, "reply_markup": keyboard(buttons) }))
        }
        Call::Pressed { press } => ("answerCallbackQuery", json!({ "callback_query_id": press })),
        // The fields of a file go as a form; see `form`.
        Call::File { .. } => (file_method(call), json!({})),
        Call::Send { chat, text } => {
            let text: String = text.chars().take(MAX_MESSAGE_CHARS).collect();
            ("sendMessage", json!({ "chat_id": chat, "text": text, "disable_web_page_preview": true }))
        }
    };
    Http {
        url: format!("https://api.telegram.org/bot{token}/{method}"),
        headers: vec![("content-type", "application/json".to_string())],
        body: body.to_string(),
    }
}

/// One row of buttons.
fn keyboard(buttons: &[Button]) -> Value {
    json!({ "inline_keyboard": [buttons.iter().map(|(label, data)| json!({ "text": label, "callback_data": data })).collect::<Vec<_>>()] })
}

/// Pictures go as photos (shown in the chat), sounds as audio, anything else as a document.
fn file_method(call: &Call) -> &'static str {
    let Call::File { name, .. } = call else { return "sendDocument" };
    match name.rsplit('.').next().unwrap_or_default().to_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "webp" => "sendPhoto",
        "mp3" | "m4a" => "sendAudio",
        _ => "sendDocument",
    }
}

/// The longest caption Telegram takes under a file.
const MAX_CAPTION_CHARS: usize = 1024;

/// The body of a [`Call::File`] as `multipart/form-data`: the content type and the bytes.
pub fn form(call: &Call) -> Option<(String, Vec<u8>)> {
    let Call::File { chat, name, bytes, caption, buttons } = call else { return None };
    let field = match file_method(call) {
        "sendPhoto" => "photo",
        "sendAudio" => "audio",
        _ => "document",
    };
    let boundary = format!("cedarhub-{}", uuid::Uuid::now_v7().simple());
    let mut body = Vec::with_capacity(bytes.len() + 1024);
    let caption: String = caption.chars().take(MAX_CAPTION_CHARS).collect();
    let mut fields = vec![("chat_id", chat.to_string()), ("caption", caption)];
    if !buttons.is_empty() {
        fields.push(("reply_markup", keyboard(buttons).to_string()));
    }
    for (key, value) in fields {
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n").as_bytes());
    }
    // The name is CedarHub's own (from `file_stem`); quotes and line ends are dropped anyway.
    let name: String = name.chars().filter(|c| !c.is_control() && *c != '"').collect();
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    Some((format!("multipart/form-data; boundary={boundary}"), body))
}

/// Reads the answer to `call`, or says what went wrong in words for the user.
pub fn parse(call: &Call, status: u16, body: &str) -> Result<Reply, String> {
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return Err(format!("Telegram answered {status} with something that is not JSON."));
    };
    if v.get("ok").and_then(Value::as_bool) != Some(true) {
        let why = v.get("description").and_then(Value::as_str).unwrap_or("no reason given");
        return Err(match status {
            401 | 404 => format!("Telegram does not accept the bot token ({why}). Check it in Settings."),
            409 => format!("Another program is reading this bot's messages ({why}). Only one can."),
            _ => format!("Telegram answered {status}: {why}"),
        });
    }
    let result = v.get("result").unwrap_or(&Value::Null);
    Ok(match call {
        Call::Me => Reply::Me(result.get("username").and_then(Value::as_str).unwrap_or_default().to_string()),
        Call::Send { .. } | Call::Ask { .. } | Call::File { .. } | Call::Pressed { .. } => Reply::Sent,
        Call::Updates { .. } => Reply::Updates(result.as_array().into_iter().flatten().filter_map(|u| {
            let id = u.get("update_id")?.as_i64()?;
            // An update with no text (a photo, a sticker) still moves the offset on.
            // A button press carries the message the button is under, and who pressed it.
            let press = u.get("callback_query");
            let message = press.map_or_else(|| u.get("message"), |p| p.get("message"));
            let text = match press {
                Some(p) => p.get("data"),
                None => message.and_then(|m| m.get("text")),
            }.and_then(Value::as_str).unwrap_or_default().to_string();
            let chat = message.and_then(|m| m.get("chat"));
            let from = press.map_or_else(|| message.and_then(|m| m.get("from")), |p| p.get("from"));
            Some(Update {
                id,
                chat: chat.and_then(|c| c.get("id")).and_then(Value::as_i64).unwrap_or(0),
                private: chat.and_then(|c| c.get("type")).and_then(Value::as_str) == Some("private")
                    && from.and_then(|f| f.get("is_bot")).and_then(Value::as_bool) != Some(true),
                from: from.and_then(|f| f.get("first_name")).and_then(Value::as_str).unwrap_or_default().chars().take(40).collect(),
                text,
                pressed: press.and_then(|p| p.get("id")).and_then(Value::as_str).map(str::to_string),
            })
        }).collect()),
    })
}

/// Sends `call` and reads the answer. Blocks for up to the poll time; call it off the UI thread.
pub fn run(call: &Call, keys: &Credentials) -> Result<Reply, String> {
    let token = match keys.read(SERVICE) {
        Ok(Some(found)) => String::from_utf8_lossy(found.secret()).trim().to_string(),
        Ok(None) => return Err("No bot token. Add one in Settings.".to_string()),
        Err(e) => return Err(format!("Cannot read the bot token: {e}")),
    };
    if let Call::Updates { wait, .. } = call {
        std::thread::sleep(std::time::Duration::from_secs(*wait));
    }
    let http = request(call, &token);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(POLL_SECONDS + 15)))
        .http_status_as_error(false)
        .build()
        .into();
    // The address holds the token, so an error is worded without it.
    let hide = |e: ureq::Error| format!("Cannot reach Telegram: {}", e.to_string().replace(&token, "<token>"));
    let sent = match form(call) {
        Some((kind, body)) => agent.post(&http.url).header("content-type", &kind).send(&body[..]),
        None => agent.post(&http.url).header("content-type", "application/json").send(http.body.as_bytes()),
    };
    let mut response = sent.map_err(hide)?;
    let status = response.status().as_u16();
    let body = response.body_mut().read_to_string().map_err(hide)?;
    parse(call, status, &body)
}

/// A code the user sends to the bot to tie it to their chat: six digits, new for every run.
pub fn pairing_code() -> String {
    // The low bits of a version 7 UUID are random.
    format!("{:06}", uuid::Uuid::now_v7().as_u128() % 1_000_000)
}

/// What a message to the bot asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Incoming {
    /// `/start` or `/help`, possibly with the pairing code after `/start`.
    Help(String),
    /// A plain message: a task proposal. The first line is the title.
    Task { title: String, body: String },
    /// `/block Title`, then the text: a design block proposal.
    Block { title: String, body: String },
    /// Nothing to store (no text, or an unknown command).
    Nothing,
}

/// The longest title taken from a message; the rest of a long first line goes into the text.
const TITLE_CHARS: usize = 120;

fn split(text: &str) -> Option<(String, String)> {
    let text = text.trim();
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let first = first.trim();
    if first.is_empty() {
        return None;
    }
    if first.chars().count() <= TITLE_CHARS {
        return Some((first.to_string(), rest.trim().to_string()));
    }
    // A long first line is the text; its start is the title.
    let title: String = first.chars().take(TITLE_CHARS - 3).collect();
    Some((format!("{}...", title.trim_end()), text.to_string()))
}

/// Reads one message. Nothing in it is run: a command only picks the kind of proposal.
pub fn read(text: &str) -> Incoming {
    let text = text.trim();
    let Some(command) = text.strip_prefix('/') else {
        return split(text).map_or(Incoming::Nothing, |(title, body)| Incoming::Task { title, body });
    };
    let (name, rest) = command.split_once(|c: char| c.is_whitespace()).unwrap_or((command, ""));
    // In a group a command can be `/task@botname`; the name is not needed here.
    match name.split('@').next().unwrap_or_default().to_lowercase().as_str() {
        "start" | "help" => Incoming::Help(rest.trim().to_string()),
        "task" => split(rest).map_or(Incoming::Nothing, |(title, body)| Incoming::Task { title, body }),
        "block" => split(rest).map_or(Incoming::Nothing, |(title, body)| Incoming::Block { title, body }),
        _ => Incoming::Nothing,
    }
}

pub const HELP: &str = "CedarHub bot.\n\nSend a message and it waits in the CedarHub Inbox as a task proposal: the first line is the title, the rest is the note.\n/block Title, then the text on the next lines: a design block proposal.\n\nNothing becomes a task or a block until you apply it in the Inbox. CedarHub answers only while it is running on the Mac.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_carry_the_token_in_the_address_only() {
        let poll = request(&Call::Updates { offset: 8, wait: 0 }, "123:abc");
        assert_eq!(poll.url, "https://api.telegram.org/bot123:abc/getUpdates");
        assert_eq!(serde_json::from_str::<Value>(&poll.body).unwrap(), json!({ "offset": 8, "timeout": 10, "allowed_updates": ["message", "callback_query"] }));
        let send = request(&Call::Send { chat: -5, text: "x".repeat(5000) }, "123:abc");
        let body: Value = serde_json::from_str(&send.body).unwrap();
        assert_eq!((body["chat_id"].as_i64(), body["text"].as_str().map(str::len)), (Some(-5), Some(4096)));
        assert!(!send.body.contains("123:abc") && !poll.body.contains("123:abc"));
    }

    #[test]
    fn updates_are_read_and_errors_are_worded_for_the_user() {
        let body = r#"{"ok":true,"result":[
            {"update_id":7,"message":{"message_id":1,"from":{"id":42,"is_bot":false,"first_name":"Marty"},"chat":{"id":42,"type":"private"},"text":"Fix the gate"}},
            {"update_id":8,"message":{"message_id":2,"from":{"id":9,"is_bot":false,"first_name":"X"},"chat":{"id":-100,"type":"group"},"text":"hi"}},
            {"update_id":9,"message":{"message_id":3,"from":{"id":42,"is_bot":false,"first_name":"Marty"},"chat":{"id":42,"type":"private"},"photo":[]}}]}"#;
        let call = Call::Updates { offset: 0, wait: 0 };
        let Ok(Reply::Updates(updates)) = parse(&call, 200, body) else { panic!("updates") };
        assert_eq!(updates.len(), 3);
        assert_eq!(updates[0], Update { id: 7, chat: 42, private: true, from: "Marty".to_string(), text: "Fix the gate".to_string(), pressed: None });
        assert!(!updates[1].private && updates[2].text.is_empty());
        assert_eq!(parse(&Call::Me, 200, r#"{"ok":true,"result":{"id":1,"is_bot":true,"username":"cedar_bot"}}"#), Ok(Reply::Me("cedar_bot".to_string())));
        // A button press: the data is the text, the chat is the one the button is in.
        let press = r#"{"ok":true,"result":[{"update_id":10,"callback_query":{"id":"cb1","from":{"id":42,"is_bot":false,"first_name":"Marty"},"message":{"message_id":5,"from":{"id":1,"is_bot":true,"first_name":"Bot"},"chat":{"id":42,"type":"private"},"text":"Do it?"},"data":"req:abc:yes"}}]}"#;
        let Ok(Reply::Updates(updates)) = parse(&call, 200, press) else { panic!("a press") };
        assert_eq!(updates[0], Update { id: 10, chat: 42, private: true, from: "Marty".to_string(), text: "req:abc:yes".to_string(), pressed: Some("cb1".to_string()) });
        let ask = request(&Call::Ask { chat: 42, text: "Do it?".to_string(), buttons: vec![("Do it".to_string(), "req:abc:yes".to_string())] }, "t");
        assert_eq!(serde_json::from_str::<Value>(&ask.body).unwrap()["reply_markup"], json!({ "inline_keyboard": [[{ "text": "Do it", "callback_data": "req:abc:yes" }]] }));
        // A picture goes as a form to sendPhoto, with its bytes whole.
        let file = Call::File { chat: 42, name: "gate.png".to_string(), bytes: vec![0, 159, 255], caption: "Gate".to_string(), buttons: vec![("Save".to_string(), "res:1:0:save".to_string())] };
        assert!(request(&file, "t").url.ends_with("/sendPhoto"));
        let (kind, body) = form(&file).unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(kind.starts_with("multipart/form-data; boundary=cedarhub-") && text.contains("name=\"chat_id\"\r\n\r\n42\r\n") && text.contains("name=\"photo\"; filename=\"gate.png\"") && text.contains("res:1:0:save"));
        assert!(body.windows(3).any(|w| w == [0, 159, 255]));
        assert!(parse(&Call::Me, 401, r#"{"ok":false,"error_code":401,"description":"Unauthorized"}"#).unwrap_err().contains("does not accept the bot token"));
        assert!(parse(&call, 409, r#"{"ok":false,"description":"Conflict"}"#).unwrap_err().contains("Another program"));
        assert!(parse(&call, 502, "<html>").unwrap_err().contains("not JSON"));
    }

    #[test]
    fn a_message_is_a_task_unless_a_command_says_otherwise() {
        assert_eq!(read("Fix the gate\n\nIt sticks at night.\n"), Incoming::Task { title: "Fix the gate".to_string(), body: "It sticks at night.".to_string() });
        assert_eq!(read("/block Night watch\nThe lamp burns oil."), Incoming::Block { title: "Night watch".to_string(), body: "The lamp burns oil.".to_string() });
        assert_eq!(read("/task@cedar_bot Record wind"), Incoming::Task { title: "Record wind".to_string(), body: String::new() });
        assert_eq!(read("/start 123456"), Incoming::Help("123456".to_string()));
        assert_eq!((read("/rm -rf"), read("  "), read("/block")), (Incoming::Nothing, Incoming::Nothing, Incoming::Nothing));
        let long = "word ".repeat(60);
        let Incoming::Task { title, body } = read(&long) else { panic!("a task") };
        assert!(title.chars().count() <= 120 && title.ends_with("...") && body == long.trim());
        let code = pairing_code();
        assert!(code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()));
    }
}
