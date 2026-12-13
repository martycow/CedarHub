//! Numbers of a game: colours in their ways of writing, units, and vectors. No UI.

// ── Colours ─────────────────────────────────────────────────────────────────────────────────

/// A colour as red, green, blue and alpha, each from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub [f32; 4]);

impl Rgba {
    pub const WHITE: Rgba = Rgba([1.0; 4]);

    pub fn from_bytes(b: [u8; 4]) -> Rgba {
        Rgba(b.map(|v| v as f32 / 255.0))
    }
    pub fn bytes(self) -> [u8; 4] {
        self.0.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
    }

    /// Hue in degrees, saturation and value from 0 to 1.
    pub fn hsv(self) -> [f32; 3] {
        let [r, g, b, _] = self.0;
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let d = max - min;
        let h = if d == 0.0 { 0.0 } else if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
        [h * 60.0, if max == 0.0 { 0.0 } else { d / max }, max]
    }
    pub fn from_hsv([h, s, v]: [f32; 3], a: f32) -> Rgba {
        let h = h.rem_euclid(360.0) / 60.0;
        let part = |n: f32| { let k = (n + h).rem_euclid(6.0); v - v * s * k.min(4.0 - k).clamp(0.0, 1.0) };
        Rgba([part(5.0), part(3.0), part(1.0), a])
    }

    /// Hue in degrees, saturation and lightness from 0 to 1.
    pub fn hsl(self) -> [f32; 3] {
        let [h, s, v] = self.hsv();
        let l = v * (1.0 - s / 2.0);
        [h, if l <= 0.0 || l >= 1.0 { 0.0 } else { (v - l) / l.min(1.0 - l) }, l]
    }
    pub fn from_hsl([h, s, l]: [f32; 3], a: f32) -> Rgba {
        let v = l + s * l.min(1.0 - l);
        Rgba::from_hsv([h, if v <= 0.0 { 0.0 } else { 2.0 * (1.0 - l / v) }, v], a)
    }

    /// The same colour as light, for a shader that counts in linear space.
    pub fn linear(self) -> [f32; 3] {
        let one = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        [one(self.0[0]), one(self.0[1]), one(self.0[2])]
    }

    /// The contrast to another colour as WCAG counts it, from 1 to 21.
    pub fn contrast(self, other: Rgba) -> f32 {
        let light = |c: Rgba| { let [r, g, b] = c.linear(); 0.2126 * r + 0.7152 * g + 0.0722 * b };
        let (a, b) = (light(self) + 0.05, light(other) + 0.05);
        a.max(b) / a.min(b)
    }

    pub fn mix(self, other: Rgba, t: f32) -> Rgba {
        let mut out = [0.0; 4];
        for (i, v) in out.iter_mut().enumerate() { *v = self.0[i] + (other.0[i] - self.0[i]) * t; }
        Rgba(out)
    }

    pub fn hex(self) -> String {
        let [r, g, b, a] = self.bytes();
        if a == 255 { format!("#{r:02X}{g:02X}{b:02X}") } else { format!("#{r:02X}{g:02X}{b:02X}{a:02X}") }
    }
}

/// The ways a colour is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writing {
    Hex,
    Bytes,
    Parts,
    Hsv,
    Hsl,
    CSharp,
    CSharp32,
    Linear,
}

impl Writing {
    pub const ALL: [Writing; 8] = [Writing::Hex, Writing::Bytes, Writing::Parts, Writing::Hsv, Writing::Hsl, Writing::CSharp, Writing::CSharp32, Writing::Linear];
    pub fn label(self) -> &'static str {
        match self {
            Writing::Hex => "HEX",
            Writing::Bytes => "RGB 0-255",
            Writing::Parts => "RGB 0-1",
            Writing::Hsv => "HSV",
            Writing::Hsl => "HSL",
            Writing::CSharp => "Unity Color",
            Writing::CSharp32 => "Unity Color32",
            Writing::Linear => "Linear",
        }
    }
    pub fn of(self, c: Rgba) -> String {
        let [r, g, b, a] = c.bytes();
        let solid = a == 255;
        let angle = |[h, s, x]: [f32; 3]| format!("{}, {}%, {}%{}", short(h as f64, 1), short(s as f64 * 100.0, 1), short(x as f64 * 100.0, 1), if solid { String::new() } else { format!(", {}", short(c.0[3] as f64, 3)) });
        let parts = |v: &[f32], end: &str| v.iter().map(|v| format!("{}{end}", short(*v as f64, 3))).collect::<Vec<_>>().join(", ");
        let shown = &c.0[..if solid { 3 } else { 4 }];
        match self {
            Writing::Hex => c.hex(),
            Writing::Bytes => if solid { format!("{r}, {g}, {b}") } else { format!("{r}, {g}, {b}, {a}") },
            Writing::Parts => parts(shown, ""),
            Writing::Hsv => angle(c.hsv()),
            Writing::Hsl => angle(c.hsl()),
            Writing::CSharp => format!("new Color({})", parts(shown, "f")),
            Writing::CSharp32 => format!("new Color32({r}, {g}, {b}, {a})"),
            Writing::Linear => parts(&c.linear(), ""),
        }
    }

    /// Reads what was typed into the field of this way of writing.
    pub fn read(self, text: &str, before: Rgba) -> Result<Rgba, String> {
        if self == Writing::Hex { return hex(text); }
        let inside = text.rsplit('(').next().unwrap_or(text);
        let n: Vec<f32> = inside.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).filter(|p| !p.is_empty()).map(|p| p.parse::<f32>().map_err(|_| format!("{p} is no number"))).collect::<Result<_, _>>()?;
        let (Some(three), true) = (n.get(..3), n.len() <= 4) else { return Err("Three numbers, and a fourth for alpha if it is not solid.".to_string()) };
        let three = [three[0], three[1], three[2]];
        let within = |v: f32, max: f32| if (0.0..=max).contains(&v) { Ok(v / max) } else { Err(format!("{v} is not between 0 and {max}.")) };
        let alpha = |max: f32| n.get(3).map_or(Ok(1.0), |v| within(*v, max));
        Ok(match self {
            Writing::Bytes | Writing::CSharp32 => Rgba([within(three[0], 255.0)?, within(three[1], 255.0)?, within(three[2], 255.0)?, alpha(255.0)?]),
            Writing::Parts | Writing::CSharp => Rgba([within(three[0], 1.0)?, within(three[1], 1.0)?, within(three[2], 1.0)?, alpha(1.0)?]),
            Writing::Hsv => Rgba::from_hsv([within(three[0], 360.0)? * 360.0, within(three[1], 100.0)?, within(three[2], 100.0)?], alpha(1.0)?),
            Writing::Hsl => Rgba::from_hsl([within(three[0], 360.0)? * 360.0, within(three[1], 100.0)?, within(three[2], 100.0)?], alpha(1.0)?),
            _ => before,
        })
    }
}

/// `#RGB`, `#RGBA`, `#RRGGBB` or `#RRGGBBAA`, with or without its `#`.
pub fn hex(text: &str) -> Result<Rgba, String> {
    let t = text.trim().trim_start_matches('#').trim_start_matches("0x");
    if !t.chars().all(|c| c.is_ascii_hexdigit()) || !matches!(t.len(), 3 | 4 | 6 | 8) { return Err("A colour is #RRGGBB, or #RRGGBBAA with its alpha.".to_string()); }
    let wide: String = if t.len() <= 4 { t.chars().flat_map(|c| [c, c]).collect() } else { t.to_string() };
    let mut out = [255; 4];
    for (i, v) in out.iter_mut().enumerate().take(wide.len() / 2) { *v = u8::from_str_radix(&wide[i * 2..i * 2 + 2], 16).map_err(|e| e.to_string())?; }
    Ok(Rgba::from_bytes(out))
}

/// A number with at most `digits` after the point and no zeros at its end.
pub fn short(v: f64, digits: usize) -> String {
    if !v.is_finite() { return "-".to_string(); }
    if v != 0.0 && v.abs() < 0.5 * 10f64.powi(-(digits as i32)) { return format!("{v:.2e}"); }
    let out = format!("{v:.digits$}");
    let out = if out.contains('.') { out.trim_end_matches('0').trim_end_matches('.') } else { &out };
    if out == "-0" { "0".to_string() } else { out.to_string() }
}

/// A number as people type it: a comma is a point, and `3/4` or `2*16` is counted.
pub fn number(text: &str) -> Option<f64> {
    let t = text.trim().replace(',', ".").replace(' ', "");
    let t = t.trim_end_matches('f');
    let one = |t: &str| t.parse::<f64>().ok().filter(|v| v.is_finite());
    if let Some(v) = one(t) { return Some(v); }
    if let Some((a, b)) = t.split_once('*') { return Some(one(a)? * one(b)?); }
    let (a, b) = t.split_once('/')?;
    one(a).zip(one(b)).map(|(a, b)| a / b).filter(|v| v.is_finite())
}

// ── Units ───────────────────────────────────────────────────────────────────────────────────

/// What a game measures its units by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    /// Pixels of a sprite in one unit.
    pub pixels: f64,
    /// Units in one tile.
    pub tile: f64,
    /// Metres in one unit.
    pub metres: f64,
    pub fps: f64,
    /// Seconds of one fixed step.
    pub fixed: f64,
    pub bpm: f64,
}

impl Default for Scale {
    fn default() -> Scale {
        Scale { pixels: 100.0, tile: 1.0, metres: 1.0, fps: 60.0, fixed: 0.02, bpm: 120.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Measure {
    #[default]
    Length,
    Speed,
    Time,
    Angle,
    Volume,
    Size,
}

type Pair = (&'static str, fn(f64, &Scale) -> f64, fn(f64, &Scale) -> f64);

impl Measure {
    pub const ALL: [Measure; 6] = [Measure::Length, Measure::Speed, Measure::Time, Measure::Angle, Measure::Volume, Measure::Size];
    pub fn label(self) -> &'static str {
        match self {
            Measure::Length => "Length",
            Measure::Speed => "Speed",
            Measure::Time => "Time",
            Measure::Angle => "Angle",
            Measure::Volume => "Loudness",
            Measure::Size => "Data",
        }
    }
    /// The units: name, into the base of the measure, and back out of it.
    pub fn units(self) -> &'static [Pair] {
        match self {
            Measure::Length => &[
                ("Units", |v, _| v, |v, _| v), ("Pixels", |v, s| v / s.pixels, |v, s| v * s.pixels), ("Tiles", |v, s| v * s.tile, |v, s| v / s.tile),
                ("Metres", |v, s| v / s.metres, |v, s| v * s.metres), ("Centimetres", |v, s| v / 100.0 / s.metres, |v, s| v * 100.0 * s.metres),
                ("Feet", |v, s| v * 0.3048 / s.metres, |v, s| v / 0.3048 * s.metres), ("Inches", |v, s| v * 0.0254 / s.metres, |v, s| v / 0.0254 * s.metres),
            ],
            Measure::Speed => &[
                ("Units per second", |v, _| v, |v, _| v), ("Units per frame", |v, s| v * s.fps, |v, s| v / s.fps), ("Units per fixed step", |v, s| v / s.fixed, |v, s| v * s.fixed),
                ("Pixels per second", |v, s| v / s.pixels, |v, s| v * s.pixels), ("Pixels per frame", |v, s| v * s.fps / s.pixels, |v, s| v * s.pixels / s.fps), ("Tiles per second", |v, s| v * s.tile, |v, s| v / s.tile),
                ("Metres per second", |v, s| v / s.metres, |v, s| v * s.metres), ("Kilometres per hour", |v, s| v / 3.6 / s.metres, |v, s| v * 3.6 * s.metres), ("Miles per hour", |v, s| v * 0.44704 / s.metres, |v, s| v / 0.44704 * s.metres),
            ],
            Measure::Time => &[
                ("Seconds", |v, _| v, |v, _| v), ("Milliseconds", |v, _| v / 1000.0, |v, _| v * 1000.0), ("Frames", |v, s| v / s.fps, |v, s| v * s.fps), ("Fixed steps", |v, s| v * s.fixed, |v, s| v / s.fixed),
                ("Beats", |v, s| v * 60.0 / s.bpm, |v, s| v * s.bpm / 60.0), ("Bars of four", |v, s| v * 240.0 / s.bpm, |v, s| v * s.bpm / 240.0), ("Minutes", |v, _| v * 60.0, |v, _| v / 60.0), ("Hours", |v, _| v * 3600.0, |v, _| v / 3600.0),
            ],
            Measure::Angle => &[("Degrees", |v, _| v, |v, _| v), ("Radians", |v, _| v.to_degrees(), |v, _| v.to_radians()), ("Turns", |v, _| v * 360.0, |v, _| v / 360.0), ("Parts of pi", |v, _| v * 180.0, |v, _| v / 180.0)],
            Measure::Volume => &[("Volume 0-1", |v, _| v, |v, _| v), ("Decibels", |v, _| 10f64.powf(v / 20.0), |v, _| 20.0 * v.log10()), ("Percent", |v, _| v / 100.0, |v, _| v * 100.0)],
            Measure::Size => &[("Bytes", |v, _| v, |v, _| v), ("KB", |v, _| v * 1024.0, |v, _| v / 1024.0), ("MB", |v, _| v * 1048576.0, |v, _| v / 1048576.0), ("GB", |v, _| v * 1073741824.0, |v, _| v / 1073741824.0), ("Bits", |v, _| v / 8.0, |v, _| v * 8.0)],
        }
    }
    /// `v` of unit `from` in every unit of the measure.
    pub fn all(self, v: f64, from: usize, s: &Scale) -> Vec<(&'static str, f64)> {
        let units = self.units();
        let base = units[from.min(units.len() - 1)].1(v, s);
        units.iter().map(|(name, _, out)| (*name, out(base, s))).collect()
    }
}

// ── Vectors ─────────────────────────────────────────────────────────────────────────────────

pub type V3 = [f64; 3];

fn each(a: V3, b: V3, f: impl Fn(f64, f64) -> f64) -> V3 {
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}
fn times(a: V3, k: f64) -> V3 {
    a.map(|v| v * k)
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// A vector as typed: numbers with anything between them, such as `1, 2` or `(1.5, 0, -3)`.
pub fn vector(text: &str) -> Option<V3> {
    let inside = text.rsplit('(').next().unwrap_or(text).trim_end_matches(')');
    let parts: Vec<f64> = inside.split([',', ';', ' ', '\t']).filter(|p| !p.trim().is_empty()).map(|p| p.trim().trim_end_matches('f').parse().ok().filter(|v: &f64| v.is_finite())).collect::<Option<_>>()?;
    match parts[..] {
        [x, y] => Some([x, y, 0.0]),
        [x, y, z] => Some([x, y, z]),
        _ => None,
    }
}

/// One line of what two vectors give.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Number(f64),
    Vector(V3),
    /// It has no answer, such as the direction of nothing.
    None,
}

/// What the points or vectors `a` and `b` give, `t` of the way and `cell` units to a cell.
/// Counted as Unity counts: a signed angle goes counter-clockwise in 2D.
pub fn between(a: V3, b: V3, t: f64, cell: f64) -> Vec<(&'static str, Said, &'static str)> {
    let ab = each(b, a, |b, a| b - a);
    let (la, lb) = (length(a), length(b));
    let unit = |v: V3| { let l = length(v); if l > 1e-12 { Said::Vector(times(v, 1.0 / l)) } else { Said::None } };
    let angle = if la > 1e-12 && lb > 1e-12 { Some((dot(a, b) / la / lb).clamp(-1.0, 1.0).acos().to_degrees()) } else { None };
    let signed = angle.map(|_| (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]).to_degrees());
    let on = |v: V3, to: V3| { let d = dot(to, to); (d > 1e-24).then(|| times(to, dot(v, to) / d)) };
    let number = |v: Option<f64>| v.map_or(Said::None, Said::Number);
    let vector = |v: Option<V3>| v.map_or(Said::None, Said::Vector);
    let in_cell = |v: V3| if cell > 0.0 { Said::Vector(v.map(|x| (x / cell).floor())) } else { Said::None };
    vec![
        ("Distance", Said::Number(length(ab)), "Vector3.Distance(a, b)"),
        ("A to B", Said::Vector(ab), "b - a"),
        ("Direction A to B", unit(ab), "(b - a).normalized"),
        ("A + B", Said::Vector(each(a, b, |a, b| a + b)), "a + b"),
        ("A x B by parts", Said::Vector(each(a, b, |a, b| a * b)), "Vector3.Scale(a, b)"),
        ("Between (t)", Said::Vector(each(a, b, |a, b| a + (b - a) * t)), "Vector3.LerpUnclamped(a, b, t)"),
        ("Length of A", Said::Number(la), "a.magnitude"),
        ("Length of B", Said::Number(lb), "b.magnitude"),
        ("A of length 1", unit(a), "a.normalized"),
        ("Dot", Said::Number(dot(a, b)), "Vector3.Dot(a, b)"),
        ("Cross", Said::Vector(cross(a, b)), "Vector3.Cross(a, b)"),
        ("Angle", number(angle), "Vector3.Angle(a, b)"),
        ("Signed angle in 2D", number(signed), "Vector2.SignedAngle(a, b)"),
        ("A laid on B", vector(on(a, b)), "Vector3.Project(a, b)"),
        ("A off a wall facing B", vector(on(a, b).map(|p| each(a, p, |a, p| a - 2.0 * p))), "Vector3.Reflect(a, b.normalized)"),
        ("Cell of A", in_cell(a), "Vector3Int.FloorToInt(a / cell)"),
        ("Cell of B", in_cell(b), "Vector3Int.FloorToInt(b / cell)"),
        ("Steps between cells", if cell > 0.0 { Said::Number((0..3).map(|i| ((b[i] / cell).floor() - (a[i] / cell).floor()).abs()).sum()) } else { Said::None }, ""),
    ]
}

/// The quaternion of the angles of Unity's inspector, in degrees: about z, then x, then y.
pub fn quaternion(euler: V3) -> [f64; 4] {
    let h = euler.map(|v| v.to_radians() / 2.0);
    let (s, c) = (h.map(f64::sin), h.map(f64::cos));
    [
        s[0] * c[1] * c[2] + c[0] * s[1] * s[2],
        c[0] * s[1] * c[2] - s[0] * c[1] * s[2],
        c[0] * c[1] * s[2] - s[0] * s[1] * c[2],
        c[0] * c[1] * c[2] + s[0] * s[1] * s[2],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_goes_through_every_writing_and_back() {
        for bytes in [[255, 136, 0, 255], [12, 200, 77, 128], [0, 0, 0, 255], [255, 255, 255, 255], [90, 90, 90, 255], [130, 3, 250, 255]] {
            let c = Rgba::from_bytes(bytes);
            for w in Writing::ALL.into_iter().filter(|w| *w != Writing::Linear) {
                let back = w.read(&w.of(c), c).unwrap().bytes();
                assert!(back.iter().zip(bytes).all(|(a, b)| a.abs_diff(b) <= 1), "{w:?} {} {back:?} {bytes:?}", w.of(c));
            }
        }
        let c = hex("f80").unwrap();
        assert_eq!((Writing::Hsv.of(c), Writing::Hsl.of(c), Writing::CSharp.of(c)), ("32, 100%, 100%".into(), "32, 100%, 50%".into(), "new Color(1f, 0.533f, 0f)".into()));
        assert!(hex("#12345").is_err() && Writing::Bytes.read("300, 0, 0", c).is_err() && Writing::Parts.read("1, 2", c).is_err());
        assert!((Rgba::WHITE.contrast(hex("000").unwrap()) - 21.0).abs() < 0.01);
    }

    #[test]
    fn units_lead_to_each_other() {
        let s = Scale { pixels: 16.0, ..Scale::default() };
        for m in Measure::ALL {
            for from in 0..m.units().len() {
                for (i, (_, v)) in m.all(0.75, from, &s).into_iter().enumerate() {
                    let back = m.all(v, i, &s)[from].1;
                    assert!((back - 0.75).abs() < 1e-9, "{m:?} {from} {i}");
                }
            }
        }
        let of = |m: Measure, v, from, name: &str| m.all(v, from, &s).into_iter().find(|u| u.0 == name).unwrap().1;
        assert_eq!(of(Measure::Length, 3.0, 0, "Pixels"), 48.0);
        assert!((of(Measure::Speed, 36.0, 7, "Units per second") - 10.0).abs() < 1e-9);
        assert_eq!(of(Measure::Time, 4.0, 4, "Frames"), 120.0);
        assert!((of(Measure::Volume, 0.5, 0, "Decibels") + 6.0206).abs() < 1e-3);
        assert_eq!((number("3/4"), number("2 * 16"), number("1,5"), number("x"), number("1/0")), (Some(0.75), Some(32.0), Some(1.5), None, None));
        assert_eq!((short(1.0 / 3.0, 3), short(-0.0, 2), short(100.0, 2), short(0.00001, 3)), ("0.333".into(), "0".into(), "100".into(), "1.00e-5".into()));
    }

    #[test]
    fn vectors_answer_as_unity_does() {
        let (a, b) = (vector("(3, 4)").unwrap(), vector("new Vector3(0f, 10f, 0f)").unwrap());
        let of = |name: &str| between(a, b, 0.5, 2.0).into_iter().find(|l| l.0 == name).unwrap().1;
        assert_eq!((of("Length of A"), of("Dot"), of("Cross"), of("Between (t)"), of("Cell of A"), of("Steps between cells")), (Said::Number(5.0), Said::Number(40.0), Said::Vector([0.0, 0.0, 30.0]), Said::Vector([1.5, 7.0, 0.0]), Said::Vector([1.0, 2.0, 0.0]), Said::Number(4.0)));
        assert_eq!((of("A laid on B"), of("A off a wall facing B")), (Said::Vector([0.0, 4.0, 0.0]), Said::Vector([3.0, -4.0, 0.0])));
        assert!(matches!(of("Signed angle in 2D"), Said::Number(v) if (v - 36.8699).abs() < 1e-3));
        assert!(between(a, [0.0; 3], 0.0, 0.0).iter().any(|l| l.1 == Said::None));
        assert!(vector("1").is_none() && vector("a, b").is_none());
        // Quaternion.Euler(30, 45, 60) in Unity.
        let q = quaternion([30.0, 45.0, 60.0]);
        for (got, want) in q.iter().zip([0.391904, 0.200562, 0.360423, 0.822363]) { assert!((got - want).abs() < 1e-5, "{q:?}"); }
    }
}
