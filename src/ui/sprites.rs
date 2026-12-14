//! Pixel art drawn as small pictures: the icons of the sidebar and of cards, the sleeping
//! opossum, and the twilight forest of the banner. The sprites are text files with a letter per
//! pixel (`assets/pixel/`); the forest is drawn by rules from a seed, so it has any width. All of
//! it is CedarHub's own and has nothing to do with the assets of the game.

use std::cell::RefCell;
use std::collections::HashMap;

use rune::{El, ImageFilter, Pixels, SurfaceFit, el};

const ICONS: &str = include_str!("../../assets/pixel/icons.txt");
const OPOSSUM: &str = include_str!("../../assets/pixel/opossum.txt");

/// The colours of the letters. The same in every skin: the sprites carry their own light.
const COLORS: [(char, u32); 26] = [
    ('K', 0x1A1230), ('W', 0xF8F5E8), ('w', 0xCFCBEA), ('g', 0x9A93B8), ('G', 0x5E5880), ('R', 0xD9574E), ('r', 0x9A3440),
    ('O', 0xF08A6A), ('Y', 0xFFD070), ('y', 0xD99A3C), ('b', 0x8A5236), ('B', 0x5A3430), ('P', 0x9A7BEA), ('p', 0xC4B0FA),
    ('D', 0x5F48A8), ('M', 0x93EFC1), ('m', 0x4FA37C), ('N', 0x245848), ('S', 0x6FB6F0), ('s', 0x3E6FB8), ('I', 0xF5A6A8),
    ('i', 0xC86E7C), ('a', 0x2C2F63), ('A', 0x22254F), ('e', 0xFF5A4E), ('c', 0xFFB35C),
];

fn rgb(letter: char) -> Option<[u8; 3]> {
    COLORS.iter().find(|(c, _)| *c == letter).map(|(_, v)| [(v >> 16) as u8, (v >> 8) as u8, *v as u8])
}

/// The rows of the sprite `name` of the icon file.
fn rows(name: &str) -> Vec<&'static str> {
    ICONS.split("# ").find(|part| part.lines().next() == Some(name)).map(|part| part.lines().skip(1).filter(|l| !l.is_empty()).collect()).unwrap_or_default()
}

fn picture(rows: &[&str]) -> Pixels {
    let (w, h) = (rows.first().map_or(1, |r| r.chars().count()), rows.len().max(1));
    let mut rgba = vec![0; w * h * 4];
    for (y, row) in rows.iter().enumerate() {
        for (x, letter) in row.chars().enumerate() {
            if let Some([r, g, b]) = rgb(letter) {
                rgba[(y * w + x) * 4..][..4].copy_from_slice(&[r, g, b, 255]);
            }
        }
    }
    Pixels::from_rgba(w as u32, h as u32, rgba)
}

thread_local! {
    /// Each picture is made once.
    static MADE: RefCell<HashMap<String, Pixels>> = RefCell::new(HashMap::new());
}

fn made(key: &str, make: impl FnOnce() -> Pixels) -> Pixels {
    if let Some(found) = MADE.with(|m| m.borrow().get(key).cloned()) {
        return found;
    }
    let pixels = make();
    MADE.with(|m| m.borrow_mut().insert(key.to_string(), pixels.clone()));
    pixels
}

fn shown(pixels: &Pixels, w: f32, h: f32) -> El {
    el().size(w, h).a11y_hidden().pixels_fit(pixels, SurfaceFit::Fill).image_filter(ImageFilter::Nearest)
}

/// The 16 x 16 sprite `name`, about `pt` points wide: a pixel of it covers whole device pixels.
pub fn sprite(name: &str, pt: f32, scale: f32) -> El {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let side = (pt * scale / 16.0).round().max(1.0) * 16.0 / scale;
    shown(&made(name, || picture(&rows(name))), side, side)
}

/// The sprite of a folder every project has (`workspace::REQUIRED_DIRS`, and `PreProduction`
/// that holds two of them).
pub fn folder(rel: &std::path::Path) -> &'static str {
    match rel.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).as_deref() {
        Some("art") => "folder-art",
        Some("docs") => "folder-docs",
        Some("game") => "folder-game",
        Some("preproduction") => "folder-preproduction",
        Some("concept") => "folder-concept",
        Some("references") => "folder-references",
        Some("screenshots") => "folder-screenshots",
        _ => "files",
    }
}

/// The sleeping opossum of empty places, `px` points a pixel.
pub fn opossum(px: f32) -> El {
    let rows: Vec<&str> = OPOSSUM.lines().filter(|l| !l.is_empty()).collect();
    let (w, h) = (rows[0].len() as f32 * px, rows.len() as f32 * px);
    shown(&made(":opossum", || picture(&rows)), w, h)
}

/// A small generator of even numbers: the forest is the same at every start.
pub(crate) struct Dice(u32);

impl Dice {
    pub(crate) fn new(seed: u32) -> Dice {
        Dice(seed.max(1))
    }
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
    pub(crate) fn upto(&mut self, n: u32) -> i32 {
        (self.next() % n.max(1)) as i32
    }
}

/// A picture that is drawn into another one: clear pixels have no colour.
pub(crate) struct Bitmap {
    w: usize,
    h: usize,
    px: Vec<[u8; 4]>,
}

impl Bitmap {
    /// The colour at a place from 0 to 1 across and down.
    pub(crate) fn at(&self, x: f32, y: f32) -> Option<[u8; 3]> {
        if !(0.0..1.0).contains(&x) || !(0.0..1.0).contains(&y) {
            return None;
        }
        let [r, g, b, a] = self.px[(y * self.h as f32) as usize * self.w + (x * self.w as f32) as usize];
        (a > 0).then_some([r, g, b])
    }
}

/// A pine alone; there are three.
pub(crate) fn tree(n: u32) -> Bitmap {
    let (mut c, mut dice) = (Canvas::new(17, 27), Dice(0x7EE5 + n * 77));
    c.pine(8, 26, 25, if n == 2 { 0x24523F } else { 0x183A30 }, [0x4FA37C, 0x6FBF8A, 0x5FB084][n as usize % 3], &mut dice);
    c.bitmap()
}

/// The 16 x 16 sprite `name`.
pub(crate) fn icon(name: &str) -> Bitmap {
    let rows = rows(name);
    let w = rows.first().map_or(1, |r| r.chars().count());
    let px = rows.iter().flat_map(|r| r.chars()).map(|c| rgb(c).map_or([0; 4], |[r, g, b]| [r, g, b, 255])).collect::<Vec<_>>();
    if px.is_empty() { Bitmap { w: 1, h: 1, px: vec![[0; 4]] } } else { Bitmap { w, h: px.len() / w, px } }
}

/// The picture of a lake or a waterfall, as [`land`] shows it.
pub(crate) fn land_bitmap(kind: &str, w: f32, h: f32) -> Bitmap {
    let px = if w * h > 1_500_000.0 { 4.0 } else { 2.0 };
    let (w, h) = ((w / px).round().max(12.0) as i32, (h / px).round().max(12.0) as i32);
    if kind == "lake" { lake(w, h) } else { fall(w, h) }.bitmap()
}

/// A canvas of colours with a clear ground.
struct Canvas {
    w: i32,
    h: i32,
    px: Vec<[u8; 4]>,
}

impl Canvas {
    fn new(w: i32, h: i32) -> Canvas {
        Canvas { w, h, px: vec![[0; 4]; (w * h) as usize] }
    }
    fn bitmap(self) -> Bitmap {
        Bitmap { w: self.w as usize, h: self.h as usize, px: self.px }
    }
    fn dot(&mut self, x: i32, y: i32, c: u32) {
        if (0..self.w).contains(&x) && (0..self.h).contains(&y) {
            self.px[(y * self.w + x) as usize] = [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255];
        }
    }
    fn bar(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.dot(xx, yy, c);
            }
        }
    }
    /// A pine with its foot at (`x`, `y`): tiers that widen downwards, lit from the left.
    fn pine(&mut self, x: i32, y: i32, tall: i32, dark: u32, light: u32, dice: &mut Dice) {
        let crown = tall - tall / 10 - 1;
        self.bar(x, y - tall, 1, tall, dark);
        for i in 0..crown {
            let tier = 5 + tall / 12;
            let wide = (i * tall / 3 / crown.max(1)) * 2 / 3 + (i % tier) * tall / 9 / tier + i32::from(i > 2);
            let (l, r) = (wide - dice.upto(2), wide - dice.upto(2));
            let yy = y - tall + i;
            self.bar(x - l.max(0), yy, l.max(0) + r.max(0) + 1, 1, dark);
            if i % tier < tier - 1 && wide > 1 {
                for k in 0..wide / 2 {
                    if dice.upto(3) > 0 {
                        self.dot(x - wide + 1 + k, yy, light);
                    }
                }
            }
        }
    }
    /// A far ridge of hills with `top(x)` as its line.
    fn ridge(&mut self, top: impl Fn(i32) -> i32, c: u32) {
        for x in 0..self.w {
            let from = top(x);
            self.bar(x, from, 1, self.h - from, c);
        }
    }
    /// The radio tower: two legs that close in, cross bars, and the red light.
    fn tower(&mut self, x: i32, foot: i32, tall: i32, c: u32) {
        let half = (tall / 9).max(2);
        for i in 0..tall {
            let at = half * (tall - i) / tall;
            let y = foot - i;
            self.dot(x - at, y, c);
            self.dot(x + at, y, c);
            let step = 6;
            if i % step == 0 {
                self.bar(x - at, y, at * 2 + 1, 1, c);
            } else if at > 0 {
                // The braces go to and fro between the bars.
                let k = (i % step) * at * 2 / step;
                self.dot(if (i / step) % 2 == 0 { x - at + k } else { x + at - k }, y, c);
            }
        }
        self.bar(x, foot - tall - 5, 1, 6, c);
    }
    fn light(&mut self, x: i32, y: i32) {
        for (dx, dy, c) in [(-1, -1, 0x8A3350), (0, -2, 0xB83E54), (1, -1, 0x8A3350), (-2, 0, 0xB83E54), (2, 0, 0xB83E54), (0, 2, 0xB83E54), (-1, 1, 0x8A3350), (1, 1, 0x8A3350)] {
            self.dot(x + dx, y + dy, c);
        }
        for (dx, dy) in [(-1, 0), (0, -1), (1, 0), (0, 1)] {
            self.dot(x + dx, y + dy, 0xFF5A4E);
        }
        self.dot(x, y, 0xFFF0D8);
    }
    /// The station: a low house with two warm windows.
    fn house(&mut self, x: i32, y: i32, wall: u32, roof: u32) {
        self.bar(x, y - 8, 19, 8, wall);
        for i in 0..4 {
            self.bar(x - 2 + i, y - 9 - i, 23 - i * 2, 1, roof);
        }
        self.bar(x + 15, y - 15, 2, 4, roof);
        for at in [3, 10] {
            self.bar(x + at, y - 6, 5, 4, 0xFFC868);
            self.bar(x + at, y - 3, 5, 1, 0xE8923E);
            self.bar(x + at + 2, y - 6, 1, 4, 0x7A4030);
        }
    }
    fn pixels(self) -> Pixels {
        Pixels::from_rgba(self.w as u32, self.h as u32, self.px.concat())
    }
}

/// A wavy line from a few sines, between 0 and 1.
fn wave(x: i32, seed: f32) -> f32 {
    let x = x as f32;
    ((x * 0.021 + seed).sin() + (x * 0.047 + seed * 2.3).sin() * 0.6 + (x * 0.11 + seed * 4.1).sin() * 0.25) / 3.7 + 0.5
}

/// The banner: a twilight sky over mountains, mist and pines, with the radio tower at the right.
fn twilight(w: i32, h: i32) -> Pixels {
    let mut c = Canvas::new(w, h);
    let mut dice = Dice(0x2C1B_77A5);
    // The sky in bands, with the next band strewn in as dots where they meet.
    let sky = [0x1B1F4B, 0x22265A, 0x2E2C69, 0x403476, 0x593F82, 0x77498A, 0x9C578C, 0xC56C87, 0xE98A82, 0xF7AC86];
    let horizon = h * 68 / 100;
    for y in 0..h {
        let at = (y * sky.len() as i32 * 8 / horizon.max(1)).min(sky.len() as i32 * 8 - 1);
        let (band, part) = ((at / 8) as usize, at % 8);
        for x in 0..w {
            let weave = [[0, 4, 1, 5], [6, 2, 7, 3]][(y % 2) as usize][(x % 4) as usize];
            let band = if part > weave { band + 1 } else { band };
            c.dot(x, y, sky[band.min(sky.len() - 1)]);
        }
    }
    for _ in 0..w / 9 {
        let (x, y) = (dice.upto(w as u32), dice.upto((h * 2 / 5) as u32));
        c.dot(x, y, if dice.upto(3) == 0 { 0xF8F5E8 } else { 0x8C8CC8 });
    }
    // Long thin clouds that catch the light from below.
    for _ in 0..w / 34 {
        let (x, y, long) = (dice.upto(w as u32), h * 22 / 100 + dice.upto((h * 30 / 100) as u32), 12 + dice.upto(34));
        c.bar(x + 4, y - 1, long - 9, 1, 0x8A5A98);
        c.bar(x, y, long, 1, 0xA8649A);
        c.bar(x + 3, y + 1, long - 5, 1, 0xF09A94);
    }
    // The mountain, its lit side and its snow.
    let (peak, top) = (w * 56 / 100, h * 36 / 100);
    let side = |x: i32, seed: f32| top + ((x - peak).abs() as f32 * 0.42) as i32 + ((x as f32 * 0.7 + seed).sin() * 1.6) as i32;
    c.ridge(|x| side(x, 0.0).min(h * 58 / 100 + (wave(x, 5.0) * 8.0) as i32), 0x4A4585);
    for y in top..top + h * 16 / 100 {
        for x in peak - w / 6..peak + w / 6 {
            if y >= side(x, 0.0) && (x + y) % 5 != 0 && y - side(x, 0.0) < 5 - (x - peak).abs() / 9 {
                c.dot(x, y, if x < peak { 0xE8B4C4 } else { 0x9C86C0 });
            }
        }
    }
    c.ridge(|x| h * 60 / 100 - (wave(x, 1.0) * h as f32 * 0.14) as i32, 0x3C3A78);
    // Mist between the ridges.
    for (i, color) in [0x5A5596, 0x6A62A2, 0x5A5596].into_iter().enumerate() {
        c.ridge(|x| h * 62 / 100 + i as i32 * 2 - (wave(x, 7.0 + i as f32) * 5.0) as i32, color);
    }
    c.ridge(|x| h * 70 / 100 - (wave(x, 3.0) * h as f32 * 0.12) as i32, 0x2C3068);
    for x in (0..w).step_by(3) {
        let foot = h * 72 / 100 - (wave(x, 3.0) * h as f32 * 0.12) as i32;
        let tall = 5 + dice.upto(8);
        c.pine(x, foot + 2, tall, 0x2C3068, 0x363B78, &mut dice);
    }
    c.ridge(|x| h * 82 / 100 - (wave(x, 9.0) * h as f32 * 0.10) as i32, 0x1C2150);
    for x in (0..w).step_by(7) {
        let tall = h / 8 + dice.upto((h / 6) as u32);
        c.pine(x + dice.upto(5), h * 86 / 100 - (wave(x, 9.0) * h as f32 * 0.08) as i32 + 2, tall, 0x1A1F4C, 0x2A3166, &mut dice);
    }
    // The hill at the right with the tower and the station.
    let (mast, hill) = (w * 85 / 100, h * 74 / 100);
    c.tower(mast, hill + 1, h * 58 / 100, 0x141638);
    c.light(mast, hill - h * 58 / 100 - 5);
    c.ridge(|x| hill + (((x - mast).abs() as f32 / w as f32).powi(2) * 9.0 * h as f32) as i32 + (wave(x * 3, 2.0) * 3.0) as i32, 0x141638);
    c.house(mast - 29, hill + 3, 0x3A2A4C, 0x1E1A3C);
    // The near pines stand at both edges and leave the middle open.
    for _ in 0..w / 9 {
        let x = dice.upto(w as u32);
        let edge = (x - w / 2).abs() as f32 / (w as f32 / 2.0);
        if (x - mast).abs() < 34 || edge < 0.35 {
            continue;
        }
        let tall = (h as f32 * (0.18 + edge * edge * 0.62)) as i32 + dice.upto((h / 8) as u32);
        c.pine(x, h + 3, tall, 0x0C0F28, 0x1B2348, &mut dice);
    }
    c.ridge(|x| h - 4 - (wave(x * 2, 4.0) * 5.0) as i32, 0x0C0F28);
    c.pixels()
}

/// The banner's picture for a box of `w` x `h` points, two points a pixel.
pub fn banner(w: f32, h: f32) -> El {
    // Steps of 32 points: a window that is being resized does not draw it anew at every width.
    let (gw, gh) = ((w / 64.0).ceil().clamp(4.0, 60.0) as i32 * 32, (h / 2.0).ceil().clamp(20.0, 260.0) as i32);
    shown(&made(&format!(":banner {gw} {gh}"), || twilight(gw, gh)), gw as f32 * 2.0, gh as f32 * 2.0)
}

/// A low strip of forest in two colours of the skin, for the foot of a calm screen.
pub fn treeline(w: f32, far: u32, near: u32) -> El {
    let gw = (w / 64.0).ceil().clamp(4.0, 60.0) as i32 * 32;
    let gh = 30;
    let pixels = made(&format!(":trees {gw} {far} {near}"), || {
        let mut c = Canvas::new(gw, gh);
        let mut dice = Dice(0x51A7_0D13);
        c.ridge(|x| gh - 5 - (wave(x, 2.0) * 8.0) as i32, far);
        for x in (0..gw).step_by(11) {
            let tall = 6 + dice.upto(17);
            c.pine(x + dice.upto(7), gh, tall, if tall > 13 { near } else { far }, if tall > 13 { near } else { far }, &mut dice);
        }
        c.pixels()
    });
    shown(&pixels, gw as f32 * 2.0, gh as f32 * 2.0)
}

/// A wood seen from above and a little from the south, `w` x `h` pixels, with a ragged edge.
fn wood(w: i32, h: i32) -> Pixels {
    let (mut c, mut dice) = (Canvas::new(w, h), Dice(0x5EED));
    // The floor, with an edge that goes in and out.
    let edge: Vec<i32> = (0..(w + h) * 2).scan(3, |at, _| { *at = (*at + dice.upto(3) - 1).clamp(0, 6); Some(*at) }).collect();
    for y in 0..h {
        for x in 0..w {
            let near = [(y, edge[x as usize]), (h - 1 - y, edge[(w + x) as usize]), (x, edge[y as usize]), (w - 1 - x, edge[(h + y) as usize])];
            if near.iter().all(|(d, e)| d >= e) {
                c.dot(x, y, match dice.upto(14) { 0 => 0x3F7A58, 1 => 0x27503F, _ => 0x2F6149 });
            }
        }
    }
    // Trees from the far row to the near one, every other row moved by half a step.
    let (mut foot, mut row) = (26, 0);
    while foot < h - 1 {
        let mut x = 11 + (row % 2) * 9;
        while x < w - 9 {
            let (tall, at) = (19 + dice.upto(7), x + dice.upto(7) - 3);
            if dice.upto(7) > 0 {
                let light = if dice.upto(3) == 0 { 0x6FBF8A } else { 0x4FA37C };
                c.pine(at, (foot + dice.upto(5)).min(h - 2), tall, 0x183A30, light, &mut dice);
            }
            x += 18;
        }
        foot += 14;
        row += 1;
    }
    c.pixels()
}

/// A waterfall, `w` x `h` pixels: rock at both sides, the water between, foam at its foot.
fn fall(w: i32, h: i32) -> Canvas {
    let (mut c, mut dice) = (Canvas::new(w, h), Dice(0xFA11));
    let (bank, pool) = ((w / 5).clamp(3, 18), (h / 5).clamp(5, 22));
    let foot = h - pool;
    for y in 0..foot {
        for x in 0..w {
            let side = x.min(w - 1 - x);
            if side < bank {
                // Blocks of rock, lit from the left.
                let (bx, by) = (x / 5, (y + (x / 5) * 3) / 6);
                let tone = (bx * 7 + by * 13) % 4;
                c.dot(x, y, if (y + (x / 5) * 3) % 6 == 0 || x % 5 == 0 { 0x3B3954 } else { [0x6B678A, 0x5E5A7C, 0x7A7699, 0x55516F][tone as usize] });
            }
        }
        if y < 3 {
            for x in (0..w).filter(|x| (*x).min(w - 1 - x) < bank) {
                c.dot(x, y, if y == 0 { 0x6FBF8A } else { 0x4FA37C });
            }
        }
    }
    // Every column of the water falls in strands of its own.
    for x in bank..w - bank {
        let (mut y, deep) = (0, dice.upto(3));
        while y < foot {
            let (long, tone) = (4 + dice.upto(12), dice.upto(6));
            c.bar(x, y, 1, long.min(foot - y), match tone { 0 => 0xF8F5E8, 1 | 2 => 0xA8D8FA, 3 => 0x6FB6F0, _ => if deep == 0 { 0x3E6FB8 } else { 0x5596DA } });
            y += long;
        }
    }
    // The pool is round at its sides.
    for y in foot..h {
        let cut = ((y - foot - pool / 2).abs() * 3 / pool.max(1)) * 2;
        for x in cut..w - cut {
            c.dot(x, y, match dice.upto(9) { 0 => 0x6FB6F0, 1 => 0x5596DA, _ => 0x3E6FB8 });
        }
    }
    for y in foot - 2..foot + pool / 3 {
        for x in bank - 2..w - bank + 2 {
            if dice.upto(3) > 0 {
                c.dot(x, y, if dice.upto(3) == 0 { 0xCFE9FB } else { 0xF8F5E8 });
            }
        }
    }
    c
}

/// A lake, `w` x `h` pixels: a shore of sand that goes in and out, shallow water, and the deep in
/// the colour of rivers, so that one that ends here flows into it.
fn lake(w: i32, h: i32) -> Canvas {
    let (mut c, mut dice) = (Canvas::new(w, h), Dice(0x1A6E));
    let (half_w, half_h) = (w as f32 / 2.0, h as f32 / 2.0);
    // How many pixels a place lies inside the shore.
    let inside = |x: i32, y: i32| {
        let (nx, ny) = ((x as f32 + 0.5 - half_w) / half_w, (y as f32 + 0.5 - half_h) / half_h);
        let turn = ny.atan2(nx);
        let edge = 0.91 + 0.05 * (turn * 3.0 + 0.7).sin() + 0.03 * (turn * 5.0 + 2.1).sin() + 0.015 * (turn * 11.0).sin();
        (edge - (nx.abs().powf(2.5) + ny.abs().powf(2.5)).powf(0.4)) * half_w.min(half_h)
    };
    for y in 0..h {
        for x in 0..w {
            let deep = inside(x, y);
            if deep < 0.0 {
                continue;
            }
            c.dot(x, y, match deep {
                d if d < 1.0 => 0x7A5A3C,
                d if d < 3.0 => if dice.upto(5) == 0 { 0xE8C088 } else { 0xC99A5C },
                d if d < 4.0 => 0xA8D8FA,
                d if d < 7.0 => 0x5596DA,
                d if d < 9.0 && (x + y) % 2 == 0 => 0x5596DA,
                _ => 0x3E6FB8,
            });
        }
    }
    // Ripples, and leaves of water lilies near the shore.
    for _ in 0..w * h / 170 {
        let (x, y, long) = (dice.upto(w as u32), dice.upto(h as u32), 3 + dice.upto(7));
        if inside(x, y) > 9.0 && inside(x + long, y) > 9.0 {
            c.bar(x, y, long, 1, if dice.upto(3) == 0 { 0xA8D8FA } else { 0x6FB6F0 });
        }
    }
    for _ in 0..(w + h) / 12 {
        let (x, y) = (dice.upto(w as u32), dice.upto(h as u32));
        if (6.0..14.0).contains(&inside(x, y)) && inside(x + 3, y) > 5.0 {
            c.bar(x, y, 4, 1, 0x6FBF8A);
            c.bar(x, y + 1, 3, 1, 0x3F7A58);
        }
    }
    c
}

/// Hills, `w` x `h` pixels: round heights one behind another, lit from the left. What lies
/// between them is clear.
fn hills(w: i32, h: i32) -> Pixels {
    let (mut c, mut dice) = (Canvas::new(w, h), Dice(0x4111));
    let (mut foot, mut row) = ((h - 2).min(17), 0);
    while foot < h {
        let mut x = if row % 2 == 0 { 17 } else { 36 };
        while x - 12 < w {
            let (half, tall) = (14 + dice.upto(8), 9 + dice.upto(7));
            let (at, base) = (x + dice.upto(9) - 4, (foot + dice.upto(5) - 2).min(h - 1));
            // One that would be cut by the edge is left out.
            if at - half >= 0 && at + half < w && base - tall >= 0 {
                for dx in -half..=half {
                    let f = dx as f32 / half as f32;
                    let high = ((1.0 - f * f).sqrt() * tall as f32) as i32;
                    for up in 0..=high {
                        let (edge, lit) = (high - up, f + (tall - up) as f32 / tall as f32 * 0.35);
                        let color = match edge {
                            0 => 0x27503F,
                            1 | 2 if f < 0.35 => 0xA6D98A,
                            _ if lit < -0.15 => 0x6FBF8A,
                            _ if lit < 0.5 => if (dx + up) % 2 == 0 && lit > 0.35 { 0x3F8A64 } else { 0x4FA37C },
                            _ => 0x3F7A58,
                        };
                        c.dot(at + dx, base - up, color);
                    }
                }
                // Tufts of grass.
                for _ in 0..3 {
                    let (gx, gy) = (at + dice.upto((half * 2 - 8) as u32) - half + 4, base - 1 - dice.upto((tall / 2) as u32));
                    c.bar(gx, gy, 2, 1, 0x2F6149);
                }
            }
            x += 38;
        }
        foot += 13;
        row += 1;
    }
    c.pixels()
}

/// Mountains, `w` x `h` pixels: peaks one row behind another, the left side in the light and
/// snow on the high ones. What lies between them is clear.
fn mountains(w: i32, h: i32) -> Pixels {
    let (mut c, mut dice) = (Canvas::new(w, h), Dice(0x3EA7));
    let (mut foot, mut row) = ((h - 2).min(38), 0);
    while foot < h {
        let mut x = if row % 2 == 0 { 22 } else { 44 };
        while x - 18 < w {
            let tall = (26 + dice.upto(11)).min(h - 3);
            let (at, base) = (x + dice.upto(9) - 4, (foot + dice.upto(5) - 2).min(h - 1));
            let half = tall * 7 / 10;
            if at - half >= 0 && at + half < w && base - tall >= 0 {
                let mut ridge = 0;
                for down in 0..=tall {
                    // The sides are ragged, and the ridge between light and shade wanders.
                    let (left, right) = (down * 7 / 10 - dice.upto(2), down * 7 / 10 - dice.upto(2));
                    ridge = (ridge + dice.upto(3) - 1).clamp(-down / 4, down / 4);
                    let snow = tall / 3 + [0, 3, 1, 4, 2][((down + at) % 5).unsigned_abs() as usize] - 2;
                    for dx in -left..=right {
                        let light = dx < ridge;
                        let white = down < snow - (dx * 5).rem_euclid(4);
                        c.dot(at + dx, base - tall + down, match (dx == -left || dx == right, white, light) {
                            (true, ..) => 0x3B3954,
                            (_, true, true) => 0xF8F5E8,
                            (_, true, false) => 0xB9C2E6,
                            (_, _, true) => if (dx * 3 + down * 2) % 11 == 0 { 0x7A7699 } else { 0x9A93B8 },
                            _ => if (dx * 2 - down * 3) % 9 == 0 { 0x3B3954 } else { 0x5E5A7C },
                        });
                    }
                }
            }
            x += 44;
        }
        foot += 20;
        row += 1;
    }
    c.pixels()
}

/// The picture of a piece of land of a world map (see `board::is_land`), `w` x `h` points.
pub fn land(kind: &str, w: f32, h: f32) -> El {
    // Two points a pixel; a very large one has larger pixels, so that it is drawn fast.
    let px = if w * h > 1_500_000.0 { 4.0 } else { 2.0 };
    let (gw, gh) = ((w / px).round().max(12.0) as i32, (h / px).round().max(12.0) as i32);
    // While it is resized, every size is a picture: only the last ones are kept.
    thread_local!(static LANDS: RefCell<Vec<(String, Pixels)>> = const { RefCell::new(Vec::new()) });
    let key = format!("{kind}:{gw}x{gh}");
    let found = LANDS.with(|l| l.borrow().iter().find(|(k, _)| *k == key).map(|(_, p)| p.clone()));
    let pixels = found.unwrap_or_else(|| {
        let made = match kind { "forest" => wood(gw, gh), "lake" => lake(gw, gh).pixels(), "hills" => hills(gw, gh), "mountains" => mountains(gw, gh), _ => fall(gw, gh).pixels() };
        LANDS.with(|l| {
            let mut l = l.borrow_mut();
            if l.len() >= crate::store::MAX_BOARD_ITEMS as usize {
                l.remove(0);
            }
            l.push((key, made.clone()));
        });
        made
    });
    shown(&pixels, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sprite_is_square_and_of_known_letters() {
        let names: Vec<&str> = ICONS.lines().filter_map(|l| l.strip_prefix("# ")).collect();
        assert!(names.len() >= 14);
        for name in names {
            let rows = rows(name);
            assert_eq!(rows.len(), 16, "{name}");
            assert!(rows.iter().all(|r| r.chars().count() == 16 && r.chars().all(|c| c == '.' || rgb(c).is_some())), "{name}");
        }
        // Every folder a project always has got a picture of its own.
        for dir in crate::workspace::REQUIRED_DIRS.iter().chain(&["preproduction"]) {
            let name = folder(std::path::Path::new(dir));
            assert!(name != "files" && !super::rows(name).is_empty(), "{dir}");
        }
        let body: Vec<&str> = OPOSSUM.lines().filter(|l| !l.is_empty()).collect();
        assert!(body.iter().all(|r| r.len() == body[0].len() && r.chars().all(|c| c == '.' || rgb(c).is_some())));
    }

    #[test]
    fn the_forest_is_drawn_at_any_size_and_always_the_same() {
        for (w, h) in [(128, 20), (480, 70), (1920, 260)] {
            assert_eq!(twilight(w, h).size(), (w as u32, h as u32));
        }
        assert_eq!(twilight(320, 70).to_rgba(), twilight(320, 70).to_rgba());
        for (w, h) in [(12, 12), (22, 110), (165, 110), (1320, 30)] {
            let size = (w as u32, h as u32);
            assert_eq!([wood(w, h).size(), fall(w, h).pixels().size(), lake(w, h).pixels().size(), hills(w, h).size(), mountains(w, h).size()], [size; 5]);
        }
    }
}
