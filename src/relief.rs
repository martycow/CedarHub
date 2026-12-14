//! The relief of a world map: heights on a grid over the whole canvas, the brushes that shape
//! them, and how they are drawn the way a physical map in geography shows them. Land and sea
//! are tinted by height, contour lines run at even steps with every fifth one thicker and
//! numbered, slopes are shaded by a light from the north-west, summits and hollows have their
//! height written beside them.
//!
//! Heights are kept in contour steps, not metres: what a step stands for is a number of the map,
//! and changing it changes only what is written.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rune::Pixels;

use crate::app::{BOARD_SIZE, State};
use crate::board::{Hand, Tool};

/// The side of a cell of the grid, in points of the canvas.
pub const CELL: f32 = 22.0;
pub const COLS: usize = 241;
pub const ROWS: usize = 161;
/// The lowest and the highest place, in contour steps. Between two lines, so that a flat top
/// lies on none.
pub const LOWEST: f32 = -11.5;
pub const HIGHEST: f32 = 39.5;
/// The height of land nobody shaped.
pub const PLAIN: f32 = 0.5;
/// How many parts of a contour step a stored height counts.
const PARTS: f32 = 200.0;
/// The side of a piece of the picture, in points.
pub const TILE: f32 = 352.0;
/// Every how many contour lines one is thick and numbered.
pub const INDEX: i32 = 5;
/// What a contour step can stand for, in metres.
pub const METRES: [i64; 7] = [1, 2, 5, 10, 20, 50, 100];
/// The radius of the brush for each of the three widths.
pub const RADIUS: [f32; 3] = [66.0, 154.0, 308.0];

/// What of the relief is shown: bits of [`Relief::show`].
pub const COLOURS: i64 = 1;
pub const LINES: i64 = 2;
pub const SHADE: i64 = 4;
pub const NUMBERS: i64 = 8;
pub const SCALE: i64 = 16;
pub const ALL: i64 = COLOURS | LINES | SHADE | NUMBERS | SCALE;

/// The bands of colour: from which contour step on, and the colour. Blue below the sea, green
/// lowland, yellow and brown heights, as school maps have them.
pub const BANDS: [(i32, u32); 12] = [
    (-12, 0x3E7FBF), (-6, 0x62A3D6), (-3, 0x8CC1E6), (-1, 0xB4DBF0),
    (0, 0x7DB873), (2, 0xA3CB80), (5, 0xCFDC92), (10, 0xF2DB8E), (15, 0xE9B567), (20, 0xD28E4B), (25, 0xB26B39), (30, 0x8F4E2E),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relief {
    cells: Vec<i16>,
    /// What one contour step stands for.
    pub metres: i64,
    pub show: i64,
}

/// A whole landscape to begin with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ready {
    Plain,
    Island,
    Valley,
    Mountains,
}

/// What is written on the relief.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    /// The number of a thick contour line.
    Line,
    Summit,
    Hollow,
    /// A short stroke on a line that points down the slope.
    Stroke,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub kind: MarkKind,
    pub at: [f32; 2],
    /// Contour steps; for a stroke nothing.
    pub height: f32,
    /// Down the slope, of length 1.
    pub down: [f32; 2],
}

fn noise(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

/// Smooth noise between 0 and 1, about one hill to every unit.
pub(crate) fn waves(x: f32, y: f32, seed: u32) -> f32 {
    let (cx, cy) = (x.floor(), y.floor());
    let ease = |f: f32| f * f * (3.0 - 2.0 * f);
    let (fx, fy) = (ease(x - cx), ease(y - cy));
    let at = |dx: i32, dy: i32| noise(cx as i32 + dx, cy as i32 + dy, seed);
    let mix = |a: f32, b: f32, f: f32| a + (b - a) * f;
    mix(mix(at(0, 0), at(1, 0), fx), mix(at(0, 1), at(1, 1), fx), fy)
}

/// Several sizes of [`waves`] over each other.
pub(crate) fn rough(x: f32, y: f32, seed: u32) -> f32 {
    (0..4).map(|k| waves(x * 2f32.powi(k), y * 2f32.powi(k), seed + k as u32) * 0.5f32.powi(k)).sum::<f32>() / 1.875
}

impl Relief {
    pub fn new(ready: Ready, seed: u32) -> Relief {
        let mut made = Relief { cells: vec![0; COLS * ROWS], metres: 10, show: ALL };
        for row in 0..ROWS {
            for col in 0..COLS {
                // The canvas is 3 units wide and 2 high.
                let (x, y) = (col as f32 / 80.0, row as f32 / 80.0);
                let ridge = 1.0 - (2.0 * rough(x * 1.6 + 9.0, y * 1.6, seed + 50) - 1.0).abs() * 2.2;
                let height = match ready {
                    Ready::Plain => PLAIN,
                    Ready::Island => {
                        let far = ((x - 1.5) / 1.35).hypot((y - 1.0) / 0.88) + (rough(x * 2.0, y * 2.0, seed) - 0.5) * 0.75;
                        let land = (1.0 - far).clamp(-0.6, 1.0);
                        if land < 0.0 { land * 18.0 } else { land * 13.0 + land * land * ridge.max(0.0) * 24.0 }
                    }
                    Ready::Valley => {
                        let middle = 1.0 + (rough(x * 0.9, 3.0, seed) - 0.5) * 1.1;
                        let away = ((y - middle).abs() - 0.10).max(0.0);
                        PLAIN + (away * 1.5).min(1.0).powf(1.3) * (15.0 + ridge.max(0.0) * 13.0) * (0.55 + rough(x * 2.2, y * 2.2, seed + 9) * 0.9)
                    }
                    Ready::Mountains => 2.5 + rough(x * 1.1, y * 1.1, seed) * 11.0 + ridge.max(0.0).powf(1.6) * 21.0,
                };
                made.set(col, row, height);
            }
        }
        made
    }

    pub fn from_bytes(bytes: &[u8], metres: i64, show: i64) -> Option<Relief> {
        (bytes.len() == COLS * ROWS * 2).then(|| Relief { cells: bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect(), metres: metres.clamp(1, 1000), show })
    }

    /// From a height for every cell, in contour steps, row by row from the north-west.
    pub fn from_heights(heights: impl Iterator<Item = f32>, metres: i64, show: i64) -> Relief {
        let mut made = Relief { cells: vec![0; COLS * ROWS], metres, show };
        for (n, height) in heights.take(COLS * ROWS).enumerate() {
            made.set(n % COLS, n / COLS, height);
        }
        made
    }

    pub fn bytes(&self) -> Vec<u8> {
        self.cells.iter().flat_map(|c| c.to_le_bytes()).collect()
    }

    fn set(&mut self, col: usize, row: usize, height: f32) {
        self.cells[row * COLS + col] = (height.clamp(LOWEST, HIGHEST) * PARTS).round() as i16;
    }

    /// The height kept for the cell `n`, counted row by row.
    pub fn kept(&self, n: usize) -> f32 {
        self.cells[n] as f32 / PARTS
    }

    /// The height kept for a cell; beyond the edge that of the nearest one.
    fn cell(&self, col: i32, row: i32) -> f32 {
        self.cells[row.clamp(0, ROWS as i32 - 1) as usize * COLS + col.clamp(0, COLS as i32 - 1) as usize] as f32 / PARTS
    }

    /// The height at a place of the canvas, in contour steps. The surface bends without edges.
    pub fn at(&self, p: [f32; 2]) -> f32 {
        let weigh = |v: f32| {
            let near = v.round();
            let f = v - near;
            (near as i32, [0.5 * (0.5 - f) * (0.5 - f), 0.75 - f * f, 0.5 * (0.5 + f) * (0.5 + f)])
        };
        let ((col, wx), (row, wy)) = (weigh(p[0] / CELL), weigh(p[1] / CELL));
        (0..3).map(|j| wy[j] * (0..3).map(|i| wx[i] * self.cell(col + i as i32 - 1, row + j as i32 - 1)).sum::<f32>()).sum()
    }

    /// How steep the place is across and down, in contour steps a point.
    fn slope(&self, p: [f32; 2]) -> [f32; 2] {
        let d = CELL / 2.0;
        [(self.at([p[0] + d, p[1]]) - self.at([p[0] - d, p[1]])) / CELL, (self.at([p[0], p[1] + d]) - self.at([p[0], p[1] - d])) / CELL]
    }

    /// Down the slope, of length 1.
    fn down(&self, p: [f32; 2]) -> [f32; 2] {
        let [x, y] = self.slope(p);
        let long = x.hypot(y).max(1e-6);
        [-x / long, -y / long]
    }

    pub fn metres_at(&self, height: f32) -> i64 {
        (height * self.metres as f32).round() as i64
    }

    /// One touch of a brush. `level` is the height [`Tool::Level`] brings the ground to.
    pub fn touch(&mut self, tool: Tool, p: [f32; 2], radius: f32, strong: bool, level: f32) {
        let span = |v: f32, most: usize| (((v - radius) / CELL).ceil().max(0.0) as usize, (((v + radius) / CELL).floor().max(0.0) as usize).min(most - 1));
        let ((c0, c1), (r0, r1)) = (span(p[0], COLS), span(p[1], ROWS));
        let mut next = Vec::new();
        for row in r0..=r1 {
            for col in c0..=c1 {
                let far = (col as f32 * CELL - p[0]).hypot(row as f32 * CELL - p[1]) / radius;
                if far >= 1.0 {
                    continue;
                }
                let (c, r) = (col as i32, row as i32);
                let (now, soft) = (self.cell(c, r), (1.0 - far * far).powi(2));
                let toward = |to: f32, gentle: f32, hard: f32| now + (to - now) * soft * if strong { hard } else { gentle };
                let to = match tool {
                    Tool::Raise => now + soft * if strong { 0.4 } else { 0.12 },
                    Tool::Lower => now - soft * if strong { 0.4 } else { 0.12 },
                    Tool::Level => toward(level, 0.2, 0.6),
                    _ => toward((-1..=1).flat_map(|j| (-1..=1).map(move |i| (i, j))).map(|(i, j)| self.cell(c + i, r + j)).sum::<f32>() / 9.0, 0.35, 0.95),
                };
                next.push((col, row, to));
            }
        }
        for (col, row, to) in next {
            self.set(col, row, to);
        }
    }

    /// The picture of one piece, `px` points a pixel, as RGBA; `dark` says what it lies on when
    /// the colours are not shown.
    pub fn picture(&self, col: usize, row: usize, px: f32, dark: bool) -> (u32, Vec<u8>) {
        let side = (TILE / px) as usize;
        // One pixel more at every side, so that lines go on from piece to piece.
        let wide = side + 2;
        let place = |i: usize, j: usize| [col as f32 * TILE + (i as f32 - 0.5) * px, row as f32 * TILE + (j as f32 - 0.5) * px];
        let heights: Vec<f32> = (0..wide * wide).map(|k| self.at(place(k % wide, k / wide))).collect();
        let (colours, lines, shade) = (self.show & COLOURS != 0, self.show & LINES != 0, self.show & SHADE != 0);
        let mut out = Vec::with_capacity(side * side * 4);
        for j in 1..=side {
            for i in 1..=side {
                let at = j * wide + i;
                let (v, step) = (heights[at], |k: usize| heights[k].floor() as i32);
                let (mut color, mut alpha) = if colours { (tint(v), 255.0) } else { (if dark { [0.0; 3] } else { [60.0, 40.0, 80.0] }, 0.0) };
                if shade {
                    let (gx, gy) = ((heights[at + 1] - heights[at - 1]) / (2.0 * px), (heights[at + wide] - heights[at - wide]) / (2.0 * px));
                    // Sea has a fainter light than land.
                    let k = if v < 0.0 { 6.0 } else { 13.0 };
                    let (nx, ny) = (-gx * k, -gy * k);
                    let light = ((-0.5 * nx - 0.5 * ny + std::f32::consts::FRAC_1_SQRT_2) / (nx * nx + ny * ny + 1.0).sqrt()) / std::f32::consts::FRAC_1_SQRT_2 - 1.0;
                    // Five tones a side with their edges strewn, in the manner of the pixel art.
                    let weave = [[0.0, 0.5], [0.75, 0.25]][j % 2][i % 2] - 0.375;
                    let light = ((light * 7.0 + weave * 0.8).round() / 7.0).clamp(-0.72, 0.42);
                    if colours {
                        let (to, f) = if light < 0.0 { ([52.0, 34.0, 84.0], -light * 0.6) } else { ([255.0, 250.0, 228.0], light * 0.95) };
                        color = std::array::from_fn(|c| color[c] + (to[c] - color[c]) * f);
                    } else {
                        if light > 0.0 { color = [255.0, 250.0, 228.0]; }
                        alpha = light.abs() * if light > 0.0 { 110.0 } else { 190.0 };
                    }
                }
                if lines {
                    let here = step(at);
                    // The line between two steps has the number of the upper one.
                    let line = [at + 1, at + wide].into_iter().map(step).filter(|n| *n != here).map(|n| n.max(here)).max_by_key(|n| (n % INDEX == 0, *n));
                    let thick = [at - 1, at - wide].into_iter().map(step).filter(|n| *n != here).map(|n| n.max(here)).find(|n| n % INDEX == 0);
                    if let Some(n) = line.filter(|n| px < 8.0 || n % INDEX == 0).or(thick) {
                        let index = n % INDEX == 0;
                        color = rgb(match (n, colours || !dark) {
                            (0, true) => 0x1F4F8C,
                            (0, false) => 0x7DB8F0,
                            (n, true) if n < 0 => if index { 0x2B63A6 } else { 0x4A86C4 },
                            (n, false) if n < 0 => if index { 0x5C9BDC } else { 0x3F6FA8 },
                            (_, true) => if index { 0x6E3D22 } else { 0x9C6238 },
                            _ => if index { 0xE0A068 } else { 0x9A6A48 },
                        });
                        alpha = 255.0;
                    }
                }
                out.extend([color[0] as u8, color[1] as u8, color[2] as u8, alpha as u8]);
            }
        }
        (side as u32, out)
    }

    /// The numbers of the thick lines, the summits and the hollows, and the strokes by them.
    pub fn marks(&self) -> Vec<Mark> {
        let place = |col: i32, row: i32| [col as f32 * CELL, row as f32 * CELL];
        let mut out: Vec<Mark> = Vec::new();
        const AROUND: i32 = 8;
        for row in 1..ROWS as i32 - 1 {
            for col in 1..COLS as i32 - 1 {
                let v = self.cell(col, row);
                for sign in [1.0, -1.0] {
                    // The first of equal ones stands for a flat top.
                    let beaten = |i: i32, j: i32| {
                        let other = (self.cell(col + i, row + j) - v) * sign;
                        other > 0.0 || (other == 0.0 && (j, i) < (0, 0))
                    };
                    if beaten(1, 0) || beaten(-1, 0) || beaten(0, 1) || beaten(0, -1) || (-AROUND..=AROUND).any(|j| (-AROUND..=AROUND).any(|i| (i, j) != (0, 0) && beaten(i, j))) {
                        continue;
                    }
                    // Every way leads at least two lines down from a summit, or up from a hollow.
                    let rim = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)].map(|(i, j)| (v - self.cell(col + i * AROUND, row + j * AROUND)) * sign);
                    if rim.into_iter().fold(f32::MAX, f32::min) < 0.4 || rim.into_iter().fold(0.0, f32::max) < 2.0 {
                        continue;
                    }
                    let at = place(col, row);
                    let height = self.at(at);
                    out.push(Mark { kind: if sign > 0.0 { MarkKind::Summit } else { MarkKind::Hollow }, at, height, down: [0.0, 1.0] });
                    // The stroke stands on the first line below it, clear of its number.
                    let first = height.floor();
                    if let Some(p) = (1..60).map(|k| [at[0], at[1] + k as f32 * 4.0]).find(|p| self.at(*p).floor() != first) {
                        out.push(Mark { kind: MarkKind::Stroke, at: p, height: 0.0, down: self.down(p) });
                    }
                }
            }
        }
        let clear = |out: &[Mark], p: [f32; 2], line: f32, other: f32| out.iter().all(|m| (m.at[0] - p[0]).hypot(m.at[1] - p[1]) > if m.kind == MarkKind::Line { line } else { other });
        for row in 2..ROWS as i32 - 2 {
            for col in 2..COLS as i32 - 3 {
                let (a, b) = (self.at(place(col, row)), self.at(place(col + 1, row)));
                let n = a.max(b).floor();
                if n <= a.min(b) || n as i32 % INDEX != 0 {
                    continue;
                }
                let p = [(col as f32 + (n - a) / (b - a)) * CELL, row as f32 * CELL];
                let [x, y] = self.slope(p);
                // On a steep slope a number would cover its neighbours.
                let down = self.down(p);
                // The top of a number faces up the slope, so it stands where that is not upside down.
                if x.hypot(y) < 0.055 && down[1] > 0.25 && clear(&out, p, 310.0, 80.0) {
                    out.push(Mark { kind: MarkKind::Line, at: p, height: n, down });
                }
            }
        }
        out
    }
}

fn rgb(hex: u32) -> [f32; 3] {
    [(hex >> 16 & 255) as f32, (hex >> 8 & 255) as f32, (hex & 255) as f32]
}

/// The colour of a height, 0 to 255.
pub fn tint(height: f32) -> [f32; 3] {
    let n = height.floor() as i32;
    rgb(BANDS.iter().rev().find(|(from, _)| n >= *from).map_or(BANDS[0].1, |(_, hex)| *hex))
}

/// The pieces of the picture that are drawn, by their place, the points of a pixel and what
/// they lie on; and what is written on the relief.
#[derive(Default)]
pub struct Drawn {
    tiles: RefCell<HashMap<(usize, usize, u32, bool), Pixels>>,
    marks: RefCell<Option<Rc<Vec<Mark>>>>,
}

impl Drawn {
    fn forget(&self) {
        self.tiles.borrow_mut().clear();
        *self.marks.borrow_mut() = None;
    }

    /// Forgets the pieces a brush touched.
    fn touched(&self, p: [f32; 2], radius: f32) {
        let reach = radius + 2.0 * CELL;
        self.tiles.borrow_mut().retain(|(col, row, ..), _| {
            let (x, y) = (*col as f32 * TILE, *row as f32 * TILE);
            x > p[0] + reach || x + TILE < p[0] - reach || y > p[1] + reach || y + TILE < p[1] - reach
        });
    }
}

impl State {
    /// One piece of the picture of the relief.
    pub fn relief_tile(&self, relief: &Relief, col: usize, row: usize, px: u32, dark: bool) -> Pixels {
        self.desk.drawn.tiles.borrow_mut().entry((col, row, px, dark)).or_insert_with(|| {
            let (side, rgba) = relief.picture(col, row, px as f32, dark);
            Pixels::from_rgba(side, side, rgba)
        }).clone()
    }

    /// What is written on the relief. While a brush is at work it stays as it was.
    pub fn relief_marks(&self, relief: &Relief) -> Rc<Vec<Mark>> {
        self.desk.drawn.marks.borrow_mut().get_or_insert_with(|| Rc::new(relief.marks())).clone()
    }

    /// The board was read again: the relief it has now.
    pub(crate) fn relief_read(&mut self, relief: Option<Relief>) {
        // While a brush is at work the heights in hand are the newer ones.
        if !matches!(self.desk.hand, Some(Hand::Shape { .. })) && self.desk.relief.as_deref() != relief.as_ref() {
            self.desk.relief = relief.map(Rc::new);
            self.desk.drawn.forget();
        }
    }

    /// Whether the colours of the heights lie under the map, which are light in every skin.
    pub fn relief_light(&self) -> bool {
        self.desk.relief.as_ref().is_some_and(|r| r.show & COLOURS != 0)
    }

    pub(crate) fn relief_store(&mut self, relief: Option<Rc<Relief>>) {
        let Some(board) = self.board.clone() else { return };
        self.db(|store| store.save_board_relief(&board, relief.as_deref()));
        self.refresh_boards();
    }

    /// Lays a whole landscape under the map; another one at every press. Undo brings back what
    /// was there.
    pub fn relief_start(&mut self, ready: Ready) {
        self.desk.relief_seed = self.desk.relief_seed.wrapping_add(17);
        let mut made = Relief::new(ready, self.desk.relief_seed);
        if let Some(old) = &self.desk.relief {
            (made.metres, made.show) = (old.metres, old.show);
        }
        self.relief_store(Some(Rc::new(made)));
    }

    pub fn relief_remove(&mut self) {
        if self.desk.tool.relief() {
            self.set_board_tool(Tool::Move);
        }
        self.relief_store(None);
    }

    /// Shows or hides a part of the picture (see [`COLOURS`] and the others).
    pub fn relief_show(&mut self, part: i64) {
        if let Some(mut relief) = self.desk.relief.clone() {
            Rc::make_mut(&mut relief).show ^= part;
            self.relief_store(Some(relief));
        }
    }

    /// Says how many metres lie between two contour lines. The land stays as it is drawn.
    pub fn relief_metres(&mut self, metres: i64) {
        if let Some(mut relief) = self.desk.relief.clone() {
            Rc::make_mut(&mut relief).metres = metres;
            self.relief_store(Some(relief));
        }
    }

    /// The brush comes down: a map without relief gets a plain first.
    pub(crate) fn relief_down(&mut self, p: [f32; 2]) {
        let p = [p[0].clamp(0.0, BOARD_SIZE.0), p[1].clamp(0.0, BOARD_SIZE.1)];
        self.desk.brush_at = Some(p);
        let relief = self.desk.relief.get_or_insert_with(|| Rc::new(Relief::new(Ready::Plain, 0)));
        let level = relief.at(p);
        self.desk.hand = Some(Hand::Shape { last: p, level });
        self.relief_touch(p, level);
    }

    /// The brush goes on: it touches at even distances, however fast the hand is.
    pub(crate) fn relief_move(&mut self, p: [f32; 2]) {
        let Some(Hand::Shape { last, level }) = self.desk.hand else { return };
        self.desk.brush_at = Some(p);
        let (gap, mut at) = (RADIUS[self.desk.width.0] / 5.0, last);
        loop {
            let (dx, dy) = (p[0] - at[0], p[1] - at[1]);
            let long = dx.hypot(dy);
            if long < gap {
                break;
            }
            at = [at[0] + dx / long * gap, at[1] + dy / long * gap];
            self.relief_touch(at, level);
        }
        self.desk.hand = Some(Hand::Shape { last: at, level });
    }

    fn relief_touch(&mut self, p: [f32; 2], level: f32) {
        let (tool, radius, strong) = (self.desk.tool, RADIUS[self.desk.width.0], self.desk.strong);
        if let Some(relief) = &mut self.desk.relief {
            Rc::make_mut(relief).touch(tool, p, radius, strong, level);
            self.desk.drawn.touched(p, radius);
        }
    }

    /// The brush is lifted: its sweep is one step of Undo.
    pub(crate) fn relief_up(&mut self) {
        *self.desk.drawn.marks.borrow_mut() = None;
        let relief = self.desk.relief.clone();
        self.relief_store(relief);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brushes_shape_the_ground_only_under_them() {
        let mut r = Relief::new(Ready::Plain, 0);
        assert_eq!(r.at([1000.0, 1000.0]), PLAIN);
        for _ in 0..12 {
            r.touch(Tool::Raise, [1000.0, 1000.0], 154.0, true, 0.0);
        }
        let top = r.at([1000.0, 1000.0]);
        assert!(top > 4.0 && r.at([1080.0, 1000.0]) < top && (r.at([1200.0, 1000.0]) - PLAIN).abs() < 0.01);
        let rough = r.clone();
        r.touch(Tool::Level, [1080.0, 1000.0], 154.0, true, PLAIN);
        assert!(r.at([1080.0, 1000.0]) < rough.at([1080.0, 1000.0]));
        for _ in 0..200 {
            r.touch(Tool::Lower, [0.0, 0.0], 66.0, true, 0.0);
            r.touch(Tool::Raise, [5280.0, 3520.0], 66.0, true, 0.0);
        }
        assert!(r.at([0.0, 0.0]) >= LOWEST && r.at([5280.0, 3520.0]) <= HIGHEST);
        assert_eq!(Relief::from_bytes(&r.bytes(), 10, r.show), Some(r.clone()));
        assert_eq!(Relief::from_bytes(&r.bytes()[2..], 10, 0), None);
        r.metres = 50;
        assert_eq!(r.metres_at(4.0), 200);
    }

    #[test]
    fn a_hill_has_its_height_and_lines_and_a_plain_has_none() {
        let mut r = Relief::new(Ready::Plain, 0);
        r.show = COLOURS | LINES;
        let colours = |r: &Relief| r.picture(2, 2, 2.0, true).1.as_chunks::<4>().0.iter().map(|p| (p[0], p[1], p[2])).collect::<std::collections::HashSet<_>>();
        assert!(colours(&r).len() == 1 && r.marks().is_empty());
        for _ in 0..20 {
            r.touch(Tool::Raise, [880.0, 880.0], 154.0, true, 0.0);
        }
        // Green, light green, yellow green; thin and thick lines.
        assert!(colours(&r).len() >= 5);
        let marks = r.marks();
        let summit: Vec<&Mark> = marks.iter().filter(|m| m.kind == MarkKind::Summit).collect();
        assert!(summit.len() == 1 && summit[0].at == [880.0, 880.0] && summit[0].height > 6.0);
        let stroke = marks.iter().find(|m| m.kind == MarkKind::Stroke).unwrap();
        assert!(stroke.at[1] > 880.0 && stroke.down[1] > 0.9, "it points away from the summit");
        for m in marks.iter().filter(|m| m.kind == MarkKind::Line) {
            assert!(m.height as i32 % INDEX == 0 && (r.at(m.at) - m.height).abs() < 0.2);
        }
        // Without colours only the lines are there.
        r.show = LINES;
        let clear = r.picture(2, 2, 2.0, true).1.as_chunks::<4>().0.iter().filter(|p| p[3] == 0).count();
        assert!(clear > 176 * 176 / 2 && clear < 176 * 176);
    }

    #[test]
    fn ready_landscapes_are_what_they_are_called() {
        for seed in [0, 17, 34, 51] {
            let island = Relief::new(Ready::Island, seed);
            for p in [[0.0, 0.0], [5280.0, 0.0], [0.0, 3520.0], [5280.0, 3520.0]] {
                assert!(island.at(p) < 0.0, "the sea is around it");
            }
            assert!(island.at([2640.0, 1760.0]) > 3.0);
            assert!(Relief::new(Ready::Valley, seed).cells.iter().all(|c| *c > 0));
            assert!(Relief::new(Ready::Mountains, seed).marks().iter().filter(|m| m.kind == MarkKind::Summit).count() > 3);
        }
        assert_ne!(Relief::new(Ready::Island, 0), Relief::new(Ready::Island, 17));
    }
}
