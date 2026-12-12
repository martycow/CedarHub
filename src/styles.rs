//! Style presets: one look for the game, kept so that every concept is asked for the same way.
//! A style is a text that goes after the prompt and the Leonardo model with its settings. Styles are files next to `settings.toml` (`styles/<name>.json`). No UI.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::leonardo::{COMPLEXITY, MODELS, Options, STYLES};

/// The folder next to `settings.toml` that holds the styles.
pub const DIR: &str = "styles";
pub const MAX_NAME_CHARS: usize = 48;
pub const MAX_TEXT_CHARS: usize = 1000;
pub const MAX_STYLES: usize = 50;
const MAX_FILE_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Style {
    pub name: String,
    /// Goes after the prompt of every request made with this style.
    pub text: String,
    /// The Leonardo model, by its id.
    pub model: String,
    /// The model's quality, preset style and complexity, by name; `None` leaves the default.
    pub level: Option<String>,
    pub look: Option<String>,
    pub complexity: Option<String>,
    pub size: (u32, u32),
}

impl Style {
    /// A style from what is picked in the form.
    pub fn from_options(name: &str, text: &str, options: &Options) -> Style {
        let model = options.model();
        Style {
            name: name.trim().to_string(),
            text: text.trim().chars().take(MAX_TEXT_CHARS).collect(),
            model: model.id.to_string(),
            level: options.level.and_then(|i| model.levels.get(i)).map(|l| l.to_string()),
            look: options.style.and_then(|i| STYLES.get(i)).map(|(name, _)| name.to_string()),
            complexity: options.complexity.and_then(|i| COMPLEXITY.get(i)).map(|c| c.to_string()),
            size: options.dimensions(),
        }
    }

    /// Sets the model and its settings in `options`; what the request holds besides (count,
    /// references) stays. A style made for a model CedarHub no longer offers keeps its words
    /// and preset style, and leaves the model and the size picked.
    pub fn apply(&self, options: &mut Options) {
        let known = crate::leonardo::model_index(&self.model);
        if let Some(model) = known {
            options.model = model;
        }
        let model = &MODELS[options.model.min(MODELS.len() - 1)];
        options.level = self.level.as_ref().and_then(|l| model.levels.iter().position(|x| x == l));
        options.style = self.look.as_ref().and_then(|l| STYLES.iter().position(|(name, _)| name == l));
        options.complexity = self.complexity.as_ref().and_then(|c| COMPLEXITY.iter().position(|x| x == c));
        if known.is_some() {
            match model.sizes.iter().position(|size| *size == self.size) {
                Some(size) => (options.size, options.custom) = (size, None),
                None => options.custom = Some(self.size),
            }
        }
        options.fit();
    }

    /// `prompt` with the style's text after it.
    pub fn prompt(&self, prompt: &str) -> String {
        join(prompt, &self.text)
    }

    fn to_json(&self) -> Value {
        json!({ "text": self.text, "model": self.model, "level": self.level, "look": self.look, "complexity": self.complexity, "width": self.size.0, "height": self.size.1 })
    }

    fn parse(name: &str, text: &str) -> Option<Style> {
        let v: Value = serde_json::from_str(text).ok()?;
        let word = |key: &str| v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(|s| s.chars().take(MAX_TEXT_CHARS).collect::<String>());
        let side = |key: &str| v.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
        Some(Style {
            name: name.to_string(),
            text: word("text").unwrap_or_default(),
            model: word("model")?,
            level: word("level"),
            look: word("look"),
            complexity: word("complexity"),
            size: (side("width")?, side("height")?),
        })
    }
}

/// `prompt` and a style text as one prompt.
pub fn join(prompt: &str, style: &str) -> String {
    let (prompt, style) = (prompt.trim(), style.trim());
    match (prompt.is_empty(), style.is_empty()) {
        (_, true) => prompt.to_string(),
        (true, false) => style.to_string(),
        (false, false) => format!("{}, {style}", prompt.trim_end_matches([',', '.', ';'])),
    }
}

/// A style name as a file name, or why it cannot be one.
pub fn check_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the style a name.".to_string());
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("A style name is at most {MAX_NAME_CHARS} characters."));
    }
    if name.starts_with('.') || name.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c)) {
        return Err("A style name cannot start with a dot or hold / \\ : * ? \" < > |.".to_string());
    }
    Ok(name.to_string())
}

fn file(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.json"))
}

/// The styles in `dir`, by name. A missing folder gives none; a file that cannot be read is
/// passed over.
pub fn load(dir: &Path) -> Vec<Style> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<Style> = entries.flatten()
        .filter_map(|e| {
            let path = e.path();
            let meta = fs::symlink_metadata(&path).ok()?;
            if !meta.is_file() || meta.len() > MAX_FILE_BYTES || path.extension().is_none_or(|x| x != "json") {
                return None;
            }
            let name = path.file_stem()?.to_str()?.to_string();
            Style::parse(&name, &fs::read_to_string(&path).ok()?)
        })
        .collect();
    out.sort_by_key(|s| s.name.to_lowercase());
    out.truncate(MAX_STYLES);
    out
}

/// Writes `style` as a new file in `dir`. A style of that name is never replaced.
pub fn save(dir: &Path, style: &Style) -> Result<(), String> {
    let name = check_name(&style.name)?;
    if style.text.trim().is_empty() {
        return Err("Write the style text first: the words every prompt gets.".to_string());
    }
    fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    if load(dir).iter().any(|s| s.name.eq_ignore_ascii_case(&name)) {
        return Err(format!("There is a style \"{name}\" already. Pick another name, or delete that one first."));
    }
    let text = serde_json::to_string_pretty(&style.to_json()).map_err(|e| e.to_string())? + "\n";
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(file(dir, &name)).map_err(|e| format!("Cannot save the style \"{name}\": {e}"))?;
    std::io::Write::write_all(&mut file, text.as_bytes()).map_err(|e| format!("Cannot save the style \"{name}\": {e}"))
}

pub fn delete(dir: &Path, name: &str) -> Result<(), String> {
    let name = check_name(name)?;
    fs::remove_file(file(dir, &name)).map_err(|e| format!("Cannot delete the style \"{name}\": {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_style_is_saved_once_read_back_and_applied() {
        let dir = tempfile::tempdir().unwrap();
        let mut options = Options { model: 1, size: 1, ..Default::default() };
        options.level = Some(1);
        options.complexity = Some(2);
        let style = Style::from_options(" Cedar ", "muted teal and rust, pixel grain", &options);
        assert_eq!((style.name.as_str(), style.model.as_str(), style.size), ("Cedar", "openai/gpt-image-2.6-flare", (1376, 768)));
        save(dir.path(), &style).unwrap();
        assert!(save(dir.path(), &style).unwrap_err().contains("already"), "a style is never replaced");
        assert!(save(dir.path(), &Style { name: "../out".to_string(), ..style.clone() }).is_err());
        assert!(save(dir.path(), &Style { name: "Empty".to_string(), text: String::new(), ..style.clone() }).is_err());
        std::fs::write(dir.path().join("broken.json"), "not json").unwrap();
        assert_eq!(load(dir.path()), vec![style.clone()]);

        // Applied to another form: the model and its settings change, the count stays.
        let mut other = Options { count: 2, ..Default::default() };
        style.apply(&mut other);
        assert_eq!((other.model, other.level, other.complexity, other.size, other.count), (options.model, Some(1), Some(2), 1, 2));
        // A size that is not in the list comes back as a size of one's own.
        let own = Style { size: (1200, 800), ..style.clone() };
        own.apply(&mut other);
        assert_eq!(other.dimensions(), (1200, 800));
        // A style made for a model that is gone keeps its words and leaves the model and size.
        let gone = Style { model: "concept-art".to_string(), size: (1536, 1024), ..style.clone() };
        let mut form = Options::default();
        gone.apply(&mut form);
        assert_eq!((form.model, form.dimensions(), form.level), (0, (1024, 1024), None));

        assert_eq!(style.prompt("A gate at night."), "A gate at night, muted teal and rust, pixel grain");
        assert_eq!((join("", "x"), join("a", " ")), ("x".to_string(), "a".to_string()));
        delete(dir.path(), "Cedar").unwrap();
        assert!(load(dir.path()).is_empty());
    }
}
