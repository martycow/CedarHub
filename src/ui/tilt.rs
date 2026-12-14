//! A world map seen aslant: the picture, the names over it, and how it is turned.

use rune::{Cursor, Drag, El, ImageFilter, Key, KeyEvent, Phase, PointerButton, SurfaceFit, Tx, WheelEvent, col, el, row, text};

use super::boards::{floating, tool_button};
use super::icons;
use super::kit::{caption, divider, segment, segments};
use super::theme::{Cut, Theme};
use crate::app::State;
use crate::tilt::{PIXEL, TALL, View};

/// "Map" and "3D": how the open map is shown.
pub fn switch(t: &Theme, on: bool) -> El {
    segments(t, "How the map is shown").key("map-look")
        .child(segment(t, "map-look:flat", "Map", !on).help("From above, where the map is drawn").on_press(|s: &mut State| if s.tilted() { s.tilt_toggle() }))
        .child(segment(t, "map-look:tilt", "3D", on).help("Aslant: how high the land and the things on it are").on_press(|s: &mut State| if !s.tilted() { s.tilt_toggle() }))
}

pub fn panel(s: &State, t: &Theme) -> El {
    let tilt = &s.desk.tilt;
    let shown = tilt.shown();
    let moves = |tx: &Tx| tx.button() == PointerButton::Middle || tx.mods().shift;
    let mut stage = el().key("tilt-stage").role("img").label("The map aslant: drag to turn it").focusable(true).w_full().grow(1.0).min_h(0.0).clip_rounded(0.0).focus_ring(2.0, -2.0, t.focus)
        .cursor(Cursor::Grab).pointer_buttons([PointerButton::Primary, PointerButton::Middle])
        .on_layout(|s: &mut State, r| s.tilt_size(r[2], r[3]))
        .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| match d.phase {
            Phase::Down => s.tilt_grab(),
            _ => s.tilt_drag(d.dx, d.dy, moves(tx)),
        })
        .on_wheel(|s: &mut State, e: WheelEvent, _| {
            s.tilt_view(|v| v.zoomed((e.dy / 300.0).exp()));
            true
        })
        .on_magnify(|s: &mut State, e: rune::MagnifyEvent, _| {
            s.tilt_view(|v| v.zoomed(1.0 + e.delta));
            true
        })
        .on_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let (yaw, pitch) = match ev.key {
                Key::Left => (0.15, 0.0),
                Key::Right => (-0.15, 0.0),
                Key::Up => (0.0, 0.1),
                Key::Down => (0.0, -0.1),
                Key::Escape => { s.tilt_toggle(); return true; }
                _ => return false,
            };
            s.tilt_view(|v| v.turned(yaw, pitch));
            true
        });
    if let Some(crate::tilt::Shown { pixels, size: (w, h), names }) = shown {
        stage = stage.child(el().key("tilt-picture").pin(Some(0.0), Some(0.0), None, None).size(w as f32 * PIXEL, h as f32 * PIXEL).pixels_fit(&pixels, SurfaceFit::Fill).image_filter(ImageFilter::Nearest).a11y_hidden());
        for (label, [x, y]) in names {
            let id = label.item;
            stage = stage.child(col().pin(Some((x * PIXEL).round() - 160.0), Some((y * PIXEL).round() - 30.0), None, None).w(320.0).items_center()
                .child(el().key(format!("tilt-name:{id}")).role("button").label(label.text.clone()).help("Show it on the map").focusable(true).h(20.0).px(7.0).center().cut(t.bar.alpha(0.88), t.line_dim).hot(t).focus_ring(2.0, 1.0, t.focus)
                    .child(text(label.text).font(t.small).color(t.text))
                    .on_press_tx(move |s: &mut State, tx| s.tilt_open(id, tx)))
                .child(el().size(2.0, 10.0).fill(t.bar.alpha(0.88))));
        }
    } else {
        stage = stage.child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().child(text("The map is being laid out...").key("tilt-waiting").font(t.body).color(t.ink_muted)));
    }
    let mut tall = segments(t, "How much the heights are drawn out").key("tilt-tall");
    for (name, k) in TALL {
        tall = tall.child(segment(t, &format!("tilt-tall:{name}"), name, tilt.view.tall == k).on_press(move |s: &mut State| s.tilt_view(|v| View { tall: k, ..v })));
    }
    let quarter = std::f32::consts::FRAC_PI_4;
    let step = |key: &str, name: &str, art: &[&str]| tool_button(t, key, name, art, false).role("button");
    let turning = floating(t).key("tilt-tools").role("toolbar").label("How the map is looked at")
        .child(step("tilt-left", "Turn it to the left (Left)", icons::TURN_LEFT).on_press(move |s: &mut State| s.tilt_view(|v| v.turned(quarter, 0.0))))
        .child(step("tilt-right", "Turn it to the right (Right)", icons::TURN_RIGHT).on_press(move |s: &mut State| s.tilt_view(|v| v.turned(-quarter, 0.0))))
        .child(divider(t.line_dim, 22.0).mx(4.0))
        .child(el().px(4.0).child(caption(t, "Heights", t.muted))).child(tall);
    let scale = floating(t).role("group").label("Scale of the map")
        .child(step("tilt-less", "Smaller (wheel)", icons::MINUS).on_press(|s: &mut State| s.tilt_view(|v| v.zoomed(0.8))))
        .child(step("tilt-more", "Larger (wheel)", icons::PLUS_ART).on_press(|s: &mut State| s.tilt_view(|v| v.zoomed(1.25))))
        .child(el().key("tilt-reset").role("button").label("The first view again").help("The whole map, as it was at first").focusable(true).h(34.0).px(10.0).center().focus_ring(2.0, 0.0, t.focus)
            .child(text("Reset").font(t.body).color(t.text)).on_press(|s: &mut State| s.tilt_view(|v| View { tall: v.tall, ..View::default() })))
        .child(divider(t.line_dim, 22.0).mx(4.0)).child(switch(t, true));
    col().w_full().grow(1.0).min_h(0.0).child(stage)
        .child(row().pin(Some(10.0), Some(10.0), None, None).child(turning))
        .child(row().pin(Some(10.0), None, Some(20.0), Some(20.0)).justify_between().items_end()
            .child(el().px(8.0).py(5.0).cut(t.bar, t.line_dim).child(text("Drag turns the map, Shift moves it, the wheel zooms. A name leads to its place.").key("tilt-about").font(t.small).color(t.muted)))
            .child(scale))
}
