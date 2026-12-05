//! Concept art from the Leonardo.Ai API: one request starts a generation, the result is asked
//! for until it is ready, and the pictures are then downloaded. The models, their settings and
//! the style names come from Leonardo's published API definition (read 2026-12-04, checked
//! again 2026-12-05).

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
pub const COUNTS: [u32; 6] = [1, 2, 3, 4, 6, 8];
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

/// Preset styles by name and id. A model takes only some of them. The API definition lists
/// more ids than Leonardo's documentation names; those are offered as `Style <start of id>`
/// until their names are known.
pub const STYLES: [(&str, &str); 65] = [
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
    ("Style 726585f5", "726585f5-d231-4a3a-bee9-9a5e5d3df779"),
    ("Style 5d256598", "5d256598-5671-424c-8152-27943f1000f1"),
    ("Style 6e13a467", "6e13a467-7dde-415a-8020-0ce2b27bc4e8"),
    ("Style fed4e15f", "fed4e15f-84b3-4f6e-9b20-9d3a3798eab8"),
    ("Style 5e931eed", "5e931eed-1ab9-48a0-aad0-ea5c7d13d472"),
    ("Style e4d8224a", "e4d8224a-d804-4b00-b383-b1f3213b9faf"),
    ("Style d574325d", "d574325d-1278-43fc-9159-e8ff2154e9f7"),
    ("Style b220bdb6", "b220bdb6-1378-43fc-9159-e8ff2154e9f7"),
    ("Style 32b653d2", "32b653d2-8819-4363-bc82-a6466dfcb825"),
    ("Style 5f611024", "5f611024-668e-41cc-b538-4569a7985cad"),
    ("Style df2def02", "df2def02-1104-46c8-a857-39292fcd9091"),
    ("Style aab2fcb9", "aab2fcb9-3600-4039-9c25-a2a26515df5f"),
    ("Style 1824f984", "1824f984-dc0b-4f72-aa32-0442091d488c"),
    ("Style 16818741", "16818741-bdbb-474f-a7a8-1e33d706658e"),
    ("Style bf0b8b5f", "bf0b8b5f-735f-4141-a365-8d8aa78fd147"),
    ("Style ca934804", "ca934804-ef39-4e1b-af37-608021452444"),
    ("Style e89ca6f0", "e89ca6f0-7653-4db6-8a24-ded9d1267d84"),
    ("Style 785d778b", "785d778b-cdd3-4cf5-8ec1-d6e995254077"),
    ("Style ee13fe69", "ee13fe69-c387-4728-b274-de390a067200"),
    ("Style d4fb14b9", "d4fb14b9-972b-4215-b461-616a51b6eeb8"),
    ("Style c9b08088", "c9b08088-f497-4e30-b258-6d535d928cc5"),
    ("Style 0717967c", "0717967c-1a32-4c67-bc56-b020e97b1b81"),
    ("Style 39a14739", "39a14739-5d21-420b-a4ef-e8a80978185a"),
    ("Style 3e645868", "3e645868-7d35-4b8c-974c-10bd8c2de972"),
];

/// The models offered, the first one being the default.
pub const MODELS: [Model; 36] = [
    Model { id: "phoenix-v1.0", label: "Phoenix 1.0", level: "mode", levels: &["FAST", "QUALITY", "ULTRA"], contrast: true, negative: true, enhance: true, styles: &[0, 3, 4, 6, 7, 8, 9, 15, 16, 18, 20, 21, 23, 25, 26, 30, 31, 32, 33, 35, 36, 37, 39] },
    Model { id: "lucid-origin", label: "Lucid Origin", level: "mode", levels: &["FAST", "ULTRA"], contrast: false, negative: false, enhance: true, styles: &[4, 7, 8, 9, 25, 26, 37, 39] },
    Model { id: "lucid-realism", label: "Lucid Realism", level: "mode", levels: &["FAST", "ULTRA"], contrast: false, negative: false, enhance: true, styles: &[3, 4, 5, 7, 8, 9, 10, 11, 17, 19, 20, 21, 22, 23, 24, 25, 26, 34, 37, 38, 39] },
    Model { id: "concept-art", label: "Concept Art", level: "mode", levels: &["FAST", "QUALITY"], contrast: true, negative: true, enhance: true, styles: &[6, 12, 41, 42, 43, 44, 45, 46] },
    Model { id: "illustrative-albedo", label: "Illustrative Albedo", level: "mode", levels: &["FAST", "QUALITY"], contrast: true, negative: true, enhance: true, styles: &[0, 2, 8, 11, 18, 21, 23, 25, 26, 33, 35, 36, 43, 44, 45, 46] },
    Model { id: "kino-xl", label: "Cinematic Kino", level: "mode", levels: &["FAST", "QUALITY"], contrast: true, negative: true, enhance: true, styles: &[3, 4, 5, 7, 8, 9, 10, 17, 20, 21, 22, 23, 24, 25, 26, 34, 37, 38, 39, 47, 48] },
    Model { id: "anime-xl", label: "Anime", level: "mode", levels: &["FAST", "QUALITY"], contrast: true, negative: true, enhance: true, styles: &[2, 41, 42, 49, 50, 51, 52, 53, 54, 55, 56, 57] },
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
    Model { id: "phoenix-v0.9", label: "Phoenix 0.9", level: "mode", levels: &["FAST", "QUALITY", "ULTRA"], contrast: true, negative: true, enhance: true, styles: &[0, 3, 4, 6, 7, 8, 9, 15, 16, 18, 20, 21, 23, 25, 26, 30, 31, 32, 33, 35, 36, 37, 39] },
    Model { id: "graphic-design", label: "Graphic Design", level: "mode", levels: &["FAST", "QUALITY"], contrast: true, negative: true, enhance: true, styles: &[13, 14, 15, 16, 25, 58, 59] },
    Model { id: "lifelike-vision", label: "Lifelike Vision", level: "mode", levels: &["FAST", "QUALITY"], contrast: true, negative: true, enhance: true, styles: &[0, 3, 4, 5, 7, 8, 9, 10, 17, 18, 20, 21, 22, 23, 25, 26, 33, 34, 39, 48] },
    Model { id: "portrait-perfect", label: "Portrait Perfect", level: "mode", levels: &["FAST", "QUALITY"], contrast: true, negative: true, enhance: true, styles: &[25, 28, 29, 60, 61, 62, 63, 64] },
    Model { id: "stock-photography", label: "Stock Photography", level: "mode", levels: &["FAST", "QUALITY"], contrast: true, negative: true, enhance: true, styles: &[25, 37] },
    Model { id: "flux-kontext-pro", label: "FLUX.1 Kontext", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[0, 1, 7, 8, 9, 12, 13, 14, 18, 25, 26, 28, 29, 30, 31, 32, 33, 37, 40] },
    Model { id: "flux-kontext-max", label: "FLUX.1 Kontext Max", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[0, 1, 7, 8, 9, 12, 13, 14, 18, 25, 26, 28, 29, 30, 31, 32, 33, 37, 40] },
    Model { id: "krea/krea-2", label: "Krea 2", level: "quality", levels: &["MEDIUM", "HIGH"], contrast: false, negative: false, enhance: true, styles: &[] },
    Model { id: "krea-2-turbo", label: "Krea 2 Turbo", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[] },
    Model { id: "seedream-4.0", label: "Seedream 4.0", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[4, 7, 8, 9, 25, 26, 37, 39] },
    Model { id: "openai/gpt-image-2.6-sunburst", label: "GPT Image 2.6 Sunburst", level: "quality", levels: &["LOW", "MEDIUM", "HIGH", "XHIGH", "MAX"], contrast: false, negative: false, enhance: true, styles: &[0, 1, 4, 7, 8, 9, 12, 13, 14, 18, 25, 26, 28, 29, 30, 31, 32, 33, 37, 39, 40] },
    Model { id: "microsoft/mai-image-2.7", label: "MAI Image 2.7", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[] },
    Model { id: "minimax/h3-image", label: "MiniMax H3 Image", level: "quality", levels: &["STANDARD", "ACCELERATED"], contrast: false, negative: false, enhance: false, styles: &[] },
    Model { id: "gemini-2.5-flash-image", label: "Nano Banana", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[0, 1, 4, 7, 8, 9, 12, 13, 14, 18, 25, 26, 28, 29, 30, 31, 32, 33, 37, 39, 40] },
    Model { id: "nano-banana-2-lite", label: "Nano Banana 2 Lite", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[0, 1, 4, 7, 8, 9, 12, 13, 14, 18, 25, 26, 28, 29, 30, 31, 32, 33, 37, 39, 40] },
    Model { id: "nano-banana-2", label: "Nano Banana 2", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[0, 1, 7, 8, 9, 12, 13, 14, 18, 25, 26, 28, 29, 30, 31, 32, 33, 37, 40] },
    Model { id: "google/nano-banana-2.1", label: "Nano Banana 2.1", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[0, 1, 7, 8, 9, 12, 13, 14, 18, 25, 26, 28, 29, 30, 31, 32, 33, 37, 40] },
    Model { id: "gemini-image-2", label: "Nano Banana Pro", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[0, 1, 7, 8, 9, 12, 13, 14, 18, 25, 26, 28, 29, 30, 31, 32, 33, 37, 40] },
    Model { id: "bfl/flux-3-image", label: "FLUX 3", level: "", levels: &[], contrast: false, negative: false, enhance: true, styles: &[] },
];

/// The kinds of reference picture a request can carry: the `guidances` key, the name on
/// screen and what the picture is used for.
pub const REF_KINDS: [(&str, &str, &str); 9] = [
    ("style", "Style", "the look of the picture: palette, brushwork, mood"),
    ("content", "Content", "the shapes and layout of the picture"),
    ("character", "Character", "the same character again"),
    ("image_to_image", "Image to image", "a new take on the whole picture"),
    ("depth", "Depth", "the depth of the scene"),
    ("edge", "Edge", "the outlines in the picture"),
    ("pose", "Pose", "the pose of the figures"),
    ("text_image", "Text image", "lettering to keep"),
    ("image_reference", "Reference", "a picture the model goes by; say in the prompt what to take from it"),
];

const S0: [&str; 0] = [];
const S3: [&str; 3] = ["LOW", "MID", "HIGH"];
const S4: [&str; 4] = ["LOW", "MID", "HIGH", "ULTRA"];
const S5: [&str; 5] = ["LOW", "MID", "HIGH", "ULTRA", "MAX"];

// Models whose sides are a fixed list take only these pairs.
/// Nano Banana: the ten sizes of the model, each side one the API definition lists.
const NB1: [(u32, u32); 10] = [(1024, 1024), (1344, 768), (768, 1344), (1248, 832), (832, 1248), (1184, 864), (864, 1184), (1152, 896), (896, 1152), (1536, 672)];
/// Nano Banana 2 Lite: the 1K sizes of Leonardo's Nano Banana 2 guide.
const NB_1K: [(u32, u32); 10] = [(1024, 1024), (1376, 768), (768, 1376), (1264, 848), (848, 1264), (1200, 896), (896, 1200), (1152, 928), (928, 1152), (1584, 672)];
/// Nano Banana 2, 2.1 and Pro: the 1K, 2K and 4K sizes of Leonardo's guide (the guide for Pro
/// lists the same sides and no pairs).
const NB2: [(u32, u32); 30] = [(1024, 1024), (1376, 768), (768, 1376), (1264, 848), (848, 1264), (1200, 896), (896, 1200), (1152, 928), (928, 1152), (1584, 672), (2048, 2048), (2752, 1536), (1536, 2752), (2528, 1696), (1696, 2528), (2400, 1792), (1792, 2400), (2304, 1856), (1856, 2304), (3168, 1344), (4096, 4096), (5504, 3072), (3072, 5504), (5056, 3392), (3392, 5056), (4800, 3584), (3584, 4800), (4608, 3712), (3712, 4608), (6336, 2688)];
/// FLUX 3: Leonardo publishes the sides but no pairs. These are the pairs the sides form at one
/// area per step (about 1, 4 and 16 megapixels); each side is one the API definition lists.
const FLUX3: [(u32, u32); 39] = [(1024, 1024), (1360, 768), (768, 1360), (1248, 832), (832, 1248), (1184, 880), (880, 1184), (1152, 912), (912, 1152), (1216, 864), (864, 1216), (1456, 720), (1568, 672), (2048, 2048), (2736, 1536), (1536, 2736), (2512, 1680), (1680, 2512), (2368, 1776), (1776, 2368), (2288, 1824), (1824, 2288), (2416, 1728), (1728, 2416), (2896, 1456), (3136, 1344), (4096, 4096), (5456, 3072), (3072, 5456), (5024, 3344), (3344, 5024), (4736, 3552), (3552, 4736), (4576, 3664), (3664, 4576), (4848, 3456), (3456, 4848), (5792, 2896), (6256, 2688)];

/// One kind of reference a model takes.
#[derive(Debug)]
pub struct RefSlot {
    /// An index into [`REF_KINDS`].
    pub kind: usize,
    /// How many pictures of this kind one request takes.
    pub max: usize,
    /// The strengths to pick from; empty when the kind has none.
    pub strengths: &'static [&'static str],
}

/// What a model takes besides the settings in [`Model`], from Leonardo's API definition
/// (read 2026-12-04). Sizes are capped at 4096 here where the model would take more.
#[derive(Debug)]
pub struct Limits {
    pub min: u32,
    pub max_w: u32,
    pub max_h: u32,
    /// Width and height are multiples of this.
    pub step: u32,
    pub seed: bool,
    pub tiling: bool,
    pub transparency: bool,
    pub refs: &'static [RefSlot],
    /// The only width and height pairs the model takes; empty when any size inside the limits
    /// above goes.
    pub sizes: &'static [(u32, u32)],
}

const LIMITS: [(&str, Limits); 36] = [
    ("phoenix-v1.0", Limits { min: 256, max_w: 2048, max_h: 2048, step: 8, seed: true, tiling: true, transparency: false, refs: &[RefSlot { kind: 0, max: 4, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }, RefSlot { kind: 2, max: 1, strengths: &S3 }, RefSlot { kind: 3, max: 1, strengths: &S3 }], sizes: &[] }),
    ("lucid-origin", Limits { min: 256, max_w: 3840, max_h: 3616, step: 8, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 0, max: 1, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }], sizes: &[] }),
    ("lucid-realism", Limits { min: 256, max_w: 2496, max_h: 2496, step: 8, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 0, max: 1, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }], sizes: &[] }),
    ("concept-art", Limits { min: 256, max_w: 1584, max_h: 1536, step: 8, seed: true, tiling: true, transparency: true, refs: &[RefSlot { kind: 0, max: 4, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }, RefSlot { kind: 2, max: 1, strengths: &S3 }, RefSlot { kind: 3, max: 1, strengths: &S3 }, RefSlot { kind: 4, max: 1, strengths: &S3 }, RefSlot { kind: 5, max: 1, strengths: &S3 }, RefSlot { kind: 6, max: 1, strengths: &S3 }, RefSlot { kind: 7, max: 1, strengths: &S3 }], sizes: &[] }),
    ("illustrative-albedo", Limits { min: 256, max_w: 1584, max_h: 1536, step: 8, seed: true, tiling: true, transparency: true, refs: &[RefSlot { kind: 0, max: 4, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }, RefSlot { kind: 2, max: 1, strengths: &S3 }, RefSlot { kind: 3, max: 1, strengths: &S3 }, RefSlot { kind: 4, max: 1, strengths: &S3 }, RefSlot { kind: 5, max: 1, strengths: &S3 }, RefSlot { kind: 6, max: 1, strengths: &S3 }, RefSlot { kind: 7, max: 1, strengths: &S3 }], sizes: &[] }),
    ("kino-xl", Limits { min: 256, max_w: 1536, max_h: 1536, step: 8, seed: true, tiling: true, transparency: true, refs: &[RefSlot { kind: 0, max: 4, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }, RefSlot { kind: 2, max: 1, strengths: &S3 }, RefSlot { kind: 3, max: 1, strengths: &S3 }, RefSlot { kind: 4, max: 1, strengths: &S3 }, RefSlot { kind: 5, max: 1, strengths: &S3 }, RefSlot { kind: 6, max: 1, strengths: &S3 }, RefSlot { kind: 7, max: 1, strengths: &S3 }], sizes: &[] }),
    ("anime-xl", Limits { min: 256, max_w: 1584, max_h: 1536, step: 8, seed: true, tiling: true, transparency: true, refs: &[RefSlot { kind: 0, max: 4, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }, RefSlot { kind: 2, max: 1, strengths: &S3 }, RefSlot { kind: 3, max: 1, strengths: &S3 }, RefSlot { kind: 4, max: 1, strengths: &S3 }, RefSlot { kind: 5, max: 1, strengths: &S3 }, RefSlot { kind: 6, max: 1, strengths: &S3 }, RefSlot { kind: 7, max: 1, strengths: &S3 }], sizes: &[] }),
    ("lightning-xl", Limits { min: 256, max_w: 1584, max_h: 1536, step: 8, seed: true, tiling: true, transparency: true, refs: &[RefSlot { kind: 0, max: 4, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }, RefSlot { kind: 2, max: 1, strengths: &S3 }, RefSlot { kind: 3, max: 1, strengths: &S3 }, RefSlot { kind: 4, max: 1, strengths: &S3 }, RefSlot { kind: 5, max: 1, strengths: &S3 }, RefSlot { kind: 6, max: 1, strengths: &S3 }, RefSlot { kind: 7, max: 1, strengths: &S3 }], sizes: &[] }),
    ("flux-dev", Limits { min: 480, max_w: 2048, max_h: 2048, step: 8, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 0, max: 1, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }], sizes: &[] }),
    ("flux-schnell", Limits { min: 256, max_w: 2048, max_h: 2048, step: 8, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 0, max: 1, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }], sizes: &[] }),
    ("flux-pro-2.0", Limits { min: 256, max_w: 4096, max_h: 4096, step: 8, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 8, max: 4, strengths: &S0 }], sizes: &[] }),
    ("ideogram-v3.0", Limits { min: 256, max_w: 2048, max_h: 2048, step: 8, seed: true, tiling: false, transparency: false, refs: &[], sizes: &[] }),
    ("ideogram/ideogram-4.6", Limits { min: 256, max_w: 4096, max_h: 4096, step: 32, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 8, max: 5, strengths: &S0 }], sizes: &[] }),
    ("seedream-4.5", Limits { min: 256, max_w: 4096, max_h: 4096, step: 8, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 8, max: 6, strengths: &S0 }], sizes: &[] }),
    ("bytedance/seedream-5.5", Limits { min: 256, max_w: 4096, max_h: 4096, step: 16, seed: false, tiling: false, transparency: true, refs: &[RefSlot { kind: 8, max: 10, strengths: &S0 }], sizes: &[] }),
    ("krea/krea-3", Limits { min: 256, max_w: 3200, max_h: 3200, step: 16, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 8, max: 8, strengths: &S0 }], sizes: &[] }),
    ("openai/gpt-image-2.6-flare", Limits { min: 256, max_w: 3840, max_h: 3840, step: 16, seed: false, tiling: false, transparency: true, refs: &[RefSlot { kind: 8, max: 16, strengths: &S0 }], sizes: &[] }),
    ("phoenix-v0.9", Limits { min: 256, max_w: 2048, max_h: 2048, step: 8, seed: true, tiling: true, transparency: false, refs: &[RefSlot { kind: 0, max: 4, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }, RefSlot { kind: 2, max: 1, strengths: &S3 }, RefSlot { kind: 3, max: 1, strengths: &S3 }], sizes: &[] }),
    ("graphic-design", Limits { min: 256, max_w: 1584, max_h: 1536, step: 8, seed: true, tiling: true, transparency: true, refs: &[RefSlot { kind: 0, max: 4, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }, RefSlot { kind: 2, max: 1, strengths: &S3 }, RefSlot { kind: 3, max: 1, strengths: &S3 }, RefSlot { kind: 4, max: 1, strengths: &S3 }, RefSlot { kind: 5, max: 1, strengths: &S3 }, RefSlot { kind: 6, max: 1, strengths: &S3 }, RefSlot { kind: 7, max: 1, strengths: &S3 }], sizes: &[] }),
    ("lifelike-vision", Limits { min: 256, max_w: 1584, max_h: 1536, step: 8, seed: true, tiling: true, transparency: true, refs: &[RefSlot { kind: 0, max: 4, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }, RefSlot { kind: 2, max: 1, strengths: &S3 }, RefSlot { kind: 3, max: 1, strengths: &S3 }, RefSlot { kind: 4, max: 1, strengths: &S3 }, RefSlot { kind: 5, max: 1, strengths: &S3 }, RefSlot { kind: 6, max: 1, strengths: &S3 }, RefSlot { kind: 7, max: 1, strengths: &S3 }], sizes: &[] }),
    ("portrait-perfect", Limits { min: 256, max_w: 1536, max_h: 1536, step: 8, seed: true, tiling: true, transparency: true, refs: &[RefSlot { kind: 0, max: 4, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }, RefSlot { kind: 2, max: 1, strengths: &S3 }, RefSlot { kind: 3, max: 1, strengths: &S3 }, RefSlot { kind: 4, max: 1, strengths: &S3 }, RefSlot { kind: 5, max: 1, strengths: &S3 }, RefSlot { kind: 6, max: 1, strengths: &S3 }, RefSlot { kind: 7, max: 1, strengths: &S3 }], sizes: &[] }),
    ("stock-photography", Limits { min: 256, max_w: 1536, max_h: 1536, step: 8, seed: true, tiling: true, transparency: true, refs: &[RefSlot { kind: 0, max: 4, strengths: &S5 }, RefSlot { kind: 1, max: 1, strengths: &S4 }, RefSlot { kind: 2, max: 1, strengths: &S3 }, RefSlot { kind: 3, max: 1, strengths: &S3 }, RefSlot { kind: 4, max: 1, strengths: &S3 }, RefSlot { kind: 5, max: 1, strengths: &S3 }, RefSlot { kind: 6, max: 1, strengths: &S3 }, RefSlot { kind: 7, max: 1, strengths: &S3 }], sizes: &[] }),
    ("flux-kontext-pro", Limits { min: 256, max_w: 2048, max_h: 2048, step: 8, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 8, max: 4, strengths: &S0 }], sizes: &[] }),
    ("flux-kontext-max", Limits { min: 256, max_w: 2048, max_h: 2048, step: 8, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 8, max: 4, strengths: &S0 }], sizes: &[] }),
    ("krea/krea-2", Limits { min: 256, max_w: 4096, max_h: 4096, step: 8, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 0, max: 10, strengths: &S5 }], sizes: &[] }),
    ("krea-2-turbo", Limits { min: 256, max_w: 4096, max_h: 4096, step: 8, seed: false, tiling: false, transparency: false, refs: &[], sizes: &[] }),
    ("seedream-4.0", Limits { min: 256, max_w: 4096, max_h: 4096, step: 8, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 8, max: 6, strengths: &S0 }], sizes: &[] }),
    ("openai/gpt-image-2.6-sunburst", Limits { min: 256, max_w: 3840, max_h: 3840, step: 16, seed: false, tiling: false, transparency: true, refs: &[RefSlot { kind: 8, max: 16, strengths: &S0 }], sizes: &[] }),
    ("microsoft/mai-image-2.7", Limits { min: 768, max_w: 4096, max_h: 4096, step: 16, seed: false, tiling: false, transparency: true, refs: &[RefSlot { kind: 8, max: 5, strengths: &S0 }], sizes: &[] }),
    ("minimax/h3-image", Limits { min: 480, max_w: 4096, max_h: 4096, step: 16, seed: false, tiling: false, transparency: false, refs: &[RefSlot { kind: 8, max: 16, strengths: &S0 }], sizes: &[] }),
    ("gemini-2.5-flash-image", Limits { min: 672, max_w: 6336, max_h: 6336, step: 16, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 8, max: 6, strengths: &S0 }], sizes: &NB1 }),
    ("nano-banana-2-lite", Limits { min: 672, max_w: 6336, max_h: 6336, step: 16, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 8, max: 6, strengths: &S0 }], sizes: &NB_1K }),
    ("nano-banana-2", Limits { min: 672, max_w: 6336, max_h: 6336, step: 16, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 8, max: 6, strengths: &S0 }], sizes: &NB2 }),
    ("google/nano-banana-2.1", Limits { min: 672, max_w: 6336, max_h: 6336, step: 16, seed: false, tiling: false, transparency: false, refs: &[RefSlot { kind: 8, max: 14, strengths: &S0 }], sizes: &NB2 }),
    ("gemini-image-2", Limits { min: 672, max_w: 6336, max_h: 6336, step: 16, seed: true, tiling: false, transparency: false, refs: &[RefSlot { kind: 8, max: 14, strengths: &S0 }], sizes: &NB2 }),
    ("bfl/flux-3-image", Limits { min: 672, max_w: 6336, max_h: 6336, step: 16, seed: false, tiling: false, transparency: false, refs: &[RefSlot { kind: 8, max: 10, strengths: &S0 }], sizes: &FLUX3 }),
];

/// The largest seed sent; every model that takes a seed takes this much.
pub const MAX_SEED: u64 = 2_147_483_637;
/// The most reference pictures one request carries here, whatever the model would take.
pub const MAX_REFS: usize = 6;

impl Model {
    pub fn limits(&self) -> &'static Limits {
        &LIMITS.iter().find(|(id, _)| *id == self.id).expect("every model has limits").1
    }

    /// The sizes offered for this model: its own pairs, or [`SIZES`].
    pub fn sizes(&self) -> &'static [(u32, u32)] {
        let own = self.limits().sizes;
        if own.is_empty() { &SIZES } else { own }
    }

    /// Whether the model takes only the sizes listed for it.
    pub fn fixed_sizes(&self) -> bool {
        !self.limits().sizes.is_empty()
    }
}

/// A reference picture of a request, held in memory. It goes to Leonardo inside the request
/// the user sends, and nowhere else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    /// An index into [`REF_KINDS`].
    pub kind: usize,
    /// An index into the slot's strengths.
    pub strength: usize,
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
    /// An index into the model's [`Model::sizes`].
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
    /// A width and height of the user's own, in place of `size`.
    pub custom: Option<(u32, u32)>,
    /// A fixed seed, so the same request gives the same picture; `None` lets Leonardo pick.
    pub seed: Option<u64>,
    /// A picture that repeats without seams.
    pub tiling: bool,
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
        match model.sizes().iter().position(|size| *size == (w, h)) {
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
        self.size = self.size.min(model.sizes().len() - 1);
        self.count = self.count.min(COUNTS.len() - 1);
        self.level = self.level.filter(|i| *i < model.levels.len());
        self.style = self.style.filter(|i| model.styles.contains(i));
        self.contrast = self.contrast.filter(|i| model.contrast && *i < CONTRASTS.len());
        if !model.negative {
            self.negative.clear();
        }
        self.enhance &= model.enhance;
        let limits = model.limits();
        // A size of the user's own is brought inside what the model takes.
        if model.fixed_sizes() {
            self.custom = None;
        }
        self.custom = self.custom.map(|(w, h)| {
            let snap = |v: u32, max: u32| (v.clamp(limits.min, max) / limits.step * limits.step).max(limits.min.div_ceil(limits.step) * limits.step);
            (snap(w, limits.max_w), snap(h, limits.max_h))
        });
        self.seed = self.seed.filter(|_| limits.seed).map(|seed| seed.min(MAX_SEED));
        self.tiling &= limits.tiling;
        self.transparency &= limits.transparency;
        // References the model does not take, or more than it takes of a kind, are dropped.
        let mut seen = [0usize; REF_KINDS.len()];
        self.refs.retain_mut(|r| {
            let Some(slot) = limits.refs.iter().find(|slot| slot.kind == r.kind) else { return false };
            seen[r.kind] += 1;
            r.strength = r.strength.min(slot.strengths.len().saturating_sub(1));
            seen[r.kind] <= slot.max
        });
        self.refs.truncate(MAX_REFS);
    }

    /// The width and height that go into the request.
    pub fn dimensions(&self) -> (u32, u32) {
        let sizes = self.model().sizes();
        self.custom.unwrap_or(sizes[self.size.min(sizes.len() - 1)])
    }

    /// The strengths a reference of `kind` can have with the picked model; `None` when the
    /// model takes no such reference.
    pub fn slot(&self, kind: usize) -> Option<&'static RefSlot> {
        self.model().limits().refs.iter().find(|slot| slot.kind == kind)
    }

    /// The settings in a line, for the dialog.
    pub fn summary(&self) -> String {
        let model = self.model();
        let (w, h) = self.dimensions();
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
        if let Some(seed) = self.seed {
            parts.push(format!("seed {seed}"));
        }
        if self.tiling {
            parts.push("tiling".to_string());
        }
        if self.transparency {
            parts.push("transparent background".to_string());
        }
        for r in &self.refs {
            let strength = self.slot(r.kind).and_then(|slot| slot.strengths.get(r.strength)).map(|s| format!(" {}", s.to_lowercase())).unwrap_or_default();
            parts.push(format!("{} reference {}{strength}", REF_KINDS[r.kind].1.to_lowercase(), r.name));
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
    let (width, height) = options.dimensions();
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
    if let Some(seed) = options.seed {
        parameters["seed"] = json!(seed);
    }
    if options.tiling {
        parameters["tiling"] = json!(true);
    }
    if options.transparency {
        parameters["transparency"] = json!(true);
    }
    // Reference pictures go inside the request as base64, grouped by kind, in the order added.
    let mut guidances = serde_json::Map::new();
    for (order, r) in options.refs.iter().enumerate() {
        let Some(slot) = options.slot(r.kind) else { continue };
        let mut entry = json!({ "image": { "type": "BASE64", "data": r.data } });
        if let Some(strength) = slot.strengths.get(r.strength) {
            entry["strength"] = json!(strength);
        }
        if REF_KINDS[r.kind].0 != "image_to_image" {
            entry["order"] = json!(order);
        }
        guidances.entry(REF_KINDS[r.kind].0).or_insert_with(|| json!([])).as_array_mut().expect("a list").push(entry);
    }
    if !guidances.is_empty() {
        parameters["guidances"] = Value::Object(guidances);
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
        let full = Options { model: concept, size: 1, count: 3, level: Some(1), style: Some(game), contrast: Some(2), negative: " text, logo ".to_string(), enhance: true, ..Default::default() };
        assert_eq!(serde_json::from_str::<Value>(&create(&full, "Gate", "k").body).unwrap(), json!({
            "model": "concept-art", "public": false,
            "parameters": { "prompt": "Gate", "width": 1344, "height": 768, "quantity": 4, "mode": "QUALITY",
                "style_ids": ["09d2b5b5-d7c5-4c02-905d-9f84051640f4"], "contrast": "HIGH", "negative_prompt": "text, logo", "prompt_enhance": "ON" },
        }));
        assert_eq!(full.summary(), "1344x768, 4 picture(s), mode quality, style Game Concept, contrast high");

        // What only some models take: a seed, tiling, a transparent background, a size of
        // the user's own and reference pictures by kind.
        let kind = |id: &str| REF_KINDS.iter().position(|(k, ..)| *k == id).unwrap();
        let picture = |k: &str, strength: usize, name: &str| Reference { kind: kind(k), strength, name: name.to_string(), data: "QUJD".to_string() };
        let rich = Options {
            model: concept, custom: Some((1700, 1001)), seed: Some(7), tiling: true, transparency: true,
            refs: vec![picture("style", 4, "a.png"), picture("character", 9, "b.png"), picture("character", 0, "c.png"), picture("image_reference", 0, "d.png")],
            ..Default::default()
        };
        let body: Value = serde_json::from_str(&create(&rich, "Gate", "k").body).unwrap();
        let sent = &body["parameters"];
        assert_eq!((sent["width"].as_u64(), sent["height"].as_u64(), sent["seed"].as_u64(), &sent["tiling"], &sent["transparency"]), (Some(1584), Some(1000), Some(7), &json!(true), &json!(true)));
        assert_eq!(sent["guidances"], json!({
            "style": [{ "image": { "type": "BASE64", "data": "QUJD" }, "strength": "MAX", "order": 0 }],
            "character": [{ "image": { "type": "BASE64", "data": "QUJD" }, "strength": "HIGH", "order": 1 }],
        }), "one character reference, its strength inside the list, and no kind the model does not take");
        let mut fitted = rich.clone();
        fitted.fit();
        assert_eq!(fitted.summary(), "1584x1000, 1 picture(s), seed 7, tiling, transparent background, style reference a.png max, character reference b.png high");
        // The same on a model that takes plain references only, and no seed.
        let flare = model_index("openai/gpt-image-2.6-flare").unwrap();
        let body: Value = serde_json::from_str(&create(&Options { model: flare, ..rich.clone() }, "Gate", "k").body).unwrap();
        let sent = &body["parameters"];
        assert!(sent.get("seed").is_none() && sent.get("tiling").is_none() && sent["transparency"] == json!(true));
        assert_eq!(sent["guidances"], json!({ "image_reference": [{ "image": { "type": "BASE64", "data": "QUJD" }, "order": 0 }] }));
        // Every model has its limits, and the sizes on offer fit each of them.
        for model in &MODELS {
            let limits = model.limits();
            for (w, h) in SIZES {
                assert!(w <= limits.max_w && h <= limits.max_h && w >= limits.min && w % limits.step == 0 && h % limits.step == 0, "{} {w}x{h}", model.id);
            }
        }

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
            // Every listed size is one the model takes.
            let limits = model.limits();
            assert!(model.sizes().iter().all(|(w, h)| *w >= limits.min && *h >= limits.min && *w <= limits.max_w && *h <= limits.max_h && w % limits.step == 0 && h % limits.step == 0), "{}", model.id);
        }
        // No style id or name is listed twice, and Concept Art offers the eight styles of the API.
        for (i, (name, id)) in STYLES.iter().enumerate() {
            assert!(STYLES[..i].iter().all(|(n, d)| n != name && d != id), "{name}");
        }
        assert_eq!(MODELS[model_index("concept-art").unwrap()].styles.len(), 8);
        assert!(SIZES.iter().all(|(w, h)| w % 16 == 0 && h % 16 == 0));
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
    fn a_model_with_listed_sizes_sends_only_one_of_them() {
        let banana = model_index("nano-banana-2").unwrap();
        let mut options = Options { model: model_index("concept-art").unwrap(), size: 1, custom: Some((1000, 1000)), seed: Some(5), ..Options::default() };
        // A size the new model does not list becomes its first one, and no size of one's own stays.
        options.set_model(banana);
        assert_eq!((options.size, options.custom, options.dimensions()), (0, None, (1024, 1024)));
        options.size = 99;
        let body: Value = serde_json::from_str(&create(&options, "a lamp", "k").body).unwrap();
        assert_eq!((body["model"].as_str(), &body["parameters"]["width"], &body["parameters"]["height"], &body["parameters"]["seed"]), (Some("nano-banana-2"), &json!(6336), &json!(2688), &json!(5)));
        // A size both models list is kept.
        options.size = 0;
        options.set_model(model_index("bfl/flux-3-image").unwrap());
        assert_eq!((options.dimensions(), options.seed), ((1024, 1024), None));
        options.set_model(0);
        assert_eq!((options.size, options.dimensions()), (0, SIZES[0]));
        for id in ["gemini-2.5-flash-image", "nano-banana-2-lite", "nano-banana-2", "google/nano-banana-2.1", "gemini-image-2", "bfl/flux-3-image"] {
            let model = &MODELS[model_index(id).unwrap()];
            assert!(model.fixed_sizes() && model.sizes()[0] == (1024, 1024), "{id}");
        }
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
