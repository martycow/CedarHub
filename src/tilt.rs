//! A world map seen aslant: the ground with its heights, and the things on it as high as they
//! are. It is a picture to look at, not a world to walk in: the map is laid out once as a field
//! of heights with a colour for every place ([`Scene::new`], off the UI thread) and drawn
//! column by column, near to far, for every turn of the hand ([`Scene::render`]).

use std::cell::RefCell;
use std::sync::Arc;

use image::RgbaImage;
use rune::{Latest, Pixels};

use crate::app::{BOARD_SIZE, State};
use crate::board::{self, Snap};
use crate::relief::{self, LINES, PLAIN, Relief, SHADE};
use crate::store::{BoardItem, BoardLine};
use crate::ui::sprites::{self, Bitmap};
use crate::workspace::Root;

/// The side of a place of the ground, in points of the canvas, and how many there are.
const TEX: f32 = 4.0;
const GW: usize = (BOARD_SIZE.0 / TEX) as usize;
const GH: usize = (BOARD_SIZE.1 / TEX) as usize;
/// How many points a contour step is high when heights are shown as they are.
const STEP: f32 = 16.0;
/// How much higher than that heights can be shown.
pub const TALL: [(&str, f32); 3] = [("Low", 0.6), ("Normal", 1.0), ("High", 2.0)];
/// The heights a thing can be given, in contour steps.
pub const STEPS: [f64; 13] = [0.3, 0.5, 0.8, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0];
/// How high the ground falls at a cliff, and how far from it that is made up for.
const CLIFF: (f32, f32) = (4.0, 330.0);

/// The usual height of a thing in contour steps; `None` for what lies flat.
pub fn usual(item: &BoardItem) -> Option<f64> {
    Some(match item.kind.as_str() {
        // A frame marks a place on the ground, a filled shape is a body.
        "shape" => if item.look == 0 { 3.0 } else { 0.0 },
        "block" => 3.0,
        "forest" => 3.0,
        "hills" => 4.0,
        "mountains" => 16.0,
        "waterfall" => 4.0,
        _ => return None,
    })
}

fn high(item: &BoardItem) -> f32 {
    usual(item).map_or(0.0, |usual| if item.tall > 0.0 { item.tall } else { usual }) as f32
}

/// How the map is looked at: turned by `yaw`, from `pitch` above the ground (radians), `zoom`
/// times as large as it fits, around a point of the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub at: [f32; 2],
    pub tall: f32,
}

impl Default for View {
    fn default() -> View {
        View { yaw: -0.45, pitch: 0.75, zoom: 1.0, at: [BOARD_SIZE.0 / 2.0, BOARD_SIZE.1 / 2.0], tall: 1.0 }
    }
}

impl View {
    pub fn turned(self, yaw: f32, pitch: f32) -> View {
        View { yaw: (self.yaw + yaw).rem_euclid(std::f32::consts::TAU), pitch: (self.pitch + pitch).clamp(0.3, 1.45), ..self }
    }

    pub fn zoomed(self, factor: f32) -> View {
        View { zoom: (self.zoom * factor).clamp(0.5, 10.0), ..self }
    }

    /// Pixels of the picture for a point of the canvas, in a picture of this size.
    fn scale(self, w: usize, h: usize) -> f32 {
        let long = BOARD_SIZE.0.hypot(BOARD_SIZE.1);
        (w as f32 / long).min(h as f32 / (long * self.pitch.sin() + 500.0)) * 1.12 * self.zoom
    }

    /// Moves what is in the middle by pixels of the picture.
    pub fn moved(self, dx: f32, dy: f32, w: usize, h: usize) -> View {
        let k = self.scale(w, h);
        let (x, y) = (-dx / k, -dy / k / self.pitch.sin());
        let (sin, cos) = self.yaw.sin_cos();
        let at = [self.at[0] + x * cos - y * sin, self.at[1] + x * sin + y * cos];
        View { at: [at[0].clamp(0.0, BOARD_SIZE.0), at[1].clamp(0.0, BOARD_SIZE.1)], ..self }
    }
}

/// What a scene is made from, so that it can be made on another thread.
pub struct Input {
    pub relief: Option<Relief>,
    /// From the lowest to the topmost, with their places and the names they show.
    pub items: Vec<(BoardItem, [f32; 4], String)>,
    pub lines: Vec<BoardLine>,
    /// The paths between things, and how they look.
    pub paths: Vec<([f32; 2], [f32; 2], i64)>,
    /// The ink of the board and its colours.
    pub colors: Vec<[u8; 3]>,
    pub root: Option<Root>,
}

/// A name that stands over its thing.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub item: i64,
    pub text: String,
    at: [f32; 2],
    /// In contour steps, with the thing.
    top: f32,
}

/// A picture that stands upright on the ground and always faces the eye.
struct Card {
    at: [f32; 2],
    foot: f32,
    /// Points of the canvas.
    wide: f32,
    high: f32,
    art: usize,
}

pub struct Scene {
    /// Height and colour of every place, then those of every second one, for a far look.
    levels: [Field; 2],
    cards: Vec<Card>,
    art: Vec<Bitmap>,
    pub labels: Vec<Label>,
    /// The lowest place of the block the map is cut out of.
    base: f32,
    /// The ground below the sea at the edge, for the cut.
    relief: Relief,
}

struct Field {
    w: usize,
    h: usize,
    /// Contour steps.
    top: Vec<f32>,
    color: Vec<[u8; 3]>,
    /// The colour of the side of a thing that stands here; `None` for the ground.
    wall: Vec<Option<[u8; 3]>>,
}

/// A picture of the map and how far every pixel of it is, for what stands before what.
pub struct Shot {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
    near: Vec<f32>,
}

fn mix(a: [u8; 3], b: [u8; 3], f: f32) -> [u8; 3] {
    std::array::from_fn(|k| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * f) as u8)
}

fn hex(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

fn inside(shape: &[[f32; 2]], p: [f32; 2]) -> bool {
    let mut odd = false;
    for (n, a) in shape.iter().enumerate() {
        let b = shape[(n + 1) % shape.len()];
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd;
        }
    }
    odd
}

/// The places within a box of the canvas, with their middles.
fn within([x, y, w, h]: [f32; 4]) -> impl Iterator<Item = (usize, [f32; 2])> {
    let span = |from: f32, long: f32, most: usize| ((from / TEX).floor().max(0.0) as usize).min(most)..((((from + long) / TEX).ceil()).max(0.0) as usize).min(most);
    let cols = span(x, w, GW);
    span(y, h, GH).flat_map(move |j| cols.clone().map(move |i| (j * GW + i, [(i as f32 + 0.5) * TEX, (j as f32 + 0.5) * TEX])))
}

/// What lies within `half` of a line: the place, how far from the line it is (to the right of
/// its direction more than 0), and how far along.
fn beside(points: &[[f32; 2]], half: f32, mut put: impl FnMut(usize, f32, f32)) {
    let mut gone = 0.0;
    let mut near = std::collections::HashMap::<usize, (f32, f32)>::new();
    for s in points.windows(2) {
        let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
        let long = dx.hypot(dy).max(0.01);
        let low = [0, 1].map(|k| s[0][k].min(s[1][k]) - half);
        let size = [0, 1].map(|k| (s[0][k] - s[1][k]).abs() + 2.0 * half);
        for (at, p) in within([low[0], low[1], size[0], size[1]]) {
            let f = (((p[0] - s[0][0]) * dx + (p[1] - s[0][1]) * dy) / long / long).clamp(0.0, 1.0);
            let (ox, oy) = (p[0] - s[0][0] - dx * f, p[1] - s[0][1] - dy * f);
            let far = ox.hypot(oy);
            if far <= half && near.get(&at).is_none_or(|n| far < n.0.abs()) {
                near.insert(at, (if dx * oy - dy * ox >= 0.0 { far } else { -far }, gone + f * long));
            }
        }
        gone += long;
    }
    for (at, (far, along)) in near {
        put(at, far, along);
    }
}

/// Raises the ground where hills, mountains and cliffs are drawn, so that they are heights like
/// the others.
fn raise(ground: &Relief, input: &Input) -> Relief {
    let mut add = vec![0.0f32; relief::COLS * relief::ROWS];
    let place = |n: usize| [(n % relief::COLS) as f32 * relief::CELL, (n / relief::COLS) as f32 * relief::CELL];
    for (item, [x, y, w, h], _) in input.items.iter().filter(|i| matches!(i.0.kind.as_str(), "hills" | "mountains")) {
        let peaks = item.kind == "mountains";
        for (n, more) in add.iter_mut().enumerate() {
            let p = place(n);
            let (fx, fy) = ((p[0] - x) / w * 2.0 - 1.0, (p[1] - y) / h * 2.0 - 1.0);
            if fx.abs() >= 1.0 || fy.abs() >= 1.0 {
                continue;
            }
            let seed = item.id as u32;
            // The foot is round and uneven, whatever the box it is drawn in.
            let out = (fx.abs().powi(3) + fy.abs().powi(3)).cbrt() + relief::waves(p[0] / 150.0, p[1] / 150.0, seed ^ 0x5A) * 0.3;
            let edge = ((1.05 - out) / 0.5).clamp(0.0, 1.0);
            let edge = edge * edge * (3.0 - 2.0 * edge);
            let part = if peaks {
                let ridge = 1.0 - (2.0 * relief::rough(p[0] / 260.0, p[1] / 260.0, seed) - 1.0).abs() * 2.6;
                0.25 + ridge.max(0.0).powf(1.5) * 0.75
            } else {
                relief::waves(p[0] / 120.0, p[1] / 120.0, seed).powf(1.6)
            };
            *more = more.max(high(item) * part * edge);
        }
    }
    for line in input.lines.iter().filter(|l| l.kind == "cliff") {
        for (n, more) in add.iter_mut().enumerate() {
            let p = place(n);
            let near = line.points.windows(2).map(|s| {
                let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
                let long = (dx * dx + dy * dy).max(0.01);
                let f = (((p[0] - s[0][0]) * dx + (p[1] - s[0][1]) * dy) / long).clamp(0.0, 1.0);
                let (ox, oy) = (p[0] - s[0][0] - dx * f, p[1] - s[0][1] - dy * f);
                (ox.hypot(oy), dx * oy - dy * ox)
            }).min_by(|a, b| a.0.total_cmp(&b.0));
            // The ground falls to the right of the way it is drawn.
            if let Some((far, side)) = near.filter(|(far, side)| *side < 0.0 && *far < CLIFF.1) {
                let _ = side;
                let f = 1.0 - far / CLIFF.1;
                *more += CLIFF.0 * f * f * (3.0 - 2.0 * f);
            }
        }
    }
    Relief::from_heights((0..add.len()).map(|n| ground.kept(n) + add[n]), ground.metres, ground.show)
}

impl Scene {
    pub fn new(input: &Input) -> Scene {
        let drawn = input.relief.clone().unwrap_or_else(|| Relief::new(relief::Ready::Plain, 0));
        let land = raise(&drawn, input);
        let all = GW * GH;
        let middle = |at: usize| [((at % GW) as f32 + 0.5) * TEX, ((at / GW) as f32 + 0.5) * TEX];
        let mut top: Vec<f32> = (0..all).map(|at| land.at(middle(at))).collect();
        // Land in the colours of its height. Without them it is meadow, or what a picture shows.
        let tinted = input.relief.is_none() || land.show & relief::COLOURS != 0;
        let mut color: Vec<[u8; 3]> = top.iter().map(|h| if tinted { relief::tint(*h).map(|c| c as u8) } else if *h < 0.0 { hex(0x8CC1E6) } else { hex(0xC9D6A3) }).collect();
        for at in top.iter_mut() {
            *at = at.max(0.0);
        }
        let mut wall: Vec<Option<[u8; 3]>> = vec![None; all];

        for (item, rect, _) in &input.items {
            match item.kind.as_str() {
                "mountains" => for (at, p) in within(*rect) {
                    let more = land.at(p) - drawn.at(p);
                    let f = (more / high(item) * 3.0).clamp(0.0, 1.0);
                    let rock = if more > high(item) * 0.5 { hex(0xF4F3FA) } else { hex(0x9A93A8) };
                    color[at] = mix(color[at], rock, f * 0.9);
                },
                "hills" => for (at, p) in within(*rect) {
                    let f = ((land.at(p) - drawn.at(p)) / high(item) * 4.0).clamp(0.0, 1.0);
                    color[at] = mix(color[at], hex(0x7DBB78), f * 0.75);
                },
                _ => {}
            }
        }
        let over = |show: i64, color: &mut [[u8; 3]]| {
            let mut light = land.clone();
            light.show = show;
            let side = (relief::TILE / TEX) as usize;
            for row in 0..GH / side {
                for col in 0..GW / side {
                    let (_, part) = light.picture(col, row, TEX, false);
                    for (n, p) in part.as_chunks::<4>().0.iter().enumerate() {
                        let at = (row * side + n / side) * GW + col * side + n % side;
                        color[at] = mix(color[at], [p[0], p[1], p[2]], p[3] as f32 / 255.0);
                    }
                }
            }
        };
        if land.show & LINES != 0 && input.relief.is_some() {
            over(LINES, &mut color);
        }

        // What lies flat on the ground, from the lowest to the topmost.
        let of = |n: i64| input.colors[(n.max(0) as usize).min(input.colors.len() - 1)];
        for (item, rect, _) in &input.items {
            let [x, y, w, h] = *rect;
            match item.kind.as_str() {
                "image" => if let Some(picture) = input.root.as_ref().and_then(|root| picture(root, &item.target, w.max(h))) {
                    for (at, p) in within(*rect) {
                        let (i, j) = (((p[0] - x) / w * picture.width() as f32) as i32, ((p[1] - y) / h * picture.height() as f32) as i32);
                        if i >= 0 && j >= 0 && i < picture.width() as i32 && j < picture.height() as i32 {
                            let c = picture.get_pixel(i as u32, j as u32).0;
                            color[at] = mix(color[at], [c[0], c[1], c[2]], c[3] as f32 / 255.0);
                        }
                    }
                },
                "container" => for (at, p) in within(*rect) {
                    let edge = (p[0] - x).min(x + w - p[0]).min(p[1] - y).min(y + h - p[1]);
                    color[at] = mix(color[at], of(item.color), if edge < 6.0 { 0.8 } else if item.look == 0 { 0.22 } else { 0.0 });
                },
                "forest" => for (at, p) in within(*rect) {
                    let edge = (p[0] - x).min(x + w - p[0]).min(p[1] - y).min(y + h - p[1]);
                    if edge > 8.0 * relief::waves(p[0] / 14.0, p[1] / 14.0, 5) {
                        color[at] = mix(color[at], hex(0x2F6149), 0.85);
                    }
                },
                "shape" if high(item) == 0.0 => {
                    let mut round = board::outline(&item.target, *rect);
                    round.push(round[0]);
                    beside(&round, 5.0, |at, _, _| color[at] = of(item.color));
                }
                _ => {}
            }
        }
        // Ways, in the order they lie on the map. Every one stands over the edges of its kind.
        for kind in ["stream", "river", "cliff", "sidewalk", "trail", "road"] {
            let these: Vec<(Vec<[f32; 2]>, f32)> = input.lines.iter().filter(|l| l.kind == kind).map(|l| (board::smooth(&l.points), l.width as f32 / 2.0)).collect();
            let (edge, body) = match kind {
                "stream" => (2.0, 0x3E6FB8), "river" => (6.0, 0x3E6FB8), "cliff" => (0.0, 0x6B678A), "sidewalk" => (2.0, 0xCFCBDD), "trail" => (0.0, 0x8A5236), _ => (3.0, 0x4A4663),
            };
            let rim = match kind { "stream" | "river" => 0xC99A5C, "sidewalk" => 0x77738F, _ => 0x9A93B8 };
            if edge > 0.0 {
                for (points, half) in &these {
                    beside(points, half + edge, |at, _, _| if top[at] > 0.0 { color[at] = hex(rim) });
                }
            }
            for (points, half) in &these {
                beside(points, half.max(TEX * 0.7), |at, far, along| {
                    color[at] = match kind {
                        "road" if far.abs() < 2.5 && along % 44.0 < 24.0 => hex(0xF2DB8E),
                        "stream" | "river" if (along + far * 3.0).rem_euclid(37.0) < 6.0 => hex(0x6FB6F0),
                        "cliff" if (along + far).rem_euclid(13.0) < 4.0 => hex(0x4A4663),
                        _ => hex(body),
                    };
                });
            }
        }
        for (from, to, look) in &input.paths {
            let dot = match look { 1 => hex(0xB3263C), 2 => hex(0x7A7699), _ => hex(0xB5461C) };
            beside(&[*from, *to], 4.0, |at, _, along| if along % if *look == 2 { 44.0 } else { 22.0 } < 11.0 { color[at] = dot });
        }
        for line in input.lines.iter().filter(|l| matches!(l.kind.as_str(), "pen" | "line" | "arrow")) {
            let paint = of(line.color);
            let half = (line.width as f32 / 2.0).max(TEX * 0.7);
            beside(&line.points, half, |at, _, _| color[at] = paint);
            if let ("arrow", [from, to]) = (line.kind.as_str(), &line.points[..]) {
                beside(&board::head(*from, *to, line.width as f32), half, |at, _, _| color[at] = paint);
            }
        }
        if land.show & SHADE != 0 || input.relief.is_none() {
            over(SHADE, &mut color);
        }

        // What has a height of its own.
        let mut cards = Vec::new();
        let mut art = vec![sprites::tree(0), sprites::tree(1), sprites::tree(2), sprites::icon("save"), sprites::icon("resource"), sprites::icon("npc")];
        let mut labels = Vec::new();
        for line in input.lines.iter().filter(|l| l.kind == "bridge" && l.points.len() > 1) {
            let (from, to) = (line.points[0], line.points[line.points.len() - 1]);
            let (a, b) = (land.at(from).max(0.0), land.at(to).max(0.0));
            let long: f32 = line.points.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
            let half = line.width as f32 / 2.0;
            beside(&line.points, half + 4.0, |at, far, along| {
                // Its ends are straight.
                if along < 0.5 || along > long - 0.5 {
                    return;
                }
                let f = along / long.max(1.0);
                let rail = far.abs() > half;
                top[at] = (a + (b - a) * f + 0.5 + 0.5 * (f * std::f32::consts::PI).sin()).max(top[at]) + if rail { 0.35 } else { 0.0 };
                color[at] = hex(if rail { 0x5A3430 } else if along % 12.0 < 4.0 { 0x8A5236 } else { 0xA06A45 });
                wall[at] = Some(hex(0x3A2026));
            });
        }
        for (item, rect, name) in &input.items {
            let [x, y, w, h] = *rect;
            let heart = [x + w / 2.0, y + h / 2.0];
            let mut roof = land.at(heart).max(0.0);
            let mut name_at = heart;
            match item.kind.as_str() {
                "lake" => {
                    let picture = sprites::land_bitmap("lake", w, h);
                    let part = |p: [f32; 2]| picture.at((p[0] - x) / w, (p[1] - y) / h);
                    // Water is level: it stands as high as the lowest place of its shore.
                    let level = within(*rect).filter(|(_, p)| part(*p).is_some()).map(|(at, _)| top[at]).fold(f32::MAX, f32::min);
                    for (at, p) in within(*rect) {
                        if let Some(c) = part(p) {
                            (top[at], color[at]) = (level, c);
                        }
                    }
                    roof = level;
                }
                "waterfall" => {
                    let picture = sprites::land_bitmap("waterfall", w, (high(item) * STEP * 1.4).max(40.0));
                    roof = land.at([heart[0], y + h]).max(0.0);
                    name_at = [heart[0], y + h];
                    cards.push(Card { at: name_at, foot: roof, wide: w, high: high(item) * STEP, art: art.len() });
                    art.push(picture);
                    roof += high(item);
                }
                "forest" => {
                    let mut dice = sprites::Dice::new(0x5EED ^ item.id as u32);
                    // A very large wood has its trees farther apart.
                    let apart = (w * h / (36.0 * 28.0) / 3000.0).sqrt().max(1.0);
                    let (dx, dy) = (36.0 * apart, 28.0 * apart);
                    let mut row = 0;
                    while (row as f32 + 0.6) * dy < h {
                        let mut col = 0;
                        while (col as f32 + 0.5 + (row % 2) as f32 * 0.5) * dx < w {
                            let mut off = |long: f32| (dice.upto(100) as f32 / 100.0 - 0.5) * long;
                            let p = [x + (col as f32 + 0.5 + (row % 2) as f32 * 0.5) * dx + off(dx * 0.5), y + (row as f32 + 0.6) * dy + off(dy * 0.5)];
                            let tall = high(item) * STEP * (1.0 + off(0.5));
                            let at = ((p[1] / TEX) as usize).min(GH - 1) * GW + ((p[0] / TEX) as usize).min(GW - 1);
                            // Not on the water, a road or a house.
                            if wall[at].is_none() && top[at] > 0.0 && clear(&input.lines, p) {
                                cards.push(Card { at: p, foot: top[at], wide: tall * 0.62, high: tall, art: dice.upto(3) as usize });
                            }
                            col += 1;
                        }
                        row += 1;
                    }
                    roof += high(item);
                }
                "hills" | "mountains" => {
                    // The name stands over the highest place.
                    if let Some((_, p)) = within(*rect).max_by(|a, b| top[a.0].total_cmp(&top[b.0])) {
                        (name_at, roof) = (p, land.at(p));
                    }
                }
                "shape" | "block" if high(item) > 0.0 => {
                    let (round, paint) = if item.kind == "block" {
                        // A place is a round tower: what stands there is for the block to say.
                        let side = 88.0;
                        (board::outline("ellipse", [heart[0] - side / 2.0, heart[1] - side / 2.0, side, side]), if item.color > 0 { of(item.color) } else { hex(0xE8D9B8) })
                    } else {
                        (board::outline(&item.target, *rect), if item.color > 0 { of(item.color) } else { hex(0xC4B8A8) })
                    };
                    let low = [0, 1].map(|k| round.iter().map(|p| p[k]).fold(f32::MAX, f32::min));
                    let most = [0, 1].map(|k| round.iter().map(|p| p[k]).fold(f32::MIN, f32::max));
                    let foot: Vec<(usize, [f32; 2])> = within([low[0], low[1], most[0] - low[0], most[1] - low[1]]).filter(|(_, p)| inside(&round, *p)).collect();
                    // The roof is level, over the highest ground it stands on.
                    roof = foot.iter().map(|(at, _)| top[*at]).fold(0.0, f32::max) + high(item);
                    for (at, p) in foot {
                        // Where the wall faces: away from the nearest side.
                        let (far, out) = (0..round.len()).map(|n| {
                            let (a, b) = (round[n], round[(n + 1) % round.len()]);
                            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                            let f = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(0.01)).clamp(0.0, 1.0);
                            let (ox, oy) = (a[0] + dx * f - p[0], a[1] + dy * f - p[1]);
                            (ox.hypot(oy), [ox, oy])
                        }).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, [0.0, 1.0]));
                        // Light comes from the north-west, as on the map, and some from the west.
                        let light = (-out[0] * 0.8 - out[1] * 0.45) / far.max(0.01);
                        top[at] = roof;
                        color[at] = if far < 5.0 { mix(paint, [255; 3], 0.45) } else { mix(paint, [255; 3], 0.18) };
                        wall[at] = Some(mix(paint, hex(0x2B2440), (0.36 - light * 0.28).clamp(0.05, 0.7)));
                    }
                }
                kind if board::is_mark(kind) => {
                    let foot = [heart[0], y + 48.0];
                    let at = ((foot[1] / TEX) as usize).min(GH - 1) * GW + ((foot[0] / TEX) as usize).min(GW - 1);
                    cards.push(Card { at: foot, foot: top[at], wide: 64.0, high: 64.0, art: match kind { "save" => 3, "resource" => 4, _ => 5 } });
                    (name_at, roof) = (foot, top[at] + 64.0 / STEP);
                }
                "image" => continue,
                "container" => {
                    name_at = [heart[0], y + 12.0];
                    roof = land.at(name_at).max(0.0);
                }
                _ => {}
            }
            let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
            if !name.is_empty() {
                let text = if name.chars().count() > 36 { name.chars().take(35).collect::<String>() + "…" } else { name };
                labels.push(Label { item: item.id, text, at: name_at, top: roof });
            }
        }
        let base = (0..relief::COLS * relief::ROWS).map(|n| land.kept(n)).fold(PLAIN, f32::min) - 3.0;
        let fine = Field { w: GW, h: GH, top, color, wall };
        let far = fine.half();
        Scene { levels: [fine, far], cards, art, labels, base, relief: land }
    }

    /// Draws the map into a picture of this size; what is not map stays clear.
    pub fn render(&self, view: View, w: usize, h: usize) -> Shot {
        let (w, h) = (w.max(1), h.max(1));
        let eye = Eye::new(view, w, h);
        let field = &self.levels[usize::from(eye.k * TEX < 0.8)];
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
        let part = w.div_ceil(threads);
        // Columns are drawn whole, so they lie next to each other here.
        let mut columns: Vec<([u8; 4], f32)> = vec![([0; 4], f32::MIN); w * h];
        std::thread::scope(|scope| {
            for (n, chunk) in columns.chunks_mut(part * h).enumerate() {
                let eye = &eye;
                scope.spawn(move || for (i, column) in chunk.chunks_mut(h).enumerate() {
                    self.column(field, eye, n * part + i, column);
                });
            }
        });
        let mut shot = Shot { w, h, rgba: vec![0; w * h * 4], near: vec![f32::MIN; w * h] };
        for y in 0..h {
            for x in 0..w {
                let (c, near) = columns[x * h + y];
                shot.rgba[(y * w + x) * 4..][..4].copy_from_slice(&c);
                shot.near[y * w + x] = near;
            }
        }
        for card in &self.cards {
            self.card(card, &eye, &mut shot);
        }
        shot
    }

    /// One column of the picture: along the ground from the eye away. What is farther shows only
    /// where it stands higher than everything before it.
    fn column(&self, field: &Field, eye: &Eye, x: usize, out: &mut [([u8; 4], f32)]) {
        let across = (x as f32 + 0.5 - eye.w / 2.0) / eye.k;
        // Where the line of sight crosses the map.
        let (mut from, mut to) = (f32::MAX, f32::MIN);
        for (at, step, most) in [(eye.at[0] + across * eye.cos, -eye.sin, BOARD_SIZE.0), (eye.at[1] + across * eye.sin, eye.cos, BOARD_SIZE.1)] {
            if step.abs() < 1e-5 {
                if at < 0.0 || at >= most { return; }
                continue;
            }
            let (a, b) = (-at / step, (most - at) / step);
            (from, to) = (from.min(a.max(b)), to.max(a.min(b)));
        }
        if from <= to {
            return;
        }
        // From the near side (large) to the far one, about a pixel of the picture at a time.
        let step = (0.9 / eye.k).min(field.side() * 0.9);
        let mut along = from - 0.01;
        let mut free = out.len() as i32;
        let mut before: Option<(f32, bool)> = None;
        while along > to {
            let p = [eye.at[0] + across * eye.cos - along * eye.sin, eye.at[1] + across * eye.sin + along * eye.cos];
            let at = field.place(p);
            let (high, wall) = (field.top[at], field.wall[at]);
            let y = eye.down(along, high).ceil().clamp(0.0, out.len() as f32) as i32;
            if before.is_none() {
                // The cut through the ground: the sea, then the earth in layers.
                let bed = self.relief.at(p);
                let foot = (eye.down(along, self.base).ceil() as i32).min(free);
                for row in y.max(0)..foot {
                    let v = high - (row as f32 + 0.5 - eye.down(along, high)) / eye.rise;
                    let c = if v > bed && bed < 0.0 && wall.is_none() { mix(hex(0x3E7FBF), hex(0x8CC1E6), (1.0 + v / 6.0).clamp(0.0, 1.0)) } else {
                        match v - bed { d if d > -0.35 => hex(0x5E8A4E), _ if (v * 0.5).floor() as i32 % 2 == 0 => hex(0x8A5E42), _ => hex(0x75503C) }
                    };
                    out[row as usize] = ([c[0], c[1], c[2], 255], along);
                }
                free = y.min(free);
            } else if y < free {
                // A side shows where a thing begins or goes up, not where its roof goes on.
                let side = wall.filter(|_| before.is_none_or(|(last, thing)| !thing || high - last > 0.3));
                // Ground that goes up like a wall is bare rock: a shore cut into a slope, a cliff.
                let steep = wall.is_none() && before.is_some_and(|(last, _)| high - last > 0.7 * (step / TEX).max(1.0));
                let c = side.unwrap_or(if steep { mix(field.color[at], hex(0x6B5A5E), 0.7) } else { field.color[at] });
                for row in y..free {
                    out[row as usize] = ([c[0], c[1], c[2], 255], along);
                }
                if side.is_some() {
                    let c = field.color[at];
                    out[y as usize].0 = [c[0], c[1], c[2], 255];
                }
                free = y;
            }
            before = Some((high, wall.is_some()));
            along -= step;
        }
    }

    fn card(&self, card: &Card, eye: &Eye, shot: &mut Shot) {
        let (x, along) = eye.turn(card.at);
        let foot = eye.down(along, card.foot);
        // Seen from above a tree would be a dot, so it stays a little taller than it is.
        let (wide, high) = (card.wide * eye.k, card.high * eye.k * eye.tall * eye.lean.max(0.4));
        let art = &self.art[card.art];
        let (left, upper) = (x - wide / 2.0, foot - high);
        for row in upper.floor().max(0.0) as i32..(foot.ceil().min(shot.h as f32)) as i32 {
            for col in left.floor().max(0.0) as i32..((left + wide).ceil().min(shot.w as f32)) as i32 {
                let at = row as usize * shot.w + col as usize;
                if shot.near[at] > along + 6.0 {
                    continue;
                }
                if let Some(c) = art.at((col as f32 + 0.5 - left) / wide, (row as f32 + 0.5 - upper) / high) {
                    shot.rgba[at * 4..][..4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                    shot.near[at] = along;
                }
            }
        }
    }

    /// Where the foot of a name stands in the picture; `None` when it is outside or something
    /// nearer hides its thing.
    pub fn label_at(&self, label: &Label, view: View, shot: &Shot) -> Option<[f32; 2]> {
        let eye = Eye::new(view, shot.w, shot.h);
        let (x, along) = eye.turn(label.at);
        let y = eye.down(along, label.top);
        if x < 0.0 || y < 0.0 || x >= shot.w as f32 || y >= shot.h as f32 {
            return None;
        }
        // Its own roof goes on towards the eye for a little.
        (shot.near[y as usize * shot.w + x as usize] < along + 60.0).then_some([x, y])
    }
}

impl Field {
    fn side(&self) -> f32 {
        BOARD_SIZE.0 / self.w as f32
    }

    fn place(&self, p: [f32; 2]) -> usize {
        let side = self.side();
        ((p[1] / side).max(0.0) as usize).min(self.h - 1) * self.w + ((p[0] / side).max(0.0) as usize).min(self.w - 1)
    }

    fn half(&self) -> Field {
        let (w, h) = (self.w / 2, self.h / 2);
        let mut out = Field { w, h, top: Vec::with_capacity(w * h), color: Vec::with_capacity(w * h), wall: Vec::with_capacity(w * h) };
        for j in 0..h {
            for i in 0..w {
                let four = [0, 1, self.w, self.w + 1].map(|n| j * 2 * self.w + i * 2 + n);
                let wall = four.into_iter().find_map(|n| self.wall[n]);
                out.wall.push(wall);
                // The edge of a thing stays a step.
                let same = |n: &usize| self.wall[*n].is_some() == wall.is_some();
                let count = four.iter().filter(|n| same(n)).count() as f32;
                out.top.push(four.iter().filter(|n| same(n)).map(|n| self.top[*n]).sum::<f32>() / count);
                out.color.push(std::array::from_fn(|k| (four.iter().filter(|n| same(n)).map(|n| self.color[*n][k] as f32).sum::<f32>() / count) as u8));
            }
        }
        out
    }
}

/// A view worked out for a picture.
struct Eye {
    at: [f32; 2],
    sin: f32,
    cos: f32,
    /// Pixels for a point.
    k: f32,
    /// How much of the ground and of the heights the eye sees.
    flat: f32,
    lean: f32,
    tall: f32,
    /// Pixels for a contour step.
    rise: f32,
    w: f32,
    h: f32,
}

impl Eye {
    fn new(view: View, w: usize, h: usize) -> Eye {
        let (sin, cos) = view.yaw.sin_cos();
        let (flat, lean) = view.pitch.sin_cos();
        let k = view.scale(w, h);
        Eye { at: view.at, sin, cos, k, flat, lean, tall: view.tall, rise: (STEP * view.tall * lean * k).max(1e-4), w: w as f32, h: h as f32 }
    }

    /// The row of a place this far towards the eye and this high. The middle of the view stands
    /// a little low, so that heights have room.
    fn down(&self, along: f32, high: f32) -> f32 {
        self.h * 0.54 + along * self.flat * self.k - high * self.rise
    }

    /// The column of a place of the canvas, and how far towards the eye it is.
    fn turn(&self, p: [f32; 2]) -> (f32, f32) {
        let (dx, dy) = (p[0] - self.at[0], p[1] - self.at[1]);
        (self.w / 2.0 + (dx * self.cos + dy * self.sin) * self.k, dy * self.cos - dx * self.sin)
    }
}

/// Whether no way runs here.
fn clear(lines: &[BoardLine], p: [f32; 2]) -> bool {
    lines.iter().filter(|l| !matches!(l.kind.as_str(), "pen" | "line" | "arrow")).all(|l| {
        let reach = l.width as f32 / 2.0 + 10.0;
        l.points.windows(2).all(|s| board::distance(p, s[0], s[1]) > reach) && (l.points.len() > 1 || l.points.first().is_none_or(|a| (a[0] - p[0]).hypot(a[1] - p[1]) > reach))
    })
}

/// A picture of the project, as small as it lies on the ground.
fn picture(root: &Root, target: &str, side: f32) -> Option<RgbaImage> {
    let bytes = root.read_bytes(std::path::Path::new(target), crate::workspace::MAX_IMAGE_BYTES).ok()?;
    let picture = crate::pixels::read(&bytes).ok()?;
    let k = side / TEX / picture.width().max(picture.height()) as f32;
    if k >= 1.0 {
        return Some(picture);
    }
    let size = |v: u32| ((v as f32 * k).round() as u32).max(1);
    Some(image::imageops::thumbnail(&picture, size(picture.width()), size(picture.height())))
}

/// A picture of the map as it is looked at.
#[derive(Clone)]
pub struct Shown {
    pub pixels: Pixels,
    pub size: (usize, usize),
    /// The names that can be seen, with their places in the picture.
    pub names: Vec<(Label, [f32; 2])>,
}

/// The slanted look of the open map, while it is on.
#[derive(Default)]
pub struct Tilt {
    pub on: bool,
    pub view: View,
    scene: Option<Arc<Scene>>,
    /// What the scene was made from, and what the one in work is made from.
    of: Option<(Option<String>, Snap, Vec<String>)>,
    job: Latest<Arc<Scene>>,
    /// The view when the hand took it.
    grab: View,
    /// The size of the picture, in its own pixels.
    size: (usize, usize),
    shot: RefCell<Option<(View, Shown)>>,
}

impl Tilt {
    /// The picture as it is looked at now; `None` until the map is laid out.
    pub fn shown(&self) -> Option<Shown> {
        let scene = self.scene.as_ref()?;
        let mut kept = self.shot.borrow_mut();
        if kept.as_ref().is_none_or(|k| k.0 != self.view || k.1.size != self.size) {
            let shot = scene.render(self.view, self.size.0, self.size.1);
            let mut seen: Vec<(Label, [f32; 2])> = scene.labels.iter().filter_map(|l| Some((l.clone(), scene.label_at(l, self.view, &shot)?))).collect();
            // The nearer name stays where two would lie over each other.
            seen.sort_by(|a, b| b.1[1].total_cmp(&a.1[1]));
            let mut names: Vec<(Label, [f32; 2])> = Vec::new();
            for (label, at) in seen {
                let wide = |l: &Label| l.text.chars().count() as f32 * 3.6 + 10.0;
                if names.iter().all(|(l, p)| (p[0] - at[0]).abs() > wide(l) + wide(&label) || (p[1] - at[1]).abs() > 24.0) {
                    names.push((label, at));
                }
            }
            *kept = Some((self.view, Shown { pixels: Pixels::from_rgba(shot.w as u32, shot.h as u32, shot.rgba), size: self.size, names }));
        }
        kept.as_ref().map(|k| k.1.clone())
    }

    pub fn set_waker(&self, waker: rune::Waker) {
        self.job.set_waker(waker);
    }

    pub fn working(&self) -> bool {
        self.job.is_pending()
    }
}

impl State {
    pub fn tilted(&self) -> bool {
        self.desk.tilt.on && self.board_kind == "map" && self.board.is_some()
    }

    /// Shows the open map aslant, or from above again.
    pub fn tilt_toggle(&mut self) {
        self.set_board_tool(board::Tool::Move);
        self.board_pick_only(None);
        self.desk.tilt.on = !self.desk.tilt.on;
        self.menu = None;
        if self.desk.tilt.size.0 == 0 {
            self.desk.tilt.size = (960, 600);
        }
        self.tilt_sync();
    }

    pub fn tilt_view(&mut self, change: impl FnOnce(View) -> View) {
        self.desk.tilt.view = change(self.desk.tilt.view);
    }

    /// The hand turns the map, or moves it.
    pub fn tilt_grab(&mut self) {
        self.desk.tilt.grab = self.desk.tilt.view;
    }

    pub fn tilt_drag(&mut self, dx: f32, dy: f32, moves: bool) {
        let tilt = &mut self.desk.tilt;
        tilt.view = if moves { tilt.grab.moved(dx / PIXEL, dy / PIXEL, tilt.size.0, tilt.size.1) } else { tilt.grab.turned(-dx * 0.006, dy * 0.005) };
    }

    /// The picture takes this much of the window, in points.
    pub fn tilt_size(&mut self, w: f32, h: f32) {
        self.desk.tilt.size = ((w / PIXEL).round().max(1.0) as usize, (h / PIXEL).round().max(1.0) as usize);
    }

    /// Goes to a thing on the map from above.
    pub fn tilt_open(&mut self, item: i64, tx: &mut rune::Tx) {
        self.tilt_toggle();
        self.board_pick_only(Some(item));
        self.board_show(item, tx);
    }

    /// Makes the scene anew when the map is not the one it was made from; what was made is taken.
    pub(crate) fn tilt_sync(&mut self) -> bool {
        let mut drawn = false;
        if let Some(scene) = self.desk.tilt.job.take() {
            self.desk.tilt.scene = Some(scene);
            *self.desk.tilt.shot.borrow_mut() = None;
            drawn = true;
        }
        if !self.tilted() || self.desk.tilt.job.is_pending() {
            return drawn;
        }
        let of = (self.board.clone(), self.board_snap(), self.board_order().into_iter().map(|i| self.tilt_name(i)).collect());
        if self.desk.tilt.of.as_ref() == Some(&of) {
            return drawn;
        }
        if self.desk.tilt.of.as_ref().is_some_and(|o| o.0 != of.0) {
            // Another map: nothing of the last one is shown while this one is made.
            (self.desk.tilt.scene, self.desk.tilt.view) = (None, View { tall: self.desk.tilt.view.tall, ..View::default() });
            *self.desk.tilt.shot.borrow_mut() = None;
        }
        let input = self.tilt_input();
        self.desk.tilt.of = Some(of);
        self.desk.tilt.job.request(input, |input| Arc::new(Scene::new(&input)));
        true
    }

    /// What stands over a thing: not the file names of pictures.
    fn tilt_name(&self, item: &BoardItem) -> String {
        if item.kind == "image" { String::new() } else { self.board_name(item) }
    }

    fn tilt_input(&self) -> Input {
        let items = self.board_order().into_iter().map(|i| {
            (i.clone(), self.board_rect(i), self.tilt_name(i))
        }).collect();
        let lines = self.desk.lines.iter().map(|l| BoardLine { points: self.board_route(l), ..l.clone() }).collect();
        let paths = self.board_edges.iter().filter_map(|e| self.board_way(e).map(|(a, b)| (a, b, e.look))).collect();
        Input { relief: self.desk.relief.as_deref().cloned(), items, lines, paths, colors: crate::ui::theme::board_colors(), root: self.root.clone() }
    }

    /// The height of the picked things that can have one, in contour steps: their own, or the
    /// usual one of their kind.
    pub fn board_tall(&self) -> Option<(f64, bool)> {
        let item = self.board_free().into_iter().filter_map(|id| self.board_item(id)).find(|i| usual(i).is_some())?;
        Some((if item.tall > 0.0 { item.tall } else { usual(item)? }, item.tall > 0.0))
    }

    /// Makes the picked things higher or lower by a step, or (0) as high as usual.
    pub fn board_set_tall(&mut self, way: i32) {
        let ids: Vec<i64> = self.board_free();
        let mut changed = Vec::new();
        for item in self.board_items.iter_mut().filter(|i| ids.contains(&i.id)) {
            let Some(usual) = usual(item) else { continue };
            let now = if item.tall > 0.0 { item.tall } else { usual };
            item.tall = match way {
                0 => 0.0,
                1.. => STEPS.into_iter().find(|s| *s > now + 0.01).unwrap_or(now),
                _ => STEPS.into_iter().rev().find(|s| *s < now - 0.01).unwrap_or(STEPS[0]),
            };
            changed.push(item.clone());
        }
        self.db(|store| store.save_board_items(&changed));
        self.refresh_boards();
    }
}

/// The points of the window a pixel of the picture takes, in the manner of the pixel art.
pub const PIXEL: f32 = 1.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i64, kind: &str, target: &str, rect: [f32; 4], tall: f64) -> (BoardItem, [f32; 4], String) {
        (BoardItem { id, kind: kind.into(), target: target.into(), tall, ..Default::default() }, rect, format!("{kind} {id}"))
    }

    fn input(relief: Option<Relief>, items: Vec<(BoardItem, [f32; 4], String)>) -> Input {
        Input { relief, items, lines: Vec::new(), paths: Vec::new(), colors: crate::ui::theme::board_colors(), root: None }
    }

    fn top(scene: &Scene, p: [f32; 2]) -> f32 {
        scene.levels[0].top[scene.levels[0].place(p)]
    }

    #[test]
    fn things_stand_as_high_as_they_are() {
        let house = [2000.0, 1500.0, 200.0, 200.0];
        let scene = Scene::new(&input(None, vec![
            item(1, "shape", "rectangle", house, 0.0),
            item(2, "shape", "rectangle", [3000.0, 1500.0, 200.0, 200.0], 12.0),
            item(3, "mountains", "", [1000.0, 2000.0, 800.0, 600.0], 0.0),
            item(4, "forest", "", [3000.0, 2500.0, 400.0, 300.0], 0.0),
        ]));
        assert_eq!(top(&scene, [2100.0, 1600.0]) - PLAIN, 3.0);
        assert_eq!(top(&scene, [3100.0, 1600.0]) - PLAIN, 12.0);
        assert_eq!(top(&scene, [500.0, 500.0]), PLAIN);
        let peak = within([1000.0, 2000.0, 800.0, 600.0]).map(|(at, _)| scene.levels[0].top[at]).fold(0.0, f32::max);
        assert!((6.0..=17.0).contains(&peak), "{peak}");
        // The box a mountain is drawn in does not show: its corners are plain ground.
        assert!(top(&scene, [1004.0, 2004.0]) < PLAIN + 0.3);
        assert!(scene.cards.len() > 50);
        assert_eq!(scene.labels.len(), 4);
    }

    #[test]
    fn what_is_nearer_hides_what_is_behind_and_every_side_can_be_seen() {
        let scene = Scene::new(&input(None, vec![
            item(1, "shape", "rectangle", [2400.0, 1800.0, 480.0, 120.0], 24.0),
            item(2, "npc", "", [2590.0, 1640.0, 110.0, 66.0], 0.0),
        ]));
        let label = |id: i64| scene.labels.iter().find(|l| l.item == id).unwrap();
        let view = View { yaw: 0.0, pitch: 0.4, zoom: 3.0, ..View::default() };
        let shot = scene.render(view, 600, 400);
        assert!(scene.label_at(label(1), view, &shot).is_some());
        assert_eq!(scene.label_at(label(2), view, &shot), None, "behind the wall");
        let back = View { yaw: std::f32::consts::PI, ..view };
        let shot = scene.render(back, 600, 400);
        assert!(scene.label_at(label(2), back, &shot).is_some(), "in front of it from the other side");
        // Straight views too, and a picture of no size, are no trouble.
        for (n, size) in [(0, (300, 200)), (1, (1, 1)), (2, (300, 200)), (3, (7, 300))] {
            let view = View { yaw: n as f32 * std::f32::consts::FRAC_PI_2, ..View::default() };
            let shot = scene.render(view, size.0, size.1);
            assert_eq!(shot.rgba.len(), size.0 * size.1 * 4);
            assert!(size.0 < 300 || shot.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count() > size.0 * size.1 / 5);
        }
    }

    /// The heights of hand and sea, and how long it takes (`-- --nocapture` shows it).
    #[test]
    fn a_whole_island_is_drawn() {
        let island = Relief::new(relief::Ready::Island, 7);
        let at = std::time::Instant::now();
        let scene = Scene::new(&input(Some(island.clone()), vec![item(1, "forest", "", [2000.0, 1500.0, 900.0, 700.0], 0.0)]));
        let made = at.elapsed();
        let at = std::time::Instant::now();
        let shot = scene.render(View::default(), 1160, 735);
        println!("laid out in {made:?}, drawn in {:?}", at.elapsed());
        assert!(shot.rgba.iter().any(|v| *v > 0));
        // The sea is level, the land is not.
        assert_eq!(top(&scene, [20.0, 20.0]), 0.0);
        assert!(scene.levels[0].top.iter().any(|h| *h > 5.0));
    }

    #[test]
    fn the_view_moves_under_the_hand() {
        let view = View::default();
        let moved = view.moved(50.0, 30.0, 1000, 600);
        let (a, b) = (Eye::new(view, 1000, 600), Eye::new(moved, 1000, 600));
        let p = [2000.0, 2000.0];
        let at = |eye: &Eye| { let (x, along) = eye.turn(p); [x, eye.down(along, 0.0)] };
        let (from, to) = (at(&a), at(&b));
        assert!((to[0] - from[0] - 50.0).abs() < 0.1 && (to[1] - from[1] - 30.0).abs() < 0.1, "{from:?} {to:?}");
        assert_eq!(view.turned(0.0, 9.0).pitch, 1.45);
        assert_eq!(view.zoomed(100.0).zoom, 10.0);
    }
}
