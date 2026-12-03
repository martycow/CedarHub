//! Generated media: a picture from the OpenAI Images API, a sound from the ElevenLabs sound
//! effects API. A request is built whole before anything is sent, so the user can be shown
//! all of it; the reply is bytes that the user looks at before they become a project file.

use base64::Engine;
use rune::credentials::Credentials;
use serde_json::{Value, json};

use crate::ai::Http;

/// How long a generation may take.
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);
/// The largest reply read.
const MAX_REPLY_BYTES: u64 = 64 * 1024 * 1024;
/// The longest prompt sent.
pub const MAX_PROMPT_CHARS: usize = 4000;

pub const IMAGE_MODEL: &str = "gpt-image-2";
pub const IMAGE_SIZES: [&str; 3] = ["1024x1024", "1536x1024", "1024x1536"];
pub const SOUND_MODEL: &str = "eleven_text_to_sound_v2";
/// Sound lengths offered, in seconds; 0 lets the provider pick from the prompt.
pub const SOUND_SECONDS: [u32; 5] = [0, 2, 5, 10, 22];

/// The Keychain service of the ElevenLabs key. The OpenAI key is the one text requests use.
pub const ELEVENLABS_SERVICE: &str = "app.cedarhub.elevenlabs.api-key";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Image,
    Sound,
    /// A 3D model, made by the generator of the user's Blender MCP server.
    Model,
}

impl What {
    pub const ALL: [What; 3] = [What::Image, What::Sound, What::Model];

    pub fn label(self) -> &'static str {
        match self {
            What::Image => "Image",
            What::Sound => "Sound",
            What::Model => "3D model",
        }
    }

    pub fn provider(self) -> &'static str {
        match self {
            What::Image => "OpenAI",
            What::Sound => "ElevenLabs",
            What::Model => "Blender MCP",
        }
    }

    /// Where the prompt goes, as the dialog shows it.
    pub fn destination(self) -> &'static str {
        match self {
            What::Image => "api.openai.com (Images API), billed to your OpenAI key",
            What::Sound => "api.elevenlabs.io (sound effects), billed to your ElevenLabs key",
            What::Model => "the Blender MCP server on this computer, which sends the prompt to the 3D generator set up in its Blender add-on; that can use one of your generations there. The model also appears in the open Blender scene",
        }
    }

    pub fn service(self) -> &'static str {
        match self {
            What::Image => crate::ai::Provider::OpenAi.service().unwrap_or_default(),
            What::Sound => ELEVENLABS_SERVICE,
            // The add-on holds its own sign-in; CedarHub stores no key for it.
            What::Model => "",
        }
    }

    /// The extension of the file a reply becomes.
    pub fn extension(self) -> &'static str {
        match self {
            What::Image => "png",
            What::Sound => "mp3",
            What::Model => "glb",
        }
    }
}

/// One generation request, complete before anything is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub what: What,
    pub prompt: String,
    /// The model id; empty means the default of the provider ([`IMAGE_MODEL`], [`SOUND_MODEL`]).
    pub model: String,
    /// Images: one of [`IMAGE_SIZES`].
    pub size: String,
    /// Sounds: the length in seconds, 0 for the provider's pick.
    pub seconds: u32,
    /// 3D models: the command of the Blender MCP server.
    pub command: String,
}

impl Request {
    pub fn model(&self) -> &str {
        match (self.model.trim(), self.what) {
            ("", What::Image) => IMAGE_MODEL,
            ("", What::Sound) => SOUND_MODEL,
            ("", What::Model) => "the generator picked in the add-on",
            (model, _) => model,
        }
    }
}

/// The HTTP request for `request`, built apart from sending it so that tests can read it.
pub fn http(request: &Request, key: &str) -> Http {
    match request.what {
        // Not an HTTP call of CedarHub's own: see `blender::generate_model`.
        What::Model => Http { url: String::new(), headers: Vec::new(), body: String::new() },
        What::Image => Http {
            url: "https://api.openai.com/v1/images/generations".to_string(),
            headers: vec![("Authorization", format!("Bearer {key}")), ("Content-Type", "application/json".to_string())],
            body: json!({ "model": request.model(), "prompt": request.prompt, "n": 1, "size": request.size, "output_format": "png" }).to_string(),
        },
        What::Sound => {
            let mut body = json!({ "text": request.prompt, "model_id": request.model() });
            if request.seconds > 0 {
                body["duration_seconds"] = json!(request.seconds);
            }
            Http {
                url: "https://api.elevenlabs.io/v1/sound-generation?output_format=mp3_44100_128".to_string(),
                headers: vec![("xi-api-key", key.to_string()), ("Content-Type", "application/json".to_string())],
                body: body.to_string(),
            }
        }
    }
}

/// The provider's own words for a failure, from an error body of either API.
fn failure(what: What, status: u16, body: &[u8]) -> String {
    let value: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let said = value["error"]["message"].as_str()
        .or_else(|| value["detail"]["message"].as_str())
        .or_else(|| value["detail"].as_str())
        .unwrap_or_default();
    let said: String = said.chars().take(400).collect();
    if said.is_empty() { format!("{} answered {status}.", what.provider()) } else { format!("{} answered {status}: {said}", what.provider()) }
}

/// The media bytes in a reply: the decoded picture of an Images reply, the body of a sound reply.
pub fn reply(what: What, status: u16, body: &[u8]) -> Result<Vec<u8>, String> {
    if !(200..300).contains(&status) {
        return Err(failure(what, status, body));
    }
    let bytes = match what {
        What::Sound | What::Model => body.to_vec(),
        What::Image => {
            let value: Value = serde_json::from_slice(body).map_err(|_| "OpenAI sent a reply that is not JSON.".to_string())?;
            let encoded = value["data"][0]["b64_json"].as_str().ok_or("OpenAI sent no picture.")?;
            base64::engine::general_purpose::STANDARD.decode(encoded).map_err(|_| "OpenAI sent a picture that cannot be decoded.".to_string())?
        }
    };
    if bytes.is_empty() { Err(format!("{} sent an empty reply.", what.provider())) } else { Ok(bytes) }
}

/// How the app sends a generation; tests put a function of their own here.
pub type Runner = fn(&Request, &Credentials) -> Result<Vec<u8>, String>;

/// Sends `request` and returns the media bytes. Blocks; call it off the UI thread.
pub fn run(request: &Request, keys: &Credentials) -> Result<Vec<u8>, String> {
    let what = request.what;
    if what == What::Model {
        return crate::blender::generate_model(&request.command, &request.prompt, crate::workspace::MAX_MODEL_BYTES);
    }
    let key = match keys.read(what.service()) {
        Ok(Some(found)) => String::from_utf8_lossy(found.secret()).into_owned(),
        Ok(None) => return Err(format!("No API key for {}. Add one in Settings.", what.provider())),
        Err(e) => return Err(format!("Cannot read the {} key: {e}", what.provider())),
    };
    let call = http(request, &key);
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(TIMEOUT)).http_status_as_error(false).build().into();
    let mut post = agent.post(&call.url);
    for (name, value) in &call.headers {
        post = post.header(*name, value);
    }
    let unreachable = |e: ureq::Error| format!("Cannot reach {}: {e}", what.provider());
    let mut response = post.send(call.body.as_str()).map_err(unreachable)?;
    let status = response.status().as_u16();
    let body = response.body_mut().with_config().limit(MAX_REPLY_BYTES).read_to_vec().map_err(unreachable)?;
    reply(what, status, &body)
}

/// A file name for what `prompt` made: its first words, lower case, joined by `-`.
pub fn file_stem(prompt: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for word in prompt.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        words.push(word.to_lowercase());
        if words.len() == 6 || words.iter().map(String::len).sum::<usize>() > 40 {
            break;
        }
    }
    let stem: String = words.join("-").chars().take(48).collect();
    if stem.is_empty() { "generated".to_string() } else { stem }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(what: What) -> Request {
        Request { what, prompt: "A lamp \"in\" fog".to_string(), model: String::new(), size: "1536x1024".to_string(), seconds: 5, command: String::new() }
    }

    #[test]
    fn requests_have_the_documented_shapes_and_carry_only_the_prompt() {
        let image = http(&request(What::Image), "sk-test");
        assert_eq!(image.url, "https://api.openai.com/v1/images/generations");
        assert_eq!(image.headers[0], ("Authorization", "Bearer sk-test".to_string()));
        let body: Value = serde_json::from_str(&image.body).unwrap();
        assert_eq!(body, json!({ "model": "gpt-image-2", "prompt": "A lamp \"in\" fog", "n": 1, "size": "1536x1024", "output_format": "png" }));

        let sound = http(&request(What::Sound), "xi-test");
        assert_eq!(sound.url, "https://api.elevenlabs.io/v1/sound-generation?output_format=mp3_44100_128");
        assert_eq!(sound.headers[0], ("xi-api-key", "xi-test".to_string()));
        let body: Value = serde_json::from_str(&sound.body).unwrap();
        assert_eq!(body, json!({ "text": "A lamp \"in\" fog", "model_id": "eleven_text_to_sound_v2", "duration_seconds": 5 }));
        let auto = http(&Request { seconds: 0, model: "other".to_string(), ..request(What::Sound) }, "k");
        assert_eq!(serde_json::from_str::<Value>(&auto.body).unwrap(), json!({ "text": "A lamp \"in\" fog", "model_id": "other" }));
    }

    #[test]
    fn replies_become_bytes_and_failures_keep_the_providers_words() {
        let ok = json!({ "data": [{ "b64_json": "aGVsbG8=" }] }).to_string();
        assert_eq!(reply(What::Image, 200, ok.as_bytes()).unwrap(), b"hello");
        assert_eq!(reply(What::Image, 200, b"{\"data\":[]}").unwrap_err(), "OpenAI sent no picture.");
        let refused = json!({ "error": { "message": "Billing hard limit reached" } }).to_string();
        assert_eq!(reply(What::Image, 400, refused.as_bytes()).unwrap_err(), "OpenAI answered 400: Billing hard limit reached");
        assert_eq!(reply(What::Sound, 200, b"ID3data").unwrap(), b"ID3data");
        let detail = json!({ "detail": { "status": "invalid_api_key", "message": "Invalid API key" } }).to_string();
        assert_eq!(reply(What::Sound, 401, detail.as_bytes()).unwrap_err(), "ElevenLabs answered 401: Invalid API key");
        assert_eq!(reply(What::Sound, 500, b"oops").unwrap_err(), "ElevenLabs answered 500.");
        assert!(run(&request(What::Sound), &Credentials::memory()).unwrap_err().starts_with("No API key for ElevenLabs"));
    }

    #[test]
    fn file_names_come_from_the_first_words_of_the_prompt() {
        assert_eq!(file_stem("A rusty lamp, in FOG: night / wide shot of the station platform"), "a-rusty-lamp-in-fog-night");
        assert_eq!(file_stem("  ../../ "), "generated");
        assert_eq!(file_stem("Фонарь в тумане"), "фонарь-в-тумане");
    }
}
