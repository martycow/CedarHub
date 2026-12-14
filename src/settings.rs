//! User settings, stored as `settings.toml` in the OS config directory
//! (macOS: `~/Library/Application Support/CedarHub`). Only flat `key = "value"` lines are
//! used; lines this version does not know are kept as they are on save.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::ai::Provider;

const FILE: &str = "settings.toml";

/// How pixel text is rasterised. Maps to `rune::FontSmoothing` in `main.rs`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Smoothing {
    /// The platform default (on macOS: CoreText-like smoothing with dilation).
    Default,
    /// No smoothing: the crispest pixel text, and the default.
    #[default]
    Off,
    Hinted,
}

impl Smoothing {
    pub const ALL: [Smoothing; 3] = [Smoothing::Default, Smoothing::Off, Smoothing::Hinted];

    pub fn id(self) -> &'static str {
        match self {
            Smoothing::Default => "default",
            Smoothing::Off => "off",
            Smoothing::Hinted => "hinted",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Smoothing::Default => "Default",
            Smoothing::Off => "Off",
            Smoothing::Hinted => "Hinted",
        }
    }

    fn parse(s: &str) -> Option<Smoothing> {
        Smoothing::ALL.into_iter().find(|m| m.id() == s)
    }
}

/// Heading sizes move in steps of half the font's 11 px grid, so they stay crisp at scale 2.
pub const SIZE_STEP: f32 = 5.5;

/// A value a setting may take: `min..=max` with a default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub min: u16,
    pub max: u16,
    pub default: u16,
}

impl Limits {
    pub fn clamp(self, v: i32) -> u16 {
        v.clamp(self.min as i32, self.max as i32) as u16
    }
}

/// Heading 1 size in [`SIZE_STEP`]s: 22 to 55 pt, 33 pt by default.
pub const H1_STEPS: Limits = Limits { min: 4, max: 10, default: 6 };
/// Heading 2 size in [`SIZE_STEP`]s: 16.5 to 44 pt, 22 pt by default.
pub const H2_STEPS: Limits = Limits { min: 3, max: 8, default: 4 };
/// How many of the last projects are kept.
pub const RECENT: usize = 8;
/// The longest delay of a recording that is made up for, in milliseconds.
pub const MAX_DELAY: u16 = 500;
/// Project tree panel width in points.
pub const TREE_WIDTH: Limits = Limits { min: 220, max: 560, default: 320 };

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub font_smoothing: Smoothing,
    /// The project root opened last, reopened on launch.
    pub last_root: Option<PathBuf>,
    /// Markdown heading sizes in [`SIZE_STEP`]s, within [`H1_STEPS`] and [`H2_STEPS`].
    pub h1_steps: u16,
    pub h2_steps: u16,
    /// Project tree panel width in points, within [`TREE_WIDTH`].
    pub tree_width: u16,
    /// Long lines wrap at the editor width; off, they run on and the editor scrolls sideways.
    pub text_wrap: bool,
    /// The AI provider requests go to. API keys are not settings: they live in the Keychain.
    pub ai_provider: Provider,
    /// The model asked for, by [`Provider::index`]; empty means the provider's default.
    pub ai_models: [String; 4],
    /// The AI chat panel is shown.
    pub chat_open: bool,
    /// The chat looks in the project for what a message is about.
    pub chat_context: bool,
    /// Mermaid diagrams are drawn beside the text they come from.
    pub diagrams: bool,
    /// The project tree leaves out files CedarHub cannot show, and folders that hold only such.
    pub hide_unsupported: bool,
    /// The command that starts the Blender MCP server.
    pub blender_mcp: String,
    /// The command that starts the Unity MCP relay; empty means the relay Unity installed.
    pub unity_mcp: String,
    /// Where the picture dialog starts: `openai` or `leonardo`.
    pub image_via: String,
    /// The Leonardo model picked last, by its id; empty means the first one.
    pub leonardo_model: String,
    /// The style preset every concept is asked for with; empty means none.
    pub gen_style: String,
    /// The order of the list of blocks (see `store::BlockSort::to_setting`); empty for the
    /// default one.
    pub block_order: String,
    /// The categories folded in the list of blocks, in lower case, joined by `|`.
    pub block_folded: String,
    /// The typeface of the window, and the one of texts in the editor: the name of a family,
    /// empty for Cedar Pixel in the window and Inter in the editor.
    pub font_ui: String,
    pub font_text: String,
    /// The project folder generated files are saved into, with `/`; empty for the usual
    /// one (`State::usual_gen_dir`).
    pub gen_dir: String,
    /// The size of the gallery's tiles: `s`, `l`, or empty for the middle one.
    pub media_tile: String,
    /// Boards: the names of pictures and the grid are shown.
    pub board_names: bool,
    pub board_grid: bool,
    /// Ways of a world map are drawn from point to point, not by hand.
    pub board_line: bool,
    /// Pictures of 3D models are made by Blender on their own. `model_previews = "off"`.
    pub model_previews: bool,
    /// The models on tiles turn. `model_turn = "off"`.
    pub model_turn: bool,
    /// The MCP server (`cedarhub --mcp`) serves its tools. `mcp = "off"` switches it off.
    pub mcp: bool,
    /// Proposals are allowed even when the server was started without
    /// `--allow-proposals`. Off unless the user switches it on.
    pub mcp_proposals: bool,
    /// The MCP tools the user switched off: names joined by commas.
    pub mcp_off: String,
    /// The skin's id (see `ui::theme::SKINS`); empty for the default one.
    pub skin: String,
    /// The colours of the skin the user made: 22 `#RRGGBB` joined by commas, in the order of
    /// `ui::theme::NAMES`; empty when there is none.
    pub skin_custom: String,
    /// Preferred navigation width in points. None follows the window.
    pub sidebar_width: Option<u16>,
    /// The projects opened last, the newest first (`recent`, joined by `|`).
    pub recent: Vec<PathBuf>,
    /// The installed app looks for new commits when it starts.
    pub update_check: bool,
    /// Music: the MIDI port of the synth and of the keyboard, whether the beat is sent too,
    /// the sound input the synth is recorded from with its first channel (from 0) and whether
    /// two channels are taken, and how late the sound comes back, in milliseconds.
    pub midi_out: String,
    pub midi_in: String,
    pub midi_clock: bool,
    pub audio_in: String,
    pub audio_channel: u16,
    pub audio_stereo: bool,
    pub audio_delay: u16,
    /// The repository updates come from, when the user picked it; empty to look for it.
    pub update_repo: String,
}

/// The settings key of a provider's model.
fn model_key(p: Provider) -> String {
    format!("ai_model_{}", p.id())
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            font_smoothing: Smoothing::default(),
            last_root: None,
            h1_steps: H1_STEPS.default,
            h2_steps: H2_STEPS.default,
            tree_width: TREE_WIDTH.default,
            text_wrap: true,
            ai_provider: Provider::default(),
            ai_models: Default::default(),
            chat_open: false,
            chat_context: true,
            diagrams: true,
            hide_unsupported: false,
            blender_mcp: crate::blender::MCP_COMMAND.to_string(),
            unity_mcp: String::new(),
            image_via: String::new(),
            leonardo_model: String::new(),
            gen_style: String::new(),
            sidebar_width: None,
            recent: Vec::new(),
            skin: String::new(),
            skin_custom: String::new(),
            block_order: String::new(),
            block_folded: String::new(),
            font_ui: String::new(),
            font_text: String::new(),
            gen_dir: String::new(),
            media_tile: String::new(),
            board_names: true,
            board_grid: true,
            board_line: false,
            model_previews: true,
            model_turn: true,
            mcp: true,
            mcp_proposals: false,
            mcp_off: String::new(),
            update_check: true,
            update_repo: String::new(),
            midi_out: String::new(),
            midi_in: String::new(),
            midi_clock: false,
            audio_in: String::new(),
            audio_channel: 0,
            audio_stereo: true,
            audio_delay: 0,
        }
    }
}

/// A heading size in points from a settings value, falling back to the default.
fn parse_steps(value: &str, limits: Limits) -> u16 {
    match value.parse::<f32>() {
        Ok(pt) if pt.is_finite() => limits.clamp((pt / SIZE_STEP).round() as i32),
        _ => limits.default,
    }
}

/// The settings file path: `$CEDARHUB_CONFIG_DIR` when set, else the OS config directory.
pub fn default_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CEDARHUB_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir).join(FILE));
    }
    let home = crate::paths::home;
    let dir = if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support/CedarHub")
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?).join("CedarHub")
    } else {
        match std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()) {
            Some(dir) => PathBuf::from(dir).join("cedarhub"),
            None => home()?.join(".config/cedarhub"),
        }
    };
    Some(dir.join(FILE))
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn unquote(s: &str) -> Option<String> {
    let inner = s.trim().strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        out.push(if c == '\\' { chars.next()? } else { c });
    }
    Some(out)
}

fn key_of(line: &str) -> Option<&str> {
    line.split_once('=').map(|(k, _)| k.trim())
}

impl Settings {
    /// Settings parsed from `text`; unknown keys and bad values fall back to defaults.
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let Some(value) = unquote(value) else { continue };
            match key.trim() {
                "font_smoothing" => s.font_smoothing = Smoothing::parse(&value).unwrap_or_default(),
                "last_root" => s.last_root = Some(PathBuf::from(value)),
                "h1_size" => s.h1_steps = parse_steps(&value, H1_STEPS),
                "h2_size" => s.h2_steps = parse_steps(&value, H2_STEPS),
                "text_wrap" => s.text_wrap = value != "off",
                "tree_width" => s.tree_width = value.parse::<f32>().ok().filter(|w| w.is_finite()).map_or(TREE_WIDTH.default, |w| TREE_WIDTH.clamp(w.round() as i32)),
                "ai_provider" => s.ai_provider = Provider::parse(&value).unwrap_or_default(),
                "ai_chat" => s.chat_open = value == "on",
                "chat_context" => s.chat_context = value != "off",
                "diagrams" => s.diagrams = value != "off",
                "hide_unsupported" => s.hide_unsupported = value == "on",
                "blender_mcp" if !value.trim().is_empty() => s.blender_mcp = value.trim().to_string(),
                "unity_mcp" => s.unity_mcp = value.trim().to_string(),
                "image_via" => s.image_via = crate::generate::Via::from_id(value.trim()).filter(|via| *via != Default::default()).map(|via| via.id().to_string()).unwrap_or_default(),
                "leonardo_model" => s.leonardo_model = crate::leonardo::model_index(value.trim()).filter(|i| *i > 0).map(|i| crate::leonardo::MODELS[i].id.to_string()).unwrap_or_default(),
                "gen_style" => s.gen_style = crate::styles::check_name(&value).unwrap_or_default(),
                "block_order" => {
                    let (by, descending) = crate::store::BlockSort::from_setting(&value);
                    s.block_order = by.to_setting(descending);
                }
                "block_folded" => s.block_folded = value.chars().filter(|c| !c.is_control()).take(4000).collect(),
                "font_ui" if crate::fonts::family(&value).is_some() => s.font_ui = value,
                "font_text" if crate::fonts::family(&value).is_some() => s.font_text = value,
                "midi_out" => s.midi_out = value,
                "midi_in" => s.midi_in = value,
                "midi_clock" => s.midi_clock = value == "on",
                "audio_in" => s.audio_in = value,
                "audio_channel" => s.audio_channel = value.parse().unwrap_or(0).min(63),
                "audio_stereo" => s.audio_stereo = value != "off",
                "audio_delay" => s.audio_delay = value.parse().unwrap_or(0).min(MAX_DELAY),
                "gen_dir" => s.gen_dir = value.chars().filter(|c| !c.is_control()).take(512).collect(),
                "board_names" => s.board_names = value != "off",
                "board_grid" => s.board_grid = value != "off",
                "board_line" => s.board_line = value == "on",
                "model_turn" => s.model_turn = value != "off",
                "model_previews" => s.model_previews = value != "off",
                "media_tile" => s.media_tile = if matches!(value.as_str(), "s" | "l") { value.to_string() } else { String::new() },
                "skin_custom" => s.skin_custom = value.chars().filter(|c| c.is_ascii_hexdigit() || matches!(c, '#' | ',')).take(22 * 8).collect(),
                "skin" => s.skin = value.chars().filter(|c| c.is_ascii_alphanumeric()).take(24).collect(),
                "sidebar_width" => s.sidebar_width = value.parse().ok(),
                "sidebar" => s.sidebar_width = match value.as_str() { "open" => Some(220), "folded" => Some(60), _ => None },
                "recent" => s.recent = value.split('|').filter(|p| !p.trim().is_empty()).map(PathBuf::from).take(RECENT).collect(),
                "update_check" => s.update_check = value != "off",
                "update_repo" => s.update_repo = value.chars().filter(|c| !c.is_control()).take(1024).collect(),
                "mcp" => s.mcp = value != "off",
                "mcp_proposals" => s.mcp_proposals = value == "on",
                "mcp_off" => s.mcp_off = value.chars().filter(|c| c.is_ascii_lowercase() || matches!(c, '_' | ',')).take(1024).collect(),
                // Only the known names count, so the file cannot point a request at another file.
                key => {
                    if let Some(p) = Provider::ALL.into_iter().find(|p| model_key(*p) == key) {
                        s.ai_models[p.index()] = value.trim().to_string();
                    }
                }
            }
        }
        s
    }

    /// Puts `root` at the head of the last projects.
    pub fn remember(&mut self, root: &Path) {
        self.recent.retain(|p| p != root);
        self.recent.insert(0, root.to_path_buf());
        self.recent.truncate(RECENT);
    }

    /// The MCP tools the user switched off.
    pub fn mcp_hidden(&self) -> Vec<String> {
        self.mcp_off.split(',').filter(|name| !name.is_empty()).map(str::to_string).collect()
    }

    /// Loads `path`; a missing or unreadable file gives the defaults.
    pub fn load(path: &Path) -> Settings {
        fs::read_to_string(path).map(|t| Settings::parse(&t)).unwrap_or_default()
    }

    /// Writes the settings to `path`, creating its folder and keeping unknown lines.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut lines: Vec<String> = fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter(|l| !matches!(key_of(l), Some("font_smoothing" | "last_root" | "h1_size" | "h2_size" | "tree_width" | "text_wrap" | "ai_provider" | "lm_studio_url" | "ai_context" | "ai_chat" | "chat_context" | "diagrams" | "hide_unsupported" | "blender_mcp" | "unity_mcp" | "image_via" | "leonardo_model" | "telegram" | "telegram_chat" | "telegram_summary" | "telegram_summary_day" | "gen_style" | "update_check" | "sidebar" | "sidebar_width" | "recent" | "update_repo" | "skin" | "skin_custom" | "block_order" | "block_folded" | "font_ui" | "font_text" | "gen_dir" | "media_tile" | "board_names" | "board_grid" | "board_line" | "model_previews" | "model_turn" | "mcp" | "mcp_proposals" | "mcp_off" | "midi_out" | "midi_in" | "midi_clock" | "audio_in" | "audio_channel" | "audio_stereo" | "audio_delay")))
            .filter(|l| !key_of(l).is_some_and(|k| k.starts_with("ai_model_")))
            .map(str::to_string)
            .collect();
        lines.push(format!("font_smoothing = {}", quote(self.font_smoothing.id())));
        if let Some(root) = &self.last_root {
            lines.push(format!("last_root = {}", quote(&root.to_string_lossy())));
        }
        lines.push(format!("h1_size = {}", quote(&(self.h1_steps as f32 * SIZE_STEP).to_string())));
        lines.push(format!("h2_size = {}", quote(&(self.h2_steps as f32 * SIZE_STEP).to_string())));
        lines.push(format!("tree_width = {}", quote(&self.tree_width.to_string())));
        if !self.text_wrap {
            lines.push("text_wrap = \"off\"".to_string());
        }
        // AI lines are written only when they differ from the defaults.
        if self.ai_provider != Provider::default() {
            lines.push(format!("ai_provider = {}", quote(self.ai_provider.id())));
        }
        for p in Provider::ALL {
            let model = &self.ai_models[p.index()];
            if !model.is_empty() {
                lines.push(format!("{} = {}", model_key(p), quote(model)));
            }
        }
        if !self.unity_mcp.is_empty() {
            lines.push(format!("unity_mcp = {}", quote(&self.unity_mcp)));
        }
        if self.blender_mcp != crate::blender::MCP_COMMAND {
            lines.push(format!("blender_mcp = {}", quote(&self.blender_mcp)));
        }
        if !self.image_via.is_empty() {
            lines.push(format!("image_via = {}", quote(&self.image_via)));
        }
        if !self.leonardo_model.is_empty() {
            lines.push(format!("leonardo_model = {}", quote(&self.leonardo_model)));
        }
        if !self.block_order.is_empty() {
            lines.push(format!("block_order = {}", quote(&self.block_order)));
        }
        if !self.block_folded.is_empty() {
            lines.push(format!("block_folded = {}", quote(&self.block_folded)));
        }
        for (key, name) in [("font_ui", &self.font_ui), ("font_text", &self.font_text)] {
            if !name.is_empty() {
                lines.push(format!("{key} = {}", quote(name)));
            }
        }
        if self.board_line {
            lines.push("board_line = \"on\"".to_string());
        }
        for (key, on) in [("board_names", self.board_names), ("board_grid", self.board_grid), ("model_previews", self.model_previews), ("model_turn", self.model_turn)] {
            if !on {
                lines.push(format!("{key} = \"off\""));
            }
        }
        for (key, value) in [("midi_out", &self.midi_out), ("midi_in", &self.midi_in), ("audio_in", &self.audio_in)] {
            if !value.is_empty() {
                lines.push(format!("{key} = {}", quote(value)));
            }
        }
        for (key, value) in [("audio_channel", self.audio_channel), ("audio_delay", self.audio_delay)] {
            if value > 0 {
                lines.push(format!("{key} = \"{value}\""));
            }
        }
        if self.midi_clock {
            lines.push("midi_clock = \"on\"".to_string());
        }
        if !self.audio_stereo {
            lines.push("audio_stereo = \"off\"".to_string());
        }
        if !self.media_tile.is_empty() {
            lines.push(format!("media_tile = {}", quote(&self.media_tile)));
        }
        if !self.update_repo.is_empty() {
            lines.push(format!("update_repo = {}", quote(&self.update_repo)));
        }
        if !self.gen_dir.is_empty() {
            lines.push(format!("gen_dir = {}", quote(&self.gen_dir)));
        }
        if !self.skin_custom.is_empty() {
            lines.push(format!("skin_custom = {}", quote(&self.skin_custom)));
        }
        if let Some(width) = self.sidebar_width {
            lines.push(format!("sidebar_width = {}", quote(&width.to_string())));
        }
        if !self.recent.is_empty() {
            lines.push(format!("recent = {}", quote(&self.recent.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("|"))));
        }
        if !self.skin.is_empty() {
            lines.push(format!("skin = {}", quote(&self.skin)));
        }
        if !self.gen_style.is_empty() {
            lines.push(format!("gen_style = {}", quote(&self.gen_style)));
        }
        if !self.update_check {
            lines.push("update_check = \"off\"".to_string());
        }
        if !self.mcp {
            lines.push("mcp = \"off\"".to_string());
        }
        if self.mcp_proposals {
            lines.push("mcp_proposals = \"on\"".to_string());
        }
        if !self.mcp_off.is_empty() {
            lines.push(format!("mcp_off = {}", quote(&self.mcp_off)));
        }
        if self.hide_unsupported {
            lines.push("hide_unsupported = \"on\"".to_string());
        }
        if !self.diagrams {
            lines.push("diagrams = \"off\"".to_string());
        }
        if !self.chat_context {
            lines.push("chat_context = \"off\"".to_string());
        }
        if self.chat_open {
            lines.push("ai_chat = \"on\"".to_string());
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, lines.join("\n") + "\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_keeps_unknown_lines() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("nested/settings.toml");
        assert_eq!(Settings::load(&path), Settings::default());

        let s = Settings { font_smoothing: Smoothing::Hinted, last_root: Some(PathBuf::from("/tmp/a \"b\"\\c")), h1_steps: 8, h2_steps: 3, tree_width: 400, text_wrap: false, ..Settings::default() };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);

        // AI settings round-trip; no key is ever among them.
        let mut ai = s.clone();
        ai.ai_provider = Provider::Claude;
        ai.ai_models[Provider::Claude.index()] = "claude-sonnet-5-5".to_string();
        ai.save(&path).unwrap();
        assert_eq!(Settings::load(&path), ai);
        assert!(fs::read_to_string(&path).unwrap().contains("ai_model_claude = \"claude-sonnet-5-5\""));
        s.save(&path).unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains("ai_"));

        fs::write(&path, "# note\nfuture_key = \"1\"\nfont_smoothing = \"hinted\"\n").unwrap();
        Settings { font_smoothing: Smoothing::Default, ..Settings::default() }.save(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text, "# note\nfuture_key = \"1\"\nfont_smoothing = \"default\"\nh1_size = \"33\"\nh2_size = \"22\"\ntree_width = \"320\"\n");
    }

    #[test]
    fn bad_values_fall_back_to_default() {
        assert_eq!(Settings::default().font_smoothing, Smoothing::Off);
        assert_eq!(Settings::parse("font_smoothing = \"lcd\"\ngarbage").font_smoothing, Smoothing::Off);
        assert_eq!(Settings::parse("font_smoothing = default").font_smoothing, Smoothing::Off);
        let s = Settings::parse("h1_size = \"900\"\nh2_size = \"16.5\"\ntree_width = \"10\"");
        assert_eq!((s.h1_steps, s.h2_steps, s.tree_width), (H1_STEPS.max, 3, TREE_WIDTH.min));
        let s = Settings::parse("h1_size = \"big\"\ntree_width = \"NaN\"");
        assert_eq!((s.h1_steps, s.tree_width), (H1_STEPS.default, TREE_WIDTH.default));
    }
}
