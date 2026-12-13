//! The state of the tools that draw, count and turn files into others: colours, gradients,
//! noise, atlases, sheets, sizes, units, vectors, sounds and names. What is typed and picked
//! lives in memory; only a pressed Save or Rename changes the project.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::RgbaImage;
use rune::{Latest, Pixels, TextEdit, Tx};

use crate::app::{Notice, Prompt, State, Tab};
use crate::bench::{Goes, Memo, Tool};
use crate::exports::Body;
use crate::numbers::{Measure, Rgba, Scale, Writing, number};
use crate::pixels::{self, Cut, Fit, Format, Gradient, Noise, Packing, Placed, Shown, Spread};
use crate::sounds::Make;
use crate::tools::Naming;
use crate::workspace::{Root, slashed};

/// The most files one tool takes at once.
pub const MAX_SOURCES: usize = 500;
/// The most colours kept beside the picker.
const MAX_KEPT: usize = 24;
/// The largest side of a picture drawn while it is being set up.
const PREVIEW: u32 = 512;

/// A colour under the hand: moved on the plane, or typed into one of its writings.
pub struct Hand {
    /// Hue, saturation, value: kept as such, so black does not forget its hue.
    hsv: [f32; 3],
    alpha: f32,
    /// The writing that is typed in, with its text; it leads while it can be read.
    pub typed: Option<(Writing, TextEdit)>,
    /// Takes the keys that come after the field was left.
    spare: TextEdit,
}

impl Hand {
    pub fn new(c: Rgba) -> Hand {
        Hand { hsv: c.hsv(), alpha: c.0[3], typed: None, spare: TextEdit::new("") }
    }
    /// What is wrong with the typed text.
    pub fn wrong(&self) -> Option<String> {
        let (w, edit) = self.typed.as_ref()?;
        w.read(&edit.text, Rgba::WHITE).err()
    }
    pub fn colour(&self) -> Rgba {
        let base = Rgba::from_hsv(self.hsv, self.alpha);
        // Text that says the same colour changes nothing, so no rounding creeps in.
        match &self.typed {
            Some((w, edit)) if edit.text != w.of(base) => w.read(&edit.text, base).unwrap_or(base),
            _ => base,
        }
    }
    pub fn hsv(&self) -> [f32; 3] {
        let (c, base) = (self.colour(), Rgba::from_hsv(self.hsv, self.alpha));
        if c == base { self.hsv } else { c.hsv() }
    }
    /// Takes what was typed as the colour and leaves the field.
    pub fn settle(&mut self) {
        (self.hsv, self.alpha) = (self.hsv(), self.colour().0[3]);
        self.typed = None;
    }
    pub fn put(&mut self, hsv: [f32; 3], alpha: f32) {
        (self.hsv, self.alpha, self.typed) = (hsv, alpha, None);
    }
    /// The field that is typed in.
    pub fn field(&mut self) -> &mut TextEdit {
        match &mut self.typed { Some((_, edit)) => edit, None => &mut self.spare }
    }
    pub fn alpha(&self) -> f32 {
        self.colour().0[3]
    }
    /// Opens a writing for typing.
    pub fn write(&mut self, w: Writing) {
        self.settle();
        let mut edit = TextEdit::new(w.of(self.colour()));
        edit.set_selection(0, edit.text.len());
        self.typed = Some((w, edit));
    }
}

/// A file a tool works on. It is only read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub name: String,
    pub path: PathBuf,
    /// Its place in the project, when it is in it.
    pub rel: Option<PathBuf>,
    /// Width and height of a picture.
    pub size: Option<(u32, u32)>,
}

/// A picture that is looked at: for its colours, or as a sheet of sprites.
pub struct Looked {
    pub source: Source,
    pub picture: Arc<RgbaImage>,
    pub pixels: Pixels,
    pub colours: Vec<Rgba>,
}

/// What was drawn in the background, for the question it answers.
pub struct Drawn {
    pub of: String,
    pub result: Result<(Arc<RgbaImage>, Pixels, Vec<Placed>), String>,
}

type Files = Result<Vec<(PathBuf, Body)>, String>;

pub struct Craft {
    pub hand: Hand,
    pub kept: Vec<Rgba>,
    pub looked: Option<Looked>,
    pub plane: Memo<Pixels>,

    gradient: Gradient,
    pub stop: usize,
    /// The colour of the stop in hand.
    pub tint: Hand,
    pub wide: TextEdit,
    pub high: TextEdit,
    pub drawn_gradient: Memo<Pixels>,

    pub noise: Noise,
    pub side: u32,

    /// The files of the atlas, of the resizer and of the converter.
    pub sources: [Vec<Source>; 3],
    pub packing: Packing,

    pub sheet: Option<Looked>,
    /// Columns and rows, or the size of a frame; then the margin, the gap.
    pub by_size: bool,
    pub cut: [TextEdit; 6],
    pub fps: f32,
    pub playing: bool,
    pub frame: usize,
    /// The frames played, from and to; none plays all.
    pub range: Option<(usize, usize)>,
    /// The frame that is shown.
    pub shot: Memo<Pixels>,
    tick: Latest<()>,

    pub fit: Fit,
    pub size: TextEdit,
    pub sharp: bool,
    /// None keeps the format of each file.
    pub format: Option<Format>,
    /// The folder the new files go into (empty: beside the old ones), and the end of their
    /// names, for pictures and for sounds.
    pub out: [(TextEdit, TextEdit); 2],

    pub make: Make,

    pub measure: Measure,
    pub amount: TextEdit,
    pub unit: usize,
    /// Pixels in a unit, units in a tile, metres in a unit, frames a second, the fixed step, beats a minute.
    pub scale: [TextEdit; 6],

    pub a: TextEdit,
    pub b: TextEdit,
    pub t: TextEdit,
    pub cell: TextEdit,
    pub euler: TextEdit,

    pub dir: PathBuf,
    pub names: Vec<String>,
    pub only: TextEdit,
    pub naming: Naming,
    pub rule: [TextEdit; 4],

    pub drawn: Option<Drawn>,
    asked: String,
    draw: Latest<Drawn>,
    job: Latest<(String, Files)>,
    ready: Option<(String, Vec<(PathBuf, Body)>)>,
}

impl Default for Craft {
    fn default() -> Craft {
        let e = |t: &str| TextEdit::new(t);
        let (first, last) = (Rgba::from_bytes([38, 28, 74, 255]), Rgba::from_bytes([246, 178, 107, 255]));
        Craft {
            hand: Hand::new(Rgba::from_bytes([142, 240, 190, 255])), kept: Vec::new(), looked: None, plane: Memo::default(),
            gradient: Gradient { stops: vec![(0.0, first), (1.0, last)], spread: Spread::Linear, angle: 0.0, bands: 0 }, stop: 0, tint: Hand::new(first),
            wide: e("512"), high: e("64"), drawn_gradient: Memo::default(),
            noise: Noise::default(), side: 512,
            sources: Default::default(), packing: Packing::default(),
            sheet: None, by_size: false, cut: [e("4"), e("1"), e("0"), e("0"), e("0"), e("0")], fps: 8.0, playing: false, frame: 0, range: None, shot: Memo::default(), tick: Latest::default(),
            fit: Fit::Percent, size: e("50"), sharp: false, format: None, out: [(e(""), e("-small")), (e(""), e("-new"))],
            make: Make::default(),
            measure: Measure::Length, amount: e("1"), unit: 0, scale: [e("100"), e("1"), e("1"), e("60"), e("0.02"), e("120")],
            a: e("4, 1"), b: e("2, 3"), t: e("0.5"), cell: e("1"), euler: e("0, 90, 0"),
            dir: PathBuf::new(), names: Vec::new(), only: e(""), naming: Naming::default(), rule: [e(""), e(""), e(""), e("")],
            drawn: None, asked: String::new(), draw: Latest::default(), job: Latest::default(), ready: None,
        }
    }
}

/// The list of files of a tool that takes several.
pub fn list_of(tool: Tool) -> Option<usize> {
    match tool {
        Tool::Atlas => Some(0),
        Tool::Resize => Some(1),
        Tool::Sounds => Some(2),
        _ => None,
    }
}

fn whole(edit: &TextEdit) -> Option<u32> {
    edit.text.trim().parse().ok()
}

/// The picture over a checkerboard, so what is clear can be seen.
fn over_checks(p: &RgbaImage) -> Pixels {
    let mut out = p.clone();
    let step = (p.width().max(p.height()) / 32).clamp(1, 32);
    for (x, y, px) in out.enumerate_pixels_mut() {
        let a = px[3] as u32;
        if a < 255 {
            let ground = if (x / step + y / step).is_multiple_of(2) { 92 } else { 72 };
            for c in 0..3 { px[c] = ((px[c] as u32 * a + ground * (255 - a)) / 255) as u8; }
            px[3] = 255;
        }
    }
    Pixels::from_rgba(out.width(), out.height(), out.into_raw())
}

impl Craft {
    /// Another project: its files go, what was set stays.
    pub fn leave(&mut self) {
        self.draw.cancel();
        self.job.cancel();
        (self.looked, self.sheet, self.drawn, self.ready) = Default::default();
        (self.sources, self.dir, self.names, self.playing) = Default::default();
        self.asked.clear();
    }

    pub fn set_waker(&mut self, waker: rune::Waker) {
        self.tick.set_waker(waker.clone());
        self.draw.set_waker(waker.clone());
        self.job.set_waker(waker);
    }

    pub fn working(&self) -> bool {
        self.job.is_pending()
    }
    pub fn drawing(&self) -> bool {
        self.draw.is_pending()
    }

    // ── Colours ────────────────────────────────────────────────────────────────────────────

    pub fn keep(&mut self, c: Rgba) {
        self.kept.retain(|k| k.bytes() != c.bytes());
        self.kept.insert(0, c);
        self.kept.truncate(MAX_KEPT);
    }

    // ── Gradients ──────────────────────────────────────────────────────────────────────────

    /// The gradient with the colour in hand at its stop.
    pub fn gradient(&self) -> Gradient {
        let mut g = self.gradient.clone();
        if let Some(stop) = g.stops.get_mut(self.stop) { stop.1 = self.tint.colour(); }
        g
    }
    pub fn set_gradient(&mut self, change: impl FnOnce(&mut Gradient)) {
        self.gradient = self.gradient();
        change(&mut self.gradient);
        self.stop = self.stop.min(self.gradient.stops.len().saturating_sub(1));
        self.tint = Hand::new(self.gradient.stops[self.stop].1);
    }
    pub fn pick_stop(&mut self, i: usize) {
        self.gradient = self.gradient();
        self.stop = i.min(self.gradient.stops.len() - 1);
        self.tint = Hand::new(self.gradient.stops[self.stop].1);
    }
    /// A new stop at `at`, in the colour the gradient has there.
    pub fn add_stop(&mut self, at: f32) {
        let mut g = self.gradient();
        if g.stops.len() >= 16 { return; }
        let smooth = Gradient { bands: 0, ..g.clone() };
        g.stops.push((at, smooth.at(at)));
        self.gradient = g;
        self.pick_stop_last();
    }
    fn pick_stop_last(&mut self) {
        self.stop = self.gradient.stops.len() - 1;
        self.tint = Hand::new(self.gradient.stops[self.stop].1);
    }
    pub fn drop_stop(&mut self) {
        if self.gradient.stops.len() > 2 {
            self.gradient.stops.remove(self.stop);
            self.stop = self.stop.saturating_sub(1);
            self.tint = Hand::new(self.gradient.stops[self.stop].1);
        }
    }
    /// The size of the picture of the gradient, or why it cannot be made.
    pub fn gradient_size(&self) -> Result<(u32, u32), String> {
        match (whole(&self.wide), whole(&self.high)) {
            (Some(w), Some(h)) if (1..=pixels::MAX_SIDE).contains(&w) && (1..=pixels::MAX_SIDE).contains(&h) => Ok((w, h)),
            _ => Err(format!("A side is a number from 1 to {}.", pixels::MAX_SIDE)),
        }
    }

    // ── Sheets ─────────────────────────────────────────────────────────────────────────────

    /// How the open sheet is cut, or which number is missing.
    pub fn cutting(&self) -> Result<Cut, String> {
        let size = self.sheet.as_ref().map_or((1, 1), |s| s.picture.dimensions());
        let mut n = [0; 6];
        for (n, edit) in n.iter_mut().zip(&self.cut) { *n = whole(edit).filter(|v| *v <= 16384).ok_or("Every field is a whole number.")?; }
        let [a, b, mx, my, gx, gy] = n;
        if a == 0 || b == 0 { return Err(if self.by_size { "A frame is at least one pixel wide and high." } else { "There is at least one column and one row." }.to_string()); }
        if self.by_size { return Ok(Cut { cell: [a, b], margin: [mx, my], gap: [gx, gy] }); }
        // Columns share what margins and gaps leave.
        let share = |side: u32, n: u32, margin: u32, gap: u32| side.checked_sub(margin + gap * (n - 1)).map(|left| left / n).filter(|v| *v > 0).ok_or("The sheet is too small for that many frames.".to_string());
        Ok(Cut { cell: [share(size.0, a, mx, gx)?, share(size.1, b, my, gy)?], margin: [mx, my], gap: [gx, gy] })
    }

    pub fn frames(&self) -> Vec<[u32; 4]> {
        let Some(sheet) = &self.sheet else { return Vec::new() };
        self.cutting().map(|c| c.frames(sheet.picture.dimensions())).unwrap_or_default()
    }

    /// The first and the last frame that play.
    pub fn span(&self) -> (usize, usize) {
        let last = self.frames().len().saturating_sub(1);
        let (a, b) = self.range.unwrap_or((0, last));
        (a.min(last), b.min(last).max(a.min(last)))
    }

    pub fn step(&mut self, by: i32) {
        let (a, b) = self.span();
        let n = (b - a + 1) as i32;
        self.frame = a + (self.frame.clamp(a, b) as i32 - a as i32 + by).rem_euclid(n) as usize;
    }

    // ── Numbers ────────────────────────────────────────────────────────────────────────────

    pub fn scale(&self) -> Scale {
        let usual = Scale::default();
        let n = |i: usize, or: f64| number(&self.scale[i].text).filter(|v| *v > 0.0).unwrap_or(or);
        Scale { pixels: n(0, usual.pixels), tile: n(1, usual.tile), metres: n(2, usual.metres), fps: n(3, usual.fps), fixed: n(4, usual.fixed), bpm: n(5, usual.bpm) }
    }

    // ── Names ──────────────────────────────────────────────────────────────────────────────

    /// The files whose names hold every word typed.
    pub fn named(&self) -> Vec<String> {
        let words = crate::find::words(&self.only.text);
        self.names.iter().filter(|n| { let low = n.to_lowercase(); words.iter().all(|w| low.contains(w.as_str())) }).cloned().collect()
    }

    /// The old and the new names, or why the rule cannot be used.
    pub fn renames(&self) -> Result<Vec<(String, String)>, String> {
        let old = self.named();
        let naming = Naming { find: self.rule[0].text.clone(), with: self.rule[1].text.clone(), before: self.rule[2].text.clone(), after: self.rule[3].text.clone(), ..self.naming.clone() };
        let new = naming.names(&old)?;
        let mut seen: std::collections::HashSet<String> = self.names.iter().filter(|n| !old.contains(n)).map(|n| n.to_lowercase()).collect();
        for name in &new {
            Root::check_name(name).map_err(|e| e.to_string())?;
            if !seen.insert(name.to_lowercase()) { return Err(format!("{name} would be there twice.")); }
        }
        Ok(old.into_iter().zip(new).collect())
    }
}

fn read_picture(source: &Source) -> Result<RgbaImage, String> {
    let bytes = read_file(source)?;
    pixels::read(&bytes).map_err(|e| format!("{}: {e}", source.name))
}

fn read_file(source: &Source) -> Result<Vec<u8>, String> {
    const MAX: u64 = 512 * 1024 * 1024;
    let said = |e: std::io::Error| format!("Cannot read {}: {e}", source.name);
    if std::fs::metadata(&source.path).map_err(said)?.len() > MAX { return Err(format!("{} is too large.", source.name)); }
    std::fs::read(&source.path).map_err(said)
}

fn atlas(sources: &[Source], how: Packing) -> Result<(RgbaImage, Vec<Placed>), String> {
    let mut pictures = Vec::new();
    for s in sources {
        // Two files of one name in different folders are told apart by their folders.
        let twice = sources.iter().filter(|o| o.name == s.name).count() > 1;
        let name = if twice { s.rel.as_ref().map_or_else(|| s.path.to_string_lossy().into_owned(), |r| slashed(r)) } else { s.name.clone() };
        pictures.push((name, read_picture(s)?));
    }
    pixels::pack(&pictures, how)
}

impl State {
    /// A file picked for a tool of this module.
    pub(crate) fn craft_open(&mut self, name: &str, path: &Path, rel: Option<PathBuf>) {
        let source = Source { size: self.craft_size(path), name: Path::new(name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path: path.to_path_buf(), rel };
        let tool = self.bench.tool;
        if let Some(i) = list_of(tool) {
            let list = &mut self.bench.craft.sources[i];
            if let Some(at) = list.iter().position(|s| s.path == source.path) {
                // In the open picker a second press drops it again.
                if self.prompt == Some(Prompt::ToolFile) { list.remove(at); }
            } else if list.len() < MAX_SOURCES {
                list.push(source);
            } else {
                self.error(format!("{MAX_SOURCES} files at once are the most."));
            }
            return;
        }
        match read_picture(&source) {
            Ok(picture) => {
                let found = crate::swatch::palette(picture.width(), picture.height(), picture.as_raw(), crate::swatch::COLORS);
                let looked = Looked { source, pixels: over_checks(&picture), picture: Arc::new(picture), colours: found.into_iter().map(|[r, g, b]| Rgba::from_bytes([r, g, b, 255])).collect() };
                let c = &mut self.bench.craft;
                if tool == Tool::Sheet {
                    (c.sheet, c.frame, c.range, c.playing) = (Some(looked), 0, None, false);
                } else {
                    c.looked = Some(looked);
                }
            }
            Err(e) => self.error(e),
        }
    }

    fn craft_size(&self, path: &Path) -> Option<(u32, u32)> {
        if self.bench.tool == Tool::Sounds { None } else { image::image_dimensions(path).ok() }
    }

    /// Adds every file of the dialog that lies in the folder `dir`.
    pub fn craft_folder(&mut self, dir: &Path) {
        let Some(i) = list_of(self.bench.tool) else { return };
        let Some(root) = self.root.clone() else { return };
        let files: Vec<PathBuf> = self.bench.files.iter().filter(|f| f.parent() == Some(dir)).cloned().collect();
        for rel in files {
            let Ok(path) = root.file_path(&rel) else { continue };
            let list = &mut self.bench.craft.sources[i];
            if list.len() >= MAX_SOURCES { break; }
            if !list.iter().any(|s| s.path == path) {
                let size = if i == 2 { None } else { image::image_dimensions(&path).ok() };
                list.push(Source { name: rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path, rel: Some(rel), size });
            }
        }
    }

    /// Takes the pixel under the pointer of the picture that is looked at.
    pub fn craft_pixel(&mut self, u: f32, v: f32) {
        let c = &mut self.bench.craft;
        let Some(l) = &c.looked else { return };
        let (w, h) = l.picture.dimensions();
        let at = |k: f32, side: u32| ((k.clamp(0.0, 1.0) * side as f32) as u32).min(side - 1);
        c.hand = Hand::new(Rgba::from_bytes(l.picture.get_pixel(at(u, w), at(v, h)).0));
    }

    /// Keeps the colours beside the picker as a design block of the category Palette.
    pub fn craft_palette(&mut self, tx: &mut Tx) {
        let colours: Vec<[u8; 3]> = self.bench.craft.kept.iter().map(|c| { let [r, g, b, _] = c.bytes(); [r, g, b] }).collect();
        if colours.is_empty() { return; }
        let body = crate::swatch::block_text("Tools, Colour", &colours);
        if let Some(id) = self.db(|store| store.add_block_with("Palette", "Palette", &body)) {
            self.reload_records();
            self.go(&crate::find::Ref::Record(crate::store::Kind::Block, id), tx);
            self.notice = Some(Notice::Info("Kept as the block \"Palette\"".to_string()));
        }
    }

    // ── Work in the background ─────────────────────────────────────────────────────────────

    /// Asks for the picture the tool in use shows, when it is another than the last one, moves
    /// a playing sheet on, and lands what is done. True when something is to be drawn anew.
    pub(crate) fn craft_poll(&mut self) -> bool {
        let mut changed = false;
        let here = self.tab == Tab::Tools;
        let tool = self.bench.tool;
        let c = &mut self.bench.craft;
        if let Some(drawn) = c.draw.take() {
            c.drawn = Some(drawn);
            changed = true;
        }
        let want = match tool {
            Tool::Noise if here => format!("{:?} {}", c.noise, c.side),
            Tool::Atlas if here && !c.sources[0].is_empty() => format!("{:?} {:?}", c.packing, c.sources[0]),
            _ => String::new(),
        };
        if !want.is_empty() && want != c.asked {
            c.asked.clone_from(&want);
            if tool == Tool::Noise {
                let side = c.side.min(PREVIEW);
                c.draw.request((want, c.noise, side), |(of, noise, side)| {
                    let p = noise.draw(side, side);
                    Drawn { of, result: Ok((Arc::new(p.clone()), over_checks(&p), Vec::new())) }
                });
            } else {
                c.draw.request((want, c.sources[0].clone(), c.packing), |(of, sources, how)| Drawn { of, result: atlas(&sources, how).map(|(p, placed)| { let shown = over_checks(&p); (Arc::new(p), shown, placed) }) });
            }
        }
        if c.tick.take().is_some() && c.playing {
            c.step(1);
            changed = true;
        }
        if here && tool == Tool::Sheet && c.playing && !c.tick.is_pending() {
            let wait = std::time::Duration::from_secs_f32(1.0 / c.fps.clamp(1.0, 60.0));
            c.tick.request(wait, std::thread::sleep);
        }
        if let Some((about, files)) = c.job.take() {
            changed = true;
            match files {
                Ok(files) => self.bench.craft.ready = Some((about, files)),
                Err(e) => self.error(e),
            }
        }
        // The list of files waits until no other dialog is open.
        if self.prompt.is_none() && let Some((about, files)) = self.bench.craft.ready.take() {
            changed = true;
            self.put_files(about, files);
        }
        changed
    }

    /// Writes one or two new files at once; more, or ones that are there, are listed first.
    fn put_files(&mut self, about: String, files: Vec<(PathBuf, Body)>) {
        let Some(root) = self.root.clone() else { return };
        if files.len() > 2 || files.iter().any(|(rel, _)| root.size(rel).is_some()) {
            return self.ask_export(about, false, files);
        }
        for (rel, body) in &files {
            if let Err(e) = crate::exports::write(&root, rel, body) { return self.error(e); }
        }
        self.rebuild_rows();
        self.notice = Some(Notice::Info(format!("Saved {}", files.iter().map(|(rel, _)| slashed(rel)).collect::<Vec<_>>().join(" and "))));
    }

    /// Where the picture of the tool in use goes at first.
    pub(crate) fn craft_usual(&self) -> Option<String> {
        Some(match self.bench.tool {
            Tool::Gradient => "Art/gradient.png",
            Tool::Noise => "Art/noise.png",
            Tool::Atlas => "Art/atlas.png",
            _ => return None,
        }.to_string())
    }

    /// Draws the picture in its full size and saves it as the PNG file `rel`.
    pub(crate) fn craft_save(&mut self, rel: PathBuf) {
        let c = &mut self.bench.craft;
        let png = |p: RgbaImage| pixels::file(&p, Format::Png);
        match self.bench.tool {
            Tool::Gradient => {
                let (g, size) = (c.gradient(), match c.gradient_size() { Ok(size) => size, Err(e) => return self.error(e) });
                c.job.request((), move |()| ("The picture of a gradient.".to_string(), png(g.draw(size.0, size.1)).map(|b| vec![(rel, Body::Bytes(b))])));
            }
            Tool::Noise => {
                let (noise, side) = (c.noise, c.side);
                c.job.request((), move |()| ("The picture of a noise.".to_string(), png(noise.draw(side, side)).map(|b| vec![(rel, Body::Bytes(b))])));
            }
            Tool::Atlas => {
                let (sources, how) = (c.sources[0].clone(), c.packing);
                c.job.request((), move |()| {
                    let made = atlas(&sources, how).and_then(|(p, placed)| {
                        let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let json = pixels::atlas_json(&name, p.dimensions(), &placed);
                        Ok(vec![(rel.clone(), Body::Bytes(png(p)?)), (rel.with_extension("json"), Body::Text(json))])
                    });
                    (format!("An atlas of {} pictures, with the places of each as JSON.", sources.len()), made)
                });
            }
            _ => {}
        }
    }

    /// The path of a new file made from `source`: in the folder typed, or beside the old one.
    fn craft_target(&self, source: &Source, kind: usize, ext: &str) -> Result<PathBuf, String> {
        let (into, end) = &self.bench.craft.out[kind];
        let typed = into.text.trim().trim_matches('/');
        let dir = if !typed.is_empty() { PathBuf::from(typed) } else {
            match &source.rel {
                Some(rel) if !self.locked(rel) => rel.parent().unwrap_or(Path::new("")).to_path_buf(),
                Some(_) => return Err(format!("{} lies in the Unity project, which is read-only here. Type a folder the new files go into.", source.name)),
                None => return Err(format!("{} is not from the project. Type a folder the new files go into.", source.name)),
            }
        };
        let stem = Path::new(&source.name).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.writable(&dir.join(format!("{stem}{}.{ext}", end.text.trim())))
    }

    /// The files of a tool that takes several, with the paths of the new ones.
    pub fn craft_targets(&self) -> Result<Vec<(Source, PathBuf)>, String> {
        let c = &self.bench.craft;
        let (list, kind) = match self.bench.tool { Tool::Resize => (1, 0), Tool::Sounds => (2, 1), _ => return Ok(Vec::new()) };
        let mut seen = std::collections::HashSet::new();
        c.sources[list].iter().map(|s| {
            let ext = if kind == 1 { c.make.kind.ext() } else { self.format_of(s).ext() };
            let to = self.craft_target(s, kind, ext)?;
            if !seen.insert(slashed(&to).to_lowercase()) { return Err(format!("Two of the new files would be {}.", slashed(&to))); }
            if s.rel.as_ref() == Some(&to) { return Err(format!("{} would replace itself. Give the new files an end of the name or a folder.", s.name)); }
            Ok((s.clone(), to))
        }).collect()
    }

    fn format_of(&self, s: &Source) -> Format {
        self.bench.craft.format.unwrap_or_else(|| match Path::new(&s.name).extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
            Some("jpg" | "jpeg") => Format::Jpeg,
            Some("webp") => Format::WebP,
            _ => Format::Png,
        })
    }

    /// Makes the other sizes, or the other sounds, and shows them in a list before any is written.
    pub fn craft_batch(&mut self) {
        let targets = match self.craft_targets() { Ok(t) if !t.is_empty() => t, Ok(_) => return, Err(e) => return self.error(e) };
        let many = targets.len();
        if self.bench.tool == Tool::Resize {
            let formats: Vec<Format> = targets.iter().map(|(s, _)| self.format_of(s)).collect();
            let c = &mut self.bench.craft;
            let Some(to) = number(&c.size.text) else { return self.error("The size is a number above 0.") };
            let (fit, sharp) = (c.fit, c.sharp);
            c.job.request((), move |()| (format!("{many} pictures in another size. The old ones stay."), targets.into_iter().zip(formats).map(|((s, rel), format)| {
                let p = read_picture(&s)?;
                let size = fit.size(p.dimensions(), to).map_err(|e| format!("{}: {e}", s.name))?;
                Ok((rel, Body::Bytes(pixels::file(&pixels::resize(&p, size, sharp), format)?)))
            }).collect()));
        } else {
            let make = self.bench.craft.make;
            self.bench.craft.job.request((), move |()| (format!("{many} sounds as {}. The old ones stay.", make.kind.label()), targets.into_iter().map(|(s, rel)| Ok((rel, Body::Bytes(crate::sounds::convert(read_file(&s)?, Path::new(&s.name), &make)?)))).collect()));
        }
    }

    /// Saves the frames that play as pictures of their own, in a folder beside the sheet.
    /// Clear frames are left out.
    pub fn save_frames(&mut self) {
        let c = &self.bench.craft;
        let Some(sheet) = &c.sheet else { return };
        let stem = Path::new(&sheet.source.name).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let dir = match &sheet.source.rel { Some(rel) if !self.locked(rel) => rel.with_file_name(format!("{stem} frames")), _ => Path::new("Art").join(format!("{stem} frames")) };
        let (a, b) = c.span();
        let (frames, picture) = (c.frames(), sheet.picture.clone());
        if frames.is_empty() { return; }
        if let Err(e) = self.writable(&dir.join("x.png")) { return self.error(e); }
        self.bench.craft.job.request((), move |()| {
            let made: Files = frames[a..=b].iter().enumerate().filter(|(_, f)| !pixels::is_clear(&picture, **f))
                .map(|(i, f)| Ok((dir.join(format!("{stem}_{:02}.png", a + i)), Body::Bytes(pixels::file(&pixels::part_of(&picture, *f), Format::Png)?)))).collect();
            (format!("The frames of {stem}, each as a picture."), made.and_then(|f| if f.is_empty() { Err("Every frame is clear.".to_string()) } else { Ok(f) }))
        });
    }

    // ── Names ──────────────────────────────────────────────────────────────────────────────

    /// Shows the files of the folder `dir` in the renamer.
    pub fn names_in(&mut self, dir: &Path) {
        if self.prompt == Some(Prompt::ToolFile) { self.prompt = None; }
        let Some(root) = &self.root else { return };
        match root.list(dir) {
            Ok(entries) => {
                let names = entries.into_iter().filter(|e| !e.is_dir).map(|e| e.name).collect();
                let c = &mut self.bench.craft;
                (c.dir, c.names) = (dir.to_path_buf(), names);
            }
            Err(e) => self.error(e),
        }
    }

    /// Opens the picker of a folder for the renamer.
    pub fn ask_names_dir(&mut self) {
        if self.prompt.is_some() { return; }
        let Some(root) = &self.root else { return };
        let mut dirs: Vec<PathBuf> = crate::find::scan(root).paths.iter().filter_map(|f| f.parent().map(Path::to_path_buf)).filter(|d| !self.locked(d)).collect();
        dirs.sort();
        dirs.dedup();
        (self.bench.files, self.bench.query, self.bench.into) = (dirs, TextEdit::new(""), Goes::Folder);
        self.prompt = Some(Prompt::ToolFile);
    }

    /// Renames the files by the rule shown. Nothing is replaced: names that wait for each
    /// other (a to b while b goes to c) are taken in an order that lets each one go.
    pub fn rename_files(&mut self) {
        let Some(root) = self.root.clone() else { return };
        let dir = self.bench.craft.dir.clone();
        if self.refuse_locked(&dir) { return; }
        let mut left: Vec<(String, String)> = match self.bench.craft.renames() { Ok(r) => r.into_iter().filter(|(a, b)| a != b).collect(), Err(e) => return self.error(e) };
        if let Some(doc) = self.doc.as_ref().filter(|d| d.dirty() && left.iter().any(|(old, _)| d.rel == dir.join(old))) {
            let name = doc.name.clone();
            return self.error(format!("{name} has unsaved changes. Save or discard them first."));
        }
        let (mut done, mut failed) = (0, None);
        let mut ring = 0;
        while let Some(at) = left.iter().position(|(old, new)| !left.iter().any(|(o, _)| o != old && o.to_lowercase() == new.to_lowercase())).or((!left.is_empty()).then_some(0)) {
            let (old, new) = left[at].clone();
            let waits = left.iter().any(|(o, _)| *o != old && o.to_lowercase() == new.to_lowercase());
            // All wait in a ring: one steps aside under a name of its own.
            let aside = if waits { ring += 1; Some(format!("{old}.cedarhub-{ring}")) } else { None };
            let to = aside.clone().unwrap_or_else(|| new.clone());
            match root.rename(&dir.join(&old), &to) {
                Ok(now) => {
                    if let Some(Err(e)) = self.store.as_ref().map(|store| store.rename_path(&dir.join(&old), &now)) { failed = Some(e.to_string()); }
                    self.moved(&dir.join(&old), &now);
                    match aside { Some(name) => left[at].0 = name, None => { left.remove(at); done += 1; } }
                }
                Err(e) => { failed = Some(e.to_string()); break; }
            }
        }
        self.reload_records();
        self.rebuild_rows();
        self.names_in(&dir);
        match failed {
            Some(e) => self.error(format!("Renamed {done} files, then stopped: {e}")),
            None => self.notice = Some(Notice::Info(format!("Renamed {done} files"))),
        }
    }
}

/// The picture of the plane a colour is picked on: saturation to the right, value up.
pub fn plane(hue: f32) -> Pixels {
    // The shape of the plane on the screen: another one would be cut.
    let (w, h) = (100, 72);
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w { out.extend(Rgba::from_hsv([hue, x as f32 / (w - 1) as f32, 1.0 - y as f32 / (h - 1) as f32], 1.0).bytes()); }
    }
    Pixels::from_rgba(w as u32, h as u32, out)
}

/// One frame of a sheet over a checkerboard.
pub fn frame_pixels(p: &RgbaImage, frame: [u32; 4]) -> Pixels {
    over_checks(&pixels::part_of(p, frame))
}

/// A gradient as a picture over a checkerboard.
pub fn gradient_pixels(g: &Gradient, w: u32, h: u32) -> Pixels {
    over_checks(&g.draw(w, h))
}

/// Gradients to begin with: name and stops.
pub const GRADIENTS: [(&str, &[(f32, &str)]); 8] = [
    ("Dusk", &[(0.0, "261C4A"), (0.45, "A0466E"), (1.0, "F6B26B")]),
    ("Fire", &[(0.0, "1A0500"), (0.35, "B81F00"), (0.7, "FF9A1F"), (1.0, "FFF6C8")]),
    ("Ice", &[(0.0, "0B2545"), (0.5, "5AA9E6"), (1.0, "F0FBFF")]),
    ("Poison", &[(0.0, "0D1B0F"), (0.5, "3F8F2F"), (1.0, "D8FF5A")]),
    ("Health", &[(0.0, "D7263D"), (0.5, "F6AE2D"), (1.0, "4CB944")]),
    ("Grey", &[(0.0, "000000"), (1.0, "FFFFFF")]),
    ("Fade out", &[(0.0, "FFFFFFFF"), (1.0, "FFFFFF00")]),
    ("Rainbow", &[(0.0, "FF0000"), (0.17, "FFFF00"), (0.33, "00FF00"), (0.5, "00FFFF"), (0.67, "0000FF"), (0.83, "FF00FF"), (1.0, "FF0000")]),
];

impl State {
    pub fn craft_preset(&mut self, stops: &[(f32, &str)]) {
        let stops = stops.iter().filter_map(|(at, c)| Some((*at, crate::numbers::hex(c).ok()?))).collect();
        let c = &mut self.bench.craft;
        c.stop = 0;
        c.set_gradient(|_| {});
        c.gradient.stops = stops;
        c.tint = Hand::new(c.gradient.stops[0].1);
    }

    pub fn another_noise(&mut self) {
        let n = &mut self.bench.craft.noise;
        n.seed = n.seed % 9999 + 1;
    }

    pub fn set_noise_shown(&mut self, shown: Shown) {
        self.bench.craft.noise.shown = shown;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_in_hand_keeps_its_hue_and_follows_what_is_typed() {
        let mut h = Hand::new(Rgba::from_bytes([255, 128, 0, 255]));
        let hue = h.hsv()[0];
        h.put([hue, 0.0, 0.0], 1.0);
        assert_eq!((h.colour().hex(), h.hsv()[0]), ("#000000".to_string(), hue), "black keeps the hue");
        h.write(Writing::Hex);
        assert_eq!(h.hsv()[0], hue);
        h.typed.as_mut().unwrap().1 = TextEdit::new("#00FF");
        assert_eq!((h.colour().hex(), h.wrong()), ("#0000FF".to_string(), None), "four digits are a colour with its alpha");
        h.typed.as_mut().unwrap().1 = TextEdit::new("#00F0F");
        assert!(h.wrong().is_some() && h.colour().hex() == "#000000");
        h.typed.as_mut().unwrap().1 = TextEdit::new("#00FF00");
        h.settle();
        assert_eq!((h.colour().hex(), h.typed.is_none()), ("#00FF00".to_string(), true));
    }

    #[test]
    fn stops_are_added_moved_and_taken_out() {
        let mut c = Craft::default();
        c.set_gradient(|g| g.stops = vec![(0.0, crate::numbers::hex("000").unwrap()), (1.0, crate::numbers::hex("fff").unwrap())]);
        c.add_stop(0.5);
        assert_eq!((c.stop, c.tint.colour().hex()), (2, "#808080".to_string()));
        c.tint.put([0.0, 1.0, 1.0], 1.0);
        c.pick_stop(0);
        assert_eq!(c.gradient().at(0.5).hex(), "#FF0000");
        c.drop_stop();
        c.drop_stop();
        assert_eq!(c.gradient().stops.len(), 2, "two stay");
    }

    #[test]
    fn names_that_meet_are_refused_before_anything_is_renamed() {
        let mut c = Craft { names: ["a1.txt", "a2.txt", "b.txt"].map(String::from).to_vec(), only: TextEdit::new("a"), ..Craft::default() };
        c.rule[0] = TextEdit::new("1");
        c.rule[1] = TextEdit::new("2");
        assert!(c.renames().unwrap_err().contains("twice"));
        c.rule[1] = TextEdit::new("3");
        assert_eq!(c.renames().unwrap()[0], ("a1.txt".to_string(), "a3.txt".to_string()));
        c.rule = [TextEdit::new("a1"), TextEdit::new("b"), TextEdit::new(""), TextEdit::new("")];
        assert!(c.renames().is_err(), "b.txt is there, though not among the files renamed");
    }
}
