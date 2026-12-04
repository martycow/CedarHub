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
    pub fn new(scale: f32) -> Theme {
        let style = |pt: f32, lh: f32| {
            let size = snap_size(pt, scale);
            TextStyle::new(size, 400.0).family(Family::Named(FAMILY)).lh(lh.max(size.ceil()))
        };
        Theme {
            scale,
            bg: hex("#16292A"),
            bar: hex("#122222"),
            bar_line: hex("#2C4C48"),
            panel: hex("#1D3838"),
            line: hex("#7FA595"),
            line_dim: hex("#4A6E66"),
            text: hex("#F2E9D4"),
            muted: hex("#9CC2B2"),
            title: hex("#B8E3B4"),
            paper: hex("#F2E9D4"),
            ink: hex("#1A1F1E"),
            ink_muted: hex("#5E6B66"),
            paper_line: hex("#E8DCC0"),
            paper_inset: hex("#F7F0DF"),
            accent: hex("#B5461C"),
            accent_hi: hex("#E2662A"),
            focus: hex("#E8B84A"),
            selected: hex("#24443F"),
            folder: hex("#E8C060"),
            folder_shade: hex("#B8913A"),
            ridge: [hex("#3E6E62"), hex("#2F5A52")],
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
    use super::snap_size;

    #[test]
    fn sizes_land_on_the_font_grid() {
        for pt in [11.0, 16.5, 22.0, 33.0] {
            assert_eq!(snap_size(pt, 2.0), pt);
        }
        assert_eq!(snap_size(16.5, 1.0), 22.0);
        assert_eq!(snap_size(11.0, 1.0), 11.0);
    }
}
