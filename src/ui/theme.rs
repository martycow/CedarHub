//! Theme tokens: palette, pixel-grid text styles and the double-line frame.
//! Values follow the "Rune theme tokens" style guide of the design reference.

use rune::{Color, El, Family, ScrollSpec, TextStyle, col, el};
use rune_kit::{ScrollBar, ScrollBarStyle};

pub const FONT: &[u8] = include_bytes!("../../assets/fonts/DepartureMono-Regular.otf");
pub const FAMILY: &str = "Departure Mono";

/// Departure Mono's native size: 550 units per em and 50 units per font pixel.
const GRID_PX: f32 = 11.0;

fn hex(s: &str) -> Color {
    rune::color::hex(s).expect("valid theme colour")
}

/// The nearest size to `pt` whose device size is a whole multiple of the font's 11 px grid,
/// so every font pixel covers whole device pixels (scale 2: 11, 16.5, 22, 33 pt stay as they
/// are; scale 1: 16.5 pt becomes 22 pt).
pub fn snap_size(pt: f32, scale: f32) -> f32 {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    (pt * scale / GRID_PX).round().max(1.0) * GRID_PX / scale
}

/// A skin: one palette for the whole window. The grid, the font and the frames are the same in
/// every skin; only the colours change.
pub struct Skin {
    pub id: &'static str,
    pub label: &'static str,
    /// bg, bar, bar_line, panel, line, line_dim, text, muted, title, paper, ink, ink_muted,
    /// paper_line, paper_inset, accent, accent_hi, focus, selected, folder, folder_shade and
    /// the two ridge colours, in the order of [`Theme`]'s fields.
    pub colors: [&'static str; 22],
}

/// The skins, the default first. Each is a dark frame around light paper with one hot accent,
/// in the manner of 16-bit console games; the palettes are CedarHub's own.
pub const SKINS: [Skin; 6] = [
    Skin { id: "cedar", label: "Cedar", colors: [
        "#16292A", "#122222", "#2C4C48", "#1D3838", "#7FA595", "#4A6E66", "#F2E9D4", "#9CC2B2", "#B8E3B4", "#F2E9D4", "#1A1F1E",
        "#5E6B66", "#E8DCC0", "#F7F0DF", "#B5461C", "#E2662A", "#E8B84A", "#24443F", "#E8C060", "#B8913A", "#3E6E62", "#2F5A52"] },
    Skin { id: "starport", label: "Starport", colors: [
        "#171A3E", "#101232", "#2E3478", "#1F2456", "#7FA0F0", "#4A5AA8", "#EEF0FF", "#A8B4F0", "#8FF0E0", "#ECEBFF", "#16172B",
        "#5A5C80", "#DCDAF5", "#F5F4FF", "#C2267A", "#F0509C", "#FFD84A", "#2C3478", "#FFD060", "#C8962E", "#3A449A", "#2C347C"] },
    Skin { id: "sunset", label: "Sunset", colors: [
        "#2C1834", "#221228", "#56305E", "#3A2044", "#E09A8A", "#8E5A6E", "#FFEEDA", "#E4B0A8", "#FFC86A", "#FFEEDA", "#24141C",
        "#6E5560", "#F5DCC0", "#FFF6E8", "#C8402A", "#F4703A", "#FFE066", "#4E2A58", "#FFC84A", "#C88A2A", "#74386E", "#5A2C5A"] },
    Skin { id: "reef", label: "Reef", colors: [
        "#0E2C4A", "#0A213C", "#1E4E78", "#14385C", "#6CC8DC", "#3A7CA0", "#EAFAF4", "#98D4E0", "#9AF0C0", "#E6F6EE", "#10222A",
        "#4E6A70", "#D0EADC", "#F2FBF6", "#C2382E", "#FF7A5E", "#FFE45A", "#1C4C78", "#FFD45A", "#C89A30", "#2A6C96", "#1E567C"] },
    Skin { id: "candy", label: "Candy", colors: [
        "#301A42", "#251436", "#5C3A7E", "#3C2254", "#E4A0E4", "#8E5AA0", "#FFF0FA", "#DCB4E8", "#A0F0D0", "#FFF0F6", "#2A1630",
        "#74587A", "#F8DCEA", "#FFF8FB", "#C83A8A", "#F860A8", "#FFE65A", "#4E2C6C", "#FFD870", "#C89A3A", "#7848A0", "#5E3884"] },
    Skin { id: "lava", label: "Lava", colors: [
        "#2C1616", "#211010", "#5E2A24", "#3A1E1C", "#E49A6A", "#8E5040", "#FFEEDD", "#E4B49A", "#7EE0D0", "#F8EAD8", "#221412",
        "#6A5248", "#ECD8BE", "#FDF4E8", "#C8381A", "#FF6A2A", "#FFD84A", "#522824", "#FFC04A", "#C8862A", "#7E3A2C", "#602C22"] },
];

/// The skin with this id, or the first one.
pub fn skin(id: &str) -> &'static Skin {
    SKINS.iter().find(|s| s.id == id).unwrap_or(&SKINS[0])
}

/// The id of the one skin the user makes: its colours are in the settings, not in [`SKINS`].
pub const CUSTOM: &str = "custom";

/// What each of a skin's 22 colours is for, in the order of [`Skin::colors`].
pub const NAMES: [&str; 22] = [
    "Window", "Bars", "Bar line", "Panel", "Line", "Dim line", "Text", "Muted text", "Titles", "Paper", "Ink",
    "Muted ink", "Paper line", "Paper inset", "Accent", "Bright accent", "Focus", "Selected", "Folder", "Folder shade", "Ridge 1", "Ridge 2",
];

/// `text` as `#RRGGBB` in capitals when it is such a colour (the `#` may be left out).
pub fn valid_hex(text: &str) -> Option<String> {
    let digits = text.trim().trim_start_matches('#');
    (digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit())).then(|| format!("#{}", digits.to_ascii_uppercase()))
}

/// The 22 colours of a palette written as `#RRGGBB` joined by commas; `None` when it is not one.
pub fn parse_palette(text: &str) -> Option<[String; 22]> {
    let colors: Vec<String> = text.split(',').map(valid_hex).collect::<Option<_>>()?;
    colors.try_into().ok()
}

/// How far apart two colours are in lightness, as WCAG counts it (1 to 21).
pub fn contrast(a: &str, b: &str) -> f32 {
    let lum = |hex: &str| {
        let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
        let ch = |shift: u32| {
            let c = ((v >> shift) & 0xff) as f32 / 255.0;
            if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Where a palette's text would be hard to read: every pair of colours that stands closer
/// than the built-in skins allow, as "Text on Panel: 3.1 (needs 7)". Empty for a good palette.
pub fn issues(c: &[&str; 22]) -> Vec<String> {
    let mut out = Vec::new();
    let mut need = |front: usize, back: usize, least: f32| {
        let got = contrast(c[front], c[back]);
        if got < least {
            out.push(format!("{} on {}: {got:.1} (needs {least})", NAMES[front], NAMES[back]));
        }
    };
    // Text on the dark frame, on every surface it stands on: window, bars, panel, selected.
    for surface in [0, 1, 3, 17] {
        need(6, surface, 7.0);
        need(7, surface, 4.5);
        need(8, surface, 4.5);
        need(15, surface, 3.0);
        need(16, surface, 3.0);
    }
    need(5, 0, 1.8);
    // Text on paper and on its insets.
    for surface in [9, 13] {
        need(10, surface, 7.0);
        need(11, surface, 4.5);
        need(14, surface, 4.0);
    }
    // Paper-coloured text on a primary button.
    need(9, 14, 4.0);
    out
}

pub struct Theme {
    /// The window scale the text styles were snapped for.
    pub scale: f32,
    pub bg: Color,
    pub bar: Color,
    pub bar_line: Color,
    pub panel: Color,
    pub line: Color,
    pub line_dim: Color,
    pub text: Color,
    pub muted: Color,
    pub title: Color,
    pub paper: Color,
    pub ink: Color,
    pub ink_muted: Color,
    /// Cursor line on paper.
    pub paper_line: Color,
    /// Code and image placeholders on paper.
    pub paper_inset: Color,
    pub accent: Color,
    pub accent_hi: Color,
    pub focus: Color,
    pub selected: Color,
    pub folder: Color,
    pub folder_shade: Color,
    pub ridge: [Color; 2],
    /// The fills of tag chips, by the tag's colour number. Paper-coloured text reads on each.
    pub tags: [Color; 8],
    /// 11 pt: tags and hints.
    pub small: TextStyle,
    /// 16.5 pt: body and labels.
    pub body: TextStyle,
    /// 22 pt: titles.
    pub heading: TextStyle,
    /// 33 pt: page title.
    pub display: TextStyle,
    /// The window's size in points; dialogs are kept inside it.
    pub window: (f32, f32),
}

impl Theme {
    /// The tokens of the skin `skin_id` (an unknown id gives the first skin).
    pub fn new(scale: f32, skin_id: &str) -> Theme {
        Theme::with(scale, &skin(skin_id).colors)
    }

    /// The tokens of the skin the settings name: the user's own colours for [`CUSTOM`] (when
    /// `custom` holds a whole palette), else the built-in skin.
    pub fn of(scale: f32, skin_id: &str, custom: &str) -> Theme {
        match parse_palette(custom).filter(|_| skin_id == CUSTOM) {
            Some(own) => Theme::with(scale, &own.each_ref().map(String::as_str)),
            None => Theme::new(scale, skin_id),
        }
    }

    /// The tokens of a palette of 22 `#RRGGBB` colours.
    pub fn with(scale: f32, p: &[&str; 22]) -> Theme {
        let style = |pt: f32, lh: f32| {
            let size = snap_size(pt, scale);
            TextStyle::new(size, 400.0).family(Family::Named(FAMILY)).lh(lh.max(size.ceil()))
        };
        let c = |i: usize| hex(p[i]);
        Theme {
            scale,
            bg: c(0),
            bar: c(1),
            bar_line: c(2),
            panel: c(3),
            line: c(4),
            line_dim: c(5),
            text: c(6),
            muted: c(7),
            title: c(8),
            paper: c(9),
            ink: c(10),
            ink_muted: c(11),
            paper_line: c(12),
            paper_inset: c(13),
            accent: c(14),
            accent_hi: c(15),
            focus: c(16),
            selected: c(17),
            folder: c(18),
            folder_shade: c(19),
            ridge: [c(20), c(21)],
            tags: [hex("#B5461C"), hex("#2F6E62"), hex("#7A5AA8"), hex("#8A6A1E"), hex("#3D6FA8"), hex("#A83D5E"), hex("#5E7A2F"), hex("#5E6B66")],
            small: style(11.0, 11.0),
            body: style(16.5, 22.0),
            heading: style(22.0, 33.0),
            display: style(33.0, 44.0),
            window: (1440.0, 900.0),
        }
    }

    /// Double-line frame with square corners: 2 pt line, 2 pt gap, 2 pt line around `inner`.
    /// Fills its parent; see [`Theme::frame_fit`] for one sized by its content.
    pub fn frame(&self, line: Color, fill: Color, inner: El) -> El {
        el().border(2.0, line).padding(4.0).fill(self.bg).grow(1.0).min_h(0.0).h_full()
            .child(col().border(2.0, line).fill(fill).grow(1.0).w_full().min_h(0.0).child(inner))
    }

    /// [`Theme::frame`] as tall as `inner`, for dialogs and menus. It never grows past the
    /// window: what does not fit scrolls inside the frame, so a long text or list can always
    /// be read and the buttons below it reached.
    pub fn frame_fit(&self, line: Color, fill: Color, inner: El) -> El {
        let room = (self.window.1 - 66.0).max(220.0);
        let bar = ScrollBarStyle::native(self.line_dim, self.muted).inside().webkit_parts(10.0, 2.0, 4.0).min_thumb(33.0);
        col().w_full().border(2.0, line).padding(4.0).fill(self.bg)
            .child(col().w_full().border(2.0, line).fill(fill)
                .child(col().key("dialog-scroll").w_full().max_h(room).scroll(ScrollSpec { stick_bottom: false }).child(inner).scroll_bar_styled(bar)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_skin_keeps_its_text_readable() {
        let mut ids: Vec<&str> = SKINS.iter().map(|s| s.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), SKINS.len());
        for skin in &SKINS {
            assert_eq!(issues(&skin.colors), Vec::<String>::new(), "{}", skin.id);
            assert!(skin.id != CUSTOM);
        }
    }

    #[test]
    fn a_palette_of_ones_own_is_read_and_checked() {
        let text = SKINS[1].colors.join(",");
        let own = parse_palette(&text).unwrap();
        assert_eq!(own[0], SKINS[1].colors[0]);
        assert!(Theme::of(2.0, CUSTOM, &text).bg == Theme::new(2.0, "starport").bg);
        // Not a whole palette, or another skin picked: the built-in colours.
        assert!(Theme::of(2.0, CUSTOM, "#112233,#445566").bg == Theme::new(2.0, "").bg);
        assert!(Theme::of(2.0, "reef", &text).bg == Theme::new(2.0, "reef").bg);
        assert_eq!(valid_hex("a1b2c3").as_deref(), Some("#A1B2C3"));
        assert_eq!(valid_hex("#12345"), None);
        assert_eq!(valid_hex("#12345G"), None);
        // Text in the colour of its surface is named.
        let mut flat = SKINS[0].colors;
        flat[6] = flat[3];
        assert!(issues(&flat).iter().any(|i| i.starts_with("Text on Panel")));
    }

    #[test]
    fn sizes_land_on_the_font_grid() {
        for pt in [11.0, 16.5, 22.0, 33.0] {
            assert_eq!(snap_size(pt, 2.0), pt);
        }
        assert_eq!(snap_size(16.5, 1.0), 22.0);
        assert_eq!(snap_size(11.0, 1.0), 11.0);
    }
}
