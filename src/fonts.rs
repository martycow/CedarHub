//! The same short list for window controls and editor text.
use crate::ui::theme::{FAMILY, READ_FAMILY, UI_FAMILY};

pub const CHOICES: [(&str, &str); 5] = [
    (UI_FAMILY, "Pixel menus"),
    (READ_FAMILY, "Everyday reading"),
    (FAMILY, "Fixed-width pixels"),
    ("Verdana", "Wide letters"),
    ("Georgia", "Serif prose"),
];

/// Resolve saved names to static Rune family names, ignoring old system choices.
pub fn family(name: &str) -> Option<&'static str> {
    CHOICES.iter().find(|(face, _)| *face == name).map(|&(face, _)| face)
}

#[cfg(test)]
mod tests {
    use crate::settings::Settings;

    #[test]
    fn old_font_choices_fall_back_independently() {
        let settings = Settings::parse("font_ui = \"Menlo\"\nfont_text = \"Georgia\"");
        assert_eq!(settings.font_ui, "");
        assert_eq!(settings.font_text, "Georgia");
        let settings = Settings::parse("font_ui = \"Verdana\"\nfont_text = \"PT Serif\"");
        assert_eq!(settings.font_ui, "Verdana");
        assert_eq!(settings.font_text, "");
    }
}
