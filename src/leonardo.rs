//! Concept art from the Leonardo.Ai API: one request starts a generation, the result is asked
//! for until it is ready, and the pictures are then downloaded. The models, their settings and
//! the style names come from Leonardo's published API definition (read 2026-12-04).

use rune::credentials::Credentials;
use serde_json::{Value, json};

use crate::ai::Http;

/// The credential store service of the Leonardo API key.
pub const SERVICE: &str = "app.cedarhub.leonardo.api-key";

const CREATE_URL: &str = "https://cloud.leonardo.ai/api/rest/v2/generations";
const RESULT_URL: &str = "https://cloud.leonardo.ai/api/rest/v1/generations";
/// How long to wait between two looks at a generation, and how long in all.
const POLL_EVERY: std::time::Duration = std::time::Duration::from_secs(3);
const POLL_FOR: std::time::Duration = std::time::Duration::from_secs(300);
const MAX_JSON_BYTES: u64 = 4 * 1024 * 1024;

/// Width and height offered; every model of [`MODELS`] accepts each of them.
pub const SIZES: [(u32, u32); 5] = [(1024, 1024), (1344, 768), (768, 1344), (1536, 1024), (1024, 1536)];
/// How many pictures one request may ask for.
pub const COUNTS: [u32; 3] = [1, 2, 4];
pub const CONTRASTS: [&str; 3] = ["LOW", "MEDIUM", "HIGH"];

/// One image model and the settings it takes.
#[derive(Debug, PartialEq, Eq)]
pub struct Model {
    /// The `model` value of a request.
    pub id: &'static str,
    pub label: &'static str,
    /// The name of the speed / quality parameter (`mode` or `quality`); empty when there is none.
    pub level: &'static str,
    pub levels: &'static [&'static str],
    pub contrast: bool,
    pub negative: bool,
    /// Whether the model takes `prompt_enhance`.
    pub enhance: bool,
    /// Indexes into [`STYLES`].
    pub styles: &'static [usize],
}

/// Preset styles by name and id. A model takes only some of them.
pub const STYLES: [(&str, &str); 41] = [
    ("3D Render", "debdf72a-91a4-467b-bf61-cc02bdeb69c6"),
    ("Acrylic", "3cbb655a-7ca4-463f-b697-8a03ad67327c"),
    ("Anime General", "b2a54a51-230b-4d4f-ad4e-8409bf58645f"),
    ("Bokeh", "9fdc5e8c-4d13-49b4-9ce6-5a74cbb19177"),
    ("Cinematic", "a5632c7c-ddbb-4e2f-ba34-8456ab3ac436"),
    ("Cinematic Close-Up", "cc53f935-884c-40a0-b7eb-1f5c42821fb5"),
    ("Cinematic Concept", "33abbb99-03b9-4dd7-9761-ee98650b2c88"),
    ("Creative", "6fedbf1f-4a17-45ec-84fb-92fe524a29ef"),
    ("Dynamic", "111dc692-d470-4eec-b791-3475abac4c46"),
    ("Fashion", "594c4a08-a522-4e0e-b7ff-e4dac4b6b622"),
    ("Film", "85da2dcc-c373-464c-9a7a-5624359be859"),
    ("Food", "d574325d-1278-4fe2-974b-768525f253c3"),
    ("Game Concept", "09d2b5b5-d7c5-4c02-905d-9f84051640f4"),
    ("Graphic Design 2D", "703d6fe5-7f1c-4a9e-8da0-5331f214d5cf"),
    ("Graphic Design 3D", "7d7c2bc5-4b12-4ac3-81a9-630057e9e89f"),
    ("Graphic Design Pop Art", "2e74ec31-f3a4-4825-b08b-2894f6d13941"),
    ("Graphic Design Vector", "1fbb6a68-9319-44d2-8d56-2957ca0ece6a"),
    ("HDR", "97c20e5c-1af6-4d42-b227-54d03d8f0727"),
    ("Illustration", "645e4195-f63d-4715-a3f2-3fb1e6eb8c70"),
    ("Long Exposure", "335e6010-a75c-45d9-afc5-032c65e9180e"),
    ("Macro", "30c1d34f-e3a9-479a-b56f-c018bbc9c02a"),
    ("Minimalist", "cadc8cd6-7838-4c99-b645-df76be8ba8d8"),
    ("Monochrome", "a2f7ea66-959b-4bbe-b508-6133238b76b6"),
    ("Moody", "621e1c9a-6319-4bee-a12d-ae40659162fa"),
    ("Neutral", "0d914779-c822-430a-b976-30075033f1c4"),
    ("None", "556c1ee5-ec38-42e8-955a-1e82dad0ffa1"),
    ("Portrait", "ab5a4220-7c42-41e5-a578-eddb9fed3d75"),
    ("Portrait (photo)", "8e2bc543-6ee2-45f9-bcd9-594b6ce84dcd"),
    ("Portrait Cinematic", "4edb03c9-8a26-4041-9d01-f85b5d4abd71"),
    ("Portrait Fashion", "0d34f8e1-46d4-428f-8ddd-4b11811fa7c9"),
    ("Pro B&W photography", "22a9a7d2-2166-4d86-80ff-22e2643adbcf"),
    ("Pro Color Photography", "7c3f932b-a572-47cb-9b9b-f20211e63b5b"),
    ("Pro Film Photography", "581ba6d6-5aac-4492-bebe-54c424a0d46e"),
    ("Ray Traced", "b504f83c-3326-4947-82e1-7fe9e839ec0f"),
    ("Retro", "6105baa2-851b-446e-9db5-08a671a8c42f"),
    ("Sketch (B&W)", "be8c6b58-739c-4d44-b9c1-b032ed308b61"),
    ("Sketch (Color)", "093accc3-7633-4ffd-82da-d34000dfc0d6"),
    ("Stock Photo", "5bdc3f2a-1be6-4d1c-8e77-992a30824a2c"),
    ("Unprocessed", "62736842-6e4b-4028-b79a-4f1a1606e893"),
    ("Vibrant", "dee282d3-891f-4f73-ba02-7f8131e5541b"),
    ("Watercolor", "1db308ce-c7ad-4d10-96fd-592fa6b75cc4"),
];

/// The models offered, the first one being the default.
pub const MODELS: [Model; 17] = [
    Model { id: "phoenix-v1.0", label: "Phoenix 1.0", level: "mode", levels: &["FAST", "QUALITY", "ULTRA"], contrast: true, negative: true, enhance: true, styles: &[0, 3, 4, 6, 7, 8, 9, 15, 16, 18, 20, 21, 23, 25, 26, 30, 31, 32, 33, 35, 36, 37, 39] },
    Model { id: "lucid-origin", label: "Lucid Origin", level: "mode", levels: &["FAST", "ULTRA"], contrast: false, negative: false, enhance: true, styles: &[4, 7, 8, 9, 25, 26, 37, 39] },
    Model { id: "lucid-realism", label: "Lucid Realism", level: "mode", levels: &["FAST", "ULTRA"], contrast: false, negative: false, enhance: true, styles: &[3, 4, 5, 7, 8, 9, 10, 11, 17, 19, 20, 21, 22, 23, 24, 25, 26, 34, 37, 38, 39] },
    Model { id: "concept-art", label: "Concept Art", level: "mode", levels: &["FAST", "QUALITY"], contrast: true, negative: true, enhance: true, styles: &[6, 12] },
    Model { id: "illustrative-albedo", label: "Illustrative Albedo", level: "mode", levels: &["FAST", "QUALITY"], contrast: true, negative: true, enhance: true, styles: &[0, 2, 8, 11, 18, 21, 23, 25, 26, 33, 35, 36] },
    Model { id: "kino-xl", label: "Cinematic Kino", level: "mode", levels: &["FAST", "QUALITY"], contrast: true, negative: true, enhance: true, styles: &[3, 4, 5, 7, 8, 9, 10, 17, 20, 21, 22, 23, 24, 25, 26, 34, 37, 38, 39] },
    Model { id: "anime-xl", label: "Anime", level: "mode", levels: &["FAST", "QUALITY"], contrast: true, negative: true, enhance: true, styles: &[2] },
    Model { id: "lightning-xl", label: "Leonardo Lightning", level: "mode", levels: &["FAST", "QUALITY"], contrast: true, negative: true, enhance: true, styles: &[0, 3, 4, 7, 8, 9, 10, 11, 18, 21, 22, 23, 24, 25, 26, 33, 34, 35, 36, 37, 38, 39] },
    Model { id: "flux-dev", label: "FLUX Dev", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[0, 1, 2, 7, 8, 9, 12, 14, 18, 25, 26, 28, 29, 33, 37, 40] },
    Model { id: "flux-schnell", label: "FLUX Schnell", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[0, 1, 2, 7, 8, 9, 12, 14, 18, 25, 26, 28, 29, 33, 37, 40] },
    Model { id: "flux-pro-2.0", label: "FLUX.2 Pro", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[0, 1, 7, 8, 9, 12, 13, 14, 18, 25, 26, 28, 29, 30, 31, 32, 33, 37, 40] },
    Model { id: "ideogram-v3.0", label: "Ideogram 3.0", level: "quality", levels: &["TURBO", "BALANCED", "QUALITY"], contrast: false, negative: true, enhance: true, styles: &[4, 7, 8, 9, 25, 26, 37, 39] },
    Model { id: "ideogram/ideogram-4.6", label: "Ideogram 4.6", level: "quality", levels: &["VERY_LOW", "LOW", "MEDIUM", "HIGH"], contrast: false, negative: false, enhance: true, styles: &[] },
    Model { id: "seedream-4.5", label: "Seedream 4.5", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[4, 7, 8, 9, 25, 26, 37, 39] },
    Model { id: "bytedance/seedream-5.5", label: "Seedream 5.5", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[] },
    Model { id: "krea/krea-3", label: "Krea 3", level: "quality", levels: &["LOW", "MEDIUM", "HIGH"], contrast: false, negative: false, enhance: false, styles: &[] },
    Model { id: "openai/gpt-image-2.6-flare", label: "GPT Image 2.6 Flare", level: "quality", levels: &["LOW", "MEDIUM", "HIGH", "XHIGH", "MAX"], contrast: false, negative: false, enhance: true, styles: &[0, 1, 4, 7, 8, 9, 12, 13, 14, 18, 25, 26, 28, 29, 30, 31, 32, 33, 37, 39, 40] },
];

/// What the user picked for one Leonardo request.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Options {
    /// An index into [`MODELS`].
    pub model: usize,
    /// An index into [`SIZES`].
    pub size: usize,
    /// An index into [`COUNTS`].
    pub count: usize,
    /// An index into the model's `levels`; `None` leaves the model's default.
    pub level: Option<usize>,
    /// An index into [`STYLES`]; `None` leaves the model's default.
    pub style: Option<usize>,
    /// An index into [`CONTRASTS`]; `None` leaves the model's default.
    pub contrast: Option<usize>,
    pub negative: String,
    /// Lets Leonardo rewrite the prompt before it draws. Off sends the prompt as written.
    pub enhance: bool,
}

impl Options {
    pub fn model(&self) -> &'static Model {
        &MODELS[self.model.min(MODELS.len() - 1)]
    }

    /// Drops every pick the model does not take, so a request never carries one.
    pub fn fit(&mut self) {
        let model = self.model();
        self.model = self.model.min(MODELS.len() - 1);
        self.size = self.size.min(SIZES.len() - 1);
        self.count = self.count.min(COUNTS.len() - 1);
        self.level = self.level.filter(|i| *i < model.levels.len());
        self.style = self.style.filter(|i| model.styles.contains(i));
        self.contrast = self.contrast.filter(|i| model.contrast && *i < CONTRASTS.len());
        if !model.negative {
            self.negative.clear();
        }
        self.enhance &= model.enhance;
    }

    /// The settings in a line, for the dialog.
    pub fn summary(&self) -> String {
        let model = self.model();
        let (w, h) = SIZES[self.size.min(SIZES.len() - 1)];
        let mut parts = vec![format!("{w}x{h}"), format!("{} picture(s)", COUNTS[self.count.min(COUNTS.len() - 1)])];
        if let Some(level) = self.level.and_then(|i| model.levels.get(i)) {
            parts.push(format!("{} {}", model.level, level.to_lowercase()));
        }
        if let Some((name, _)) = self.style.and_then(|i| STYLES.get(i)) {
            parts.push(format!("style {name}"));
        }
        if let Some(contrast) = self.contrast.and_then(|i| CONTRASTS.get(i)) {
            parts.push(format!("contrast {}", contrast.to_lowercase()));
        }
        parts.join(", ")
    }
}

/// The index of the model with this id, for the choice kept in the settings.
pub fn model_index(id: &str) -> Option<usize> {
    MODELS.iter().position(|m| m.id == id)
}

/// The request that starts a generation. It carries the prompt, the picked settings and
/// nothing else; the pictures stay private on the Leonardo account.
pub fn create(options: &Options, prompt: &str, key: &str) -> Http {
    let mut options = options.clone();
    options.fit();
    let model = options.model();
    let (width, height) = SIZES[options.size];
    let mut parameters = json!({ "prompt": prompt, "width": width, "height": height, "quantity": COUNTS[options.count] });
    if let Some(level) = options.level {
        parameters[model.level] = json!(model.levels[level]);
    }
    if let Some(style) = options.style {
        parameters["style_ids"] = json!([STYLES[style].1]);
    }
    if let Some(contrast) = options.contrast {
        parameters["contrast"] = json!(CONTRASTS[contrast]);
    }
    if !options.negative.trim().is_empty() {
        parameters["negative_prompt"] = json!(options.negative.trim());
    }
    if model.enhance {
        parameters["prompt_enhance"] = json!(if options.enhance { "ON" } else { "OFF" });
    }
    Http {
        url: CREATE_URL.to_string(),
        headers: headers(key),
        body: json!({ "model": model.id, "parameters": parameters, "public": false }).to_string(),
    }
}

fn headers(key: &str) -> Vec<(&'static str, String)> {
    vec![("Authorization", format!("Bearer {key}")), ("Accept", "application/json".to_string()), ("Content-Type", "application/json".to_string())]
}

/// The address a generation's result is read from.
pub fn result_url(id: &str) -> String {
    format!("{RESULT_URL}/{id}")
}

/// Leonardo's own words for a failure.
fn failure(status: u16, body: &[u8]) -> String {
    let value: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let said = value["error"].as_str().or_else(|| value["error"]["message"].as_str()).or_else(|| value["message"].as_str()).unwrap_or_default();
    let said: String = said.chars().take(400).collect();
    if said.is_empty() { format!("Leonardo answered {status}.") } else { format!("Leonardo answered {status}: {said}") }
}

/// The id of the generation a create reply started.
pub fn created(status: u16, body: &[u8]) -> Result<String, String> {
    if !(200..300).contains(&status) {
        return Err(failure(status, body));
    }
    let value: Value = serde_json::from_slice(body).map_err(|_| "Leonardo sent a reply that is not JSON.".to_string())?;
    // An error can come with status 200.
    if value.get("error").is_some_and(|e| !e.is_null()) && value.get("generationId").is_none() {
        return Err(failure(status, body));
    }
    let id = value["generationId"].as_str()
        .or_else(|| value["generate"]["generationId"].as_str())
        .or_else(|| value["sdGenerationJob"]["generationId"].as_str())
        .unwrap_or_default();
    // The id becomes part of an address, so it must look like one.
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("Leonardo started no generation.".to_string());
    }
    Ok(id.to_string())
}

/// Where a generation stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    Pending,
    /// The addresses of the finished pictures.
    Done(Vec<String>),
}

/// Reads a result reply. A failed generation, and one with no picture left, is an error.
pub fn progress(status: u16, body: &[u8]) -> Result<Progress, String> {
    if !(200..300).contains(&status) {
        return Err(failure(status, body));
    }
    let value: Value = serde_json::from_slice(body).map_err(|_| "Leonardo sent a reply that is not JSON.".to_string())?;
    let generation = [&value["generations_by_pk"], &value["generation"], &value].into_iter().find(|v| v.get("status").is_some());
    let Some(generation) = generation else { return Ok(Progress::Pending) };
    match generation["status"].as_str().unwrap_or_default() {
        "COMPLETE" => {
            let urls: Vec<String> = generation["generated_images"].as_array().into_iter().flatten()
                .filter_map(|image| image["url"].as_str())
                .filter(|url| url.starts_with("https://"))
                .map(str::to_string)
                .collect();
            if urls.is_empty() { Err("Leonardo finished with no picture (its content filter may have held it back).".to_string()) } else { Ok(Progress::Done(urls)) }
        }
        "FAILED" => Err("Leonardo could not make this picture.".to_string()),
        _ => Ok(Progress::Pending),
    }
}

/// Starts a generation, waits for it and downloads its pictures. Blocks for up to five minutes;
/// call it off the UI thread.
pub fn run(options: &Options, prompt: &str, keys: &Credentials) -> Result<Vec<Vec<u8>>, String> {
    let key = crate::generate::key(keys, SERVICE, "Leonardo")?;
    let (status, body) = crate::generate::post("Leonardo", &create(options, prompt, &key), MAX_JSON_BYTES)?;
    let id = created(status, &body)?;
    let started = std::time::Instant::now();
    let urls = loop {
        std::thread::sleep(POLL_EVERY);
        let (status, body) = crate::generate::get("Leonardo", &result_url(&id), &headers(&key), MAX_JSON_BYTES)?;
        match progress(status, &body)? {
            Progress::Done(urls) => break urls,
            Progress::Pending if started.elapsed() > POLL_FOR => return Err("Leonardo has not finished after five minutes. The pictures may still appear in your Leonardo library.".to_string()),
            Progress::Pending => {}
        }
    };
    let mut pictures = Vec::new();
    // The picture addresses are public links; the key is not sent with them.
    for url in urls.iter().take(COUNTS[COUNTS.len() - 1] as usize) {
        let (status, bytes) = crate::generate::get("Leonardo", url, &[], crate::workspace::MAX_IMAGE_BYTES)?;
        if !(200..300).contains(&status) || bytes.is_empty() {
            return Err(format!("Cannot download the picture from Leonardo ({status})."));
        }
        pictures.push(bytes);
    }
    Ok(pictures)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_carries_the_prompt_and_only_the_settings_the_model_takes() {
        let plain = create(&Options::default(), "A lamp in fog", "leo-test");
        assert_eq!(plain.url, "https://cloud.leonardo.ai/api/rest/v2/generations");
        assert_eq!(plain.headers[0], ("Authorization", "Bearer leo-test".to_string()));
        assert_eq!(serde_json::from_str::<Value>(&plain.body).unwrap(), json!({
            "model": "phoenix-v1.0", "public": false,
            "parameters": { "prompt": "A lamp in fog", "width": 1024, "height": 1024, "quantity": 1, "prompt_enhance": "OFF" },
        }));

        let concept = model_index("concept-art").unwrap();
        let game = STYLES.iter().position(|(name, _)| *name == "Game Concept").unwrap();
        let full = Options { model: concept, size: 1, count: 2, level: Some(1), style: Some(game), contrast: Some(2), negative: " text, logo ".to_string(), enhance: true };
        assert_eq!(serde_json::from_str::<Value>(&create(&full, "Gate", "k").body).unwrap(), json!({
            "model": "concept-art", "public": false,
            "parameters": { "prompt": "Gate", "width": 1344, "height": 768, "quantity": 4, "mode": "QUALITY",
                "style_ids": ["09d2b5b5-d7c5-4c02-905d-9f84051640f4"], "contrast": "HIGH", "negative_prompt": "text, logo", "prompt_enhance": "ON" },
        }));
        assert_eq!(full.summary(), "1344x768, 4 picture(s), mode quality, style Game Concept, contrast high");

        // The same picks on a model that takes none of them.
        let krea = Options { model: model_index("krea/krea-3").unwrap(), level: Some(2), ..full };
        assert_eq!(serde_json::from_str::<Value>(&create(&krea, "Gate", "k").body).unwrap(), json!({
            "model": "krea/krea-3", "public": false,
            "parameters": { "prompt": "Gate", "width": 1344, "height": 768, "quantity": 4, "quality": "HIGH" },
        }));
    }

    #[test]
    fn the_table_is_consistent() {
        for model in &MODELS {
            assert!(model.styles.iter().all(|i| *i < STYLES.len()), "{}", model.id);
            assert_eq!(model.level.is_empty(), model.levels.is_empty(), "{}", model.id);
            assert_eq!(model_index(model.id).map(|i| MODELS[i].label), Some(model.label));
        }
        assert!(SIZES.iter().all(|(w, h)| w % 16 == 0 && h % 16 == 0));
    }

    #[test]
    fn replies_are_read_and_failures_keep_leonardos_words() {
        assert_eq!(created(200, br#"{"generationId":"7f9d5b0e-1a2b-4c3d-9e8f-000000000001","apiCreditCost":24}"#).unwrap(), "7f9d5b0e-1a2b-4c3d-9e8f-000000000001");
        assert_eq!(created(200, br#"{"sdGenerationJob":{"generationId":"abc-1"}}"#).unwrap(), "abc-1");
        assert_eq!(created(200, br#"{"generationId":"../users/me"}"#).unwrap_err(), "Leonardo started no generation.");
        assert_eq!(created(401, br#"{"error":"Invalid API key"}"#).unwrap_err(), "Leonardo answered 401: Invalid API key");
        assert_eq!(created(200, br#"{"error":"Not enough credits","code":"unexpected"}"#).unwrap_err(), "Leonardo answered 200: Not enough credits");
        assert_eq!(created(500, b"oops").unwrap_err(), "Leonardo answered 500.");

        assert_eq!(progress(200, br#"{"generations_by_pk":{"generated_images":[],"status":"PENDING"}}"#).unwrap(), Progress::Pending);
        assert_eq!(progress(200, br#"{"generations_by_pk":null}"#).unwrap(), Progress::Pending);
        let done = br#"{"generations_by_pk":{"status":"COMPLETE","generated_images":[{"url":"https://cdn.leonardo.ai/a.jpg","id":"1"},{"url":"http://plain.example/b.jpg"},{"id":"3"}]}}"#;
        assert_eq!(progress(200, done).unwrap(), Progress::Done(vec!["https://cdn.leonardo.ai/a.jpg".to_string()]));
        assert!(progress(200, br#"{"generations_by_pk":{"status":"COMPLETE","generated_images":[]}}"#).unwrap_err().contains("no picture"));
        assert_eq!(progress(200, br#"{"generations_by_pk":{"status":"FAILED"}}"#).unwrap_err(), "Leonardo could not make this picture.");
        assert_eq!(result_url("abc-1"), "https://cloud.leonardo.ai/api/rest/v1/generations/abc-1");
        assert!(run(&Options::default(), "x", &Credentials::memory()).unwrap_err().starts_with("No API key for Leonardo"));
    }

    #[test]
    fn picks_a_model_does_not_take_are_dropped() {
        let mut options = Options { model: 0, level: Some(2), style: Some(0), contrast: Some(0), negative: "fog".to_string(), enhance: true, ..Options::default() };
        options.fit();
        assert_eq!(options.level, Some(2));
        options.model = model_index("bytedance/seedream-5.5").unwrap();
        options.fit();
        assert_eq!((options.level, options.style, options.contrast, options.negative.as_str(), options.enhance), (None, None, None, "", true));
        options.model = 99;
        options.fit();
        assert_eq!(options.model, MODELS.len() - 1);
    }
}
