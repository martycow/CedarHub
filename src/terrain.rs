//! The heights of a world map as a heightmap for a Unity terrain, and a heightmap as the
//! heights of a map.
//!
//! The file is what Unity itself reads and writes as RAW: a square of 16-bit heights, low byte
//! first, the south edge first. A small JSON file beside it says what the numbers mean in
//! metres. `assets/unity/CedarHubTerrainImporter.cs` makes the terrain from both.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use rune::{FileDialogOptions, Pixels, TextEdit, Tx};
use serde::{Deserialize, Serialize};

use crate::app::{BOARD_SIZE, Notice, Prompt, State};
use crate::exports::Body;
use crate::relief::{self, COLS, HIGHEST, LOWEST, METRES, ROWS, Relief};
use crate::workspace::{Root, slashed};

const IMPORTER: &str = include_str!("../assets/unity/CedarHubTerrainImporter.cs");
/// How wide the map can be in the game, in metres.
pub const WIDTHS: [i64; 6] = [250, 500, 1000, 2000, 4000, 8000];
/// The heights along a side of the terrain; Unity takes a power of two and one more.
pub const SIDES: [usize; 3] = [257, 513, 1025];
/// The largest file taken in, and the longest side of it.
const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_SIDE: usize = 8192;

/// What the numbers of a heightmap mean, as the script in Unity reads it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Info {
    #[serde(default)]
    pub map: String,
    /// The map of CedarHub; empty for a terrain made in Unity.
    #[serde(default)]
    pub id: String,
    pub resolution: usize,
    /// Metres from west to east and from south to north.
    pub width: f32,
    pub length: f32,
    /// What the numbers 0 and 65535 stand for, in metres above the sea.
    pub lowest: f32,
    pub highest: f32,
}

/// The heights as RAW, `side` along each side.
pub fn raw(relief: &Relief, side: usize) -> Vec<u8> {
    let last = (side - 1) as f32;
    let mut out = Vec::with_capacity(side * side * 2);
    for z in 0..side {
        for x in 0..side {
            let height = relief.at([x as f32 / last * BOARD_SIZE.0, (1.0 - z as f32 / last) * BOARD_SIZE.1]);
            let part = (height - LOWEST) / (HIGHEST - LOWEST);
            out.extend(((part * 65535.0).round().clamp(0.0, 65535.0) as u16).to_le_bytes());
        }
    }
    out
}

pub fn info(relief: &Relief, map: &str, id: &str, side: usize, width: i64) -> Info {
    let metres = relief.metres as f32;
    Info { map: map.trim().to_string(), id: id.to_string(), resolution: side, width: width as f32, length: width as f32 * BOARD_SIZE.1 / BOARD_SIZE.0, lowest: LOWEST * metres, highest: HIGHEST * metres }
}

/// A heightmap that was read: parts of 1, the north edge first.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub name: String,
    pub wide: usize,
    pub high: usize,
    values: Vec<f32>,
    pub info: Option<Info>,
}

impl Source {
    /// How much wider than high the land is.
    fn shape(&self) -> f32 {
        self.info.as_ref().map_or(self.wide as f32 / self.high as f32, |i| i.width / i.length)
    }
    /// Whether it has the shape of a map.
    pub fn fits(&self) -> bool {
        (self.shape() / (BOARD_SIZE.0 / BOARD_SIZE.1) - 1.0).abs() < 0.02
    }
}

/// Reads a heightmap: RAW by its ending, else a picture whose brightness is the height.
pub fn read(name: &str, bytes: &[u8], beside: Option<&str>) -> Result<Source, String> {
    let end = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    if !["raw", "r16"].contains(&end.as_str()) {
        let reader = || image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string());
        let (w, h) = reader()?.into_dimensions().map_err(|e| format!("{name} is neither a RAW heightmap nor a picture CedarHub reads: {e}"))?;
        if w as usize > MAX_SIDE || h as usize > MAX_SIDE || w < 2 || h < 2 {
            return Err(format!("{name} has {w} x {h} pixels; 2 to {MAX_SIDE} a side can be taken."));
        }
        let grey = reader()?.decode().map_err(|e| format!("{name}: {e}"))?.to_luma16();
        return Ok(Source { name: name.to_string(), wide: w as usize, high: h as usize, values: grey.into_raw().into_iter().map(|v| v as f32 / 65535.0).collect(), info: None });
    }
    let side = (bytes.len() / 2).isqrt();
    if !(2..=MAX_SIDE).contains(&side) || side * side * 2 != bytes.len() {
        return Err(format!("{name} is not a square of 16-bit heights, which is what Unity writes as RAW with \"Depth: Bit 16\"."));
    }
    let rows: Vec<&[u8]> = bytes.chunks(side * 2).collect();
    let values = rows.iter().rev().flat_map(|row| row.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b) as f32 / 65535.0)).collect();
    let sane = |i: &Info| i.resolution == side && i.width > 0.0 && i.length > 0.0 && i.highest > i.lowest && [i.width, i.length, i.lowest, i.highest].iter().all(|v| v.is_finite());
    let info = beside.and_then(|text| serde_json::from_str::<Info>(text.trim_start_matches('\u{feff}')).ok()).filter(sane);
    Ok(Source { name: name.to_string(), wide: side, high: side, values, info })
}

/// The source on the grid of a map. `cut` keeps its shape and takes the middle of it, else it
/// is stretched; `turned` puts its north edge south.
fn grid(source: &Source, cut: bool, turned: bool) -> Vec<f32> {
    let ratio = source.shape() / (BOARD_SIZE.0 / BOARD_SIZE.1);
    // The part of the width and of the height that is taken.
    let (pw, ph) = if !cut { (1.0, 1.0) } else if ratio > 1.0 { (1.0 / ratio, 1.0) } else { (1.0, ratio) };
    let (w, h) = ((source.wide - 1) as f32, (source.high - 1) as f32);
    // Each cell takes the mean of what lies in it, and between pixels what lies between them.
    let span = |n: usize, cells: usize, part: f32, long: f32| {
        let step = part * long / (cells - 1) as f32;
        let middle = (1.0 - part) / 2.0 * long + n as f32 * step;
        let tries = step.ceil().clamp(1.0, 64.0) as usize;
        (0..tries).map(|k| (middle + ((k as f32 + 0.5) / tries as f32 - 0.5) * step.max(1.0) * if tries > 1 { 1.0 } else { 0.0 }).clamp(0.0, long)).collect::<Vec<f32>>()
    };
    let value = |x: f32, y: f32| {
        let (c, r) = (x.floor() as usize, y.floor() as usize);
        let (fx, fy) = (x - c as f32, y - r as f32);
        let at = |c: usize, r: usize| source.values[r.min(source.high - 1) * source.wide + c.min(source.wide - 1)];
        let mix = |a: f32, b: f32, f: f32| a + (b - a) * f;
        mix(mix(at(c, r), at(c + 1, r), fx), mix(at(c, r + 1), at(c + 1, r + 1), fx), fy)
    };
    let across: Vec<Vec<f32>> = (0..COLS).map(|c| span(c, COLS, pw, w)).collect();
    let down: Vec<Vec<f32>> = (0..ROWS).map(|r| span(r, ROWS, ph, h)).collect();
    let mut out = Vec::with_capacity(COLS * ROWS);
    for r in 0..ROWS {
        let ys = &down[if turned { ROWS - 1 - r } else { r }];
        for xs in &across {
            out.push(ys.iter().map(|y| xs.iter().map(|x| value(*x, *y)).sum::<f32>()).sum::<f32>() / (xs.len() * ys.len()) as f32);
        }
    }
    out
}

/// What is set in the two dialogs.
#[derive(Default)]
pub struct Shown {
    pub width: i64,
    pub side: usize,
    pub source: Option<Source>,
    /// What the darkest and the brightest place stand for, in metres above the sea.
    pub low: TextEdit,
    pub high: TextEdit,
    pub cut: bool,
    pub turned: bool,
    grid: Vec<f32>,
}

impl Shown {
    /// The heights the map would get; `Err` says what does not work. `metres` is what the map
    /// has between two lines now, and is kept when the heights fit.
    pub fn made(&self, metres: i64, show: i64) -> Result<Relief, String> {
        let number = |e: &TextEdit, what: &str| e.text.trim().replace(',', ".").parse::<f32>().ok().filter(|v| v.is_finite()).ok_or(format!("{what} is not a number."));
        let (low, high) = (number(&self.low, "The lowest height")?, number(&self.high, "The highest height")?);
        if high <= low {
            return Err("The highest place has to be higher than the lowest.".to_string());
        }
        let heights: Vec<f32> = self.grid.iter().map(|v| low + v * (high - low)).collect();
        let (least, most) = heights.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        // A rounding error at the very edge is no reason for other lines.
        let fits = |m: i64| least >= (LOWEST - 0.01) * m as f32 && most <= (HIGHEST + 0.01) * m as f32;
        let last = METRES[METRES.len() - 1];
        let step = [metres].into_iter().chain(METRES).find(|m| fits(*m))
            .ok_or_else(|| format!("A map holds heights from {} to {} metres; this is {least:.0} to {most:.0}.", (LOWEST * last as f32) as i64, (HIGHEST * last as f32) as i64))?;
        Ok(Relief::from_heights(heights.iter().map(|v| v / step as f32), step, show))
    }
}

/// A small picture of a relief, one pixel for a cell.
pub fn preview(relief: &Relief) -> Pixels {
    let (w, h) = ((COLS - 1) as u32, (ROWS - 1) as u32);
    let mut out = vec![0; (w * h * 4) as usize];
    for row in 0..ROWS / 16 {
        for col in 0..COLS / 16 {
            let (side, part) = relief.picture(col, row, relief::CELL, true);
            let wide = side as usize * 4;
            for (n, line) in part.chunks(wide).enumerate() {
                let at = ((row * 16 + n) * w as usize + col * 16) * 4;
                out[at..at + wide].copy_from_slice(line);
            }
        }
    }
    Pixels::from_rgba(w, h, out)
}

impl State {
    fn map_title(&self) -> Option<(String, String)> {
        let id = self.board.clone()?;
        Some((self.boards.iter().find(|b| b.id == id)?.title.clone(), id))
    }

    /// The files of this map without their ending, and what is written there now. A map of the
    /// same name keeps its own.
    fn terrain_place(&self, root: &Root) -> Option<(PathBuf, bool, Option<Info>)> {
        let (title, id) = self.map_title()?;
        let (dir, unity) = self.export_dir("Terrain", "terrain");
        let name = crate::mirror::clean(&title);
        for n in 1.. {
            let stem = dir.join(if n == 1 { name.clone() } else { format!("{name} {n}") });
            let there = root.read_text(&with(&stem, "json")).ok().map(|t| serde_json::from_str::<Info>(&t).unwrap_or_default());
            if there.as_ref().is_none_or(|i| i.id == id) {
                return Some((stem, unity, there));
            }
        }
        None
    }

    /// Asks how large the map is in the game.
    pub fn ask_terrain(&mut self) {
        let (None, Some(_), Some(root)) = (&self.prompt, &self.desk.relief, self.root.clone()) else { return };
        // What was picked the last time stands in the files.
        let last = self.terrain_place(&root).and_then(|(_, _, info)| info);
        self.terrain = Shown {
            width: last.as_ref().map(|i| i.width as i64).filter(|w| WIDTHS.contains(w)).unwrap_or(1000),
            side: last.map(|i| i.resolution).filter(|s| SIDES.contains(s)).unwrap_or(513),
            ..Shown::default()
        };
        self.prompt = Some(Prompt::TerrainOut);
    }

    /// Goes on to the list of files.
    pub fn terrain_files(&mut self) {
        let (Some(Prompt::TerrainOut), Some(relief), Some(root)) = (&self.prompt, self.desk.relief.clone(), self.root.clone()) else { return };
        let (Some((stem, unity, _)), Some((title, id))) = (self.terrain_place(&root), self.map_title()) else { return };
        let info = info(&relief, &title, &id, self.terrain.side, self.terrain.width);
        let json = match serde_json::to_string_pretty(&info) {
            Ok(json) => json + "\n",
            Err(e) => return self.error(e),
        };
        let mut files = vec![(with(&stem, "raw"), Body::Bytes(raw(&relief, info.resolution))), (with(&stem, "json"), Body::Text(json))];
        let mut about = format!("The heights of \"{title}\": {} x {} m, from {} to {} m.", info.width, info.length.round(), info.lowest, info.highest);
        if unity {
            files.push((stem.with_file_name("Editor").join("CedarHubTerrainImporter.cs"), Body::Text(IMPORTER.to_string())));
            about.push_str(" Unity makes a terrain of them; CedarHub > Terrain > Place in the Open Scene puts it into a scene. What was sculpted in Unity is not replaced.");
        } else {
            about.push_str(" The project has no Unity folder, so they go into terrain/ of the project.");
        }
        self.prompt = None;
        self.ask_export(about, unity, files);
    }

    /// Shows the file dialog for a heightmap.
    pub fn ask_heightmap(&mut self, tx: &mut Tx) {
        if self.board.is_none() {
            return self.error("Make a map first: the heights go onto it");
        }
        // Where the script in Unity puts them, when it has.
        let back = self.root.as_ref().map(|root| {
            let back = root.path().join(self.export_dir("Terrain", "terrain").0).join("From Unity");
            if back.is_dir() { back } else { root.path().to_path_buf() }
        });
        let options = FileDialogOptions { title: "Take heights from a RAW file or a picture".into(), directory: back, ..Default::default() };
        tx.open_file(options, |s: &mut State, result, _| match result {
            Ok(Some(path)) => s.heightmap_path(&path),
            Ok(None) => {}
            Err(e) => s.error(format!("Cannot show the file dialog: {e}")),
        });
    }

    /// Reads a heightmap and shows what the map would become.
    pub fn heightmap_path(&mut self, path: &Path) {
        if self.prompt.is_some() || self.board.is_none() {
            return;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let bytes = match std::fs::metadata(path) {
            Ok(m) if m.len() > MAX_FILE => Err("The file is over 128 MB".to_string()),
            _ => std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display())),
        };
        let beside = std::fs::read_to_string(path.with_extension("json")).ok();
        match bytes.and_then(|bytes| read(&name, &bytes, beside.as_deref())) {
            Ok(source) => {
                let (low, high) = source.info.as_ref().map_or((0.0, 300.0), |i| (i.lowest, i.highest));
                let cut = !source.fits();
                self.terrain = Shown { low: TextEdit::new(low.to_string()), high: TextEdit::new(high.to_string()), grid: grid(&source, cut, false), cut, source: Some(source), ..Shown::default() };
                self.prompt = Some(Prompt::TerrainIn);
            }
            Err(e) => self.error(e),
        }
    }

    /// Cuts or stretches, turns round or not.
    pub fn heightmap_set(&mut self, cut: bool, turned: bool) {
        if let Some(source) = &self.terrain.source {
            (self.terrain.cut, self.terrain.turned, self.terrain.grid) = (cut, turned, grid(source, cut, turned));
        }
    }

    /// The map the dialog would make.
    pub fn heightmap_made(&self) -> Result<Relief, String> {
        let now = self.desk.relief.as_ref();
        self.terrain.made(now.map_or(10, |r| r.metres), now.map_or(relief::ALL, |r| r.show))
    }

    /// Lays the heights under the map, as one step of Undo.
    pub fn heightmap_take(&mut self, tx: &mut Tx) {
        if self.prompt != Some(Prompt::TerrainIn) {
            return;
        }
        match self.heightmap_made() {
            Ok(made) => {
                self.prompt = None;
                let name = self.terrain.source.take().map(|s| s.name).unwrap_or_default();
                self.terrain = Shown::default();
                let metres = made.metres;
                self.relief_store(Some(Rc::new(made)));
                self.board_fit(tx);
                self.notice = Some(Notice::Info(format!("Heights taken from {name}, a line every {metres} m. Undo brings back what was there.")));
            }
            Err(e) => self.error(e),
        }
    }

    /// The folder of the files, as the dialog names it.
    pub fn terrain_dir(&self) -> String {
        slashed(&self.export_dir("Terrain", "terrain").0)
    }
}

/// A name may hold a dot, so the ending is added and nothing is replaced.
fn with(stem: &Path, end: &str) -> PathBuf {
    let mut name = stem.as_os_str().to_os_string();
    name.push(format!(".{end}"));
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relief::Ready;

    fn shown(source: Source, cut: bool, turned: bool, low: &str, high: &str) -> Shown {
        Shown { grid: grid(&source, cut, turned), source: Some(source), low: TextEdit::new(low), high: TextEdit::new(high), cut, turned, ..Shown::default() }
    }

    #[test]
    fn heights_go_out_and_come_back() {
        let land = Relief::new(Ready::Island, 3);
        let bytes = raw(&land, 513);
        assert_eq!(bytes.len(), 513 * 513 * 2);
        // The first height is the south-west corner.
        let first = u16::from_le_bytes([bytes[0], bytes[1]]) as f32 / 65535.0 * (HIGHEST - LOWEST) + LOWEST;
        assert!((first - land.at([0.0, BOARD_SIZE.1])).abs() < 0.01);
        let info = info(&land, "Island", "a", 513, 2000);
        assert!((info.length - 1333.33).abs() < 0.1 && info.lowest == -115.0 && info.highest == 395.0);
        let source = read("Island.raw", &bytes, Some(&serde_json::to_string(&info).unwrap())).unwrap();
        assert!(source.fits());
        let back = shown(source, false, false, "-115", "395").made(10, 0).unwrap();
        assert_eq!(back.metres, 10);
        for p in [[300.0, 300.0], [2640.0, 1760.0], [4000.0, 900.0], [1500.0, 2600.0], [5280.0, 0.0]] {
            assert!((back.at(p) - land.at(p)).abs() < 0.5, "{p:?}: {} and {}", back.at(p), land.at(p));
        }
    }

    /// Writes an export into a Unity project, to be tried there.
    #[test]
    #[ignore = "needs CEDARHUB_TERRAIN, the Assets folder of a throwaway Unity project"]
    fn real_unity_terrain() {
        let dir = PathBuf::from(std::env::var("CEDARHUB_TERRAIN").unwrap()).join("CedarHub/Terrain");
        std::fs::create_dir_all(dir.join("Editor")).unwrap();
        let seed = std::env::var("CEDARHUB_TERRAIN_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
        let land = Relief::new(Ready::Island, seed);
        std::fs::write(dir.join("Harbour.raw"), raw(&land, 513)).unwrap();
        std::fs::write(dir.join("Harbour.json"), serde_json::to_string_pretty(&info(&land, "Harbour", "a", 513, 1000)).unwrap()).unwrap();
        std::fs::write(dir.join("Editor/CedarHubTerrainImporter.cs"), IMPORTER).unwrap();
        let p = [1800.0, 1200.0];
        println!("height at 1/3 west, 1/3 north: {} m", land.at([p[0] / 5400.0 * BOARD_SIZE.0, p[1] / 3600.0 * BOARD_SIZE.1]) * 10.0);
    }

    #[test]
    fn a_picture_is_cut_stretched_turned_and_measured() {
        // Dark in the north, bright in the south.
        let picture = image::ImageBuffer::from_fn(300, 300, |_, y| image::Luma([(y * 65535 / 299) as u16]));
        let mut png = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let source = read("slope.png", png.get_ref(), None).unwrap();
        assert!((source.wide, source.high) == (300, 300) && !source.fits());
        let ends = |cut, turned| {
            let made = shown(source.clone(), cut, turned, "0", "300").made(10, 0).unwrap();
            (made.at([2640.0, 0.0]) * made.metres as f32, made.at([2640.0, BOARD_SIZE.1]) * made.metres as f32)
        };
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 3.0 && (a.1 - b.1).abs() < 3.0;
        assert!(near(ends(false, false), (0.0, 300.0)) && near(ends(false, true), (300.0, 0.0)));
        assert!(near(ends(true, false), (50.0, 250.0)), "{:?}", ends(true, false));
        // Lines farther apart when the heights need it, and a word when nothing holds them.
        assert_eq!(shown(source.clone(), false, false, "0", "1500").made(10, 0).unwrap().metres, 50);
        assert!(shown(source.clone(), false, false, "0", "9000").made(10, 0).unwrap_err().contains("3950"));
        assert!(shown(source.clone(), false, false, "5", "5").made(10, 0).is_err() && shown(source, false, false, "a", "5").made(10, 0).is_err());
        assert!(read("x.raw", &[0; 10], None).unwrap_err().contains("square") && read("x.png", b"no", None).is_err());
        assert_eq!(read("x.raw", &[0; 8], Some("{\"resolution\": 3}")).unwrap().info, None);
    }
}
