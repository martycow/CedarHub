//! The dialogs between the heights of a world map and a terrain in Unity.

use rune::{El, ImageFilter, SurfaceFit, col, el, row, text, text_input};

use super::dialog::{Dialog, close, gap, when, words};
use super::kit::{button, caption, in_box, segment, segments, toggle};
use super::theme::{Cut, Theme};
use crate::app::{BOARD_SIZE, State};
use crate::relief::{HIGHEST, LOWEST};
use crate::terrain::{SIDES, WIDTHS, preview};

/// How large the map is in the game, before the files are listed.
pub fn out(s: &State, t: &Theme) -> El {
    let shown = &s.terrain;
    let metres = s.desk.relief.as_ref().map_or(10, |r| r.metres);
    let mut widths = segments(t, "Width of the map in metres").key("terrain-widths");
    for w in WIDTHS {
        widths = widths.child(segment(t, &format!("terrain-width:{w}"), &w.to_string(), shown.width == w).on_press(move |s: &mut State| s.terrain.width = w));
    }
    let mut sides = segments(t, "Heights along a side").key("terrain-sides");
    for n in SIDES {
        sides = sides.child(segment(t, &format!("terrain-side:{n}"), &n.to_string(), shown.side == n).on_press(move |s: &mut State| s.terrain.side = n));
    }
    let length = shown.width as f32 * BOARD_SIZE.1 / BOARD_SIZE.0;
    let said = format!("The terrain is {} x {length:.0} m, a height every {:.1} m. A contour line stands for {metres} m, so it can go from {:.0} to {:.0} m; \"Line every\" of the relief changes that.", shown.width, shown.width as f32 / (shown.side - 1) as f32, LOWEST * metres as f32, HIGHEST * metres as f32);
    let body = col().w_full().gap(10.0)
        .child(caption(t, "Width of the map, metres", t.muted)).child(row().child(widths))
        .child(caption(t, "Heights along a side", t.muted)).child(row().child(sides))
        .child(words(t, said, t.muted).key("terrain-said"));
    Dialog::new("Heights for Unity", "unity", 620.0).about(format!("The files go into {}. They are listed before anything is written.", s.terrain_dir()))
        .open(t, |s: &mut State| s.prompt_cancel(), body, vec![close(t, "Cancel"), gap(), button(t, "terrain-files", "Show the files", true, false).on_press(|s: &mut State| s.terrain_files())])
}

/// What a heightmap would make of the map.
pub fn take(s: &State, t: &Theme) -> El {
    let shown = &s.terrain;
    let Some(source) = &shown.source else { return el() };
    let made = s.heightmap_made();
    let field = |edit, key: &'static str, label: &'static str, get: fn(&mut State) -> &mut rune::TextEdit| {
        col().w(0.0).grow(1.0).gap(5.0).child(caption(t, label, t.muted))
            .child(in_box(t, text_input(edit, t.body).key(key).label(label).color(t.ink).single_line().w_full().caret(t.accent_hi, t.focus.alpha(0.45)).on_edit(get)).w_full())
    };
    let (cut, turned) = (shown.cut, shown.turned);
    let mut set = col().w(0.0).grow(1.0).min_w(0.0).gap(12.0)
        .child(row().w_full().gap(10.0)
            .child(field(&shown.low, "terrain-low", "Lowest, metres", |s| &mut s.terrain.low))
            .child(field(&shown.high, "terrain-high", "Highest, metres", |s| &mut s.terrain.high)));
    if !source.fits() {
        set = set.child(toggle(t, "terrain-cut".to_string(), "Keep its shape, take the middle", cut).on_press(move |s: &mut State| s.heightmap_set(!cut, turned)));
    }
    set = set.child(toggle(t, "terrain-turn".to_string(), "North is at the bottom", turned).on_press(move |s: &mut State| s.heightmap_set(cut, !turned)));
    set = set.child(match &made {
        Ok(r) => words(t, format!("A contour line every {} m.{}", r.metres, if source.info.is_some() { " The heights in metres are from the file beside it." } else { " Black is the lowest place, white the highest; the sea is at 0." }), t.muted).key("terrain-said"),
        Err(e) => words(t, e.clone(), t.danger).key("terrain-wrong").role("alert"),
    });
    let picture = el().size(288.0, 192.0).cut(t.bg, t.line_dim).children(made.as_ref().ok().map(|r| el().key("terrain-preview").role("img").label("The map it makes").w_full().h_full().pixels_fit(&preview(r), SurfaceFit::Fill).image_filter(ImageFilter::Nearest)));
    let mut body = col().w_full().gap(12.0).child(row().w_full().gap(16.0).child(picture).child(set));
    if s.desk.relief.is_some() {
        body = body.child(text("The heights the map has now are replaced. Undo brings them back.").font(t.body).color(t.warn).w_full().wrap_anywhere());
    }
    Dialog::new("Heights from a file", "maps", 700.0).about(format!("{}: {} x {} heights.", source.name, source.wide, source.high)).held()
        .open(t, |s: &mut State| s.prompt_cancel(), body, vec![close(t, "Cancel"), gap(), when(made.is_ok(), button(t, "terrain-take", "Lay them under the map", true, false).on_press_tx(|s: &mut State, tx| s.heightmap_take(tx)))])
}
