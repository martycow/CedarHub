//! Pictures made and changed by counting: gradients, noise, atlases, sheets of sprites, other
//! sizes. No UI, and no files: bytes come in and go out.

use image::{DynamicImage, ImageBuffer, Rgba as Pixel, RgbaImage, imageops};

use crate::numbers::{Rgba, short};

/// The largest side of a picture made here.
pub const MAX_SIDE: u32 = 4096;

/// Reads a picture. One that claims more than 64 million pixels is refused before it is.
pub fn read(bytes: &[u8]) -> Result<RgbaImage, String> {
    let reader = || image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string());
    let (w, h) = reader()?.into_dimensions().map_err(|e| e.to_string())?;
    if w as u64 * h as u64 > 64_000_000 { return Err(format!("It has {w} x {h} pixels, which is too many.")); }
    Ok(reader()?.decode().map_err(|e| e.to_string())?.to_rgba8())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Png,
    Jpeg,
    WebP,
}

impl Format {
    pub const ALL: [Format; 3] = [Format::Png, Format::Jpeg, Format::WebP];
    pub fn label(self) -> &'static str {
        match self { Format::Png => "PNG", Format::Jpeg => "JPEG", Format::WebP => "WebP" }
    }
    pub fn ext(self) -> &'static str {
        match self { Format::Png => "png", Format::Jpeg => "jpg", Format::WebP => "webp" }
    }
}

/// The file of a picture. JPEG has no alpha: what is clear becomes white. WebP is lossless.
pub fn file(picture: &RgbaImage, format: Format) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    let said = |e: image::ImageError| e.to_string();
    match format {
        Format::Png => picture.write_to(&mut out, image::ImageFormat::Png).map_err(said)?,
        Format::WebP => picture.write_to(&mut out, image::ImageFormat::WebP).map_err(said)?,
        Format::Jpeg => {
            let mut flat = RgbaImage::from_pixel(picture.width(), picture.height(), Pixel([255; 4]));
            imageops::overlay(&mut flat, picture, 0, 0);
            let rgb = DynamicImage::ImageRgba8(flat).to_rgb8();
            rgb.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92)).map_err(said)?;
        }
    }
    Ok(out.into_inner())
}

// ── Gradients ───────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spread {
    #[default]
    Linear,
    Radial,
    Around,
}

impl Spread {
    pub const ALL: [Spread; 3] = [Spread::Linear, Spread::Radial, Spread::Around];
    pub fn label(self) -> &'static str {
        match self { Spread::Linear => "Linear", Spread::Radial => "Radial", Spread::Around => "Around" }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    /// Colours with their places from 0 to 1, in any order.
    pub stops: Vec<(f32, Rgba)>,
    pub spread: Spread,
    /// Degrees; 0 goes to the right, 90 down.
    pub angle: f32,
    /// This many flat bands in place of a smooth change; 0 for smooth.
    pub bands: u32,
}

impl Gradient {
    pub fn at(&self, t: f32) -> Rgba {
        let mut stops = self.stops.clone();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        let t = if self.bands > 1 { ((t.clamp(0.0, 1.0) * self.bands as f32).floor().min(self.bands as f32 - 1.0)) / (self.bands as f32 - 1.0) } else { t };
        let (Some(first), Some(last)) = (stops.first(), stops.last()) else { return Rgba([0.0; 4]) };
        if t <= first.0 { return first.1; }
        if t >= last.0 { return last.1; }
        let i = stops.iter().rposition(|s| s.0 <= t).unwrap_or(0);
        let (a, b) = (stops[i], stops[i + 1]);
        a.1.mix(b.1, (t - a.0) / (b.0 - a.0).max(1e-6))
    }

    pub fn draw(&self, w: u32, h: u32) -> RgbaImage {
        // Colours are looked up: sorting the stops for every pixel would be slow.
        let table: Vec<[u8; 4]> = (0..=4096).map(|i| self.at(i as f32 / 4096.0).bytes()).collect();
        let (sin, cos) = self.angle.to_radians().sin_cos();
        // So long that the corners get the first and the last colour.
        let reach = (w as f32 * cos).abs() + (h as f32 * sin).abs();
        RgbaImage::from_fn(w, h, |x, y| {
            let (dx, dy) = (x as f32 + 0.5 - w as f32 / 2.0, y as f32 + 0.5 - h as f32 / 2.0);
            let t = match self.spread {
                Spread::Linear => (dx * cos + dy * sin) / reach + 0.5,
                Spread::Radial => (dx / w as f32).hypot(dy / h as f32) * 2.0,
                Spread::Around => ((dy.atan2(dx).to_degrees() - self.angle) / 360.0).rem_euclid(1.0),
            };
            Pixel(table[(t.clamp(0.0, 1.0) * 4096.0) as usize])
        })
    }

    /// The line for a stylesheet, and for UI Toolkit's newer versions.
    pub fn css(&self) -> String {
        let mut stops = self.stops.clone();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        let list = stops.iter().map(|(at, c)| format!("{} {}%", c.hex(), short(*at as f64 * 100.0, 1))).collect::<Vec<_>>().join(", ");
        match self.spread {
            Spread::Linear => format!("linear-gradient({}deg, {list})", short((self.angle as f64 + 90.0).rem_euclid(360.0), 1)),
            Spread::Radial => format!("radial-gradient({list})"),
            Spread::Around => format!("conic-gradient(from {}deg, {list})", short((self.angle as f64 + 90.0).rem_euclid(360.0), 1)),
        }
    }

    /// Unity's `Gradient`, which takes eight colours and eight alphas at most.
    pub fn csharp(&self) -> Result<String, String> {
        if self.stops.len() > 8 { return Err("A Gradient of Unity takes 8 colours at most.".to_string()); }
        let mut stops = self.stops.clone();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        let n = |v: f32| format!("{}f", short(v as f64, 3));
        let colours: Vec<String> = stops.iter().map(|(at, c)| format!("        new GradientColorKey(new Color({}, {}, {}), {}),\n", n(c.0[0]), n(c.0[1]), n(c.0[2]), n(*at))).collect();
        let alphas: Vec<String> = stops.iter().map(|(at, c)| format!("        new GradientAlphaKey({}, {}),\n", n(c.0[3]), n(*at))).collect();
        Ok(format!("var gradient = new Gradient();\ngradient.SetKeys(\n    new[]\n    {{\n{}    }},\n    new[]\n    {{\n{}    }});\n", colours.concat(), alphas.concat()))
    }
}

// ── Noise ───────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grain {
    #[default]
    Clouds,
    Ridges,
    Cells,
    Cracks,
    Blocks,
    White,
}

impl Grain {
    pub const ALL: [Grain; 6] = [Grain::Clouds, Grain::Ridges, Grain::Cells, Grain::Cracks, Grain::Blocks, Grain::White];
    pub fn label(self) -> &'static str {
        match self {
            Grain::Clouds => "Clouds",
            Grain::Ridges => "Ridges",
            Grain::Cells => "Cells",
            Grain::Cracks => "Cracks",
            Grain::Blocks => "Blocks",
            Grain::White => "White",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Grain::Clouds => "Perlin noise: smoke, terrain, fog",
            Grain::Ridges => "Perlin noise folded at its middle: mountains, lightning, marble",
            Grain::Cells => "Worley noise: distance to the nearest point",
            Grain::Cracks => "Worley noise: distance to the edge between points",
            Grain::Blocks => "A value for every cell, without a change between them",
            Grain::White => "A value for every pixel",
        }
    }
}

/// What the picture of a noise shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    Grey,
    /// White with the noise as its alpha.
    Alpha,
    /// A normal map of the noise as heights, green up, as Unity reads it.
    Normal,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Noise {
    pub grain: Grain,
    pub seed: u32,
    /// Cells along a side. Whole, so the picture repeats without a seam.
    pub cells: u32,
    pub layers: u32,
    /// How strong every finer layer is next to the one before.
    pub keep: f32,
    /// 1 leaves the values, more pulls them apart.
    pub contrast: f32,
    pub invert: bool,
    pub shown: Shown,
}

impl Default for Noise {
    fn default() -> Noise {
        Noise { grain: Grain::Clouds, seed: 1, cells: 6, layers: 5, keep: 0.5, contrast: 1.2, invert: false, shown: Shown::Grey }
    }
}

fn hash(x: u32, y: u32, seed: u32) -> u32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}
fn part(h: u32) -> f32 {
    h as f32 / u32::MAX as f32
}

impl Noise {
    /// One layer at `u`, `v` (0 to 1) with `n` cells along a side.
    fn layer(&self, u: f32, v: f32, n: u32, seed: u32) -> f32 {
        let (x, y) = (u * n as f32, v * n as f32);
        let (ix, iy) = (x.floor() as i32, y.floor() as i32);
        let (fx, fy) = (x - ix as f32, y - iy as f32);
        let wrap = |i: i32| i.rem_euclid(n as i32) as u32;
        match self.grain {
            Grain::Clouds | Grain::Ridges => {
                let lean = |dx: i32, dy: i32| {
                    let (sin, cos) = (part(hash(wrap(ix + dx), wrap(iy + dy), seed)) * std::f32::consts::TAU).sin_cos();
                    cos * (fx - dx as f32) + sin * (fy - dy as f32)
                };
                let ease = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
                let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
                let (ex, ey) = (ease(fx), ease(fy));
                let p = mix(mix(lean(0, 0), lean(1, 0), ex), mix(lean(0, 1), lean(1, 1), ex), ey) * std::f32::consts::SQRT_2;
                if self.grain == Grain::Ridges { 1.0 - p.abs() * 2.0 } else { p * 0.5 + 0.5 }
            }
            Grain::Cells | Grain::Cracks => {
                let (mut near, mut next) = (f32::MAX, f32::MAX);
                for dy in -2..=2 {
                    for dx in -2..=2 {
                        let h = hash(wrap(ix + dx), wrap(iy + dy), seed);
                        let d = (dx as f32 + part(h) - fx).hypot(dy as f32 + part(hash(h, 7, seed)) - fy);
                        if d < near { (near, next) = (d, near); } else if d < next { next = d; }
                    }
                }
                if self.grain == Grain::Cells { near } else { (next - near) * 1.5 }
            }
            Grain::Blocks | Grain::White => part(hash(wrap(ix), wrap(iy), seed)),
        }
    }

    /// The values of the picture, from 0 to 1.
    fn values(&self, w: u32, h: u32) -> Vec<f32> {
        let cells = self.cells.clamp(1, 256);
        let layers = if self.grain == Grain::White { 1 } else { self.layers.clamp(1, 8) };
        let one = |x: u32, y: u32| {
            if self.grain == Grain::White { return part(hash(x, y, self.seed)); }
            let (mut sum, mut all, mut strong) = (0.0, 0.0, 1.0);
            for i in 0..layers {
                let n = cells << i;
                // A layer finer than the pixels would only be dust.
                if i > 0 && n > w.max(h) { break; }
                sum += self.layer((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32, n, self.seed.wrapping_add(i * 101)) * strong;
                all += strong;
                strong *= self.keep.clamp(0.0, 1.0);
            }
            sum / all
        };
        let mut out = vec![0.0; (w * h) as usize];
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(12) as u32;
        let rows = h.div_ceil(threads).max(1);
        std::thread::scope(|s| for (i, band) in out.chunks_mut((rows * w) as usize).enumerate() {
            s.spawn(move || for (j, v) in band.iter_mut().enumerate() { *v = one(j as u32 % w, i as u32 * rows + j as u32 / w); });
        });
        for v in &mut out {
            let k = ((*v - 0.5) * self.contrast.max(0.0) + 0.5).clamp(0.0, 1.0);
            *v = if self.invert { 1.0 - k } else { k };
        }
        out
    }

    pub fn draw(&self, w: u32, h: u32) -> RgbaImage {
        let v = self.values(w, h);
        let at = |x: i64, y: i64| v[(y.rem_euclid(h as i64) * w as i64 + x.rem_euclid(w as i64)) as usize];
        RgbaImage::from_fn(w, h, |x, y| {
            let (x, y) = (x as i64, y as i64);
            let k = (at(x, y) * 255.0).round() as u8;
            match self.shown {
                Shown::Grey => Pixel([k, k, k, 255]),
                Shown::Alpha => Pixel([255, 255, 255, k]),
                Shown::Normal => {
                    // The same hills whatever the size of the picture.
                    let steep = w.max(h) as f32 / 48.0;
                    let n = [(at(x - 1, y) - at(x + 1, y)) * steep, (at(x, y + 1) - at(x, y - 1)) * steep, 1.0];
                    let long = (n[0] * n[0] + n[1] * n[1] + 1.0).sqrt();
                    let b = n.map(|v| ((v / long * 0.5 + 0.5) * 255.0).round() as u8);
                    Pixel([b[0], b[1], b[2], 255])
                }
            }
        })
    }
}

// ── Atlases ─────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packing {
    /// Clear pixels between the pictures.
    pub gap: u32,
    /// The edge of every picture repeated outwards, against seams.
    pub bleed: u32,
    /// Cuts off the clear border of every picture.
    pub trim: bool,
    /// Sides of 2, 4, 8 ... pixels.
    pub even: bool,
    pub max: u32,
}

impl Default for Packing {
    fn default() -> Packing {
        Packing { gap: 2, bleed: 0, trim: true, even: true, max: 2048 }
    }
}

/// One picture on an atlas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub name: String,
    /// x, y, width, height, from the upper left corner.
    pub rect: [u32; 4],
    /// What was cut off at the left and at the top, and the size before it.
    pub cut: [u32; 2],
    pub whole: [u32; 2],
}

/// The part of a picture that is not clear; a picture that is all clear keeps one pixel.
fn solid(p: &RgbaImage) -> [u32; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, px) in p.enumerate_pixels() {
        if px[3] > 0 { (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y)); }
    }
    if x0 == u32::MAX { [0, 0, 1, 1] } else { [x0, y0, x1 - x0 + 1, y1 - y0 + 1] }
}

/// Lays pictures on one sheet, as small as it finds. Every picture stands upright.
pub fn pack(pictures: &[(String, RgbaImage)], how: Packing) -> Result<(RgbaImage, Vec<Placed>), String> {
    if pictures.is_empty() { return Err("Pick the pictures first.".to_string()); }
    let parts: Vec<[u32; 4]> = pictures.iter().map(|(_, p)| if how.trim { solid(p) } else { [0, 0, p.width(), p.height()] }).collect();
    let around = how.bleed * 2 + how.gap;
    let sizes: Vec<(u32, u32)> = parts.iter().map(|p| (p[2] + around, p[3] + around)).collect();
    if let Some(i) = sizes.iter().position(|(w, h)| w.max(h) - how.gap > how.max) { return Err(format!("{} is larger than {} pixels.", pictures[i].0, how.max)); }
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse((sizes[*i].1.max(sizes[*i].0), sizes[*i].0 * sizes[*i].1)));
    let area: u64 = sizes.iter().map(|(w, h)| *w as u64 * *h as u64).sum();
    let widest = sizes.iter().map(|s| s.0).max().unwrap_or(1) - how.gap;
    // Widths to try: powers of two, or steps around a square.
    let widths: Vec<u32> = if how.even {
        (0..=14).map(|i| 1 << i).filter(|w| *w >= widest && *w <= how.max).collect()
    } else {
        let side = (area as f64).sqrt();
        (5..=20).map(|i| ((side * i as f64 / 10.0) as u32).clamp(widest, how.max)).collect()
    };
    /// The cost of a sheet, its sides, and where its pictures lie.
    type Laid = (u64, u32, u32, Vec<(u32, u32)>);
    let mut best: Option<Laid> = None;
    for w in widths {
        let Some((places, h)) = lay(&sizes, &order, w + how.gap, how.max + how.gap) else { continue };
        let h = h - how.gap;
        let h = if how.even { h.next_power_of_two() } else { h };
        let used = if how.even { w } else { order.iter().map(|i| places[*i].0 + sizes[*i].0).max().unwrap_or(w) - how.gap };
        if h > how.max { continue; }
        // As small as can be, but a long strip counts for more than it covers.
        let cost = used as u64 * h as u64 * (used.max(h) / used.min(h).max(1)).max(2) as u64;
        if best.as_ref().is_none_or(|b| (cost, used.abs_diff(h)) < (b.0, b.1.abs_diff(b.2))) { best = Some((cost, used, h, places)); }
    }
    let Some((_, w, h, places)) = best else { return Err(format!("They do not fit on {0} x {0} pixels.", how.max)) };
    let mut sheet = RgbaImage::new(w, h);
    let mut out = Vec::new();
    for (i, (name, p)) in pictures.iter().enumerate() {
        let ([cx, cy, pw, ph], (x, y), b) = (parts[i], (places[i].0 + how.bleed, places[i].1 + how.bleed), how.bleed as i64);
        for dy in -b..ph as i64 + b {
            for dx in -b..pw as i64 + b {
                let from = p.get_pixel(cx + dx.clamp(0, pw as i64 - 1) as u32, cy + dy.clamp(0, ph as i64 - 1) as u32);
                sheet.put_pixel((x as i64 + dx) as u32, (y as i64 + dy) as u32, *from);
            }
        }
        out.push(Placed { name: name.clone(), rect: [x, y, pw, ph], cut: [cx, cy], whole: [p.width(), p.height()] });
    }
    Ok((sheet, out))
}

/// Places boxes into a strip `w` wide, each as high up as it goes (the skyline of what lies
/// there already). Gives the places and the height used.
fn lay(sizes: &[(u32, u32)], order: &[usize], w: u32, max: u32) -> Option<(Vec<(u32, u32)>, u32)> {
    let mut line = vec![(0u32, 0u32, w)];
    let (mut places, mut high) = (vec![(0, 0); sizes.len()], 0);
    for &i in order {
        let (bw, bh) = sizes[i];
        let mut best: Option<(u32, u32)> = None;
        for (k, &(x, _, _)) in line.iter().enumerate() {
            if x + bw > w { break; }
            let y = line[k..].iter().take_while(|s| s.0 < x + bw).map(|s| s.1).max()?;
            if best.is_none_or(|(_, by)| y < by) { best = Some((x, y)); }
        }
        let (x, y) = best?;
        if y + bh > max { return None; }
        places[i] = (x, y);
        high = high.max(y + bh);
        let mut next = Vec::with_capacity(line.len() + 2);
        for &(sx, sy, sw) in &line {
            let end = sx + sw;
            if sx < x { next.push((sx, sy, end.min(x) - sx)); }
            if end > x + bw { let from = sx.max(x + bw); next.push((from, sy, end - from)); }
        }
        next.push((x, y + bh, bw));
        next.sort_unstable();
        line = next;
    }
    Some((places, high))
}

/// The atlas as JSON, in the "hash" form TexturePacker made common.
pub fn atlas_json(file: &str, sheet: (u32, u32), placed: &[Placed]) -> String {
    use serde_json::{Map, Value, json};
    let frames: Map<String, Value> = placed.iter().map(|p| {
        let [x, y, w, h] = p.rect;
        (p.name.clone(), json!({
            "frame": { "x": x, "y": y, "w": w, "h": h }, "rotated": false, "trimmed": p.whole != [w, h],
            "spriteSourceSize": { "x": p.cut[0], "y": p.cut[1], "w": w, "h": h }, "sourceSize": { "w": p.whole[0], "h": p.whole[1] },
        }))
    }).collect();
    let all = json!({ "frames": frames, "meta": { "app": "CedarHub", "image": file, "format": "RGBA8888", "size": { "w": sheet.0, "h": sheet.1 }, "scale": "1" } });
    serde_json::to_string_pretty(&all).unwrap_or_default() + "\n"
}

// ── Sheets of sprites ───────────────────────────────────────────────────────────────────────

/// How a sheet is cut into frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    /// Width and height of a frame.
    pub cell: [u32; 2],
    /// Left out at the upper left corner.
    pub margin: [u32; 2],
    /// Left out between frames.
    pub gap: [u32; 2],
}

impl Cut {
    /// Frames of a sheet in `columns` and `rows`.
    pub fn grid(size: (u32, u32), columns: u32, rows: u32) -> Cut {
        Cut { cell: [(size.0 / columns.max(1)).max(1), (size.1 / rows.max(1)).max(1)], margin: [0; 2], gap: [0; 2] }
    }

    /// The frames, row by row, at most 4096.
    pub fn frames(&self, size: (u32, u32)) -> Vec<[u32; 4]> {
        let along = |i: usize, side: u32| {
            let (cell, step) = (self.cell[i].max(1), self.cell[i].max(1) + self.gap[i]);
            (0..).map(move |k| self.margin[i] + k * step).take_while(move |at| at + cell <= side).collect::<Vec<_>>()
        };
        let columns = along(0, size.0);
        along(1, size.1).into_iter().flat_map(|y| columns.iter().map(move |x| [*x, y, self.cell[0].max(1), self.cell[1].max(1)]).collect::<Vec<_>>()).take(4096).collect()
    }
}

pub fn part_of(p: &RgbaImage, [x, y, w, h]: [u32; 4]) -> RgbaImage {
    imageops::crop_imm(p, x, y, w, h).to_image()
}

pub fn is_clear(p: &RgbaImage, [x, y, w, h]: [u32; 4]) -> bool {
    (y..y + h).all(|y| (x..x + w).all(|x| p.get_pixel(x, y)[3] == 0))
}

// ── Other sizes ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// Percent of the size it has.
    #[default]
    Percent,
    Width,
    Height,
    /// No side longer than this; a smaller picture stays.
    Within,
}

impl Fit {
    pub const ALL: [Fit; 4] = [Fit::Percent, Fit::Width, Fit::Height, Fit::Within];
    pub fn label(self) -> &'static str {
        match self { Fit::Percent => "Percent", Fit::Width => "Width", Fit::Height => "Height", Fit::Within => "Longest side" }
    }
    /// The new size of a picture of `size`, or why it cannot be.
    pub fn size(self, (w, h): (u32, u32), to: f64) -> Result<(u32, u32), String> {
        if to <= 0.0 { return Err("The size is a number above 0.".to_string()); }
        let k = match self {
            Fit::Percent => to / 100.0,
            Fit::Width => to / w as f64,
            Fit::Height => to / h as f64,
            Fit::Within => (to / w.max(h) as f64).min(1.0),
        };
        let one = |v: u32| (v as f64 * k).round().max(1.0);
        if one(w).max(one(h)) > 16384.0 { return Err("A side would be longer than 16384 pixels.".to_string()); }
        Ok((one(w) as u32, one(h) as u32))
    }
}

/// The picture in another size: `sharp` keeps the pixels of pixel art, else it is smooth. Clear
/// pixels lend no colour to their neighbours.
pub fn resize(p: &RgbaImage, (w, h): (u32, u32), sharp: bool) -> RgbaImage {
    if p.dimensions() == (w, h) { return p.clone(); }
    if sharp { return imageops::resize(p, w, h, imageops::FilterType::Nearest); }
    let laid: ImageBuffer<Pixel<f32>, Vec<f32>> = ImageBuffer::from_fn(p.width(), p.height(), |x, y| {
        let c = p.get_pixel(x, y).0.map(|v| v as f32 / 255.0);
        Pixel([c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]])
    });
    let made = imageops::resize(&laid, w, h, imageops::FilterType::Lanczos3);
    RgbaImage::from_fn(w, h, |x, y| {
        let c = made.get_pixel(x, y).0;
        let a = c[3].clamp(0.0, 1.0);
        let one = |v: f32| if a > 0.0 { ((v / a).clamp(0.0, 1.0) * 255.0).round() as u8 } else { 0 };
        Pixel([one(c[0]), one(c[1]), one(c[2]), (a * 255.0).round() as u8])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::numbers::hex;

    fn flat(w: u32, h: u32, c: [u8; 4]) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Pixel(c))
    }

    #[test]
    fn a_gradient_goes_from_the_first_colour_to_the_last() {
        let mut g = Gradient { stops: vec![(1.0, hex("fff").unwrap()), (0.0, hex("000").unwrap())], spread: Spread::Linear, angle: 0.0, bands: 0 };
        let p = g.draw(256, 4);
        assert!(p.get_pixel(0, 0)[0] < 2 && p.get_pixel(255, 3)[0] > 253 && p.get_pixel(128, 0)[0].abs_diff(128) < 3);
        assert_eq!(g.css(), "linear-gradient(90deg, #000000 0%, #FFFFFF 100%)");
        g.bands = 3;
        let p = g.draw(90, 1);
        assert_eq!([0, 45, 89].map(|x| p.get_pixel(x, 0)[0]), [0, 128, 255]);
        g.angle = 90.0;
        assert!(g.draw(4, 90).get_pixel(2, 89)[0] == 255);
        assert!(g.csharp().unwrap().contains("new GradientColorKey(new Color(0f, 0f, 0f), 0f)"));
        g.stops = vec![(0.5, Rgba::WHITE); 9];
        assert!(g.csharp().is_err());
    }

    #[test]
    fn noise_repeats_without_a_seam_and_the_same_seed_gives_the_same() {
        for grain in Grain::ALL {
            let n = Noise { grain, ..Noise::default() };
            let p = n.draw(128, 128);
            assert_eq!(p, n.draw(128, 128), "{grain:?}");
            assert_ne!(p, Noise { seed: 2, ..n }.draw(128, 128), "{grain:?}");
            let (low, high) = p.pixels().fold((255, 0), |(l, h), p| (p[0].min(l), p[0].max(h)));
            assert!(high - low > 90, "{grain:?} {low} {high}");
        }
        // Across the seam it changes no more than inside.
        let p = Noise { layers: 1, ..Noise::default() }.draw(128, 128);
        let step = |a: u32, b: u32| (0..128).map(|y| p.get_pixel(a, y)[0].abs_diff(p.get_pixel(b, y)[0])).max().unwrap();
        assert!(step(127, 0) <= (0..127).map(|x| step(x, x + 1)).max().unwrap() + 1);
        let flat = Noise { contrast: 0.0, shown: Shown::Normal, ..Noise::default() }.draw(8, 8);
        assert_eq!(flat.get_pixel(3, 3).0, [128, 128, 255, 255]);
    }

    #[test]
    fn an_atlas_holds_every_picture_and_none_lies_on_another() {
        let mut pictures: Vec<(String, RgbaImage)> = (0..40u32).map(|i| (format!("p{i}.png"), flat(5 + i * 7 % 60, 5 + i * 13 % 50, [i as u8 + 1, 0, 0, 255]))).collect();
        let mut framed = flat(40, 40, [0; 4]);
        framed.put_pixel(10, 12, Pixel([9, 9, 9, 255]));
        framed.put_pixel(19, 12, Pixel([9, 9, 9, 255]));
        pictures.push(("framed.png".into(), framed));
        for how in [Packing::default(), Packing { even: false, bleed: 2, gap: 0, ..Packing::default() }] {
            let (sheet, placed) = pack(&pictures, how).unwrap();
            assert_eq!(placed.len(), 41);
            assert!(!how.even || sheet.width().is_power_of_two() && sheet.height().is_power_of_two());
            let last = &placed[40];
            assert_eq!((last.rect[2], last.rect[3], last.cut, last.whole), (10, 1, [10, 12], [40, 40]));
            let room = how.gap + how.bleed * 2;
            for (i, a) in placed.iter().enumerate() {
                assert!(a.rect[0] + a.rect[2] + how.bleed <= sheet.width() && a.rect[1] + a.rect[3] + how.bleed <= sheet.height());
                if i < 40 { assert!(a.rect[0] >= how.bleed && sheet.get_pixel(a.rect[0] + a.rect[2] - 1, a.rect[1] + a.rect[3] - 1)[0] == i as u8 + 1 && sheet.get_pixel(a.rect[0] - how.bleed, a.rect[1])[0] == i as u8 + 1); }
                for b in &placed[..i] {
                    let apart = |k: usize| a.rect[k] + a.rect[k + 2] + room <= b.rect[k] || b.rect[k] + b.rect[k + 2] + room <= a.rect[k];
                    assert!(apart(0) || apart(1), "{a:?} {b:?}");
                }
            }
            let used: u32 = placed.iter().map(|p| p.rect[2] * p.rect[3]).sum();
            assert!(how.even || used as f32 / (sheet.width() * sheet.height()) as f32 > 0.5);
        }
        let json: serde_json::Value = serde_json::from_str(&atlas_json("a.png", (64, 64), &[Placed { name: "x".into(), rect: [1, 2, 3, 4], cut: [5, 6], whole: [9, 9] }])).unwrap();
        assert_eq!((json["frames"]["x"]["frame"]["w"].as_u64(), json["frames"]["x"]["trimmed"].as_bool()), (Some(3), Some(true)));
        assert!(pack(&[("big".into(), flat(300, 2, [1; 4]))], Packing { max: 256, ..Packing::default() }).is_err());
        assert!(pack(&[], Packing::default()).is_err());
    }

    #[test]
    fn a_sheet_is_cut_into_frames_and_a_picture_changes_its_size() {
        assert_eq!(Cut::grid((64, 32), 4, 2).frames((64, 32)).len(), 8);
        let cut = Cut { cell: [10, 10], margin: [1, 2], gap: [2, 0] };
        assert_eq!(cut.frames((25, 22)), [[1, 2, 10, 10], [13, 2, 10, 10], [1, 12, 10, 10], [13, 12, 10, 10]]);
        assert!(cut.frames((5, 5)).is_empty());
        assert_eq!((Fit::Percent.size((100, 50), 25.0), Fit::Width.size((100, 50), 30.0), Fit::Within.size((100, 50), 400.0)), (Ok((25, 13)), Ok((30, 15)), Ok((100, 50))));
        assert!(Fit::Percent.size((9000, 10), 900.0).is_err() && Fit::Width.size((1, 1), 0.0).is_err());
        // Red beside clear green: smooth shrinking lets no green in.
        let mut p = flat(8, 8, [0, 255, 0, 0]);
        for y in 0..8 { for x in 0..4 { p.put_pixel(x, y, Pixel([255, 0, 0, 255])); } }
        assert!(resize(&p, (3, 3), false).pixels().all(|c| c[1] < 3));
        assert_eq!(resize(&p, (16, 16), true).get_pixel(7, 0).0, [255, 0, 0, 255]);
        for format in Format::ALL {
            let back = read(&file(&p, format).unwrap()).unwrap();
            assert_eq!(back.dimensions(), (8, 8));
            if format != Format::Jpeg { assert_eq!(back.get_pixel(0, 0), p.get_pixel(0, 0)); } else { assert!(back.get_pixel(7, 7)[0] > 240); }
        }
        assert!(read(b"nothing").is_err());
    }
}
