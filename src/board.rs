//! Boards: the geometry of the canvas (docking, sizes, strokes, arrows) and what the hand does
//! on it. The boards themselves are rows of the project database (`store.rs`).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use rune::{Image, TextEdit, Tx};

use crate::app::{BOARD_GRID, BOARD_ITEM, BOARD_SIZE, State};
use crate::relief::{Drawn, Relief};
use crate::store::{BoardEdge, BoardItem, BoardLine, MAX_BOARD_TEXT, MAX_LINE_POINTS};
use crate::workspace::MAX_IMAGE_BYTES;

/// How near (points) an edge comes to another thing's edge before it docks to it.
const DOCK: f32 = 9.0;
/// Things further away than this across the other axis are not docked to.
const DOCK_REACH: f32 = 330.0;
/// The smallest side of a thing. The largest one is what the canvas has room for.
const SMALLEST: f32 = 44.0;
/// How near the edge of the window (points) a dragged thing comes before the board moves on
/// under it, and how far it moves in one step.
const PULL: (f32, f32) = (26.0, 14.0);
/// How far the pointer travels before a press becomes a drag.
const SLOP: f32 = 4.0;
/// The widths a brush, line or arrow can have.
pub const WIDTHS: [(&str, f32); 3] = [("S", 2.0), ("M", 4.0), ("L", 11.0)];
/// Which of [`WIDTHS`] is in use; the middle one at first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Width(pub usize);

impl Default for Width {
    fn default() -> Self {
        Width(1)
    }
}

/// How many colours there are: the ink, then the first colours of tags.
pub const COLORS: i64 = 7;

/// What a place of a world map can be, after "nothing in particular": the name and which colour
/// of tags it is drawn in.
pub const MARKS: [(&str, usize); 7] = [("Start", 4), ("Save", 1), ("Shop", 3), ("Quest", 2), ("Danger", 0), ("Boss", 5), ("Secret", 7)];
/// The mark of the place the player starts from.
pub const START: i64 = 1;

/// What a press on the canvas does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Move,
    Pan,
    Brush,
    Arrow,
    Line,
    Eraser,
    Rectangle,
    Ellipse,
    Triangle,
    Diamond,
    // World maps only: ways drawn by hand under the things, and areas.
    Road,
    Sidewalk,
    Trail,
    Bridge,
    River,
    Stream,
    Cliff,
    Forest,
    Waterfall,
    Lake,
    Hills,
    Mountains,
    // The heights of the map (see `relief`).
    Raise,
    Lower,
    Smooth,
    Level,
}

impl Tool {
    pub const ALL: [Tool; 26] = [Tool::Move, Tool::Pan, Tool::Brush, Tool::Arrow, Tool::Line, Tool::Eraser, Tool::Rectangle, Tool::Ellipse, Tool::Triangle, Tool::Diamond, Tool::Road, Tool::Sidewalk, Tool::Trail, Tool::Bridge, Tool::River, Tool::Stream, Tool::Cliff, Tool::Forest, Tool::Waterfall, Tool::Lake, Tool::Hills, Tool::Mountains, Tool::Raise, Tool::Lower, Tool::Smooth, Tool::Level];

    /// The shape the tool puts on the board, as it is stored.
    pub fn shape(self) -> Option<&'static str> {
        match self {
            Tool::Rectangle => Some("rectangle"),
            Tool::Ellipse => Some("ellipse"),
            Tool::Triangle => Some("triangle"),
            Tool::Diamond => Some("diamond"),
            _ => None,
        }
    }

    /// The way of a world map the tool draws, as it is stored.
    pub fn way(self) -> Option<&'static str> {
        match self {
            Tool::Road => Some("road"),
            Tool::Sidewalk => Some("sidewalk"),
            Tool::Trail => Some("trail"),
            Tool::Bridge => Some("bridge"),
            Tool::River => Some("river"),
            Tool::Stream => Some("stream"),
            Tool::Cliff => Some("cliff"),
            _ => None,
        }
    }

    /// The land of a world map the tool puts on it, as it is stored.
    pub fn land(self) -> Option<&'static str> {
        match self {
            Tool::Forest => Some("forest"),
            Tool::Waterfall => Some("waterfall"),
            Tool::Lake => Some("lake"),
            Tool::Hills => Some("hills"),
            Tool::Mountains => Some("mountains"),
            _ => None,
        }
    }

    /// Whether the tool shapes the heights of a world map.
    pub fn relief(self) -> bool {
        matches!(self, Tool::Raise | Tool::Lower | Tool::Smooth | Tool::Level)
    }

    /// Whether the tool draws along the hand; the others go from one point to another.
    fn by_hand(self) -> bool {
        matches!(self, Tool::Brush | Tool::Road | Tool::Sidewalk | Tool::Trail | Tool::River | Tool::Stream | Tool::Cliff)
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Move => "Move",
            Tool::Pan => "Pan",
            Tool::Brush => "Brush",
            Tool::Arrow => "Arrow",
            Tool::Line => "Line",
            Tool::Eraser => "Eraser",
            Tool::Rectangle => "Rectangle",
            Tool::Ellipse => "Ellipse",
            Tool::Triangle => "Triangle",
            Tool::Diamond => "Diamond",
            Tool::Road => "Road",
            Tool::Sidewalk => "Sidewalk",
            Tool::Trail => "Forest trail",
            Tool::Bridge => "Bridge",
            Tool::River => "River",
            Tool::Stream => "Stream",
            Tool::Cliff => "Cliff",
            Tool::Forest => "Woodland",
            Tool::Waterfall => "Waterfall",
            Tool::Lake => "Lake",
            Tool::Hills => "Hills",
            Tool::Mountains => "Mountains",
            Tool::Raise => "Raise",
            Tool::Lower => "Lower",
            Tool::Smooth => "Smooth",
            Tool::Level => "Level",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Tool::Move => "Pick, move and resize things; a drag on the empty canvas picks what it touches",
            Tool::Pan => "Drag the board itself under the window",
            Tool::Brush => "Draw by hand over the board",
            Tool::Arrow => "Drag from one place or thing to another to draw an arrow; an end on a thing follows it",
            Tool::Line => "Drag from one place or thing to another to draw a line; an end on a thing follows it",
            Tool::Eraser => "Press or drag over strokes, lines and arrows to remove them; pictures and texts stay",
            Tool::Rectangle => "Rectangle: drag from corner to corner, or press for the usual size",
            Tool::Ellipse => "Ellipse: drag from corner to corner, or press for a circle of the usual size",
            Tool::Triangle => "Triangle: drag from corner to corner, or press for the usual size",
            Tool::Diamond => "Diamond: drag from corner to corner, or press for the usual size",
            Tool::Road => "Road: draw it by hand; it lies under the things, and the eraser removes it",
            Tool::Sidewalk => "Sidewalk: draw it by hand; it lies under the things and under roads",
            Tool::Trail => "Forest trail: draw it by hand; it lies over woodland and under the things",
            Tool::Bridge => "Bridge: drag from one bank to the other; it lies over roads and water",
            Tool::River => "River: draw it by hand; it lies over lakes, and under roads and bridges",
            Tool::Stream => "Stream: draw it by hand; it lies over lakes, and under rivers, roads and bridges",
            Tool::Cliff => "Cliff: draw it by hand; the ground falls to the right of the way you draw",
            Tool::Hills => "Hills: drag from corner to corner, or press for the usual size",
            Tool::Mountains => "Mountains: drag from corner to corner, or press for the usual size",
            Tool::Raise => "Raise the ground under the brush; every pass makes it higher",
            Tool::Lower => "Lower the ground under the brush; below zero there is sea",
            Tool::Smooth => "Smooth the slopes under the brush",
            Tool::Level => "Bring the ground to the height where the drag begins",
            Tool::Forest => "Woodland: drag from corner to corner, or press for the usual size",
            Tool::Waterfall => "Waterfall: drag from corner to corner, or press for the usual size",
            Tool::Lake => "Lake: drag from corner to corner, or press for the usual size; a river that ends on it flows into it",
        }
    }
}

/// A drag in work on the canvas.
#[derive(Clone, Debug)]
pub enum Hand {
    /// Things on the way: each with the place it came from.
    Move(Vec<(i64, f32, f32)>),
    /// A thing that changes its size, and the size it had.
    Size(i64, Rect),
    /// The rectangle that picks things, from and to, and what was picked before.
    Pick([f32; 2], [f32; 2], BTreeSet<i64>),
    /// A brush stroke, or the two ends of a line or an arrow.
    Draw(Vec<[f32; 2]>),
    /// A brush on the relief: where it touched last, and the height it began at.
    Shape { last: [f32; 2], level: f32 },
    Erase,
}

/// A way that is drawn from point to point, while it is.
#[derive(Clone, Debug, Default)]
pub struct Run {
    /// The points that are laid.
    pub points: Vec<[f32; 2]>,
    /// Where the pointer is: the next point comes there.
    pub aim: Option<[f32; 2]>,
    /// The button is down; `true` when this press laid the first point.
    down: Option<bool>,
}

/// The most points a way drawn from point to point has: each corner is kept as three.
const RUN_POINTS: usize = 600;

/// What a drag holds: a thing (with Shift or Cmd, `true`), or a side or corner of it, which is
/// -1, 0 or 1 across and down.
#[derive(Clone, Copy, Debug)]
pub enum Grip {
    Thing(i64, bool),
    Side(i64, (i8, i8)),
}

/// A drag of a thing as the window sees it, so that it goes on while the board moves under it.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    grip: Grip,
    /// Where in the window of the canvas the drag began, and how far that was scrolled then.
    at: [f32; 2],
    from: [f32; 2],
    /// How far the pointer went since.
    by: [f32; 2],
}

/// What a board held at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snap {
    items: Vec<BoardItem>,
    lines: Vec<BoardLine>,
    edges: Vec<BoardEdge>,
    relief: Option<Rc<Relief>>,
}

/// The steps that can be undone on the open board.
#[derive(Default)]
pub struct History {
    /// The board they are of.
    board: Option<String>,
    now: Snap,
    back: Vec<Snap>,
    forward: Vec<Snap>,
    /// The board may have been changed from outside the tab (a file was renamed): its next
    /// reading is not a step of the user.
    pub outside: bool,
}

/// The most steps that are kept.
const STEPS: usize = 100;

/// What the Boards tab holds besides the rows of the open board.
#[derive(Default)]
pub struct Desk {
    pub lines: Vec<BoardLine>,
    /// Picked things besides `State::board_pick`, the one picked last.
    pub also: BTreeSet<i64>,
    pub tool: Tool,
    pub color: i64,
    pub width: Width,
    pub hand: Option<Hand>,
    pub run: Option<Run>,
    /// The heights of a world map, what is drawn of them, and which landscape came last.
    pub relief: Option<Rc<Relief>>,
    pub drawn: Drawn,
    /// The map seen aslant.
    pub tilt: crate::tilt::Tilt,
    pub relief_seed: u32,
    /// The brushes of the relief press hard.
    pub strong: bool,
    /// Where the pointer is while such a brush is in hand.
    pub brush_at: Option<[f32; 2]>,
    /// The middle button moves the board.
    pub panning: bool,
    /// The press in work became a drag, so its release is not a press.
    pub dragged: bool,
    /// The lines a drag docks to, while it does: an x and a y of the canvas.
    pub guides: (Option<f32>, Option<f32>),
    /// The text being typed on the canvas, and whose it is.
    pub text: Option<(i64, TextEdit)>,
    pub history: History,
    /// The open board's new name, while it is typed.
    pub title: Option<TextEdit>,
    /// The heights texts and cards were drawn at.
    pub heights: HashMap<i64, f32>,
    /// The shapes (width / height) of pictures, by path; `None` for one that cannot be read.
    pub ratios: RefCell<HashMap<String, Option<f32>>>,
    /// Pictures decoded for the canvas, by path and the side they were decoded for.
    pub pictures: RefCell<HashMap<(PathBuf, u32), Option<Image>>>,
    pub zoom: Zoom,
    /// How far the canvas is scrolled and how large its window is, as drawn last.
    pub seen: Rc<Cell<([f32; 2], [f32; 2])>>,
    /// Where the canvas was scrolled to when the hand took it.
    pub pan_from: [f32; 2],
    /// The field for a new board is open.
    pub making: bool,
    pub held: Option<Held>,
    /// The board moves under a held thing, because it is at the edge of the window.
    pub pulling: bool,
    /// The picked path of a world map, by its ends, with its name as it is typed.
    pub path: Option<((i64, i64), TextEdit)>,
}

/// How large the canvas is drawn: 1 is its own size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom(pub f32);

impl Default for Zoom {
    fn default() -> Zoom {
        Zoom(1.0)
    }
}

/// The scales the zoom buttons stop at.
pub const ZOOMS: [f32; 9] = [0.25, 0.33, 0.5, 0.67, 0.85, 1.0, 1.25, 1.5, 2.0];

/// The room around the canvas (left and right, above, below), so that the tools that float over
/// its window do not lie on its things.
pub const MARGIN: (f32, f32, f32) = (14.0, 66.0, 76.0);

type Rect = [f32; 4];

fn on_grid(v: f32) -> f32 {
    (v / BOARD_GRID).round() * BOARD_GRID
}

/// The smallest shift that brings one of `edges` to one of `targets`, when one is near.
fn nearest(edges: &[f32], targets: impl Iterator<Item = f32>) -> Option<(f32, f32)> {
    targets.flat_map(|to| edges.iter().map(move |e| (to - e, to)))
        .filter(|(d, _)| d.abs() <= DOCK)
        .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
}

/// The edges along one axis (0: x, 1: y) of the things within reach of `r` across the other.
fn edges<'a>(r: Rect, others: &'a [Rect], axis: usize) -> impl Iterator<Item = f32> + 'a {
    let across = 1 - axis;
    let (from, to) = (r[across] - DOCK_REACH, r[across] + r[across + 2] + DOCK_REACH);
    others.iter().filter(move |o| o[across] < to && o[across] + o[across + 2] > from).flat_map(move |o| [o[axis], o[axis] + o[axis + 2]])
}

/// Where the box `r` goes when it is let go: its edges dock to the edges of `others`, else it
/// stands on the grid; always inside the canvas. Also the lines it docked to.
pub fn dock(r: Rect, others: &[Rect]) -> ([f32; 2], (Option<f32>, Option<f32>)) {
    let side = |axis: usize, max: f32| {
        let found = nearest(&[r[axis], r[axis] + r[axis + 2]], edges(r, others, axis));
        let at = found.map_or_else(|| on_grid(r[axis]), |(d, _)| r[axis] + d);
        let held = at.clamp(0.0, (max - r[axis + 2]).max(0.0));
        (held, found.filter(|_| held == at).map(|(_, line)| line))
    };
    let ((x, gx), (y, gy)) = (side(0, BOARD_SIZE.0), side(1, BOARD_SIZE.1));
    ([x, y], (gx, gy))
}

/// The size of the box `r` whose corner is being dragged: its right and bottom edges dock like
/// those of a moved one. With `ratio` (width / height) the shape is kept.
pub fn resize(r: Rect, ratio: Option<f32>, others: &[Rect]) -> [f32; 2] {
    let edge = |axis: usize| nearest(&[r[axis] + r[axis + 2]], edges(r, others, axis)).map(|(d, _)| r[axis + 2] + d);
    let most = [BOARD_SIZE.0 - r[0], BOARD_SIZE.1 - r[1]];
    match ratio {
        Some(ratio) => {
            let w = edge(0).or_else(|| edge(1).map(|h| h * ratio)).unwrap_or_else(|| on_grid(r[2]));
            // Both sides stay within their limits; the upper one wins for a very long picture.
            let w = w.max(SMALLEST.max(SMALLEST * ratio)).min(most[0]).min(most[1] * ratio);
            [w, w / ratio]
        }
        None => [0, 1].map(|axis| edge(axis).unwrap_or_else(|| on_grid(r[axis + 2])).max(SMALLEST).min(most[axis])),
    }
}

pub(crate) fn distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let long = dx * dx + dy * dy;
    let f = if long == 0.0 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / long).clamp(0.0, 1.0) };
    (p[0] - a[0] - dx * f).hypot(p[1] - a[1] - dy * f)
}

/// A stroke without the points that lie within `slack` of the line through the rest.
pub fn simplify(points: &[[f32; 2]], slack: f32) -> Vec<[f32; 2]> {
    let mut keep = vec![false; points.len()];
    let mut spans = vec![(0, points.len().saturating_sub(1))];
    while let Some((a, b)) = spans.pop() {
        for i in [a, b] {
            if let Some(k) = keep.get_mut(i) {
                *k = true;
            }
        }
        let far = (a + 1..b).map(|i| (i, distance(points[i], points[a], points[b]))).max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, d)) = far
            && d > slack
        {
            spans.extend([(a, i), (i, b)]);
        }
    }
    points.iter().zip(keep).filter_map(|(p, k)| k.then_some(*p)).collect()
}

fn middle(r: Rect) -> [f32; 2] {
    [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]
}

/// The outline of a thing: of its shape (`rectangle`, `ellipse`, `triangle`, `diamond`), and the
/// box for everything else.
pub fn outline(shape: &str, [x, y, w, h]: Rect) -> Vec<[f32; 2]> {
    let (mx, my) = (x + w / 2.0, y + h / 2.0);
    match shape {
        "ellipse" => (0..48).map(|n| {
            let turn = n as f32 / 48.0 * std::f32::consts::TAU;
            [mx + w / 2.0 * turn.cos(), my + h / 2.0 * turn.sin()]
        }).collect(),
        "triangle" => vec![[mx, y], [x + w, y + h], [x, y + h]],
        "diamond" => vec![[mx, y], [x + w, my], [mx, y + h], [x, my]],
        _ => vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
    }
}

/// Where the line from the middle of `r` to `to` leaves the thing, a little outside its outline.
/// `None` when `to` is inside.
fn leave(shape: &str, r: Rect, to: [f32; 2]) -> Option<[f32; 2]> {
    let (m, gap) = (middle(r), 4.0);
    let (dx, dy) = (to[0] - m[0], to[1] - m[1]);
    let points = outline(shape, r);
    let out = (0..points.len()).filter_map(|n| {
        let (a, b) = (points[n], points[(n + 1) % points.len()]);
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let cross = dx * ey - dy * ex;
        if cross == 0.0 {
            return None;
        }
        let along = ((a[0] - m[0]) * ey - (a[1] - m[1]) * ex) / cross;
        let on_edge = ((a[0] - m[0]) * dy - (a[1] - m[1]) * dx) / cross;
        (along > 0.0 && (-0.001..=1.001).contains(&on_edge)).then_some(along)
    }).fold(0.0, f32::max) + gap / dx.hypot(dy).max(1.0);
    (out < 1.0).then(|| [m[0] + dx * out, m[1] + dy * out])
}

/// The ends of a line as drawn: an end tied to a thing (its shape and box) stands at that
/// thing's edge.
pub fn ends(from: [f32; 2], to: [f32; 2], a: Option<(&str, Rect)>, b: Option<(&str, Rect)>) -> ([f32; 2], [f32; 2]) {
    let (far_a, far_b) = (a.map_or(from, |a| middle(a.1)), b.map_or(to, |b| middle(b.1)));
    (a.and_then(|(shape, r)| leave(shape, r, far_b)).unwrap_or(far_a), b.and_then(|(shape, r)| leave(shape, r, far_a)).unwrap_or(far_b))
}

/// The two strokes of an arrow's head at `to`.
pub fn head(from: [f32; 2], to: [f32; 2], width: f32) -> [[f32; 2]; 3] {
    let back = (from[1] - to[1]).atan2(from[0] - to[0]);
    let long = 10.0 + width * 2.5;
    let side = |turn: f32| [to[0] + long * (back + turn).cos(), to[1] + long * (back + turn).sin()];
    [side(0.5), to, side(-0.5)]
}

/// The shape (width / height) a picture is shown in, from its header. A photo turned by its
/// camera's note counts as it is shown.
fn shape_of(bytes: &[u8]) -> Option<f32> {
    use image::ImageDecoder;
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    let turned = decoder.orientation().is_ok_and(|o| o.to_exif() >= 5);
    (w > 0 && h > 0).then(|| (if turned { h as f32 / w as f32 } else { w as f32 / h as f32 }).clamp(0.1, 10.0))
}

/// Whether a thing of this kind holds a text that is typed in place.
pub fn holds_text(kind: &str) -> bool {
    matches!(kind, "note" | "text" | "shape" | "container")
}

/// Whether a thing is a piece of land of a world map.
pub fn is_land(kind: &str) -> bool {
    matches!(kind, "forest" | "waterfall" | "lake" | "hills" | "mountains")
}

/// Whether a thing is an area that lies under the others.
pub fn is_area(kind: &str) -> bool {
    kind == "container" || is_land(kind)
}

/// Whether a thing is a mark of a world map: a picture with a name under it, of one size.
pub fn is_mark(kind: &str) -> bool {
    matches!(kind, "save" | "resource" | "npc")
}

/// How wide a mark is, so that its name has room.
pub const MARK_WIDTH: f32 = 110.0;

/// How wide a way is for each of [`WIDTHS`].
pub fn way_width(way: &str, width: Width) -> f32 {
    let widths = match way {
        "road" => [30.0, 44.0, 66.0],
        "bridge" => [26.0, 38.0, 58.0],
        "sidewalk" => [12.0, 18.0, 26.0],
        "river" => [40.0, 66.0, 110.0],
        "stream" => [8.0, 14.0, 22.0],
        "cliff" => [14.0, 22.0, 36.0],
        _ => [8.0, 12.0, 18.0],
    };
    widths[width.0.min(2)]
}

/// How far from its point the corner of a way of this width begins to turn.
pub fn reach(width: f32) -> f32 {
    (width * 0.9).max(16.0)
}

/// A line drawn by hand with its corners cut twice, so that it bends.
pub fn smooth(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut line = points.to_vec();
    for _ in 0..2 {
        if line.len() < 3 {
            break;
        }
        let mut next = vec![line[0]];
        for pair in line.windows(2) {
            let part = |f: f32| [pair[0][0] + (pair[1][0] - pair[0][0]) * f, pair[0][1] + (pair[1][1] - pair[0][1]) * f];
            next.extend([part(0.25), part(0.75)]);
        }
        next.push(line[line.len() - 1]);
        line = next;
    }
    line
}

/// A line from point to point as it is kept: a corner begins `reach` before its point and ends as
/// far behind it, so that [`smooth`] rounds only the corner and leaves the rest straight.
pub fn cornered(points: &[[f32; 2]], reach: f32) -> Vec<[f32; 2]> {
    let mut out = Vec::with_capacity(points.len() * 3);
    for (n, p) in points.iter().enumerate() {
        let toward = |to: &[f32; 2]| {
            let long = (to[0] - p[0]).hypot(to[1] - p[1]).max(0.01);
            let f = (reach / long).min(0.5);
            [p[0] + (to[0] - p[0]) * f, p[1] + (to[1] - p[1]) * f]
        };
        match (n.checked_sub(1).and_then(|k| points.get(k)), points.get(n + 1)) {
            (Some(before), Some(after)) => out.extend([toward(before), *p, toward(after)]),
            _ => out.push(*p),
        }
    }
    out.dedup();
    out
}

/// The line that runs `off` beside another: to the right of its direction, or to the left when
/// `off` is below zero.
pub fn beside(points: &[[f32; 2]], off: f32) -> Vec<[f32; 2]> {
    let mut line = points.to_vec();
    line.dedup();
    let way = |k: usize| line.get(k).zip(line.get(k + 1)).map(|(a, b)| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = dx.hypot(dy);
        [-dy / long, dx / long]
    });
    (0..line.len()).filter_map(|n| {
        let (a, b) = match (n.checked_sub(1).and_then(way), way(n)) {
            (Some(a), Some(b)) => (a, b),
            (a, b) => { let one = a.or(b)?; (one, one) }
        };
        let (x, y) = (a[0] + b[0], a[1] + b[1]);
        // At a corner the line stands farther off, at most twice as far.
        let f = off * 2.0 / (x * x + y * y).max(1.0);
        Some([line[n][0] + x * f, line[n][1] + y * f])
    }).collect()
}

/// The point nearest to `p` that lies straight from `from`: level, upright or aslant.
fn straight(from: [f32; 2], p: [f32; 2]) -> [f32; 2] {
    let (dx, dy) = (p[0] - from[0], p[1] - from[1]);
    let turn = (dy.atan2(dx) / std::f32::consts::FRAC_PI_4).round() * std::f32::consts::FRAC_PI_4;
    let long = dx * turn.cos() + dy * turn.sin();
    [from[0] + turn.cos() * long, from[1] + turn.sin() * long]
}

/// Places along a line, `step` points from one to the next, each with the direction of the line
/// there. The first stands half a step from its start.
pub fn along(points: &[[f32; 2]], step: f32) -> Vec<([f32; 2], [f32; 2])> {
    let (mut out, mut left) = (Vec::new(), step / 2.0);
    for pair in points.windows(2) {
        let (dx, dy) = (pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]);
        let long = dx.hypot(dy);
        if long == 0.0 {
            continue;
        }
        let way = [dx / long, dy / long];
        while left <= long {
            out.push(([pair[0][0] + way[0] * left, pair[0][1] + way[1] * left], way));
            left += step;
        }
        left -= long;
    }
    out
}

/// The box a shape is drawn into between two points.
pub fn spanned(a: [f32; 2], b: [f32; 2]) -> Rect {
    [a[0].min(b[0]), a[1].min(b[1]), (a[0] - b[0]).abs(), (a[1] - b[1]).abs()]
}

impl State {
    pub(crate) fn board_snap(&self) -> Snap {
        Snap { items: self.board_items.clone(), lines: self.desk.lines.clone(), edges: self.board_edges.clone(), relief: self.desk.relief.clone() }
    }

    /// Notes what the board holds after it was read: a change since the last reading is one
    /// step of Undo. Typing a text and one sweep of the eraser are a step each, when they end.
    pub(crate) fn board_remember(&mut self) {
        let now = self.board_snap();
        let outside = std::mem::take(&mut self.desk.history.outside);
        let history = &mut self.desk.history;
        if history.board != self.board {
            self.desk.run = None;
        }
        if history.board != self.board || (outside && history.now != now) {
            *history = History { board: self.board.clone(), now, ..Default::default() };
        } else if self.desk.text.is_none() && !matches!(self.desk.hand, Some(Hand::Erase | Hand::Shape { .. })) && history.now != now {
            history.back.push(std::mem::replace(&mut history.now, now));
            if history.back.len() > STEPS {
                history.back.remove(0);
            }
            history.forward.clear();
        }
    }

    pub fn board_can_undo(&self) -> bool {
        self.desk.run.is_some() || !self.desk.history.back.is_empty()
    }

    pub fn board_can_redo(&self) -> bool {
        !self.desk.history.forward.is_empty()
    }

    /// Takes the last change of the open board back, or (`forward`) makes it again.
    pub fn board_undo(&mut self, forward: bool) {
        if self.desk.hand.is_some() {
            return;
        }
        if self.desk.run.is_some() {
            if !forward {
                self.board_run_back();
            }
            return;
        }
        self.board_text_done();
        let (Some(board), history) = (self.board.clone(), &mut self.desk.history) else { return };
        let (from, onto) = if forward { (&mut history.forward, &mut history.back) } else { (&mut history.back, &mut history.forward) };
        let Some(snap) = from.pop() else { return };
        onto.push(std::mem::replace(&mut history.now, snap.clone()));
        if self.db(|store| store.restore_board(&board, &snap.items, &snap.lines, &snap.edges, snap.relief.as_deref())).is_none() {
            // Not written: the board is as it was, and what it holds is the truth.
            self.desk.history = History::default();
        }
        self.refresh_boards();
    }

    /// Puts a new thing on the open board as one step, and picks it.
    pub(crate) fn board_put(&mut self, kind: &str, target: &str, place: Rect, look: i64, align: i64) -> Option<i64> {
        let (board, color) = (self.board.clone()?, self.desk.color);
        let [x, y, w, h] = place.map(f64::from);
        let id = self.db(|store| {
            let id = store.add_board_item(&board, kind, target, "", x, y)?;
            store.save_board_items(&[BoardItem { id, kind: kind.to_string(), target: target.to_string(), body: String::new(), x, y, w, h, color, text_size: 1, align, look, ..Default::default() }])?;
            Ok(id)
        })?;
        if matches!(kind, "text" | "note") || is_mark(kind) {
            self.desk.text = Some((id, TextEdit::new("")));
        }
        self.refresh_boards();
        self.board_pick_only(Some(id));
        Some(id)
    }

    /// The picked things that are not locked: what is done to the picked ones is done to these.
    pub fn board_free(&self) -> Vec<i64> {
        self.board_picks().into_iter().filter(|id| self.board_item(*id).is_some_and(|i| !i.locked)).collect()
    }

    /// Locks the picked things, or unlocks them when all of them are locked. A locked thing is
    /// not moved, resized, changed or taken off, and a rectangle of the hand passes over it.
    pub fn board_lock(&mut self) {
        self.board_text_done();
        let ids = self.board_picks();
        let lock = !self.board_free().is_empty();
        for item in self.board_items.iter_mut().filter(|i| ids.contains(&i.id)) {
            item.locked = lock;
        }
        self.board_store(&ids);
    }

    /// The things of the board from the lowest to the topmost: by level, and on one level the
    /// containers under the rest.
    pub fn board_order(&self) -> Vec<&BoardItem> {
        let mut items: Vec<&BoardItem> = self.board_items.iter().collect();
        items.sort_by_key(|i| (i.level, !is_area(&i.kind), i.id));
        items
    }

    /// Brings the picked things over all others, or puts them under all others. A container is
    /// an area: it does not come over what lies on it.
    pub fn board_raise(&mut self, front: bool) {
        let ids = self.board_free();
        let others = || self.board_items.iter().filter(|i| !ids.contains(&i.id)).map(|i| i.level);
        let level = if front { others().max().unwrap_or(0).max(0) + 1 } else { others().min().unwrap_or(0).min(0) - 1 };
        for item in self.board_items.iter_mut().filter(|i| ids.contains(&i.id)) {
            item.level = if is_area(&item.kind) { level.min(0) } else { level };
        }
        self.board_store(&ids);
    }

    /// The picked places of a world map, which take a mark and a colour.
    pub fn board_marked(&self) -> Vec<&BoardItem> {
        self.board_free().into_iter().filter_map(|id| self.board_item(id)).filter(|i| i.kind == "block").collect()
    }

    /// Says what the picked places are ([`MARKS`]; 0 for nothing in particular).
    pub fn board_mark(&mut self, mark: i64) {
        let ids: Vec<i64> = self.board_marked().iter().map(|i| i.id).collect();
        for item in self.board_items.iter_mut().filter(|i| ids.contains(&i.id)) {
            item.mark = mark;
        }
        self.board_store(&ids);
    }

    /// The places of the map no way leads to from a place marked Start, by their ids. Locked and
    /// secret paths count as ways. Empty while no place is marked so.
    pub fn board_lost(&self) -> Vec<i64> {
        let places = || self.board_items.iter().filter(|i| i.kind == "block");
        let mut reached: BTreeSet<i64> = places().filter(|i| i.mark == START).map(|i| i.id).collect();
        if reached.is_empty() {
            return Vec::new();
        }
        loop {
            let next: Vec<i64> = self.board_edges.iter().flat_map(|e| [(e.a, e.b, e.way != 2), (e.b, e.a, e.way != 1)])
                .filter(|(from, to, open)| *open && reached.contains(from) && !reached.contains(to)).map(|(_, to, _)| to).collect();
            if next.is_empty() {
                break;
            }
            reached.extend(next);
        }
        places().filter(|i| !reached.contains(&i.id)).map(|i| i.id).collect()
    }

    /// Picks the path between two things of the map, so that it can be named and changed.
    pub fn board_pick_path(&mut self, ends: (i64, i64)) {
        let again = self.desk.path.as_ref().is_some_and(|(open, _)| *open == ends);
        self.board_pick_only(None);
        if !again && let Some(edge) = self.board_edges.iter().find(|e| (e.a, e.b) == ends) {
            self.desk.path = Some((ends, TextEdit::new(&edge.name)));
        }
    }

    /// The picked path.
    pub fn board_picked_path(&self) -> Option<&BoardEdge> {
        let (ends, _) = self.desk.path.as_ref()?;
        self.board_edges.iter().find(|e| (e.a, e.b) == *ends)
    }

    /// Changes the picked path. A name typed so far is kept with it.
    pub fn board_set_path(&mut self, change: impl Fn(&mut BoardEdge)) {
        let Some(mut edge) = self.board_picked_path().cloned() else { return };
        let was = edge.clone();
        if let Some((_, name)) = &self.desk.path {
            edge.name = name.text.trim().chars().take(crate::store::MAX_PATH_NAME).collect();
        }
        change(&mut edge);
        if edge != was {
            self.db(|store| store.save_board_edge(&edge));
            self.refresh_boards();
        }
    }

    /// Takes the picked path off the map.
    pub fn board_cut_path(&mut self) {
        if let Some(((a, b), _)) = self.desk.path.take() {
            self.db(|store| store.toggle_board_edge(a, b));
            self.refresh_boards();
        }
    }

    /// The two ends of a path as drawn: at the edges of its things.
    pub fn board_way(&self, edge: &BoardEdge) -> Option<([f32; 2], [f32; 2])> {
        let rect = |id: i64| self.board_item(id).map(|i| (i.target.as_str(), self.board_rect(i)));
        let (a, b) = (rect(edge.a)?, rect(edge.b)?);
        Some(ends(middle(a.1), middle(b.1), Some(a), Some(b)))
    }

    /// The picked things that hold a text.
    pub fn board_texts(&self) -> Vec<&BoardItem> {
        self.board_free().into_iter().filter_map(|id| self.board_item(id)).filter(|i| holds_text(&i.kind)).collect()
    }

    /// Changes how the picked texts look.
    pub fn board_set_text(&mut self, change: impl Fn(&mut BoardItem)) {
        let ids: Vec<i64> = self.board_texts().iter().map(|i| i.id).collect();
        for item in self.board_items.iter_mut().filter(|i| ids.contains(&i.id)) {
            change(item);
        }
        self.board_store(&ids);
    }

    /// The picked things of the board, the one picked last at the end.
    pub fn board_picks(&self) -> Vec<i64> {
        self.desk.also.iter().copied().filter(|id| Some(*id) != self.board_pick).chain(self.board_pick).collect()
    }

    /// Picks one thing and lets the others go. A text being typed is finished.
    pub fn board_pick_only(&mut self, id: Option<i64>) {
        self.board_path_done();
        (self.board_pick, self.desk.also) = (id, BTreeSet::new());
        if self.desk.text.as_ref().is_some_and(|(open, _)| Some(*open) != id) {
            self.board_text_done();
        }
    }

    /// A press on a thing. With `more` (Shift or Cmd) it joins or leaves the picked ones.
    pub fn board_press(&mut self, id: i64, more: bool) {
        if !more || self.board_link.is_some() {
            return self.board_pick(id);
        }
        self.board_path_done();
        if self.desk.also.remove(&id) {
            return;
        }
        if self.board_pick == Some(id) {
            self.board_pick = self.desk.also.pop_last();
        } else if let Some(last) = self.board_pick.replace(id) {
            self.desk.also.insert(last);
        }
    }

    pub fn board_item(&self, id: i64) -> Option<&BoardItem> {
        self.board_items.iter().find(|i| i.id == id)
    }

    /// The shape (width / height) of a picture, read once from the start of its file.
    pub(crate) fn board_ratio(&self, target: &str) -> Option<f32> {
        if let Some(known) = self.desk.ratios.borrow().get(target) {
            return *known;
        }
        let ratio = self.root.as_ref().and_then(|root| root.read_bytes(Path::new(target), MAX_IMAGE_BYTES).ok()).and_then(|bytes| shape_of(&bytes));
        self.desk.ratios.borrow_mut().insert(target.to_string(), ratio);
        ratio
    }

    /// The place and size of a thing on the canvas. A picture without a size of its own has the
    /// usual width and its own shape; a text is at least as high as what it says.
    pub fn board_rect(&self, item: &BoardItem) -> Rect {
        let w = if item.w > 0.0 { item.w as f32 } else { BOARD_ITEM.0 };
        let h = if item.kind != "image" {
            (item.h as f32).max(self.desk.heights.get(&item.id).copied().unwrap_or(SMALLEST))
        } else if item.h > 0.0 {
            item.h as f32
        } else {
            (w / self.board_ratio(&item.target).unwrap_or(4.0 / 3.0)).round()
        };
        [item.x as f32, item.y as f32, w, h]
    }

    /// The picture `rel` for the canvas, shown `side` points wide or high. While a larger one is
    /// being decoded, the one there is stands in.
    pub fn board_image(&self, rel: &Path, side: f32, scale: f32) -> Option<Image> {
        let size = [264, 660, 1320].into_iter().find(|s| *s as f32 >= side).unwrap_or(1320);
        let key = (rel.to_path_buf(), size);
        if !self.desk.pictures.borrow().contains_key(&key) {
            let image = self.root.as_ref().and_then(|root| root.read_bytes(rel, MAX_IMAGE_BYTES).ok())
                .map(|bytes| self.images.load_scaled(bytes, size as f32, scale));
            self.desk.pictures.borrow_mut().insert(key.clone(), image);
        }
        let pictures = self.desk.pictures.borrow();
        let wanted = pictures.get(&key).cloned().flatten()?;
        if wanted.intrinsic_size().is_none()
            && let Some(other) = pictures.iter().filter(|((path, _), _)| path == rel).find_map(|(_, i)| i.as_ref().filter(|i| i.intrinsic_size().is_some()))
        {
            return Some(other.clone());
        }
        Some(wanted)
    }

    /// The topmost thing under a point of the canvas.
    fn board_at(&self, p: [f32; 2]) -> Option<i64> {
        let under = |i: &&BoardItem| {
            let [x, y, w, h] = self.board_rect(i);
            (x..=x + w).contains(&p[0]) && (y..=y + h).contains(&p[1])
        };
        self.board_order().into_iter().rev().find(under).map(|i| i.id)
    }

    /// What the things `but` dock to. A container is an area, so only containers dock to it.
    fn board_others(&self, but: &[i64]) -> Vec<Rect> {
        let areas = but.iter().any(|id| self.board_item(*id).is_some_and(|i| is_area(&i.kind)));
        self.board_items.iter().filter(|i| !but.contains(&i.id) && (areas || !is_area(&i.kind))).map(|i| self.board_rect(i)).collect()
    }

    /// The picked things with what lies in the picked containers (by its middle; a container in
    /// a container when it lies there whole): these move together.
    pub(crate) fn board_moving(&self) -> Vec<i64> {
        let mut ids = self.board_free();
        let areas: Vec<(i64, Rect)> = ids.iter().filter_map(|id| self.board_item(*id)).filter(|i| i.kind == "container").map(|i| (i.id, self.board_rect(i))).collect();
        for item in &self.board_items {
            let r = self.board_rect(item);
            let holds = |p: [f32; 2], a: Rect| (a[0]..=a[0] + a[2]).contains(&p[0]) && (a[1]..=a[1] + a[3]).contains(&p[1]);
            let inside = areas.iter().any(|(_, a)| if is_area(&item.kind) { holds([r[0], r[1]], *a) && holds([r[0] + r[2], r[1] + r[3]], *a) } else { holds(middle(r), *a) });
            if inside && !item.locked && !ids.contains(&item.id) {
                ids.push(item.id);
            }
        }
        ids
    }

    /// Puts a container on the board: around the picked things, or an empty one on a free place.
    pub fn board_add_container(&mut self) {
        if self.board.is_none() {
            return;
        }
        self.set_board_tool(Tool::Move);
        let boxes: Vec<Rect> = self.board_picks().into_iter().filter_map(|id| self.board_item(id)).map(|i| self.board_rect(i)).collect();
        let place = if boxes.is_empty() {
            let (x, y) = self.board_free_place();
            [x as f32, y as f32, 396.0, 286.0]
        } else {
            // A margin on each side, and room for a subtitle above.
            let x = (boxes.iter().map(|b| b[0]).fold(f32::MAX, f32::min) - 22.0).max(0.0);
            let y = (boxes.iter().map(|b| b[1]).fold(f32::MAX, f32::min) - 44.0).max(0.0);
            let right = (boxes.iter().map(|b| b[0] + b[2]).fold(0.0, f32::max) + 22.0).min(BOARD_SIZE.0);
            let foot = (boxes.iter().map(|b| b[1] + b[3]).fold(0.0, f32::max) + 22.0).min(BOARD_SIZE.1);
            [x, y, right - x, foot - y]
        };
        self.board_put("container", "", place, 0, 0);
    }

    /// Starts typing a new name of the open board.
    pub fn board_rename(&mut self) {
        self.desk.title = self.board.as_ref().and_then(|id| self.boards.iter().find(|b| &b.id == id)).map(|b| {
            let mut edit = TextEdit::new(&b.title);
            edit.set_selection(0, b.title.len());
            edit
        });
    }

    /// Gives the open board the typed name. An empty one changes nothing.
    pub fn board_rename_done(&mut self) {
        let (Some(edit), Some(id)) = (self.desk.title.take(), self.board.clone()) else { return };
        let title = edit.text.trim().to_string();
        if !title.is_empty() && self.db(|store| store.rename_board(&id, &title)).is_some() {
            self.refresh_boards();
        }
    }

    fn board_place(&mut self, id: i64, at: [f32; 2]) {
        if let Some(item) = self.board_items.iter_mut().find(|i| i.id == id) {
            (item.x, item.y) = (at[0] as f64, at[1] as f64);
        }
    }

    /// Writes the named things as they stand on the canvas now.
    pub(crate) fn board_store(&mut self, ids: &[i64]) {
        let items: Vec<BoardItem> = self.board_items.iter().filter(|i| ids.contains(&i.id)).cloned().collect();
        self.db(|store| store.save_board_items(&items));
        self.refresh_boards();
    }

    /// A drag on the thing `id` went `dx`, `dy` points: it moves, with the other picked things
    /// when it is one of them. Nothing is written before [`State::board_drop`].
    pub fn board_drag(&mut self, id: i64, dx: f32, dy: f32, more: bool) {
        if self.desk.hand.is_none() {
            if dx.hypot(dy) <= SLOP {
                return;
            }
            self.desk.dragged = true;
            if !self.board_picks().contains(&id) {
                if more { self.board_press(id, true) } else { self.board_pick_only(Some(id)) }
            }
            let from = self.board_moving().into_iter().filter_map(|id| self.board_item(id)).map(|i| (i.id, i.x as f32, i.y as f32)).collect();
            self.desk.hand = Some(Hand::Move(from));
        }
        let Some(Hand::Move(from)) = self.desk.hand.clone() else { return };
        let ids: Vec<i64> = from.iter().map(|f| f.0).collect();
        // The picked things move as one box.
        let boxes: Vec<Rect> = from.iter().filter_map(|(id, x, y)| self.board_item(*id).map(|i| { let r = self.board_rect(i); [*x, *y, r[2], r[3]] })).collect();
        let low = |axis: usize| boxes.iter().map(|b| b[axis]).fold(f32::MAX, f32::min);
        let high = |axis: usize| boxes.iter().map(|b| b[axis] + b[axis + 2]).fold(0.0, f32::max);
        if boxes.is_empty() {
            return;
        }
        let (x, y) = (low(0), low(1));
        let ([to_x, to_y], guides) = dock([x + dx, y + dy, high(0) - x, high(1) - y], &self.board_others(&ids));
        self.desk.guides = guides;
        for (id, at_x, at_y) in from {
            self.board_place(id, [at_x + to_x - x, at_y + to_y - y]);
        }
    }

    /// A side or a corner of the thing `id` was dragged `dx`, `dy` points from where it was:
    /// `side` is -1 for the left or upper one, 1 for the right or lower one, 0 when the thing
    /// keeps its width or its height. What is across from it stays.
    pub fn board_stretch(&mut self, id: i64, side: (i8, i8), dx: f32, dy: f32) {
        let Some(item) = self.board_item(id).filter(|i| !i.locked) else { return };
        let picture = item.kind == "image";
        let from = match self.desk.hand {
            Some(Hand::Size(_, from)) => from,
            _ => self.board_rect(item),
        };
        self.desk.hand = Some(Hand::Size(id, from));
        // A left or an upper corner is a right or a lower one in the mirror.
        let (right, low) = (side.0 >= 0, side.1 >= 0);
        let mirror = |r: Rect| [if right { r[0] } else { BOARD_SIZE.0 - r[0] - r[2] }, if low { r[1] } else { BOARD_SIZE.1 - r[1] - r[3] }, r[2], r[3]];
        let (dx, dy) = (if right { dx } else { -dx }, if low { dy } else { -dy });
        let [x, y, w, h] = mirror(from);
        // A picture follows the hand along the side it went further on.
        let ratio = picture.then_some(w / h);
        let to = match ratio {
            Some(ratio) => w + if dx.abs() >= (dy * ratio).abs() { dx } else { dy * ratio },
            None => w + dx,
        };
        let others: Vec<Rect> = self.board_others(&[id]).into_iter().map(mirror).collect();
        let [to_w, to_h] = resize([x, y, to, ratio.map_or(h + dy, |ratio| to / ratio)], ratio, &others);
        let (w, h) = (if side.0 == 0 { w } else { to_w }, if side.1 == 0 { h } else { to_h });
        let [x, y, w, h] = mirror([x, y, w, h]);
        if let Some(item) = self.board_items.iter_mut().find(|i| i.id == id) {
            (item.x, item.y, item.w, item.h) = (x as f64, y as f64, w as f64, h as f64);
        }
    }

    /// A drag begins at the point `p` of the canvas.
    pub fn board_grip(&mut self, grip: Grip, p: [f32; 2]) {
        let (from, z) = (self.desk.seen.get().0, self.desk.zoom.0);
        self.desk.dragged = false;
        self.desk.held = Some(Held { grip, at: [p[0] * z + MARGIN.0 - from[0], p[1] * z + MARGIN.1 - from[1]], from, by: [0.0, 0.0] });
    }

    /// The pointer went `by` points from where the drag began.
    pub fn board_held_move(&mut self, by: [f32; 2], tx: &mut Tx) {
        if let Some(held) = &mut self.desk.held {
            held.by = by;
        }
        self.board_held(tx);
    }

    /// Brings the held thing to the pointer. At the edge of the window the board moves on under
    /// it, as long as it is held there.
    pub fn board_held(&mut self, tx: &mut Tx) {
        self.desk.pulling = false;
        let Some(held) = self.desk.held else { return };
        let ((offset, window), z) = (self.desk.seen.get(), self.desk.zoom.0);
        let [dx, dy] = [0, 1].map(|k| (held.by[k] + offset[k] - held.from[k]) / z);
        match held.grip {
            Grip::Thing(id, more) => self.board_drag(id, dx, dy, more),
            Grip::Side(id, side) => self.board_stretch(id, side, dx, dy),
        }
        if self.desk.hand.is_none() || window[0] < 1.0 {
            return;
        }
        let all = [BOARD_SIZE.0 * z + 2.0 * MARGIN.0, BOARD_SIZE.1 * z + MARGIN.1 + MARGIN.2];
        let to = [0, 1].map(|k| {
            let at = held.at[k] + held.by[k];
            let step = if at > window[k] - PULL.0 && held.by[k] > 0.0 { PULL.1 } else if at < PULL.0 && held.by[k] < 0.0 { -PULL.1 } else { 0.0 };
            (offset[k] + step).clamp(0.0, (all[k] - window[k]).max(0.0))
        });
        if to != offset {
            self.desk.pulling = true;
            self.desk.seen.set((to, window));
            tx.scroll_to_instant("board-scroll", to[0], to[1]);
            tx.wake_after(std::time::Duration::from_millis(16));
        }
    }

    /// Draws the canvas at `zoom`; the point of it under `at` (points of its window, the middle
    /// when none is given) stays where it is.
    pub fn board_zoom(&mut self, zoom: f32, at: Option<[f32; 2]>, tx: &mut Tx) {
        let (zoom, was) = (zoom.clamp(ZOOMS[0], ZOOMS[ZOOMS.len() - 1]), self.desk.zoom.0);
        let (offset, window) = self.desk.seen.get();
        let at = at.unwrap_or([window[0] / 2.0, window[1] / 2.0]);
        let margin = [MARGIN.0, MARGIN.1];
        self.desk.zoom = Zoom(zoom);
        let to = [0, 1].map(|k| ((offset[k] + at[k] - margin[k]) / was * zoom + margin[k] - at[k]).max(0.0));
        self.desk.seen.set((to, window));
        tx.scroll_to_instant("board-scroll", to[0], to[1]);
    }

    /// The next larger or smaller scale.
    pub fn board_zoom_step(&mut self, larger: bool, tx: &mut Tx) {
        let now = self.desk.zoom.0;
        let next = if larger { ZOOMS.into_iter().find(|z| *z > now + 0.01) } else { ZOOMS.into_iter().rev().find(|z| *z < now - 0.01) };
        if let Some(next) = next {
            self.board_zoom(next, None, tx);
        }
    }

    /// Shows everything that is on the board, at most at its own size.
    pub fn board_fit(&mut self, tx: &mut Tx) {
        let mut boxes: Vec<Rect> = self.board_items.iter().map(|i| self.board_rect(i)).collect();
        boxes.extend(self.desk.lines.iter().flat_map(|l| self.board_route(l)).map(|p| [p[0], p[1], 0.0, 0.0]));
        if self.desk.relief.is_some() {
            boxes.push([0.0, 0.0, BOARD_SIZE.0, BOARD_SIZE.1]);
        }
        let (_, window) = self.desk.seen.get();
        if boxes.is_empty() || window[0] < 1.0 {
            self.desk.zoom = Zoom(1.0);
            return tx.scroll_to_instant("board-scroll", 0.0, 0.0);
        }
        let low = [0, 1].map(|k| boxes.iter().map(|b| b[k]).fold(f32::MAX, f32::min));
        let high = [0, 1].map(|k| boxes.iter().map(|b| b[k] + b[k + 2]).fold(0.0, f32::max));
        let room = [window[0] - 2.0 * MARGIN.0, window[1] - MARGIN.1 - MARGIN.2];
        let zoom = (room[0] / (high[0] - low[0]).max(1.0)).min(room[1] / (high[1] - low[1]).max(1.0)).clamp(ZOOMS[0], 1.0);
        self.desk.zoom = Zoom(zoom);
        let to = [0, 1].map(|k| (low[k] * zoom - (room[k] - (high[k] - low[k]) * zoom).max(0.0) / 2.0).max(0.0));
        self.desk.seen.set((to, window));
        tx.scroll_to_instant("board-scroll", to[0], to[1]);
    }

    /// Scrolls the canvas so that a thing stands in its middle.
    pub fn board_show(&mut self, id: i64, tx: &mut Tx) {
        let Some(at) = self.board_item(id).map(|i| middle(self.board_rect(i))) else { return };
        self.desk.zoom = Zoom(self.desk.zoom.0.max(0.67));
        let (z, (_, window)) = (self.desk.zoom.0, self.desk.seen.get());
        let to = [(at[0] * z + MARGIN.0 - window[0] / 2.0).max(0.0), (at[1] * z + MARGIN.1 - window[1] / 2.0).max(0.0)];
        self.desk.seen.set((to, window));
        tx.scroll_to_instant("board-scroll", to[0], to[1]);
    }

    /// The hand let go: what it moved or resized is written, what it drew is kept. Cancelled,
    /// everything is as it was.
    pub fn board_drop(&mut self, cancelled: bool) {
        self.desk.guides = (None, None);
        (self.desk.held, self.desk.pulling) = (None, false);
        self.board_run_up(cancelled);
        let Some(hand) = self.desk.hand.take() else { return };
        if cancelled {
            return self.refresh_boards();
        }
        match hand {
            // Read again, now that the sweep is over: it is one step.
            Hand::Erase => self.refresh_boards(),
            Hand::Move(from) => self.board_store(&from.iter().map(|f| f.0).collect::<Vec<_>>()),
            Hand::Size(id, ..) => self.board_store(&[id]),
            Hand::Draw(points) => self.board_keep(points),
            Hand::Shape { .. } => self.relief_up(),
            Hand::Pick(..) => {}
        }
    }

    /// Makes the picked things a step larger or smaller; pictures keep their shape.
    pub fn board_grow(&mut self, step: f32) {
        let ids = self.board_free();
        for id in &ids {
            let Some(item) = self.board_item(*id).filter(|i| !is_mark(&i.kind)) else { continue };
            let (r, picture) = (self.board_rect(item), matches!(item.kind.as_str(), "image" | "shape") || is_area(&item.kind));
            let w = r[2] + step * BOARD_GRID * 2.0;
            let [w, h] = resize([r[0], r[1], w, if picture { w * r[3] / r[2] } else { r[3] }], picture.then_some(r[2] / r[3]), &[]);
            if let Some(item) = self.board_items.iter_mut().find(|i| i.id == *id) {
                (item.w, item.h) = (w as f64, if picture { h as f64 } else { item.h });
            }
        }
        self.board_store(&ids);
    }

    /// Docks the picked things edge to edge, in a row (from the left one) or a column (from the
    /// top one). Pictures take the height (in a row) or width of the first picture.
    pub fn board_line_up(&mut self, in_row: bool) {
        let (along, across) = if in_row { (0, 1) } else { (1, 0) };
        let mut things: Vec<(i64, Rect, bool)> = self.board_free().into_iter().filter_map(|id| self.board_item(id)).filter(|i| !is_area(&i.kind))
            .map(|i| (i.id, self.board_rect(i), i.kind == "image")).collect();
        things.sort_by(|a, b| a.1[along].total_cmp(&b.1[along]));
        if things.len() < 2 {
            return;
        }
        let side = things.iter().find(|t| t.2).map(|t| t.1[across + 2]);
        for (_, r, picture) in &mut things {
            if let (true, Some(side)) = (*picture, side) {
                (r[along + 2], r[across + 2]) = (r[along + 2] * side / r[across + 2], side);
            }
        }
        let max = [BOARD_SIZE.0, BOARD_SIZE.1];
        let long: f32 = things.iter().map(|t| t.1[along + 2]).sum();
        let wide = things.iter().map(|t| t.1[across + 2]).fold(0.0, f32::max);
        if long > max[along] {
            return self.error("The picked things do not fit on the board side by side. Make them smaller first.");
        }
        let mut at = things[0].1[along].min(max[along] - long);
        let level = things[0].1[across].min(max[across] - wide).max(0.0);
        let ids: Vec<i64> = things.iter().map(|t| t.0).collect();
        for (id, mut r, picture) in things {
            (r[along], r[across]) = (at, level);
            at += r[along + 2];
            if let Some(item) = self.board_items.iter_mut().find(|i| i.id == id) {
                (item.x, item.y) = (r[0] as f64, r[1] as f64);
                if picture {
                    (item.w, item.h) = (r[2] as f64, r[3] as f64);
                }
            }
        }
        self.board_store(&ids);
    }

    /// The canvas hears the hand: with the tool Move a rectangle picks things (with `more`
    /// besides the picked ones), with the others it draws or erases.
    pub fn board_hand_down(&mut self, p: [f32; 2], more: bool) {
        if self.board_by_points() {
            self.board_pick_only(None);
            return self.board_run_down(p, more);
        }
        if self.desk.tool.relief() {
            self.board_pick_only(None);
            return self.relief_down(p);
        }
        self.desk.hand = Some(match self.desk.tool {
            Tool::Move => {
                let before = if more { self.board_picks().into_iter().collect() } else { BTreeSet::new() };
                if !more {
                    self.board_pick_only(None);
                }
                Hand::Pick(p, p, before)
            }
            Tool::Eraser => {
                self.board_erase(p);
                Hand::Erase
            }
            _ => Hand::Draw(vec![p]),
        });
        // What was picked is not touched by a drawing.
        if self.desk.tool != Tool::Move {
            self.board_pick_only(None);
        }
    }

    pub fn board_hand_move(&mut self, p: [f32; 2]) {
        if self.desk.run.is_some() {
            return self.board_run_aim(p, false);
        }
        let p = [p[0].clamp(0.0, BOARD_SIZE.0), p[1].clamp(0.0, BOARD_SIZE.1)];
        let brush = self.desk.tool.by_hand();
        match self.desk.hand.as_mut() {
            Some(Hand::Pick(from, to, before)) => {
                *to = p;
                let (from, mut picked) = (*from, before.clone());
                let (x0, x1, y0, y1) = (from[0].min(p[0]), from[0].max(p[0]), from[1].min(p[1]), from[1].max(p[1]));
                picked.extend(self.board_items.iter().filter(|i| !i.locked).filter(|i| {
                    let [x, y, w, h] = self.board_rect(i);
                    if is_area(&i.kind) {
                        // An area is picked whole, so that the things on it can be picked apart.
                        return x >= x0 && x + w <= x1 && y >= y0 && y + h <= y1;
                    }
                    x < x1 && x + w > x0 && y < y1 && y + h > y0
                }).map(|i| i.id));
                self.board_pick = picked.pop_last();
                self.desk.also = picked;
            }
            Some(Hand::Draw(points)) if brush => {
                let last = points[points.len() - 1];
                if (p[0] - last[0]).hypot(p[1] - last[1]) >= 2.0 && points.len() < MAX_LINE_POINTS {
                    points.push(p);
                }
            }
            Some(Hand::Draw(points)) => {
                points.truncate(1);
                points.push(p);
            }
            Some(Hand::Erase) => self.board_erase(p),
            Some(Hand::Shape { .. }) => self.relief_move(p),
            _ => {}
        }
    }

    /// Whether a press lays the next point of a way instead of drawing it by hand.
    pub fn board_by_points(&self) -> bool {
        self.settings.board_line && self.desk.tool.way().is_some()
    }

    /// Ways are drawn by hand, or from point to point (`on`). One in work is kept as it is.
    pub fn set_board_line(&mut self, on: bool) {
        self.board_run_done();
        self.settings.board_line = on;
        self.persist_settings();
    }

    fn board_run_down(&mut self, p: [f32; 2], level: bool) {
        let first = self.desk.run.is_none();
        if first {
            let p = [p[0].clamp(0.0, BOARD_SIZE.0), p[1].clamp(0.0, BOARD_SIZE.1)];
            self.desk.run = Some(Run { points: vec![p], ..Default::default() });
        }
        self.board_run_aim(p, level);
        if let Some(run) = &mut self.desk.run {
            run.down = Some(first);
        }
    }

    /// The pointer moved: the next point would come there, with `level` straight from the last.
    pub fn board_run_aim(&mut self, p: [f32; 2], level: bool) {
        let Some(run) = &mut self.desk.run else { return };
        let last = run.points[run.points.len() - 1];
        let p = if level { straight(last, p) } else { p };
        run.aim = Some([p[0].clamp(0.0, BOARD_SIZE.0), p[1].clamp(0.0, BOARD_SIZE.1)]);
    }

    /// The button came up: the point is laid. On the last point the way ends.
    fn board_run_up(&mut self, cancelled: bool) {
        let near = 8.0 / self.desk.zoom.0;
        let Some(run) = &mut self.desk.run else { return };
        let (Some(first), Some(aim)) = (run.down.take(), run.aim) else { return };
        if cancelled {
            if first {
                self.desk.run = None;
            }
            return;
        }
        let last = run.points[run.points.len() - 1];
        if (aim[0] - last[0]).hypot(aim[1] - last[1]) > near {
            if run.points.len() >= RUN_POINTS {
                return self.error(format!("A way has up to {RUN_POINTS} points. Return ends this one."));
            }
            run.points.push(aim);
        } else if run.points.len() > 1 {
            self.board_run_done();
        }
    }

    /// Takes the last point back; without points there is no way.
    pub fn board_run_back(&mut self) {
        if let Some(run) = &mut self.desk.run {
            run.points.pop();
            if run.points.is_empty() {
                self.desk.run = None;
            }
        }
    }

    /// Ends the way in work and keeps it. One point alone is no way.
    pub fn board_run_done(&mut self) {
        let (Some(run), Some(way), Some(board)) = (self.desk.run.take(), self.desk.tool.way(), self.board.clone()) else { return };
        if run.points.len() < 2 {
            return;
        }
        let width = way_width(way, self.desk.width);
        let line = BoardLine { id: 0, kind: way.to_string(), points: cornered(&run.points, reach(width)), color: 0, width: width as f64, a: None, b: None };
        self.db(|store| store.add_board_line(&board, &line));
        self.refresh_boards();
    }

    /// Drops the way in work.
    pub fn board_run_drop(&mut self) {
        self.desk.run = None;
    }

    /// Keeps what the hand drew with the tool in use.
    fn board_keep(&mut self, points: Vec<[f32; 2]>) {
        let Some(board) = self.board.clone() else { return };
        let (first, last) = (points[0], points[points.len() - 1]);
        if let Some(shape) = self.desk.tool.shape() {
            let [x, y, w, h] = spanned(first, last);
            let usual = if w < BOARD_GRID && h < BOARD_GRID { 132.0 } else { SMALLEST };
            let (w, h) = (on_grid(w).max(usual), on_grid(h).max(usual));
            let ([x, y], _) = dock([x, y, w, h], &[]);
            self.board_put("shape", shape, [x, y, w, h], 1, 1);
            return self.set_board_tool(Tool::Move);
        }
        if let Some(land) = self.desk.tool.land() {
            let [x, y, w, h] = spanned(first, last);
            // A press without a drag: a wood is wide, a waterfall high.
            let (usual_w, usual_h) = match land {
                _ if w >= BOARD_GRID || h >= BOARD_GRID => (SMALLEST, SMALLEST),
                "forest" | "lake" | "hills" | "mountains" => (330.0, 220.0),
                _ => (132.0, 220.0),
            };
            let (w, h) = (on_grid(w).max(usual_w).min(BOARD_SIZE.0), on_grid(h).max(usual_h).min(BOARD_SIZE.1));
            let ([x, y], _) = dock([x, y, w, h], &[]);
            self.board_put(land, "", [x, y, w, h], 0, 1);
            return self.set_board_tool(Tool::Move);
        }
        if let Some(way) = self.desk.tool.way() {
            if (last[0] - first[0]).hypot(last[1] - first[1]) < BOARD_GRID && points.len() < 3 {
                return;
            }
            let width = way_width(way, self.desk.width) as f64;
            let line = BoardLine { id: 0, kind: way.to_string(), points: simplify(&points, 2.0), color: 0, width, a: None, b: None };
            self.db(|store| store.add_board_line(&board, &line));
            return self.refresh_boards();
        }
        let mut line = BoardLine { id: 0, kind: "pen".to_string(), points, color: self.desk.color, width: WIDTHS[self.desk.width.0].1 as f64, a: None, b: None };
        if self.desk.tool == Tool::Brush {
            // A press without a drag is a dot.
            line.points = if line.points.len() == 1 { vec![first, [first[0] + 0.5, first[1]]] } else { simplify(&line.points, 0.5) };
        } else {
            if (last[0] - first[0]).hypot(last[1] - first[1]) < BOARD_GRID {
                return;
            }
            line.kind = if self.desk.tool == Tool::Arrow { "arrow" } else { "line" }.to_string();
            (line.a, line.b) = (self.board_at(first), self.board_at(last));
            if line.a == line.b {
                // Inside one thing, or between no things: the ends stand where they were drawn.
                (line.a, line.b) = (None, None);
            }
        }
        self.db(|store| store.add_board_line(&board, &line));
        self.refresh_boards();
    }

    /// Draws an arrow from the thing picked before to the one picked last, or removes the
    /// arrow there is.
    pub fn board_join(&mut self) {
        let (Some(board), &[a, b]) = (self.board.clone(), self.board_picks().as_slice()) else { return };
        if let Some(id) = self.desk.lines.iter().find(|l| (l.a, l.b) == (Some(a), Some(b))).map(|l| l.id) {
            self.db(|store| store.delete_board_line(id));
        } else if let (Some(from), Some(to)) = (self.board_item(a), self.board_item(b)) {
            let points = vec![middle(self.board_rect(from)), middle(self.board_rect(to))];
            let line = BoardLine { id: 0, kind: "arrow".to_string(), points, color: self.desk.color, width: WIDTHS[self.desk.width.0].1 as f64, a: Some(a), b: Some(b) };
            self.db(|store| store.add_board_line(&board, &line));
        }
        self.refresh_boards();
    }

    /// The points a stroke, line or arrow is drawn through now.
    pub fn board_route(&self, line: &BoardLine) -> Vec<[f32; 2]> {
        if !matches!(line.kind.as_str(), "line" | "arrow") || line.points.len() < 2 {
            return line.points.clone();
        }
        let rect = |id: Option<i64>| id.and_then(|id| self.board_item(id)).map(|i| (i.target.as_str(), self.board_rect(i)));
        let (from, to) = ends(line.points[0], line.points[line.points.len() - 1], rect(line.a), rect(line.b));
        vec![from, to]
    }

    fn board_erase(&mut self, p: [f32; 2]) {
        let hit: Vec<i64> = self.desk.lines.iter().filter(|l| {
            let near = l.width as f32 / 2.0 + 6.0;
            self.board_route(l).windows(2).any(|s| distance(p, s[0], s[1]) <= near)
        }).map(|l| l.id).collect();
        if !hit.is_empty() {
            for id in hit {
                self.db(|store| store.delete_board_line(id));
            }
            self.refresh_boards();
        }
    }

    pub fn set_board_tool(&mut self, tool: Tool) {
        self.board_run_done();
        self.board_text_done();
        if matches!(self.desk.hand, Some(Hand::Shape { .. })) {
            self.desk.hand = None;
            self.relief_up();
        }
        self.desk.brush_at = None;
        (self.desk.tool, self.desk.hand, self.board_link) = (tool, None, None);
    }

    /// The colour of what is drawn next; picked texts and notes take it at once.
    pub fn set_board_color(&mut self, color: i64) {
        self.desk.color = color;
        let ids = self.board_free();
        let texts: Vec<i64> = self.board_items.iter_mut().filter(|i| ids.contains(&i.id) && (holds_text(&i.kind) || i.kind == "block")).map(|i| { i.color = color; i.id }).collect();
        if !texts.is_empty() {
            self.board_store(&texts);
        }
    }

    /// Puts an empty text on the board and opens it for typing.
    pub fn board_add_text(&mut self) {
        self.board_add_writing("text");
    }

    /// The same for a note. It comes in the colour of a note, whatever is drawn with.
    pub fn board_add_note(&mut self) {
        let color = std::mem::take(&mut self.desk.color);
        self.board_add_writing("note");
        self.desk.color = color;
    }

    fn board_add_writing(&mut self, kind: &str) {
        if self.board.is_none() {
            return;
        }
        self.set_board_tool(Tool::Move);
        let (x, y) = self.board_free_place();
        self.board_put(kind, "", [x as f32, y as f32, 0.0, 0.0], 0, 0);
    }

    /// Opens a note, a text or a shape for typing in place.
    pub fn board_edit(&mut self, id: i64) {
        let Some(item) = self.board_item(id).filter(|i| (holds_text(&i.kind) || is_mark(&i.kind) || is_land(&i.kind)) && !i.locked) else { return };
        let mut edit = TextEdit::new(self.board_name(item));
        if is_mark(&item.kind) {
            // The next key puts another name in its place.
            edit.set_selection(0, edit.text.len());
        }
        self.board_pick_only(Some(id));
        self.desk.text = Some((id, edit));
    }

    /// Something was typed on the canvas: it is written at once, like every change of a board.
    pub fn board_typed(&mut self) {
        let Some((id, text)) = self.desk.text.as_ref().map(|(id, edit)| (*id, edit.text.clone())) else { return };
        // The name of a mark says which resource or character it is: that is settled at its end.
        if self.board_item(id).is_some_and(|i| is_mark(&i.kind)) {
            return;
        }
        if text.chars().count() > MAX_BOARD_TEXT {
            self.error(format!("A text on a board is up to {MAX_BOARD_TEXT} characters; what is beyond that is not kept."));
        }
        if let Some(item) = self.board_items.iter_mut().find(|i| i.id == id) {
            item.body = text;
        }
        self.board_store(&[id]);
    }

    /// Lets go of the picked path; the name typed for it is kept.
    fn board_path_done(&mut self) {
        self.board_set_path(|_| {});
        self.desk.path = None;
    }

    /// Ends typing. A text left empty is taken off the board.
    pub fn board_text_done(&mut self) {
        self.board_path_done();
        let Some((id, edit)) = self.desk.text.take() else { return };
        if self.board_item(id).is_some_and(|i| is_mark(&i.kind)) {
            self.board_mark_named(id, &edit.text);
            return self.refresh_boards();
        }
        // A shape and a container stand without a text too.
        if edit.text.trim().is_empty() && self.board_item(id).is_some_and(|i| matches!(i.kind.as_str(), "note" | "text")) {
            self.db(|store| store.delete_board_item(id));
        }
        self.refresh_boards();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_from_point_to_point_turns_only_at_its_corners() {
        let line = cornered(&[[0.0, 0.0], [200.0, 0.0], [200.0, 200.0]], 40.0);
        assert_eq!(line, [[0.0, 0.0], [160.0, 0.0], [200.0, 0.0], [200.0, 40.0], [200.0, 200.0]]);
        // Short pieces: two corners share the middle.
        assert_eq!(cornered(&[[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [40.0, 20.0]], 40.0).len(), 7);
        assert_eq!(beside(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]], 10.0), [[0.0, 10.0], [90.0, 10.0], [90.0, 100.0]]);
        assert!(beside(&[[5.0, 5.0], [5.0, 5.0]], 10.0).is_empty());
        let p = straight([10.0, 10.0], [110.0, 100.0]);
        assert!((p[0] - p[1]).abs() < 0.01 && (p[0] - 105.0).abs() < 0.01);
    }

    #[test]
    fn a_moved_thing_docks_to_its_neighbour_else_to_the_grid() {
        let other = [100.0, 100.0, 170.0, 127.0];
        // Its left edge comes near the neighbour's right one, its top near the neighbour's top.
        assert_eq!(dock([275.0, 95.0, 80.0, 60.0], &[other]), ([270.0, 100.0], (Some(270.0), Some(100.0))));
        assert_eq!(dock([500.0, 400.0, 80.0, 60.0], &[other]), ([495.0, 396.0], (None, None)));
        // Far away across, an edge does not pull; the canvas holds everything.
        assert_eq!(dock([275.0, 900.0, 80.0, 60.0], &[other]).0, [275.0, 902.0]);
        assert_eq!(dock([-50.0, 5000.0, 80.0, 60.0], &[]).0, [0.0, BOARD_SIZE.1 - 60.0]);
    }

    #[test]
    fn a_resized_picture_keeps_its_shape() {
        assert_eq!(resize([0.0, 0.0, 223.0, 111.0], Some(2.0), &[]), [220.0, 110.0]);
        assert_eq!(resize([0.0, 0.0, 3.0, 1.5], Some(2.0), &[]), [88.0, 44.0]);
        // Its right edge docks to the left edge of another thing.
        assert_eq!(resize([0.0, 0.0, 296.0, 148.0], Some(2.0), &[[300.0, 0.0, 50.0, 50.0]]), [300.0, 150.0]);
        assert_eq!(resize([0.0, 0.0, 10.0, 300.0], None, &[]), [44.0, 297.0]);
        let [w, h] = resize([BOARD_SIZE.0 - 140.0, 0.0, 900.0, 450.0], Some(2.0), &[]);
        assert_eq!((w, h), (140.0, 70.0));
    }

    #[test]
    fn a_way_bends_and_is_walked_in_even_steps() {
        let bent = smooth(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]]);
        assert_eq!((bent[0], bent[bent.len() - 1]), ([0.0, 0.0], [100.0, 100.0]));
        assert!(bent.len() > 6 && !bent.contains(&[100.0, 0.0]), "the corner is cut");
        assert_eq!(smooth(&[[0.0, 0.0], [9.0, 0.0]]).len(), 2);
        let steps = along(&[[0.0, 0.0], [30.0, 0.0], [30.0, 30.0]], 20.0);
        assert_eq!(steps.iter().map(|s| s.0).collect::<Vec<_>>(), [[10.0, 0.0], [30.0, 0.0], [30.0, 20.0]]);
        assert_eq!(steps[2].1, [0.0, 1.0]);
    }

    #[test]
    fn strokes_are_simplified_and_arrows_stand_at_the_edges() {
        let line: Vec<[f32; 2]> = (0..50).map(|i| [i as f32 * 3.0, 10.0]).collect();
        assert_eq!(simplify(&line, 0.5), [[0.0, 10.0], [147.0, 10.0]]);
        assert_eq!(simplify(&[[0.0, 0.0], [10.0, 10.0], [20.0, 0.0]], 0.5).len(), 3);
        let (from, to) = ends([0.0, 0.0], [0.0, 0.0], Some(("", [0.0, 0.0, 100.0, 100.0])), Some(("ellipse", [300.0, 0.0, 100.0, 100.0])));
        assert_eq!((from, to), ([104.0, 50.0], [296.0, 50.0]));
        assert_eq!(ends([1.0, 2.0], [30.0, 40.0], None, None), ([1.0, 2.0], [30.0, 40.0]));
        // An arrow stops at the slope of a triangle, not at its box.
        let (_, tip) = ends([350.0, -100.0], [0.0, 0.0], None, Some(("triangle", [0.0, 0.0, 100.0, 100.0])));
        assert!(tip[0] > 50.0 && tip[0] < 100.0 && tip[1] > 0.0 && tip[1] < 50.0, "{tip:?}");
        assert!(head(from, to, 2.0).iter().all(|p| p[0] <= 296.0));
    }
}
