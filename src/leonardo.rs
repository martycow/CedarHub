//! Concept art from the Leonardo.Ai API: one request starts a generation, the result is asked
//! for until it is ready, and the pictures are then downloaded. The two models, their settings
//! and the style names come from Leonardo's published guides (read 2026-12-12).

use crate::keys::Credentials;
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

/// How many pictures one request may ask for.
pub const COUNTS: [u32; 6] = [1, 2, 3, 4, 6, 8];
/// How much a model plans the picture before it draws.
pub const COMPLEXITY: [&str; 3] = ["LOW", "MEDIUM", "HIGH"];
/// The most reference pictures one request carries here, whatever the model would take.
pub const MAX_REFS: usize = 6;

/// One image model and the settings it takes.
#[derive(Debug, PartialEq, Eq)]
pub struct Model {
    /// The `model` value of a request.
    pub id: &'static str,
    pub label: &'static str,
    /// The values of `quality`; empty when the model has none.
    pub levels: &'static [&'static str],
    /// Indexes into [`STYLES`].
    pub styles: &'static [usize],
    /// The sizes on offer. For a model with `ratios`, three of them (1K, 2K, 4K) per ratio.
    pub sizes: &'static [(u32, u32)],
    /// The aspect ratios of a model that takes only its listed sizes; empty for a model that
    /// takes any size inside [`OWN_SIZE`].
    pub ratios: &'static [&'static str],
    /// A transparent background needs `output_format` set to `png`.
    pub png_for_transparency: bool,
}

/// Preset styles by name and id, from Leonardo's guides of the two models.
pub const STYLES: [(&str, &str); 21] = [
    ("3D Render", "debdf72a-91a4-467b-bf61-cc02bdeb69c6"),
    ("Acrylic", "3cbb655a-7ca4-463f-b697-8a03ad67327c"),
    ("Cinematic", "a5632c7c-ddbb-4e2f-ba34-8456ab3ac436"),
    ("Creative", "6fedbf1f-4a17-45ec-84fb-92fe524a29ef"),
    ("Dynamic", "111dc692-d470-4eec-b791-3475abac4c46"),
    ("Fashion", "594c4a08-a522-4e0e-b7ff-e4dac4b6b622"),
    ("Game Concept", "09d2b5b5-d7c5-4c02-905d-9f84051640f4"),
    ("Graphic Design 2D", "703d6fe5-7f1c-4a9e-8da0-5331f214d5cf"),
    ("Graphic Design 3D", "7d7c2bc5-4b12-4ac3-81a9-630057e9e89f"),
    ("Illustration", "645e4195-f63d-4715-a3f2-3fb1e6eb8c70"),
    ("None", "556c1ee5-ec38-42e8-955a-1e82dad0ffa1"),
    ("Portrait", "ab5a4220-7c42-41e5-a578-eddb9fed3d75"),
    ("Portrait Cinematic", "4edb03c9-8a26-4041-9d01-f85b5d4abd71"),
    ("Portrait Fashion", "0d34f8e1-46d4-428f-8ddd-4b11811fa7c9"),
    ("Pro B&W photography", "22a9a7d2-2166-4d86-80ff-22e2643adbcf"),
    ("Pro Color Photography", "7c3f932b-a572-47cb-9b9b-f20211e63b5b"),
    ("Pro Film Photography", "581ba6d6-5aac-4492-bebe-54c424a0d46e"),
    ("Ray Traced", "b504f83c-3326-4947-82e1-7fe9e839ec0f"),
    ("Stock Photo", "5bdc3f2a-1be6-4d1c-8e77-992a30824a2c"),
    ("Vibrant", "dee282d3-891f-4f73-ba02-7f8131e5541b"),
    ("Watercolor", "1db308ce-c7ad-4d10-96fd-592fa6b75cc4"),
];

/// Nano Banana 3: the only pairs the API takes, 1K, 2K and 4K for each ratio of its guide.
const BANANA_SIZES: [(u32, u32); 42] = [
    (1024, 1024), (2048, 2048), (4096, 4096),
    (1344, 756), (2720, 1530), (5440, 3060),
    (756, 1344), (1530, 2720), (3060, 5440),
    (1248, 832), (2496, 1664), (4992, 3328),
    (832, 1248), (1664, 2496), (3328, 4992),
    (1152, 864), (2336, 1752), (4672, 3504),
    (864, 1152), (1752, 2336), (3504, 4672),
    (1120, 895), (2272, 1817), (4544, 3634),
    (895, 1120), (1817, 2272), (3634, 4544),
    (1493, 640), (3061, 1312), (6122, 2624),
    (2048, 512), (4096, 1024), (8192, 2048),
    (512, 2048), (1024, 4096), (2048, 8192),
    (2816, 352), (5632, 704), (11264, 1408),
    (352, 2816), (704, 5632), (1408, 11264),
];
const BANANA_RATIOS: [&str; 14] = ["1:1", "16:9", "9:16", "3:2", "2:3", "4:3", "3:4", "5:4", "4:5", "21:9", "4:1", "1:4", "8:1", "1:8"];
/// The three sizes of each ratio.
pub const SCALES: [&str; 3] = ["1K", "2K", "4K"];
/// GPT Image 2.6 Flare: the common sizes of its guide; any other inside [`OWN_SIZE`] goes too.
const FLARE_SIZES: [(u32, u32); 5] = [(1024, 1024), (1376, 768), (768, 1376), (1264, 848), (848, 1264)];

/// The models offered (user decision 2026-12-12), the first one being the default.
pub const MODELS: [Model; 2] = [
    Model {
        id: "google/gemini-nano-banana-3", label: "Nano Banana 3", levels: &[],
        styles: &[0, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 20],
        sizes: &BANANA_SIZES, ratios: &BANANA_RATIOS, png_for_transparency: true,
    },
    Model {
        id: "openai/gpt-image-2.6-flare", label: "GPT Image 2.6 Flare", levels: &["LOW", "MEDIUM", "HIGH", "XHIGH", "MAX"],
        styles: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20],
        sizes: &FLARE_SIZES, ratios: &[], png_for_transparency: false,
    },
];

/// A size of the user's own: the least and the most of a side, and the step. The longer side
/// is at most three times the shorter one. (Leonardo takes sides from 16; under 256 a picture
/// is of no use here.)
pub const OWN_SIZE: (u32, u32, u32) = (256, 3840, 16);

impl Model {
    /// Whether the model takes only the sizes listed for it.
    pub fn fixed_sizes(&self) -> bool {
        !self.ratios.is_empty()
    }
}

/// A reference picture of a request, held in memory. It goes to Leonardo inside the request
/// the user sends, and nowhere else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    /// The file name, for the form.
    pub name: String,
    /// The file's bytes in base64.
    pub data: String,
}

/// What the user picked for one Leonardo request.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Options {
    /// An index into [`MODELS`].
    pub model: usize,
    /// An index into the model's `sizes`.
    pub size: usize,
    /// An index into [`COUNTS`].
    pub count: usize,
    /// An index into the model's `levels`; `None` leaves the model's default.
    pub level: Option<usize>,
    /// An index into [`COMPLEXITY`]; `None` leaves the model's default.
    pub complexity: Option<usize>,
    /// An index into [`STYLES`]; `None` leaves the model's default.
    pub style: Option<usize>,
    /// Lets Leonardo rewrite the prompt before it draws. Off sends the prompt as written.
    pub enhance: bool,
    /// A width and height of the user's own, in place of `size`.
    pub custom: Option<(u32, u32)>,
    /// A picture with a transparent background.
    pub transparency: bool,
    pub refs: Vec<Reference>,
}

impl Options {
    pub fn model(&self) -> &'static Model {
        &MODELS[self.model.min(MODELS.len() - 1)]
    }

    /// Picks another model and keeps the size when the new model lists it; a size it does not
    /// list becomes its first one, or a size of the user's own where the model takes any.
    pub fn set_model(&mut self, model: usize) {
        let (w, h) = self.dimensions();
        self.model = model.min(MODELS.len() - 1);
        let model = self.model();
        match model.sizes.iter().position(|size| *size == (w, h)) {
            Some(size) => (self.size, self.custom) = (size, None),
            None if model.fixed_sizes() => (self.size, self.custom) = (0, None),
            None => (self.size, self.custom) = (0, self.custom.map(|_| (w, h))),
        }
        self.fit();
    }

    /// Drops every pick the model does not take, so a request never carries one.
    pub fn fit(&mut self) {
        let model = self.model();
        self.model = self.model.min(MODELS.len() - 1);
        self.size = self.size.min(model.sizes.len() - 1);
        self.count = self.count.min(COUNTS.len() - 1);
        self.level = self.level.filter(|i| *i < model.levels.len());
        self.complexity = self.complexity.filter(|i| *i < COMPLEXITY.len());
        self.style = self.style.filter(|i| model.styles.contains(i));
        // A size of the user's own is brought inside what the model takes: the sides first,
        // then the shorter one up to a third of the longer.
        self.custom = self.custom.filter(|_| !model.fixed_sizes()).map(|(w, h)| {
            let (min, max, step) = OWN_SIZE;
            let snap = |v: u32| v.clamp(min, max) / step * step;
            let (w, h) = (snap(w), snap(h));
            let least = w.max(h).div_ceil(3).next_multiple_of(step);
            (w.max(least), h.max(least))
        });
        self.refs.truncate(MAX_REFS);
    }

    /// The width and height that go into the request.
    pub fn dimensions(&self) -> (u32, u32) {
        let sizes = self.model().sizes;
        self.custom.unwrap_or(sizes[self.size.min(sizes.len() - 1)])
    }

    /// The settings in a line, for the dialog.
    pub fn summary(&self) -> String {
        let model = self.model();
        let (w, h) = self.dimensions();
        let mut parts = vec![format!("{w}x{h}"), format!("{} picture(s)", COUNTS[self.count.min(COUNTS.len() - 1)])];
        if let Some(level) = self.level.and_then(|i| model.levels.get(i)) {
            parts.push(format!("quality {}", level.to_lowercase()));
        }
        if let Some(complexity) = self.complexity.and_then(|i| COMPLEXITY.get(i)) {
            parts.push(format!("complexity {}", complexity.to_lowercase()));
        }
        if let Some((name, _)) = self.style.and_then(|i| STYLES.get(i)) {
            parts.push(format!("style {name}"));
        }
        if self.transparency {
            parts.push("transparent background".to_string());
        }
        parts.extend(self.refs.iter().map(|r| format!("reference {}", r.name)));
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
    let (width, height) = options.dimensions();
    let mut parameters = json!({ "prompt": prompt, "width": width, "height": height, "quantity": COUNTS[options.count], "prompt_enhance": if options.enhance { "ON" } else { "OFF" } });
    if let Some(level) = options.level {
        parameters["quality"] = json!(model.levels[level]);
    }
    if let Some(complexity) = options.complexity {
        parameters["complexity"] = json!(COMPLEXITY[complexity]);
    }
    if let Some(style) = options.style {
        parameters["style_ids"] = json!([STYLES[style].1]);
    }
    if options.transparency {
        parameters["transparency"] = json!(true);
        if model.png_for_transparency {
            parameters["output_format"] = json!("png");
        }
    }
    // Reference pictures go inside the request as base64, in the order added.
    if !options.refs.is_empty() {
        let refs: Vec<Value> = options.refs.iter().enumerate().map(|(order, r)| json!({ "image": { "type": "BASE64", "data": r.data }, "order": order })).collect();
        parameters["guidances"] = json!({ "image_reference": refs });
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
    let said = crate::generate::said(body);
    if said.is_empty() { format!("Leonardo answered {status}.") } else { format!("Leonardo answered {status}: {said}") }
}

/// The id of the generation a create reply started.
pub fn created(status: u16, body: &[u8]) -> Result<String, String> {
    if !(200..300).contains(&status) {
        return Err(failure(status, body));
    }
    let value: Value = serde_json::from_slice(body).map_err(|_| "Leonardo sent a reply that is not JSON.".to_string())?;
    // The documented reply has the id at the top; older and wrapped shapes are read too.
    let id = [&value, &value["generate"], &value["sdGenerationJob"], &value["data"], &value["data"]["generate"], &value["generation"]].into_iter()
        .find_map(|v| v["generationId"].as_str().or_else(|| v["generation_id"].as_str()))
        .unwrap_or_default();
    // The id becomes part of an address, so it must look like one.
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        // An error can come with status 200: say what Leonardo said instead of an id.
        return Err(format!("Leonardo started no generation. It answered {status}: {}", crate::generate::said(body)));
    }
    Ok(id.to_string())
}

/// The API credits a "generation created" reply says the request cost (`apiCreditCost`, which
/// Leonardo fills in for production API keys).
pub fn credits(body: &[u8]) -> Option<f64> {
    let value: Value = serde_json::from_slice(body).ok()?;
    [&value, &value["generate"], &value["sdGenerationJob"], &value["data"]].into_iter().find_map(|v| v["apiCreditCost"].as_f64())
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
        "FAILED" => {
            let why = [&generation["failure_reason"], &generation["failureReason"], &generation["error"], &generation["message"]].into_iter().find_map(|v| v.as_str()).unwrap_or_default();
            Err(if why.is_empty() { "Leonardo could not make this picture and gave no reason (its content filter, or the settings picked for this model).".to_string() } else { format!("Leonardo could not make this picture: {why}") })
        }
        _ => Ok(Progress::Pending),
    }
}

/// Starts a generation, waits for it and downloads its pictures. Blocks for up to five minutes;
/// call it off the UI thread.
pub fn run(options: &Options, prompt: &str, keys: &Credentials) -> Result<Vec<Vec<u8>>, String> {
    let key = crate::generate::key(keys, SERVICE, "Leonardo")?;
    let (status, body) = crate::generate::post("Leonardo", &create(options, prompt, &key), MAX_JSON_BYTES)?;
    let id = created(status, &body)?;
    // Leonardo takes the credits when it takes the request, whatever happens to the pictures.
    crate::spend::record(crate::spend::Entry::now("Leonardo", "image", COUNTS[options.count.min(COUNTS.len() - 1)], credits(&body), "credits"));
    let started = std::time::Instant::now();
    let mut checks = 0;
    crate::generate::note("Step 1 of 3: Leonardo took the request.");
    let urls = loop {
        std::thread::sleep(POLL_EVERY);
        checks += 1;
        // Leonardo reports a state, not a percentage, so the checks are counted instead.
        crate::generate::note(format!("Step 2 of 3: Leonardo is drawing (asked {checks} time(s), every {} seconds).", POLL_EVERY.as_secs()));
        let (status, body) = crate::generate::get("Leonardo", &result_url(&id), &headers(&key), MAX_JSON_BYTES)?;
        match progress(status, &body)? {
            Progress::Done(urls) => break urls,
            Progress::Pending if started.elapsed() > POLL_FOR => return Err("Leonardo has not finished after five minutes. The pictures may still appear in your Leonardo library.".to_string()),
            Progress::Pending => {}
        }
    };
    let mut pictures = Vec::new();
    // The picture addresses are public links; the key is not sent with them.
    let total = urls.len().min(COUNTS[COUNTS.len() - 1] as usize);
    for (i, url) in urls.iter().take(total).enumerate() {
        crate::generate::note(format!("Step 3 of 3: downloading picture {} of {total}.", i + 1));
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

    const FLARE: usize = 1;

    #[test]
    fn a_request_carries_the_prompt_and_only_the_settings_the_model_takes() {
        let plain = create(&Options::default(), "A lamp in fog", "leo-test");
        assert_eq!(plain.url, "https://cloud.leonardo.ai/api/rest/v2/generations");
        assert_eq!(plain.headers[0], ("Authorization", "Bearer leo-test".to_string()));
        assert_eq!(serde_json::from_str::<Value>(&plain.body).unwrap(), json!({
            "model": "google/gemini-nano-banana-3", "public": false,
            "parameters": { "prompt": "A lamp in fog", "width": 1024, "height": 1024, "quantity": 1, "prompt_enhance": "OFF" },
        }));

        let game = STYLES.iter().position(|(name, _)| *name == "Game Concept");
        let picture = |name: &str| Reference { name: name.to_string(), data: "QUJD".to_string() };
        let full = Options { model: FLARE, size: 1, count: 3, level: Some(3), complexity: Some(0), style: game, enhance: true, transparency: true, refs: vec![picture("a.png"), picture("b.png")], ..Default::default() };
        let guidances = json!({ "image_reference": [{ "image": { "type": "BASE64", "data": "QUJD" }, "order": 0 }, { "image": { "type": "BASE64", "data": "QUJD" }, "order": 1 }] });
        assert_eq!(serde_json::from_str::<Value>(&create(&full, "Gate", "k").body).unwrap(), json!({
            "model": "openai/gpt-image-2.6-flare", "public": false,
            "parameters": { "prompt": "Gate", "width": 1376, "height": 768, "quantity": 4, "quality": "XHIGH", "complexity": "LOW",
                "style_ids": ["09d2b5b5-d7c5-4c02-905d-9f84051640f4"], "transparency": true, "prompt_enhance": "ON", "guidances": guidances },
        }));
        assert_eq!(full.summary(), "1376x768, 4 picture(s), quality xhigh, complexity low, style Game Concept, transparent background, reference a.png, reference b.png");
        // The same picks on Nano Banana 3: it has no quality, and needs PNG for transparency.
        assert_eq!(serde_json::from_str::<Value>(&create(&Options { model: 0, ..full }, "Gate", "k").body).unwrap(), json!({
            "model": "google/gemini-nano-banana-3", "public": false,
            "parameters": { "prompt": "Gate", "width": 2048, "height": 2048, "quantity": 4, "complexity": "LOW",
                "style_ids": ["09d2b5b5-d7c5-4c02-905d-9f84051640f4"], "transparency": true, "output_format": "png", "prompt_enhance": "ON", "guidances": guidances },
        }));
    }

    #[test]
    fn the_table_is_consistent() {
        for model in &MODELS {
            assert!(model.styles.iter().all(|i| *i < STYLES.len()), "{}", model.id);
            assert_eq!(model_index(model.id).map(|i| MODELS[i].label), Some(model.label));
            assert_eq!(model.sizes[0], (1024, 1024));
            if model.fixed_sizes() {
                assert_eq!(model.sizes.len(), model.ratios.len() * SCALES.len());
                // Each pair has the shape its ratio says (the guide rounds some sides).
                for (i, (w, h)) in model.sizes.iter().enumerate() {
                    let (a, b) = model.ratios[i / 3].split_once(':').unwrap();
                    let ratio = a.parse::<f64>().unwrap() / b.parse::<f64>().unwrap();
                    assert!((*w as f64 / *h as f64 / ratio - 1.0).abs() < 0.02, "{w}x{h} is not {}", model.ratios[i / 3]);
                }
            } else {
                assert!(model.sizes.iter().all(|(w, h)| w % OWN_SIZE.2 == 0 && h % OWN_SIZE.2 == 0));
            }
        }
        for (i, (name, id)) in STYLES.iter().enumerate() {
            assert!(STYLES[..i].iter().all(|(n, d)| n != name && d != id), "{name}");
        }
    }

    #[test]
    fn replies_are_read_and_failures_keep_leonardos_words() {
        assert_eq!(created(200, br#"{"generationId":"7f9d5b0e-1a2b-4c3d-9e8f-000000000001","apiCreditCost":24}"#).unwrap(), "7f9d5b0e-1a2b-4c3d-9e8f-000000000001");
        assert_eq!(created(200, br#"{"sdGenerationJob":{"generationId":"abc-1"}}"#).unwrap(), "abc-1");
        assert_eq!(created(200, br#"{"generationId":"../users/me"}"#).unwrap_err(), r#"Leonardo started no generation. It answered 200: {"generationId":"../users/me"}"#);
        assert_eq!(created(200, br#"{"data":{"generate":{"generationId":"abc-2"}}}"#).unwrap(), "abc-2");
        // Whatever shape a refusal has, its words reach the user.
        assert_eq!(created(200, br#"{"errors":[{"message":"Not enough api tokens","extensions":{"path":"$","code":"unexpected"}}]}"#).unwrap_err(), "Leonardo started no generation. It answered 200: Not enough api tokens (unexpected)");
        assert_eq!(created(400, br#"{"error":"invalid dimensions","path":"$","code":"unexpected"}"#).unwrap_err(), "Leonardo answered 400: invalid dimensions (unexpected)");
        assert_eq!(created(200, br#"{"status":"queued"}"#).unwrap_err(), r#"Leonardo started no generation. It answered 200: {"status":"queued"}"#);
        assert!(progress(200, br#"{"generations_by_pk":{"status":"FAILED","failure_reason":"moderation"}}"#).unwrap_err().ends_with(": moderation"));
        assert_eq!(created(401, br#"{"error":"Invalid API key"}"#).unwrap_err(), "Leonardo answered 401: Invalid API key");
        assert_eq!(created(200, br#"{"error":"Not enough credits","code":"unexpected"}"#).unwrap_err(), "Leonardo started no generation. It answered 200: Not enough credits (unexpected)");
        assert_eq!(created(500, b"oops").unwrap_err(), "Leonardo answered 500: oops");

        assert_eq!(progress(200, br#"{"generations_by_pk":{"generated_images":[],"status":"PENDING"}}"#).unwrap(), Progress::Pending);
        assert_eq!(progress(200, br#"{"generations_by_pk":null}"#).unwrap(), Progress::Pending);
        let done = br#"{"generations_by_pk":{"status":"COMPLETE","generated_images":[{"url":"https://cdn.leonardo.ai/a.jpg","id":"1"},{"url":"http://plain.example/b.jpg"},{"id":"3"}]}}"#;
        assert_eq!(progress(200, done).unwrap(), Progress::Done(vec!["https://cdn.leonardo.ai/a.jpg".to_string()]));
        assert!(progress(200, br#"{"generations_by_pk":{"status":"COMPLETE","generated_images":[]}}"#).unwrap_err().contains("no picture"));
        assert_eq!(progress(200, br#"{"generations_by_pk":{"status":"FAILED"}}"#).unwrap_err(), "Leonardo could not make this picture and gave no reason (its content filter, or the settings picked for this model).");
        assert_eq!(result_url("abc-1"), "https://cloud.leonardo.ai/api/rest/v1/generations/abc-1");
        assert!(run(&Options::default(), "x", &Credentials::memory()).unwrap_err().starts_with("No API key for Leonardo"));
    }

    #[test]
    fn sizes_and_picks_are_brought_inside_what_the_model_takes() {
        let mut options = Options { model: FLARE, custom: Some((4000, 301)), level: Some(4), style: Some(2), ..Options::default() };
        options.fit();
        assert_eq!(options.dimensions(), (3840, 1280), "inside the limits, and at most 3:1");
        // Nano Banana 3 takes only its own sizes, has no quality and no Cinematic style.
        options.set_model(0);
        assert_eq!((options.size, options.custom, options.dimensions(), options.level, options.style), (0, None, (1024, 1024), None, None));
        options.size = 99;
        options.fit();
        assert_eq!(options.dimensions(), (1408, 11264));
        options.set_model(FLARE);
        assert_eq!(options.dimensions(), (1024, 1024));
        options.model = 99;
        options.fit();
        assert_eq!(options.model, MODELS.len() - 1);
    }
}
