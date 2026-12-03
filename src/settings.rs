//! User settings, stored as `settings.toml` in the OS config directory
//! (macOS: `~/Library/Application Support/CedarHub`). Only flat `key = "value"` lines are
//! used; lines this version does not know are kept as they are on save.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const FILE: &str = "settings.toml";

/// How pixel text is rasterised. Maps to `rune::FontSmoothing` in `main.rs`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Smoothing {
    /// The platform default (on macOS: CoreText-like smoothing with dilation).
    #[default]
    Default,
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub font_smoothing: Smoothing,
    /// The project root opened last, reopened on launch.
    pub last_root: Option<PathBuf>,
}

/// The settings file path: `$CEDARHUB_CONFIG_DIR` when set, else the OS config directory.
pub fn default_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CEDARHUB_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir).join(FILE));
    }
    let home = || std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from);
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
                _ => {}
            }
        }
        s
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
            .filter(|l| !matches!(key_of(l), Some("font_smoothing" | "last_root")))
            .map(str::to_string)
            .collect();
        lines.push(format!("font_smoothing = {}", quote(self.font_smoothing.id())));
        if let Some(root) = &self.last_root {
            lines.push(format!("last_root = {}", quote(&root.to_string_lossy())));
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

        let s = Settings { font_smoothing: Smoothing::Hinted, last_root: Some(PathBuf::from("/tmp/a \"b\"\\c")) };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);

        fs::write(&path, "# note\nfuture_key = \"1\"\nfont_smoothing = \"hinted\"\n").unwrap();
        Settings { font_smoothing: Smoothing::Off, last_root: None }.save(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text, "# note\nfuture_key = \"1\"\nfont_smoothing = \"off\"\n");
    }

    #[test]
    fn bad_values_fall_back_to_default() {
        assert_eq!(Settings::parse("font_smoothing = \"lcd\"\ngarbage").font_smoothing, Smoothing::Default);
        assert_eq!(Settings::parse("font_smoothing = off").font_smoothing, Smoothing::Default);
    }
}
