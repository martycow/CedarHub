//! Generated media: a picture from the OpenAI Images API or the Leonardo API, a sound or a piece of music
//! from ElevenLabs. A request is built whole before anything is sent, so the user can be shown
//! all of it; the reply is bytes that the user looks at before they become a project file.

use base64::Engine;
use crate::keys::Credentials;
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
pub const MUSIC_MODEL: &str = "music_v2_5";
/// Music lengths offered, in seconds (the API takes 3 to 600); 0 lets the model pick.
pub const MUSIC_SECONDS: [u32; 6] = [0, 15, 30, 60, 120, 180];

/// The Keychain service of the ElevenLabs key. The OpenAI key is the one text requests use.
pub const ELEVENLABS_SERVICE: &str = "app.cedarhub.elevenlabs.api-key";

/// Where a picture comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Via {
    #[default]
    OpenAi,
    Leonardo,
}

impl Via {
    pub const ALL: [Via; 2] = [Via::OpenAi, Via::Leonardo];

    pub fn id(self) -> &'static str {
        match self {
            Via::OpenAi => "openai",
            Via::Leonardo => "leonardo",
        }
    }

    pub fn from_id(id: &str) -> Option<Via> {
        Via::ALL.into_iter().find(|via| via.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Via::OpenAi => "OpenAI",
            Via::Leonardo => "Leonardo",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Image,
    Sound,
    Music,
    /// A 3D model, made by the generator of the user's Blender MCP server.
    Model,
}

impl What {
    pub const ALL: [What; 4] = [What::Image, What::Sound, What::Music, What::Model];

    pub fn label(self) -> &'static str {
        match self {
            What::Image => "Image",
            What::Sound => "Sound",
            What::Music => "Music",
            What::Model => "3D model",
        }
    }

    pub fn provider(self) -> &'static str {
        match self {
            What::Image => "OpenAI",
            What::Sound | What::Music => "ElevenLabs",
            What::Model => "Blender MCP",
        }
    }

    /// Where the prompt goes, as the dialog shows it.
    pub fn destination(self) -> &'static str {
        match self {
            What::Image => "api.openai.com (Images API), billed to your OpenAI key",
            What::Sound => "api.elevenlabs.io (sound effects), billed to your ElevenLabs key",
            What::Music => "api.elevenlabs.io (Eleven Music), billed to your ElevenLabs key",
            What::Model => "the Blender MCP server on this computer, which sends the prompt to the 3D generator set up in its Blender add-on; that can use one of your generations there. The model also appears in the open Blender scene",
        }
    }

    pub fn service(self) -> &'static str {
        match self {
            What::Image => crate::ai::Provider::OpenAi.service().unwrap_or_default(),
            What::Sound | What::Music => ELEVENLABS_SERVICE,
            // The add-on holds its own sign-in; CedarHub stores no key for it.
            What::Model => "",
        }
    }

    /// The extension of the file a reply becomes.
    pub fn extension(self) -> &'static str {
        match self {
            What::Image => "png",
            What::Sound | What::Music => "mp3",
            What::Model => "glb",
        }
    }

    /// The lengths offered, in seconds; none for what has no length.
    pub fn lengths(self) -> &'static [u32] {
        match self {
            What::Sound => &SOUND_SECONDS,
            What::Music => &MUSIC_SECONDS,
            What::Image | What::Model => &[],
        }
    }
}

/// One generation request, complete before anything is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub what: What,
    pub prompt: String,
    /// The model id; empty means the default of the provider ([`IMAGE_MODEL`], [`SOUND_MODEL`], [`MUSIC_MODEL`]).
    pub model: String,
    /// Images: one of [`IMAGE_SIZES`].
    pub size: String,
    /// Sounds and music: the length in seconds, 0 for the provider's pick.
    pub seconds: u32,
    /// Music: no voice, whatever the prompt says.
    pub instrumental: bool,
    /// 3D models: the command of the Blender MCP server.
    pub command: String,
    /// Images: where the picture comes from.
    pub via: Via,
    /// Images from Leonardo: the model and its settings.
    pub leonardo: crate::leonardo::Options,
}

impl Request {
    fn image_via(&self) -> Option<Via> {
        (self.what == What::Image).then_some(self.via)
    }

    pub fn provider(&self) -> &'static str {
        match self.image_via() {
            Some(Via::Leonardo) => "Leonardo",
            _ => self.what.provider(),
        }
    }

    /// Where the prompt goes, as the dialog shows it.
    pub fn destination(&self) -> &'static str {
        match self.image_via() {
            Some(Via::Leonardo) => "cloud.leonardo.ai (Leonardo API), paid from the credits of your Leonardo key. The pictures stay private in your Leonardo library",
            _ => self.what.destination(),
        }
    }

    /// The provider, the model and the settings in one line, kept with a saved result.
    pub fn summary(&self) -> String {
        match (self.what, self.via) {
            (What::Image, Via::Leonardo) => {
                format!("Leonardo {}, {}", self.leonardo.model().label, self.leonardo.summary())
            }
            (What::Image, _) => format!("OpenAI {}, {}", self.model(), self.size),
            (What::Sound | What::Music, _) => {
                let length = if self.seconds == 0 { "length auto".to_string() } else { format!("{} s", self.seconds) };
                format!("ElevenLabs {}, {length}{}", self.model(), if self.what == What::Music && self.instrumental { ", instrumental" } else { "" })
            }
            (What::Model, _) => format!("Blender MCP generate_3d ({})", self.command),
        }
    }

    pub fn model(&self) -> &str {
        if self.image_via() == Some(Via::Leonardo) {
            return self.leonardo.model().label;
        }
        match (self.model.trim(), self.what) {
            ("", What::Image) => IMAGE_MODEL,
            ("", What::Sound) => SOUND_MODEL,
            ("", What::Music) => MUSIC_MODEL,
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
        What::Music => {
            let mut body = json!({ "prompt": request.prompt, "model_id": request.model(), "force_instrumental": request.instrumental });
            if request.seconds > 0 {
                body["music_length_ms"] = json!(request.seconds * 1000);
            }
            Http {
                // "auto" is MP3 at the rate that suits the model.
                url: "https://api.elevenlabs.io/v1/music?output_format=auto".to_string(),
                headers: vec![("xi-api-key", key.to_string()), ("Content-Type", "application/json".to_string())],
                body: body.to_string(),
            }
        }
    }
}

/// The provider's own words in a reply that is not a result, whatever shape it has: the usual
/// places of an error message first, and when there is none, the start of the reply itself,
/// so the user always sees why. A reply holds no key of the user's.
pub fn said(body: &[u8]) -> String {
    fn text(v: &Value) -> Option<String> {
        match v {
            Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
            Value::Array(list) => list.iter().find_map(text),
            Value::Object(_) => ["message", "msg", "error", "detail", "details", "description", "status_message", "reason"].iter().find_map(|key| v.get(key).and_then(text)),
            _ => None,
        }
    }
    let value: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let found = ["error", "errors", "detail", "message", "status_message", "failure_reason"].iter().find_map(|key| value.get(key).and_then(text))
        // A GraphQL reply can carry its errors next to an empty `data`, or as a bare list.
        .or_else(|| value.as_array().and_then(|list| list.iter().find_map(text)));
    let mut said = found.unwrap_or_else(|| String::from_utf8_lossy(body).split_whitespace().collect::<Vec<_>>().join(" "));
    // A code next to the message says what kind of failure it is.
    let code = [&value["code"], &value["error"]["code"], &value["errors"][0]["extensions"]["code"], &value["error"]["type"]].into_iter().find_map(|c| c.as_str());
    if let Some(code) = code.filter(|c| !said.contains(*c)) {
        said = format!("{said} ({code})");
    }
    said.chars().filter(|c| !c.is_control()).take(400).collect()
}

fn failure(what: What, status: u16, body: &[u8]) -> String {
    let said = said(body);
    if said.is_empty() { format!("{} answered {status}.", what.provider()) } else { format!("{} answered {status}: {said}", what.provider()) }
}

/// The media bytes in a reply: the decoded picture of an Images reply, the body of a sound reply.
pub fn reply(what: What, status: u16, body: &[u8]) -> Result<Vec<u8>, String> {
    if !(200..300).contains(&status) {
        return Err(failure(what, status, body));
    }
    let bytes = match what {
        What::Sound | What::Music | What::Model => body.to_vec(),
        What::Image => {
            let value: Value = serde_json::from_slice(body).map_err(|_| "OpenAI sent a reply that is not JSON.".to_string())?;
            let encoded = value["data"][0]["b64_json"].as_str().ok_or("OpenAI sent no picture.")?;
            base64::engine::general_purpose::STANDARD.decode(encoded).map_err(|_| "OpenAI sent a picture that cannot be decoded.".to_string())?
        }
    };
    if bytes.is_empty() { Err(format!("{} sent an empty reply.", what.provider())) } else { Ok(bytes) }
}

/// How the app sends a generation; tests put a function of their own here. A reply is one
/// file, or several pictures when the request asked for more than one.
pub type Runner = fn(&Request, &Credentials) -> Result<Vec<Vec<u8>>, String>;

/// What the generator in work last said about how far it is; empty when it said nothing.
/// One line for the whole app: the form shows it while it waits.
static NOTE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Called by a generator, off the UI thread, each time it learns something from its provider.
pub fn note(text: impl Into<String>) {
    if let Ok(mut note) = NOTE.lock() {
        *note = text.into();
    }
}

/// The last [`note`], for the waiting screen.
pub fn progress() -> String {
    NOTE.lock().map(|note| note.clone()).unwrap_or_default()
}

/// The key stored under `service`, read for one request.
pub(crate) fn key(keys: &Credentials, service: &str, provider: &str) -> Result<String, String> {
    match keys.read(service) {
        Ok(Some(found)) => Ok(String::from_utf8_lossy(found.secret()).into_owned()),
        Ok(None) => Err(format!("No API key for {provider}. Add one in Settings.")),
        Err(e) => Err(format!("Cannot read the {provider} key: {e}")),
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(TIMEOUT)).http_status_as_error(false).build().into()
}

/// Sends `call` as a POST and returns the status and up to `limit` bytes of the reply.
pub(crate) fn post(provider: &str, call: &Http, limit: u64) -> Result<(u16, Vec<u8>), String> {
    post_reading(provider, call, limit, "").map(|(status, body, _)| (status, body))
}

/// [`post`], with the value of the reply header `header` when the reply has it.
pub(crate) fn post_reading(provider: &str, call: &Http, limit: u64, header: &str) -> Result<(u16, Vec<u8>, Option<String>), String> {
    let mut post = agent().post(&call.url);
    for (name, value) in &call.headers {
        post = post.header(*name, value);
    }
    let unreachable = |e: ureq::Error| format!("Cannot reach {provider}: {e}");
    let mut response = post.send(call.body.as_str()).map_err(unreachable)?;
    let status = response.status().as_u16();
    let found = (!header.is_empty()).then(|| response.headers().get(header).and_then(|v| v.to_str().ok()).map(str::to_string)).flatten();
    let body = response.body_mut().with_config().limit(limit).read_to_vec().map_err(unreachable)?;
    Ok((status, body, found))
}

/// The tokens an OpenAI Images reply says the request used (`usage.total_tokens`).
pub fn image_tokens(body: &[u8]) -> Option<f64> {
    serde_json::from_slice::<serde_json::Value>(body).ok()?.get("usage")?.get("total_tokens")?.as_f64()
}

/// The reply header ElevenLabs names a request's cost in, when it sends one.
const SOUND_COST_HEADER: &str = "character-cost";

/// A GET of `url`, which must be https, with `headers`.
pub(crate) fn get(provider: &str, url: &str, headers: &[(&'static str, String)], limit: u64) -> Result<(u16, Vec<u8>), String> {
    if !url.starts_with("https://") {
        return Err(format!("{provider} named an address that is not https."));
    }
    let mut get = agent().get(url);
    for (name, value) in headers {
        get = get.header(*name, value);
    }
    let unreachable = |e: ureq::Error| format!("Cannot reach {provider}: {e}");
    let mut response = get.call().map_err(unreachable)?;
    let status = response.status().as_u16();
    let body = response.body_mut().with_config().limit(limit).read_to_vec().map_err(unreachable)?;
    Ok((status, body))
}

/// Sends `request` and returns the media bytes. Blocks; call it off the UI thread.
pub fn run(request: &Request, keys: &Credentials) -> Result<Vec<Vec<u8>>, String> {
    let what = request.what;
    match (what, request.via) {
        (What::Model, _) => {
            let model = crate::blender::generate_model(&request.command, &request.prompt, crate::workspace::MAX_MODEL_BYTES)?;
            // The generator is the add-on's and says nothing about what a model cost.
            crate::spend::record(crate::spend::Entry::now("Blender add-on", "model", 1, None, "generations"));
            return Ok(vec![model]);
        }
        (What::Image, Via::Leonardo) => return crate::leonardo::run(&request.leonardo, &request.prompt, keys),
        _ => {}
    }
    let key = key(keys, what.service(), what.provider())?;
    note(format!("{} is working on it. It answers once, when the result is ready, and reports no progress.", what.provider()));
    let (status, body, cost) = post_reading(what.provider(), &http(request, &key), MAX_REPLY_BYTES, SOUND_COST_HEADER)?;
    let bytes = reply(what, status, &body)?;
    // Only what the provider itself reports is written down as a cost.
    crate::spend::record(match what {
        What::Sound | What::Music => crate::spend::Entry::now("ElevenLabs", if what == What::Music { "music" } else { "sound" }, 1, cost.and_then(|c| c.trim().parse().ok()), "credits"),
        _ => crate::spend::Entry::now("OpenAI Images", "image", 1, image_tokens(&body), "tokens"),
    });
    Ok(vec![bytes])
}

/// The extension for a picture, from its first bytes; providers send PNG, JPEG or WebP.
pub fn image_extension(bytes: &[u8]) -> &'static str {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => "jpg",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        _ => "png",
    }
}

/// The picture model a prompt is written for, in words for the AI that writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptTarget {
    pub name: String,
    /// The form of prompt this model follows best.
    pub how: &'static str,
    pub settings: String,
}

const HOW_GPT: &str = "plain, exact sentences, like a brief to an illustrator: the subject first, then setting, composition and camera, lighting, palette and rendering style; words that must be drawn as lettering go in quotes; no keyword lists, weights or parameter flags";
const HOW_BANANA: &str = "plain descriptive sentences, like a brief to an illustrator: the subject first, then setting, composition and camera, lighting, palette and rendering style; words that must be drawn as lettering go in quotes; say what to take from each reference picture; 40 to 120 words; no keyword lists, weights or parameter flags";

/// The kinds of picture the prompt writer can be asked for: id, name on the form, and what the
/// writer is told.
pub const SHOTS: [(&str, &str, &str); 6] = [
    ("any", "Any", "whatever serves the brief best"),
    ("key-art", "Key art", "key art: one striking moment that sums up the mood of the game, cinematic composition, room for a title"),
    ("character", "Character", "a character concept: the whole figure from head to feet, a clear silhouette, a plain background, clothes and gear easy to read"),
    ("place", "Place", "an environment concept: the place itself, a wide view with a sense of scale, how one moves through it, light and weather; people only small, if at all"),
    ("object", "Object", "an object concept: one thing alone on a plain background, three-quarter view, materials and construction easy to read"),
    ("mood", "Mood", "a mood study: light, colour and atmosphere before detail, few shapes"),
];

/// What the prompt writer is told about the model `request` goes to.
pub fn prompt_target(request: &Request) -> PromptTarget {
    match request.via {
        Via::OpenAi => PromptTarget { name: format!("OpenAI {}", request.model()), how: HOW_GPT, settings: request.size.clone() },
        Via::Leonardo => {
            let model = request.leonardo.model();
            let how = if model.id.contains("gpt-image") { HOW_GPT } else { HOW_BANANA };
            PromptTarget { name: format!("Leonardo {} ({})", model.label, model.id), how, settings: request.leonardo.summary() }
        }
    }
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
        Request { what, prompt: "A lamp \"in\" fog".to_string(), model: String::new(), size: "1536x1024".to_string(), seconds: 5, instrumental: true, command: String::new(), via: Via::OpenAi, leonardo: Default::default() }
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

        let music = http(&Request { seconds: 30, ..request(What::Music) }, "xi-test");
        assert_eq!(music.url, "https://api.elevenlabs.io/v1/music?output_format=auto");
        assert_eq!(music.headers[0], ("xi-api-key", "xi-test".to_string()));
        assert_eq!(serde_json::from_str::<Value>(&music.body).unwrap(), json!({ "prompt": "A lamp \"in\" fog", "model_id": "music_v2_5", "force_instrumental": true, "music_length_ms": 30000 }));
        let sung = Request { seconds: 0, instrumental: false, ..request(What::Music) };
        assert_eq!(serde_json::from_str::<Value>(&http(&sung, "k").body).unwrap(), json!({ "prompt": "A lamp \"in\" fog", "model_id": "music_v2_5", "force_instrumental": false }));
        assert_eq!((sung.summary().as_str(), request(What::Music).summary().as_str()), ("ElevenLabs music_v2_5, length auto", "ElevenLabs music_v2_5, 5 s, instrumental"));
        assert!(MUSIC_SECONDS.iter().all(|s| *s == 0 || (3..=600).contains(s)));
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
        assert_eq!(reply(What::Sound, 500, b"oops").unwrap_err(), "ElevenLabs answered 500: oops");
        assert!(run(&request(What::Sound), &Credentials::memory()).unwrap_err().starts_with("No API key for ElevenLabs"));
    }

    #[test]
    fn a_picture_request_names_its_own_provider_and_destination() {
        let leonardo = Request { via: Via::Leonardo, ..request(What::Image) };
        assert_eq!((leonardo.provider(), leonardo.model()), ("Leonardo", "Nano Banana 3"));
        assert!(leonardo.destination().starts_with("cloud.leonardo.ai"));
        // Only pictures have a choice: a sound stays with its provider.
        assert_eq!(Request { via: Via::Leonardo, ..request(What::Sound) }.provider(), "ElevenLabs");
        assert!(run(&leonardo, &Credentials::memory()).unwrap_err().starts_with("No API key for Leonardo"));
        assert_eq!(Via::from_id("leonardo"), Some(Via::Leonardo));
        assert_eq!(Via::from_id("other"), None);
        assert_eq!([image_extension(b"\x89PNG"), image_extension(&[0xFF, 0xD8, 0xFF, 0xE0]), image_extension(b"RIFF\0\0\0\0WEBPVP8 "), image_extension(b"")], ["png", "jpg", "webp", "png"]);
    }

    #[test]
    fn file_names_come_from_the_first_words_of_the_prompt() {
        assert_eq!(file_stem("A rusty lamp, in FOG: night / wide shot of the station platform"), "a-rusty-lamp-in-fog-night");
        assert_eq!(file_stem("  ../../ "), "generated");
        assert_eq!(file_stem("Фонарь в тумане"), "фонарь-в-тумане");
    }
}
