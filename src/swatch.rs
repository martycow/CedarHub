//! The colours of a picture: its main colours found by median cut, and a skin made of them.

/// How many colours a picture's palette has at most.
pub const COLORS: usize = 8;

pub type Rgb = [u8; 3];

/// `#RRGGBB`.
pub fn hex(c: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// How light a colour is, 0 to 1 (relative luminance of sRGB).
pub fn light(c: Rgb) -> f32 {
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// How far a colour is from grey, 0 to 255.
fn vivid(c: Rgb) -> u8 {
    c.iter().max().unwrap() - c.iter().min().unwrap()
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round().clamp(0.0, 255.0) as u8)
}

/// The main colours of an RGBA picture, up to `count`, the ones that cover the most first.
/// Pixels that are mostly transparent do not count. The picture is sampled on a grid of at
/// most 96 x 96 points, then the points are split by median cut: the box with the widest
/// channel is cut at its median until there are `count` boxes, and each gives its average.
pub fn palette(width: u32, height: u32, rgba: &[u8], count: usize) -> Vec<Rgb> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || rgba.len() < w * h * 4 || count == 0 {
        return Vec::new();
    }
    let step = (w.max(h) / 96).max(1);
    let mut points: Vec<Rgb> = Vec::new();
    for y in (0..h).step_by(step) {
        for x in (0..w).step_by(step) {
            let p = &rgba[(y * w + x) * 4..(y * w + x) * 4 + 4];
            if p[3] >= 128 {
                points.push([p[0], p[1], p[2]]);
            }
        }
    }
    if points.is_empty() {
        return Vec::new();
    }
    let spread = |b: &[Rgb]| -> (usize, u8) {
        (0..3).map(|ch| {
            let (lo, hi) = b.iter().fold((255u8, 0u8), |(lo, hi), p| (lo.min(p[ch]), hi.max(p[ch])));
            (ch, hi - lo)
        }).max_by_key(|(_, range)| *range).unwrap()
    };
    let mut boxes: Vec<Vec<Rgb>> = vec![points];
    while boxes.len() < count {
        // The box to cut: the widest one that still holds two different points.
        let Some((at, (channel, _))) = boxes.iter().enumerate().map(|(i, b)| (i, spread(b))).filter(|(_, (_, range))| *range > 0).max_by_key(|(i, (_, range))| (*range as usize) * boxes[*i].len().min(4096)) else { break };
        let mut cut = boxes.swap_remove(at);
        cut.sort_unstable_by_key(|p| p[channel]);
        // Cut between two different values nearest the middle, so equal points stay together.
        let mid = cut.len() / 2;
        let differs = |i: usize| cut[i][channel] != cut[i - 1][channel];
        let split = (mid.max(1)..cut.len()).find(|&i| differs(i)).or_else(|| (1..mid.max(1)).rev().find(|&i| differs(i)));
        match split {
            Some(i) if i > 0 => {
                let rest = cut.split_off(i);
                boxes.push(cut);
                boxes.push(rest);
            }
            _ => {
                boxes.push(cut);
                break;
            }
        }
    }
    boxes.sort_by_key(|b| std::cmp::Reverse(b.len()));
    let mut out: Vec<Rgb> = Vec::new();
    for b in boxes {
        let sum = b.iter().fold([0u64; 3], |acc, p| [acc[0] + p[0] as u64, acc[1] + p[1] as u64, acc[2] + p[2] as u64]);
        let color: Rgb = std::array::from_fn(|i| (sum[i] / b.len() as u64) as u8);
        if !out.contains(&color) {
            out.push(color);
        }
    }
    out
}

/// The 22 colours of a skin (in the order of `ui::theme::NAMES`) made from a picture's
/// colours: a dark frame from its darkest colour, paper from its lightest, the accent from
/// its most vivid one. The dark and the light are pushed apart so that text stays readable.
pub fn skin(colors: &[Rgb]) -> Option<[String; 22]> {
    let darkest = *colors.iter().min_by(|a, b| light(**a).total_cmp(&light(**b)))?;
    let lightest = *colors.iter().max_by(|a, b| light(**a).total_cmp(&light(**b)))?;
    let accent = *colors.iter().max_by_key(|c| vivid(**c))?;
    let second = *colors.iter().filter(|c| **c != accent).max_by_key(|c| vivid(**c)).unwrap_or(&accent);
    let (black, white) = ([0, 0, 0], [255, 255, 255]);
    // The frame is dark and the paper light whatever the picture holds.
    let mut dark = darkest;
    while light(dark) > 0.012 {
        dark = mix(dark, black, 0.2);
    }
    let mut paper = lightest;
    while light(paper) < 0.8 {
        paper = mix(paper, white, 0.2);
    }
    // The accent sits on paper and on the dark frame: mid lightness.
    let mut hot = if vivid(accent) < 40 { [196, 82, 42] } else { accent };
    while light(hot) > 0.15 {
        hot = mix(hot, black, 0.12);
    }
    while light(hot) < 0.07 {
        hot = mix(hot, white, 0.12);
    }
    let mut glow = mix(hot, white, 0.35);
    while light(glow) < 0.3 {
        glow = mix(glow, white, 0.15);
    }
    let mut tint = if vivid(second) < 40 { glow } else { second };
    while light(tint) < 0.35 {
        tint = mix(tint, white, 0.15);
    }
    let ink = mix(dark, black, 0.4);
    let colors: [Rgb; 22] = [
        dark,                      // Window
        mix(dark, black, 0.3),     // Bars
        mix(dark, paper, 0.28),    // Bar line
        mix(dark, paper, 0.07),    // Panel
        mix(dark, paper, 0.6),     // Line
        mix(dark, paper, 0.28),    // Dim line
        mix(paper, white, 0.5),    // Text
        mix(dark, paper, 0.72),    // Muted text
        mix(paper, tint, 0.35),    // Titles
        paper,                     // Paper
        ink,                       // Ink
        mix(ink, paper, 0.3),      // Muted ink
        mix(paper, ink, 0.22),     // Paper line
        mix(paper, white, 0.45),   // Paper inset
        hot,                       // Accent
        glow,                      // Bright accent
        tint,                      // Focus
        mix(dark, paper, 0.12),    // Selected
        tint,                      // Folder
        mix(tint, black, 0.3),     // Folder shade
        mix(dark, paper, 0.2),     // Ridge 1
        mix(dark, paper, 0.3),     // Ridge 2
    ];
    Some(colors.map(hex))
}

/// The palette as the text of a design block.
pub fn block_text(source: &str, colors: &[Rgb]) -> String {
    let mut out = format!("Colours taken from `{source}`.\n\n| Colour | Hex |\n|---|---|\n");
    for (i, c) in colors.iter().enumerate() {
        out.push_str(&format!("| {} | `{}` |\n", i + 1, hex(*c)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(parts: &[(Rgb, usize)]) -> (u32, u32, Vec<u8>) {
        let mut rgba = Vec::new();
        for (c, n) in parts {
            for _ in 0..*n {
                rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        ((rgba.len() / 4 / 10) as u32, 10, rgba)
    }

    #[test]
    fn the_main_colours_come_out_most_common_first() {
        let (w, h, rgba) = picture(&[([10, 20, 30], 500), ([240, 230, 200], 300), ([200, 40, 30], 200)]);
        let found = palette(w, h, &rgba, COLORS);
        assert_eq!(found, [[10, 20, 30], [240, 230, 200], [200, 40, 30]]);
        assert_eq!(hex(found[2]), "#C8281E");
        // Transparent pixels do not count, and a picture with nothing to see has no colours.
        let clear: Vec<u8> = (0..400).flat_map(|_| [255, 0, 0, 0]).collect();
        assert!(palette(20, 20, &clear, COLORS).is_empty());
        assert!(palette(0, 0, &[], COLORS).is_empty());
        // More colours than asked for are merged, never more returned.
        let many: Vec<(Rgb, usize)> = (0..40).map(|i| ([(i * 6) as u8, (255 - i * 5) as u8, (i * 3) as u8], 25)).collect();
        let (w, h, rgba) = picture(&many);
        assert_eq!(palette(w, h, &rgba, 6).len(), 6);
    }

    #[test]
    fn a_skin_from_a_picture_keeps_text_readable() {
        let made = skin(&[[90, 80, 70], [120, 110, 100], [150, 60, 50]]).unwrap();
        let refs: Vec<&str> = made.iter().map(String::as_str).collect();
        let colors: [&str; 22] = refs.try_into().unwrap();
        assert_eq!(crate::ui::theme::issues(&colors), Vec::<String>::new(), "{made:?}");
        assert!(made.iter().all(|c| crate::ui::theme::valid_hex(c).is_some()));
        // Whatever the picture holds: one colour, only light, only dark, loud colours.
        for colors in [vec![[255, 255, 255]], vec![[0, 0, 0]], vec![[255, 0, 0], [0, 255, 0], [0, 0, 255]], vec![[250, 240, 10], [20, 200, 220]], vec![[128, 128, 128]], vec![[255, 0, 255], [255, 255, 0]]] {
            let made = skin(&colors).unwrap();
            let refs: Vec<&str> = made.iter().map(String::as_str).collect();
            let all: [&str; 22] = refs.try_into().unwrap();
            assert_eq!(crate::ui::theme::issues(&all), Vec::<String>::new(), "{colors:?} gave {made:?}");
        }
        assert!(skin(&[]).is_none());
    }
}
