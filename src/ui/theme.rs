//! Theme tokens: palettes, text styles and the frames with pixel-cut corners.
//!
//! Cedar Pixel for controls, Inter for long texts, Departure Mono for code and Cedar Display for headings.

use rune::{Color, El, Family, ScrollSpec, Shape, TextStyle, col, el};
use rune_kit::{ScrollBar, ScrollBarStyle};

pub const FONT: &[u8] = include_bytes!("../../assets/fonts/DepartureMono-Regular.otf");
pub const FAMILY: &str = "Departure Mono";
/// The typeface of everything that is read (SIL Open Font License, see `assets/fonts`).
pub const READ_FONTS: [&[u8]; 3] = [
    include_bytes!("../../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
];
pub const READ_FAMILY: &str = "Inter";
/// Proportional UI strikes. Their 16 and 14 pixel grids fit both 1x and 2x displays.
pub const UI_FAMILY: &str = "Cedar Pixel";
pub const MINI_FAMILY: &str = "Cedar Pixel Mini";
pub const UI_FONTS: [&[u8]; 3] = [
    include_bytes!("../../assets/fonts/CedarPixel-Regular.ttf"),
    include_bytes!("../../assets/fonts/CedarPixel-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/CedarPixelMini-Regular.ttf"),
];
/// The typeface of titles: Departure Mono made heavier and set on its own widths by
/// `scripts/make-display-font.py`.
pub const DISPLAY_FONT: &[u8] = include_bytes!("../../assets/fonts/CedarDisplay.ttf");

/// Departure Mono's native size: 550 units per em and 50 units per font pixel.
const GRID_PX: f32 = 11.0;

/// The colours of tags, the same in every skin.
const TAGS: [&str; 8] = ["#B5461C", "#2F6E62", "#7A5AA8", "#8A6A1E", "#3D6FA8", "#A83D5E", "#5E7A2F", "#5E6B66"];

/// The colours of a board as they are on the ground of a map: a dark ink, then those of tags.
pub fn board_colors() -> Vec<[u8; 3]> {
    std::iter::once("#2B2440").chain(TAGS).map(|s| std::array::from_fn(|k| u8::from_str_radix(&s[1 + k * 2..3 + k * 2], 16).unwrap_or(0))).collect()
}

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

/// The skins, the default first. Twilight is dark all over, with mint for what is active. The
/// others are a dark frame around light paper with one hot accent, in the manner of 16-bit
/// console games. The palettes are CedarHub's own.
pub const SKINS: [Skin; 7] = [
    Skin { id: "twilight", label: "Twilight", colors: [
        "#0F112B", "#12142F", "#343A66", "#181B3A", "#5A619A", "#4A5088", "#F8F5E8", "#ABB0DA", "#F8EFD2", "#181B3A", "#F8F5E8",
        "#ABB0DA", "#252A52", "#11132E", "#93EFC1", "#A6F5CE", "#93EFC1", "#29474A", "#F2BE5C", "#B9822F", "#2C3168", "#20244F"] },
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
    /// Lines on paper: boxes, dividers.
    pub edge: Color,
    pub ridge: [Color; 2],
    /// The same as `0xRRGGBB`, for pictures drawn pixel by pixel.
    pub ridge_rgb: [u32; 2],
    /// The fills of tag chips, by the tag's colour number. Paper-coloured text reads on each.
    pub tags: [Color; 8],
    /// What the text on a tag chip is drawn in, in every skin.
    pub on_tag: Color,
    /// The working surfaces are dark too (Twilight, or a skin of one's own).
    pub dark_paper: bool,
    /// Meanings that keep their colour in every skin: errors and overdue things, warnings,
    /// information, what is done, and a second, quiet accent. Readable on the dark frame.
    pub danger: Color,
    pub warn: Color,
    pub info: Color,
    pub good: Color,
    pub violet: Color,
    /// The same for text on paper, which may be light.
    pub paper_danger: Color,
    pub paper_warn: Color,
    pub paper_good: Color,
    pub paper_violet: Color,
    /// Small pixel strike: hints and metadata.
    pub small: TextStyle,
    /// Menu strike: body and labels.
    pub body: TextStyle,
    /// Semibold menu strike: names of things, the word on a button.
    pub strong: TextStyle,
    /// Spaced small strike: the caption of a group, in capitals.
    pub caption: TextStyle,
    /// The same two for texts: what is written in the editor and read in its preview. They have a
    /// typeface of their own ([`Theme::set_fonts`]).
    pub read: TextStyle,
    pub read_strong: TextStyle,
    /// Cedar Display 22 pt: titles of panels and cards.
    pub heading: TextStyle,
    /// Cedar Display 16.5 pt: titles of cards.
    pub card: TextStyle,
    /// Cedar Display 33 pt: the name of the project.
    pub display: TextStyle,
    /// Departure Mono 16.5 pt and 11 pt: counters, code, hashes, keys.
    pub mono: TextStyle,
    pub mono_small: TextStyle,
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
        let read = |size: f32, weight: f32, lh: f32| TextStyle::new(size, weight).family(Family::Named(READ_FAMILY)).lh(lh);
        let menu = |weight| TextStyle::new(16.0, weight).family(Family::Named(UI_FAMILY)).lh(22.0);
        let mini = TextStyle::new(14.0, 400.0).family(Family::Named(MINI_FAMILY)).lh(16.0);
        let title = |pt: f32, lh: f32| TextStyle { weight: 700.0, ..style(pt, lh) };
        let c = |i: usize| hex(p[i]);
        // Paper darker than its ink: the colours with a meaning are the bright ones there too.
        let dark_paper = luminance(p[9]) < luminance(p[10]);
        let on_paper = |bright: &str, deep: &str| hex(if dark_paper { bright } else { deep });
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
            edge: if dark_paper { c(5) } else { c(11).alpha(0.6) },
            ridge: [c(20), c(21)],
            ridge_rgb: [20, 21].map(|i: usize| u32::from_str_radix(p[i].trim_start_matches('#'), 16).unwrap_or(0)),
            tags: TAGS.map(hex),
            on_tag: hex("#FFF8EA"),
            dark_paper,
            danger: hex("#FF8A9B"),
            warn: hex("#FFD979"),
            info: hex("#83B9F5"),
            good: hex("#87E6AD"),
            violet: hex("#C0B0F8"),
            paper_danger: on_paper("#FF8A9B", "#A62639"),
            paper_warn: on_paper("#FFD979", "#7A5200"),
            paper_good: on_paper("#87E6AD", "#1F6B42"),
            paper_violet: on_paper("#C0B0F8", "#5A3FA8"),
            small: mini,
            body: menu(400.0),
            strong: menu(600.0),
            caption: mini.tracking(1.0),
            read: read(15.0, 400.0, 22.0),
            read_strong: read(15.0, 600.0, 22.0),
            mono: style(16.5, 22.0),
            mono_small: style(11.0, 16.0),
            card: title(16.5, 22.0),
            heading: title(22.0, 33.0),
            display: title(33.0, 44.0),
            window: (1440.0, 900.0),
        }
    }

    /// Empty choices keep the window in Cedar Pixel and text in Inter.
    pub fn set_fonts(&mut self, ui: &str, text: &str) {
        let scale = self.scale;
        let set = |style: &mut TextStyle, name: &'static str, pixels: f32| {
            style.family = Family::Named(name);
            if name == FAMILY {
                style.size = snap_size(pixels, scale);
            } else if name == UI_FAMILY {
                style.size = 16.0;
            }
        };
        if let Some(ui) = crate::fonts::family(ui).filter(|&face| face != UI_FAMILY) {
            for (style, size, pixels) in [(&mut self.small, 12.5, 11.0), (&mut self.caption, 12.5, 11.0), (&mut self.body, 15.0, 16.5), (&mut self.strong, 15.0, 16.5)] {
                style.size = size;
                set(style, ui, pixels);
            }
        }
        if let Some(text) = crate::fonts::family(text) {
            for style in [&mut self.read, &mut self.read_strong] {
                set(style, text, 16.5);
            }
        }
    }

    /// One pixel of the pixel art: 1.5 points on a Retina screen, always whole device pixels.
    pub fn dot(&self) -> f32 {
        dot(self.scale)
    }

    /// A panel: one line with pixel-cut corners around `inner`. Fills its parent; see
    /// [`Theme::frame_fit`] for one sized by its content.
    pub fn frame(&self, line: Color, fill: Color, inner: El) -> El {
        let d = self.dot();
        el().cut(fill, line).padding(d).grow(1.0).min_h(0.0).h_full()
            .child(col().grow(1.0).w_full().min_h(0.0).child(inner))
    }

    /// [`Theme::frame`] as tall as `inner`, for dialogs and menus. It never grows past the
    /// window: what does not fit scrolls inside the frame, so a long text or list can always
    /// be read and the buttons below it reached.
    pub fn frame_fit(&self, line: Color, fill: Color, inner: El) -> El {
        let room = (self.window.1 - 66.0).max(220.0);
        let bar = ScrollBarStyle::native(self.line_dim, self.muted).inside().webkit_parts(10.0, 2.0, 4.0).min_thumb(33.0);
        col().w_full().cut(fill, line).padding(self.dot())
            .child(col().key("dialog-scroll").w_full().max_h(room).scroll(ScrollSpec { stick_bottom: false }).child(inner).scroll_bar_styled(bar))
    }
}

/// How bright a `#RRGGBB` colour is, roughly (0 to 1).
fn luminance(hex: &str) -> f32 {
    (contrast(hex, "#000000") * 0.05 - 0.05).clamp(0.0, 1.0)
}

/// One pixel of the pixel art in points: 1.5, snapped to whole device pixels.
pub fn dot(scale: f32) -> f32 {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    (1.5 * scale).round().max(1.0) / scale
}

/// Boxes with pixel-cut corners.
pub trait Cut {
    /// Fills the box with `fill` inside a line of `line`, with corners cut in two steps of a
    /// pixel. Painted under the content; a clear colour paints nothing.
    fn cut(self, fill: Color, line: Color) -> El;
    /// [`Cut::cut`] that lights up under the pointer and dims while pressed.
    fn hot(self, t: &Theme) -> El;
}

impl Cut for El {
    fn cut(self, fill: Color, line: Color) -> El {
        self.shape_with(move |[w, h], scale| {
            let d = dot(scale);
            let mut s = Shape::new();
            if w < d * 5.0 || h < d * 5.0 {
                return s.rect([0.0, 0.0, w, h], fill);
            }
            if fill.a > 0.0 {
                s = s.rect([d * 2.0, 0.0, w - d * 4.0, d], fill)
                    .rect([d, d, w - d * 2.0, d], fill)
                    .rect([0.0, d * 2.0, w, h - d * 4.0], fill)
                    .rect([d, h - d * 2.0, w - d * 2.0, d], fill)
                    .rect([d * 2.0, h - d, w - d * 4.0, d], fill);
            }
            if line.a > 0.0 {
                s = s.rect([d * 2.0, 0.0, w - d * 4.0, d], line)
                    .rect([d * 2.0, h - d, w - d * 4.0, d], line)
                    .rect([0.0, d * 2.0, d, h - d * 4.0], line)
                    .rect([w - d, d * 2.0, d, h - d * 4.0], line);
                for (x, y) in [(d, d), (w - d * 2.0, d), (d, h - d * 2.0), (w - d * 2.0, h - d * 2.0)] {
                    s = s.rect([x, y, d, d], line);
                }
            }
            s
        })
    }

    fn hot(self, t: &Theme) -> El {
        let _ = t;
        self.hover_brightness(1.22).press_brightness(0.86)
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
        let text = SKINS[2].colors.join(",");
        let own = parse_palette(&text).unwrap();
        assert_eq!(own[0], SKINS[2].colors[0]);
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
