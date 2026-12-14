//! Pixel icons from the design reference, drawn as filled rectangles on a pixel grid.
//! Each path is a list of `M<x> <y>h<w>v<h>h-<w>z` rectangles.

use rune::{Color, El, el};

pub const TREE: &str = "M5 0h1v1h-1zM4 1h3v1h-3zM3 2h5v1h-5zM4 3h3v1h-3zM2 4h7v1h-7zM1 5h9v1h-9zM4 6h3v1h-3zM4 7h3v1h-3z";
pub const FOLDER: &str = "M1 1h4v1h-4zM0 2h11v5h-11z";
pub const FOLDER_SHADE: &str = "M0 7h11v1h-11z";
pub const FOLDER_OUTLINE: &str = "M1 1h4v1h-4zM0 2h1v5h-1zM5 2h4v1h-4zM10 3h1v4h-1zM0 7h11v1h-11z";
pub const FILE: &str = "M1 0h6v1h-6zM1 1h1v8h-1zM6 1h2v1h-2zM7 2h2v1h-2zM3 3h2v1h-2zM7 3h1v1h-1zM8 4h1v5h-1zM3 5h4v1h-4zM3 7h4v1h-4zM1 9h8v1h-8z";
pub const ASSETS: &str = "M0 0h11v1h-11zM0 1h1v6h-1zM10 1h1v6h-1zM7 2h2v2h-2zM3 4h1v1h-1zM2 5h3v1h-3zM8 5h1v1h-1zM1 6h6v1h-6zM8 6h2v1h-2zM0 7h11v1h-11z";
pub const BLOCKS: &str = "M4 0h3v1h-3zM4 1h1v1h-1zM6 1h1v1h-1zM4 2h3v1h-3zM0 4h3v1h-3zM8 4h3v1h-3zM0 5h1v1h-1zM2 5h1v1h-1zM8 5h1v1h-1zM10 5h1v1h-1zM0 6h3v1h-3zM8 6h3v1h-3z";
pub const CHEVRON_DOWN: &str = "M0 0h5v1h-5zM1 1h3v1h-3zM2 2h1v1h-1z";
pub const CHECK: &str = "M0 0h8v1h-8zM0 1h1v6h-1zM7 1h1v6h-1zM0 7h8v1h-8zM2 4h1v1h-1zM3 5h1v1h-1zM4 4h1v1h-1zM5 3h1v1h-1z";
pub const PLUS: &str = "M2 0h1v5h-1zM0 2h5v1h-5z";
pub const PENCIL: &str = "M5 0h2v2h-2zM4 1h2v2h-2zM3 2h2v2h-2zM2 3h2v2h-2zM1 4h2v2h-2zM0 6h2v1h-2z";
pub const TRASH: &str = "M2 0h3v1h-3zM0 1h7v1h-7zM1 3h1v5h-1zM3 3h1v4h-1zM5 3h1v5h-1zM2 7h3v1h-3z";
/// The mark of an AI operation: a four-point spark with a small one beside it.
pub const SPARK: &str = "M3 0h1v7h-1zM0 3h7v1h-7zM2 2h3v3h-3zM7 6h1v3h-1zM6 7h3v1h-3z";
/// A closed padlock: a thing on a board, or a path of a map, that is locked.
pub const LOCK: &str = "M2 0h3v1h-3zM1 1h1v2h-1zM5 1h1v2h-1zM0 3h7v5h-7z";
/// A star for the rating of a file.
pub const STAR: &str = "M3 0h1v2h-1zM0 2h7v1h-7zM1 3h5v1h-5zM2 4h3v1h-3zM1 5h2v1h-2zM4 5h2v1h-2zM1 6h1v1h-1zM5 6h1v1h-1z";
/// Fold everything: a bar with an arrow pointing up at it.
pub const COLLAPSE: &str = "M0 0h7v1h-7zM3 2h1v5h-1zM2 3h3v1h-3zM1 4h5v1h-5z";
/// A clock: a due date.
pub const CLOCK: &str = "M2 0h3v1h-3zM1 1h1v1h-1zM5 1h1v1h-1zM0 2h1v3h-1zM6 2h1v3h-1zM1 5h1v1h-1zM5 5h1v1h-1zM2 6h3v1h-3zM3 1h1v3h-1zM4 3h1v1h-1z";
/// A tick in a box, and the two other ways an arrow points.
pub const TICK: &str = "M6 0h1v1h-1zM5 1h1v1h-1zM0 2h1v1h-1zM4 2h1v1h-1zM1 3h1v1h-1zM3 3h1v1h-1zM2 4h1v1h-1z";
pub const CHEVRON_UP: &str = "M2 0h1v1h-1zM1 1h3v1h-3zM0 2h5v1h-5z";
pub const CHEVRON_LEFT: &str = "M2 0h1v5h-1zM1 1h1v3h-1zM0 2h1v1h-1z";
/// A looking glass.
pub const SEARCH: &str = "M1 0h3v1h-3zM0 1h1v3h-1zM4 1h1v3h-1zM1 4h3v1h-3zM5 5h1v1h-1zM6 6h1v1h-1zM7 7h1v1h-1z";
/// Fold the sidebar, and show it: a bar with an arrow to it, and from it.
pub const FOLD: &str = "M0 0h1v7h-1zM2 3h5v1h-5zM3 2h1v3h-1zM4 1h1v5h-1z";
pub const UNFOLD: &str = "M0 0h1v7h-1zM2 3h5v1h-5zM5 2h1v3h-1zM4 1h1v5h-1z";
pub const CHEVRON_RIGHT: &str = "M0 0h1v5h-1zM1 1h1v3h-1zM2 2h1v1h-1z";

fn rects(path: &str) -> impl Iterator<Item = [f32; 4]> + '_ {
    path.split('M').filter(|s| !s.is_empty()).filter_map(|sub| {
        let (xy, rest) = sub.split_once('h')?;
        let (x, y) = xy.split_once(' ')?;
        let (w, rest) = rest.split_once('v')?;
        let (h, _) = rest.split_once('h')?;
        Some([x.parse().ok()?, y.parse().ok()?, w.parse().ok()?, h.parse().ok()?])
    })
}

/// A `grid`-pixel icon with `px` points per pixel, drawn from `(path, colour)` layers.
pub fn layered(layers: &[(&str, Color)], grid: (f32, f32), px: f32) -> El {
    let mut icon = el().size(grid.0 * px, grid.1 * px).a11y_hidden();
    for (path, color) in layers {
        for [x, y, w, h] in rects(path) {
            icon = icon.child(el().absolute(x * px, y * px).size(w * px, h * px).fill(*color));
        }
    }
    icon
}

/// The logo, the Cedar Clerk: a letter per pixel (22 x 25), a dot for nothing. The app icon is
/// made from the same file by `scripts/make-icon.py`.
const LOGO: &str = include_str!("../../assets/icon/logo.txt");
pub const LOGO_GRID: (f32, f32) = (22.0, 25.0);
/// The colours of the letters. The same in every skin, and lighter than those of the app icon:
/// the logo stands on the dark top bar with nothing behind it, the icon on its own paper.
const LOGO_COLORS: [(char, u32); 7] = [('K', 0x2B6B4C), ('D', 0x3D8A5F), ('M', 0x5BAA76), ('L', 0x94D6A0), ('R', 0xE2634F), ('r', 0xB5443A), ('o', 0xF8A488)];

/// The logo with nothing behind it, `px` points a pixel.
pub fn logo(px: f32) -> El {
    let color = |rgb: u32| rune::color::hex(&format!("#{rgb:06X}")).expect("a colour of the table");
    let mut sprite = el().size(LOGO_GRID.0 * px, LOGO_GRID.1 * px);
    for (y, line) in LOGO.lines().enumerate() {
        let letters: Vec<char> = line.chars().collect();
        let mut x = 0;
        // Neighbours of one colour are one box.
        while x < letters.len() {
            let run = letters[x..].iter().take_while(|c| **c == letters[x]).count();
            if let Some((_, rgb)) = LOGO_COLORS.iter().find(|(c, _)| *c == letters[x]) {
                sprite = sprite.child(el().absolute(x as f32 * px, y as f32 * px).size(run as f32 * px, px).fill(color(*rgb)));
            }
            x += run;
        }
    }
    sprite.a11y_hidden()
}

/// A small picture drawn as letters: `#` is ink. `px` points a pixel.
pub fn art(rows: &[&str], px: f32, color: Color) -> El {
    let wide = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let mut out = el().size(wide as f32 * px, rows.len() as f32 * px).a11y_hidden();
    for (y, line) in rows.iter().enumerate() {
        let bytes = line.as_bytes();
        let mut x = 0;
        while x < bytes.len() {
            let run = bytes[x..].iter().take_while(|b| **b == bytes[x]).count();
            if bytes[x] == b'#' {
                out = out.child(el().absolute(x as f32 * px, y as f32 * px).size(run as f32 * px, px).fill(color));
            }
            x += run;
        }
    }
    out
}

/// The tools of a board.
pub const CURSOR: &[&str] = &["#.......", "##......", "###.....", "####....", "#####...", "######..", "####....", "#..##...", "...##...", "....##.."];
pub const HAND: &[&str] = &["...#.#...", "..#.#.#..", "..#.#.##.", "..#.#.#.#", "#.#.....#", "##......#", ".#......#", "..#.....#", "...#...#.", "...#####."];
pub const LETTER: &[&str] = &["#########", "#...#...#", "....#....", "....#....", "....#....", "....#....", "....#....", "....#....", "..#####.."];
pub const NOTE: &[&str] = &["#########", "#.......#", "#.####..#", "#.......#", "#.###...#", "#....####", "#....#.#.", "#....##..", "######..."];
pub const CONTAINER: &[&str] = &["##.....##", "#########", ".#.....#.", ".#.....#.", ".#.....#.", ".#.....#.", ".#.....#.", "#########", "##.....##"];
pub const SHAPES: &[&str] = &["#####.....", "#...#.....", "#...#.....", "#...#####.", "#####....#", "...#.....#", "...#.....#", "...#.....#", "....#####."];
pub const ARROW: &[&str] = &["......#..", "......##.", "########.", "......##.", "......#.."];
pub const STROKE: &[&str] = &[".......##", "......##.", ".....##..", "....##...", "...##....", "..##.....", ".##......", "##......."];
pub const BRUSH: &[&str] = &[".......##", "......###", ".....###.", "....###..", "..####...", ".####....", ".###.....", "###......", "#........"];
pub const ERASER: &[&str] = &[".....###.", "....#...#", "...#.#..#", "..#...#.#", ".#.....#.", "#.#...#..", "#..#.#...", ".#..#....", "..##.####"];
pub const PATH: &[&str] = &["##.......", "##.......", "...#.....", "....#....", ".....#...", "......#..", ".......##", ".......##"];
/// A hill under an arrow up, the same with an arrow down, a hill with round sides, a flat one;
/// and contour lines.
pub const RAISE: &[&str] = &["....#....", "...###...", "..#.#.#..", "....#....", ".........", "....#....", "..##.##..", ".#.....#.", "#.......#"];
pub const LOWER: &[&str] = &["....#....", "..#.#.#..", "...###...", "....#....", ".........", "#.......#", ".#.....#.", "..##.##..", "....#...."];
pub const SMOOTH: &[&str] = &["...###...", "..#...#..", ".#.....#.", "#.......#", ".........", "..#####..", "##.....##"];
pub const LEVEL: &[&str] = &["..#####..", ".#.....#.", "#.......#", ".........", "#########"];
pub const CONTOURS: &[&str] = &["..#####..", ".#.....##", "#..###..#", "#.#...#.#", "#.#...#.#", "#..###..#", "##.....#.", "..#####.."];
/// A turn to the right, and to the left.
pub const TURN_RIGHT: &[&str] = &["..###..#", ".#...#.#", "#.....##", "#....###", "#.......", "#.....#.", ".#...#..", "..###..."];
pub const TURN_LEFT: &[&str] = &["#..###..", "#.#...#.", "##.....#", "###....#", ".......#", ".#.....#", "..#...#.", "...###.."];
pub const UNDO: &[&str] = &["..#.....", ".##.....", "######..", ".##...#.", "..#....#", ".......#", "......#.", "..####.."];
pub const REDO: &[&str] = &[".....#..", ".....##.", "..######", ".#...##.", "#....#..", "#.......", ".#......", "..####.."];
pub const LINK: &[&str] = &["....###.", "...#...#", "..#.#..#", ".#.#..#.", "#.#..#..", "#..##...", "#..#....", ".##....."];
pub const LIST: &[&str] = &["##.#####", "##......", "........", "##.#####", "##......", "........", "##.#####", "##......"];
pub const NUMBERS: &[&str] = &["#..#####", "#.......", "#.......", "...#####", "##......", "#.......", "##.#####", "........"];
pub const TODO: &[&str] = &["########", "#......#", "#.....##", "#....#.#", "#.#.#..#", "#..#...#", "#......#", "########"];
pub const QUOTE: &[&str] = &[".##..##.", "#...#...", "###.###.", "###.###.", "###.###.", "........"];
pub const TABLE: &[&str] = &["#########", "#########", "#...#...#", "#...#...#", "#########", "#...#...#", "#...#...#", "#########"];
pub const PICTURE: &[&str] = &["##########", "#........#", "#.....##.#", "#..#..##.#", "#.###....#", "#####.#..#", "##########"];
/// The whole window for the text, and back.
pub const WIDE: &[&str] = &["###..###", "#......#", "#......#", "........", "........", "#......#", "#......#", "###..###"];
pub const CROSS: &[&str] = &["#...#", ".#.#.", "..#..", ".#.#.", "#...#"];
pub const DOTS: &[&str] = &["##..##..##", "##..##..##"];
pub const PANEL: &[&str] = &["#########", "#.....#.#", "#.....#.#", "#.....#.#", "#.....#.#", "#.....#.#", "#########"];
pub const PLUS_ART: &[&str] = &["..#..", "..#..", "#####", "..#..", "..#.."];
pub const MINUS: &[&str] = &[".....", ".....", "#####", ".....", "....."];
pub const ARROW_OUT: &[&str] = &[".#####", "....##", "...#.#", "..#..#", ".#...#", "#....."];
pub const HISTORY: &[&str] = &["#..###..", "#.#...#.", "###..#.#", "...#.#.#", "#..##..#", ".#....#.", "..####.."];

pub fn icon(path: &str, grid: (f32, f32), px: f32, color: Color) -> El {
    layered(&[(path, color)], grid, px)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logo_fills_its_grid_with_known_letters() {
        assert_eq!(LOGO.lines().count() as f32, LOGO_GRID.1);
        for line in LOGO.lines() {
            assert_eq!(line.chars().count() as f32, LOGO_GRID.0);
            assert!(line.chars().all(|c| c == '.' || LOGO_COLORS.iter().any(|(l, _)| *l == c)), "{line}");
        }
    }

    #[test]
    fn every_icon_parses_inside_its_grid() {
        for (path, grid, count) in [
            (TREE, (11.0, 8.0), 8),
            (FOLDER, (11.0, 8.0), 2),
            (FOLDER_SHADE, (11.0, 8.0), 1),
            (FOLDER_OUTLINE, (11.0, 8.0), 5),
            (FILE, (11.0, 10.0), 10),
            (ASSETS, (11.0, 8.0), 10),
            (BLOCKS, (11.0, 7.0), 12),
            (CHEVRON_DOWN, (5.0, 3.0), 3),
            (CHEVRON_RIGHT, (3.0, 5.0), 3),
            (CHECK, (8.0, 8.0), 8),
            (PLUS, (5.0, 5.0), 2),
            (PENCIL, (7.0, 7.0), 6),
            (TRASH, (7.0, 8.0), 6),
            (LOCK, (7.0, 8.0), rects(LOCK).count()),
        ] {
            let all: Vec<_> = rects(path).collect();
            assert_eq!(all.len(), count, "{path}");
            assert!(all.iter().all(|[x, y, w, h]| *w > 0.0 && *h > 0.0 && x + w <= grid.0 && y + h <= grid.1), "{path}");
        }
    }
}
