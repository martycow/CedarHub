//! The tools of `crate::craft`: what is set stands at the left, what comes of it beside.

use std::rc::Rc;

use rune::{Drag, El, ImageFilter, Key, KeyEvent, Phase, Pixels, ScrollSpec, Shape, SurfaceFit, TextEdit, Tx, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;

use super::dialog::{when, words};
use super::icons::{self, icon};
use super::kit::{boxed_input, button, caption, choice, empty, icon_button, in_box, menu_button, segment, segments, small_button, toggle};
use super::theme::{Cut as _, Theme};
use super::tools::{bar, copy_button, labelled, line_under, more, open_button, save_button, sheet, shown};
use super::view::bars;
use crate::app::State;
use crate::bench::{Goes, Tool};
use crate::craft::{self, Hand};
use crate::numbers::{Measure, Rgba, Said, V3, Writing, between, number, quaternion, short, vector};
use crate::pixels::{Fit, Format, Grain, Shown, Spread};
use crate::sounds::Kind;
use crate::tools::Case;
use crate::workspace::slashed;

/// The width of what is set.
const SIDE: f32 = 300.0;

type Edit = fn(&mut State) -> &mut TextEdit;
type Get = fn(&mut State) -> &mut Hand;

pub fn page(s: &State, t: &Theme, room: f32) -> El {
    match s.bench.tool {
        Tool::Colour => colour(s, t, room),
        Tool::Gradient => gradient(s, t),
        Tool::Noise => noise(s, t),
        Tool::Atlas => atlas(s, t),
        Tool::Sheet => sprites(s, t),
        Tool::Resize => resize(s, t),
        Tool::Units => units(s, t),
        Tool::Vectors => vectors(s, t, room),
        Tool::Sounds => sounds(s, t),
        _ => rename(s, t),
    }
}

// ── Parts ───────────────────────────────────────────────────────────────────────────────────

fn ink(c: Rgba) -> rune::Color {
    let [r, g, b, a] = c.bytes();
    rgb(r, g, b).alpha(a as f32 / 255.0)
}

fn rgb(r: u8, g: u8, b: u8) -> rune::Color {
    rune::color::hex(&format!("#{r:02X}{g:02X}{b:02X}")).expect("six digits are a colour")
}

/// What is set at the left, scrolling, and `right` beside it.
fn beside(t: &Theme, set: Vec<El>, right: El) -> El {
    let set = col().key("tool-set").w(SIDE).h_full().border_sides([0.0, 1.0, 0.0, 0.0], t.edge).scroll(ScrollSpec { stick_bottom: false })
        .child(col().w_full().px(16.0).py(14.0).gap(14.0).children(set)).scroll_bar_styled(bars(t, true));
    row().w_full().grow(1.0).min_h(0.0).child(set).child(col().grow(1.0).w(0.0).min_w(0.0).h_full().child(right))
}

fn field(t: &Theme, edit: &TextEdit, key: &str, label: &str, hint: &str, get: Edit) -> El {
    labelled(t, label, in_box(t, boxed_input(t, edit, key, label, hint).on_edit(get)).w_full())
}

/// Two fields on one line.
fn pair(a: El, b: El) -> El {
    row().w_full().gap(10.0).child(a.grow(1.0).w(0.0).min_w(0.0)).child(b.grow(1.0).w(0.0).min_w(0.0))
}

/// Choices of one thing under its name.
fn chosen<T: Copy + PartialEq + 'static>(t: &Theme, name: &str, key: &str, all: &[(T, String)], now: T, set: fn(&mut State, T)) -> El {
    let mut line = row().w_full().role("radiogroup").label(name.to_string()).gap(6.0).flex_wrap();
    for (value, label) in all {
        let value = *value;
        line = line.child(choice(t, format!("{key}:{label}"), label, value == now).on_press(move |s: &mut State| set(s, value)));
    }
    labelled(t, name, line).w_full()
}

fn counted(all: &[u32]) -> Vec<(u32, String)> {
    all.iter().map(|n| (*n, n.to_string())).collect()
}

/// A bar that is dragged, 0 to 1, with what it says now. `step` is what an arrow key moves it by.
fn slide(t: &Theme, key: &str, name: &str, said: String, at: f32, step: f32, set: fn(&mut State, f32)) -> El {
    let at = at.clamp(0.0, 1.0);
    let bar = el().key(key.to_string()).role("slider").label(format!("{name}: {said}")).help("Drag, or the arrow keys").focusable(true).w_full().h(24.0).focus_ring(2.0, 1.0, t.focus)
        .shape_with({
            let (ground, line, fill) = (t.paper_inset, t.ink_muted, t.accent);
            move |[w, h], _| {
                let y = (h / 2.0 - 4.0).floor();
                Shape::new().rect([0.0, y, w, 8.0], line).rect([1.0, y + 1.0, w - 2.0, 6.0], ground).rect([1.0, y + 1.0, (w - 2.0) * at, 6.0], fill).rect([((w - 6.0) * at).floor(), y - 4.0, 6.0, 16.0], line)
            }
        })
        .on_drag(move |s: &mut State, d: &mut Drag, _: &mut Tx| if d.w > 0.0 { set(s, (d.x / d.w).clamp(0.0, 1.0)) })
        .on_key(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let by = match ev.key { Key::Left | Key::Down => -step, Key::Right | Key::Up => step, _ => return false };
            set(s, (at + by).clamp(0.0, 1.0));
            true
        });
    col().w_full().gap(2.0).child(row().w_full().items_center().child(caption(t, name, t.ink_muted)).child(spacer()).child(text(said).font(t.mono_small).color(t.ink))).child(bar)
}

/// A picture as large as its place allows, in its own shape. `over` is drawn on it.
fn drawn(t: &Theme, key: &str, label: &str, pixels: &Pixels, (w, h): (u32, u32), over: Option<El>) -> El {
    let filter = if w.max(h) <= 256 { ImageFilter::Nearest } else { ImageFilter::Linear };
    el().key(key.to_string()).role("img").label(label.to_string()).focus_ring(2.0, 2.0, t.focus).aspect_fit(w as f32 / h.max(1) as f32).pixels_fit(pixels, SurfaceFit::Fill).image_filter(filter).children(over)
}

fn stage(t: &Theme, inner: El) -> El {
    col().w_full().grow(1.0).min_h(0.0).padding(16.0).items_center().justify_center().fill(t.paper_inset).child(inner)
}

fn note(t: &Theme, key: &str, words: String, wrong: bool) -> El {
    let line = text(words).key(key.to_string()).font(t.body).color(if wrong { t.paper_danger } else { t.ink_muted }).w_full().wrap_anywhere();
    if wrong { line.role("alert") } else { line }
}

/// A square of a colour over light and dark, so its alpha shows.
fn swatch(t: &Theme, c: Rgba, side: f32) -> El {
    let color = ink(c);
    let line = t.ink_muted;
    el().size(side, side).shape_with(move |[w, h], _| {
        Shape::new().rect([0.0, 0.0, w, h], line).rect([1.0, 1.0, w / 2.0 - 1.0, h - 2.0], rgb(235, 235, 235)).rect([w / 2.0, 1.0, w / 2.0 - 1.0, h - 2.0], rgb(40, 40, 40)).rect([1.0, 1.0, w - 2.0, h - 2.0], color)
    })
}

// ── Colour ──────────────────────────────────────────────────────────────────────────────────

/// The plane of saturation and value, the hue and the alpha of a colour in hand.
fn hand(t: &Theme, key: &str, h: &Hand, plane: &Pixels, side: f32, get: Get) -> El {
    let [hue, sat, val] = h.hsv();
    let alpha = h.alpha();
    let move_to = move |s: &mut State, x: f32, y: f32| { let h = get(s); let (hue, a) = (h.hsv()[0], h.alpha()); h.put([hue, x.clamp(0.0, 1.0), 1.0 - y.clamp(0.0, 1.0)], a); };
    let mark = if val > 0.6 && sat < 0.6 { rgb(0, 0, 0) } else { rgb(255, 255, 255) };
    let plane = el().key(format!("{key}-plane")).role("slider").label(format!("Saturation {:.0}%, value {:.0}%", sat * 100.0, val * 100.0)).help("Saturation goes to the right, value up. Drag, or the arrow keys").focusable(true)
        .w(side).h((side * 0.72).round()).focus_ring(2.0, 2.0, t.focus).pixels_fit(plane, SurfaceFit::Fill).image_filter(ImageFilter::Linear)
        .child(el().w_full().h_full().shape_with(move |[w, h], _| {
            let (x, y) = ((w * sat).floor(), (h * (1.0 - val)).floor());
            Shape::new().rect([x - 7.0, y - 1.0, 4.0, 2.0], mark).rect([x + 3.0, y - 1.0, 4.0, 2.0], mark).rect([x - 1.0, y - 7.0, 2.0, 4.0], mark).rect([x - 1.0, y + 3.0, 2.0, 4.0], mark)
        }))
        .on_drag(move |s: &mut State, d: &mut Drag, _: &mut Tx| if d.w > 0.0 && d.h > 0.0 { move_to(s, d.x / d.w, d.y / d.h) })
        .on_key(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let (dx, dy) = match ev.key { Key::Left => (-0.02, 0.0), Key::Right => (0.02, 0.0), Key::Up => (0.0, -0.02), Key::Down => (0.0, 0.02), _ => return false };
            move_to(s, sat + dx, 1.0 - val + dy);
            true
        });
    let rail = |name: &str, what: &str, said: String, at: f32, colours: Vec<rune::Color>, set: fn(&mut Hand, f32), step: f32| {
        let line = t.ink;
        el().key(format!("{key}-{what}")).role("slider").label(format!("{name}: {said}")).help(format!("{name}. Drag, or the arrow keys")).focusable(true).w(side).h(22.0).focus_ring(2.0, 2.0, t.focus)
            .shape_with(move |[w, h], _| {
                let step = w / colours.len() as f32;
                let shape = colours.iter().enumerate().fold(Shape::new(), |shape, (i, c)| shape.rect([(i as f32 * step).floor(), 4.0, step.ceil() + 1.0, h - 8.0], *c));
                shape.rect([((w - 6.0) * at).floor(), 0.0, 6.0, h], line)
            })
            .on_drag(move |s: &mut State, d: &mut Drag, _: &mut Tx| if d.w > 0.0 { set(get(s), (d.x / d.w).clamp(0.0, 1.0)) })
            .on_key(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
                let by = match ev.key { Key::Left | Key::Down => -step, Key::Right | Key::Up => step, _ => return false };
                set(get(s), (at + by).clamp(0.0, 1.0));
                true
            })
    };
    let hues = (0..60).map(|i| ink(Rgba::from_hsv([i as f32 * 6.0, 1.0, 1.0], 1.0))).collect();
    let solid = { let mut c = h.colour(); c.0[3] = 1.0; c };
    let ground = Rgba::from_bytes([120, 120, 120, 255]);
    let alphas = (0..48).map(|i| ink(ground.mix(solid, i as f32 / 47.0))).collect();
    col().gap(8.0).child(plane)
        .child(rail("Hue", "hue", format!("{hue:.0} degrees"), hue / 360.0, hues, |h, v| { let ([_, s, x], a) = (h.hsv(), h.alpha()); h.put([v * 359.99, s, x], a) }, 1.0 / 180.0))
        .child(rail("Alpha", "alpha", format!("{:.0}%", alpha * 100.0), alpha, alphas, |h, v| { let hsv = h.hsv(); h.put(hsv, v) }, 0.02))
}

/// One way a colour is written: pressed, it is typed into.
fn writing(s: &State, t: &Theme, key: &str, h: &Hand, w: Writing, copy: bool, get: Get) -> El {
    let key = format!("{key}:{}", w.label());
    let open = h.typed.as_ref().filter(|(of, _)| *of == w).map(|(_, edit)| edit);
    let said = w.of(h.colour());
    let value = match open {
        Some(edit) => in_box(t, text_input(edit, t.mono_small).key(key.clone()).label(w.label()).color(t.ink).single_line().w_full().caret(t.accent_hi, t.focus.alpha(0.45))
            .on_edit(move |s: &mut State| get(s).field()).on_submit(move |s: &mut State, _| if get(s).wrong().is_none() { get(s).settle() })),
        None => {
            let name = key.clone();
            let field = el().key(key.clone()).role("button").label(format!("{}: {said}", w.label())).focusable(w != Writing::Linear).px(10.0).py(6.0).min_w(0.0).cut(t.paper_inset, if t.dark_paper { t.line_dim } else { t.ink_muted }).focus_ring(2.0, 2.0, t.focus)
                .child(text(said.clone()).font(t.mono_small).color(t.ink).truncate());
            // Light is only counted from the colour, not typed.
            if w == Writing::Linear { field } else { field.hot(t).help("Press to type another").on_press_tx(move |s: &mut State, tx: &mut Tx| { get(s).write(w); tx.focus(name.as_str(), true); }) }
        }
    };
    let line = row().w_full().gap(10.0).items_center().child(el().w(122.0).child(caption(t, w.label(), t.ink_muted))).child(value.grow(1.0).w(0.0));
    if !copy { return line; }
    let copied = s.bench.copied == w.label();
    line.child(small_button(t, format!("{key}-copy"), if copied { "Copied" } else { "Copy" }, &format!("Copy as {}", w.label())).on_press_tx(move |s: &mut State, tx: &mut Tx| {
        let c = s.bench.craft.hand.colour();
        s.bench.craft.keep(c);
        s.bench_copy(w.label(), w.of(c), tx);
    }))
}

fn colours(t: &Theme, key: &str, name: &str, all: &[Rgba]) -> El {
    let mut line = row().key(key.to_string()).role("group").label(name.to_string()).w_full().gap(6.0).flex_wrap();
    for (i, c) in all.iter().enumerate() {
        let c = *c;
        line = line.child(el().key(format!("{key}:{i}")).role("button").label(c.hex()).help(c.hex()).focusable(true).focus_ring(2.0, 2.0, t.focus).hot(t).child(swatch(t, c, 28.0)).on_press(move |s: &mut State| s.bench.craft.hand = Hand::new(c)));
    }
    line
}

fn colour(s: &State, t: &Theme, room: f32) -> El {
    let c = &s.bench.craft;
    let now = c.hand.colour();
    let plane = plane_of(s, &c.hand);
    let head = bar(t, vec![
        el().grow(1.0).min_w(160.0).child(text("Pick on the plane, type in any field, or take a colour from a picture.").font(t.body).color(t.ink_muted).w_full().wrap_anywhere()),
        button(t, "tool-keep", "Keep", false, true).help("Puts the colour beside the others below").on_press(|s: &mut State| { let c = s.bench.craft.hand.colour(); s.bench.craft.keep(c); }),
        when(!c.kept.is_empty() && s.root.is_some(), button(t, "tool-palette", "Keep as block", true, true)).help("Makes a design block of the category Palette from the kept colours").on_press_tx(|s: &mut State, tx| s.craft_palette(tx)),
    ]);
    let mut left = col().gap(14.0).child(hand(t, "tool-colour", &c.hand, &plane, 264.0, |s| &mut s.bench.craft.hand))
        .child(row().gap(12.0).items_center().child(swatch(t, now, 54.0)).child(col().gap(4.0)
            .child(text(format!("On white {}", short(now.contrast(Rgba::WHITE) as f64, 1))).font(t.small).color(t.ink_muted))
            .child(text(format!("On black {}", short(now.contrast(Rgba::from_bytes([0, 0, 0, 255])) as f64, 1))).font(t.small).color(t.ink_muted))
            .child(text("Text wants 4.5 or more").font(t.small).color(t.ink_muted))));
    if !c.kept.is_empty() { left = left.child(labelled(t, "Kept", colours(t, "tool-kept", "Kept colours", &c.kept)).w(264.0)); }
    let mut right = col().w_full().gap(7.0).role("group").label("Ways of writing");
    for w in Writing::ALL { right = right.child(writing(s, t, "tool-colour", &c.hand, w, true, |s| &mut s.bench.craft.hand)); }
    if let Some(wrong) = c.hand.wrong() { right = right.child(note(t, "tool-colour-error", wrong, true)); }
    let picture = match &c.looked {
        None => el(),
        Some(l) => col().w_full().gap(8.0)
            .child(text(format!("{}: press on it to take a colour", l.source.name)).font(t.small).color(t.ink_muted).truncate())
            .child(colours(t, "tool-found", "Main colours of the picture", &l.colours))
            .child(row().w_full().h(300.0).child(drawn(t, "tool-picture", "The picture", &l.pixels, l.picture.dimensions(), None)
                .on_drag(|s: &mut State, d: &mut Drag, _: &mut Tx| if d.w > 0.0 && d.h > 0.0 { s.craft_pixel(d.x / d.w, d.y / d.h) }))),
    };
    let right = right.child(row().pt(6.0).gap(8.0).child(open_button(s, t, "tool-open", Goes::Tool))).child(picture);
    let body = if room > 600.0 { row().w_full().gap(24.0).items_start().child(left).child(right.grow(1.0).w(0.0).min_w(0.0)) } else { col().w_full().gap(18.0).child(left).child(right) };
    sheet(t, vec![head, shown(t, "tool-colour-scroll", el().w_full().padding(16.0).child(body))])
}

fn plane_of(s: &State, h: &Hand) -> Rc<Pixels> {
    let hue = h.hsv()[0];
    s.bench.craft.plane.of(&[&hue.to_string()], || craft::plane(hue))
}

// ── Gradient ────────────────────────────────────────────────────────────────────────────────

fn gradient(s: &State, t: &Theme) -> El {
    let c = &s.bench.craft;
    let g = c.gradient();
    let size = c.gradient_size();
    let word = format!("{g:?}");
    let ground = [Rgba::from_bytes([92, 92, 92, 255]), Rgba::from_bytes([72, 72, 72, 255])];
    let strip: Vec<[rune::Color; 2]> = (0..128).map(|i| { let c = g.at(i as f32 / 127.0); let solid = Rgba([c.0[0], c.0[1], c.0[2], 1.0]); ground.map(|g| ink(g.mix(solid, c.0[3]))) }).collect();
    let places: Vec<f32> = g.stops.iter().map(|s| s.0).collect();
    let (at, here, all) = (c.stop, g.stops[c.stop].0, places.clone());
    let (dark, light, hot) = (t.ink, t.paper, t.accent);
    let stops = el().key("tool-stops").role("slider").label(format!("Colour {} of {} at {:.0}%", at + 1, all.len(), here * 100.0)).help("Press a mark to take its colour in hand, drag it to move it, press between marks for a new one").focusable(true).focus_ring(2.0, 2.0, t.focus)
        .w_full().h(44.0)
        .child(el().w_full().h(26.0).shape_with(move |[w, h], _| strip.iter().enumerate().fold(Shape::new(), |shape, (i, c)| {
            let (x, next) = ((w * i as f32 / 128.0).floor(), (w * (i + 1) as f32 / 128.0).floor());
            let k = i / 2 % 2;
            shape.rect([x, 0.0, next - x, h / 2.0], c[k]).rect([x, h / 2.0, next - x, h / 2.0], c[1 - k])
        })))
        .child(el().absolute(0.0, 0.0).w_full().h_full().shape_with(move |[w, _], _| places.iter().enumerate().fold(Shape::new(), |shape, (i, p)| {
            let x = (w * p).clamp(5.0, w - 5.0).floor();
            shape.rect([x - 5.0, 20.0, 10.0, 22.0], dark).rect([x - 3.0, 22.0, 6.0, 18.0], if i == at { hot } else { light })
        })))
        .on_drag(move |s: &mut State, d: &mut Drag, _: &mut Tx| {
            if d.w <= 0.0 { return; }
            let to = (d.x / d.w).clamp(0.0, 1.0);
            let c = &mut s.bench.craft;
            if d.phase == Phase::Down {
                let near = all.iter().enumerate().map(|(i, p)| (i, (p - to).abs() * d.w)).min_by(|a, b| a.1.total_cmp(&b.1));
                match near { Some((i, far)) if far < 9.0 => c.pick_stop(i), _ => c.add_stop(to) }
            } else if d.dx.abs() > 1.0 {
                let i = c.stop;
                c.set_gradient(|g| if let Some(stop) = g.stops.get_mut(i) { stop.0 = to });
            }
        })
        .on_key(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let c = &mut s.bench.craft;
            match ev.key {
                Key::Left | Key::Right => { let by = if ev.key == Key::Left { -0.01 } else { 0.01 }; c.set_gradient(|g| if let Some(stop) = g.stops.get_mut(at) { stop.0 = (stop.0 + by).clamp(0.0, 1.0) }) }
                Key::Up | Key::Down => { let n = c.gradient().stops.len(); c.pick_stop((at + if ev.key == Key::Up { 1 } else { n - 1 }) % n) }
                _ => return false,
            }
            true
        });
    let plane = plane_of(s, &c.tint);
    let set = vec![
        chosen(t, "Goes", "tool-spread", &Spread::ALL.map(|v| (v, v.label().to_string())), g.spread, |s, v| s.bench.craft.set_gradient(|g| g.spread = v)),
        if g.spread == Spread::Radial { el() } else { slide(t, "tool-angle", "Angle", format!("{:.0}", g.angle), g.angle / 360.0, 1.0 / 72.0, |s, v| s.bench.craft.set_gradient(|g| g.angle = (v * 360.0).round())) },
        chosen(t, "Bands", "tool-bands", &[0, 2, 3, 4, 6, 8, 16].map(|n| (n, if n == 0 { "Smooth".to_string() } else { n.to_string() })), g.bands, |s, v| s.bench.craft.set_gradient(|g| g.bands = v)),
        labelled(t, &format!("Colour {} of {}, at {:.0}%", at + 1, g.stops.len(), here * 100.0), hand(t, "tool-tint", &c.tint, &plane, SIDE - 34.0, |s| &mut s.bench.craft.tint)),
        writing(s, t, "tool-tint", &c.tint, Writing::Hex, false, |s| &mut s.bench.craft.tint),
        when(g.stops.len() > 2, button(t, "tool-stop-out", "Take this colour out", false, true)).on_press(|s: &mut State| s.bench.craft.drop_stop()),
        pair(field(t, &c.wide, "tool-wide", "Width", "512", |s| &mut s.bench.craft.wide), field(t, &c.high, "tool-high", "Height", "64", |s| &mut s.bench.craft.high)),
    ];
    let shown = match &size {
        Err(e) => note(t, "tool-gradient-error", e.clone(), true),
        Ok((w, h)) => {
            let k = (512.0 / *w.max(h) as f32).min(1.0);
            let small = (((*w as f32 * k) as u32).max(1), ((*h as f32 * k) as u32).max(1));
            let pixels = c.drawn_gradient.of(&[&word, &format!("{small:?}")], || craft::gradient_pixels(&g, small.0, small.1));
            drawn(t, "tool-gradient", "The gradient", &pixels, (*w, *h), None)
        }
    };
    let many = g.stops.len() > 8;
    let head = bar(t, vec![
        menu_button(s, t, "tool-gradients", "Start from", "Ready gradients", true), spacer(),
        copy_button(s, t, "css", "Copy CSS", true, |s| s.bench.craft.gradient().css()),
        copy_button(s, t, "gradient", "Copy C#", !many, |s| s.bench.craft.gradient().csharp().unwrap_or_default()).help("A Gradient of Unity, which takes 8 colours at most"),
        when(size.is_ok(), save_button(s, t)),
    ]);
    sheet(t, vec![head, beside(t, set, col().w_full().h_full().child(el().w_full().px(16.0).pt(14.0).pb(8.0).child(stops)).child(stage(t, shown)))])
}

// ── Noise ───────────────────────────────────────────────────────────────────────────────────

fn noise(s: &State, t: &Theme) -> El {
    let c = &s.bench.craft;
    let n = c.noise;
    let set = vec![
        chosen(t, "Kind", "tool-grain", &Grain::ALL.map(|v| (v, v.label().to_string())), n.grain, |s, v| s.bench.craft.noise.grain = v),
        note(t, "tool-grain-about", format!("{}.", n.grain.about()), false),
        chosen(t, "Shown as", "tool-shown", &[(Shown::Grey, "Grey".to_string()), (Shown::Alpha, "Alpha".to_string()), (Shown::Normal, "Normal map".to_string())], n.shown, State::set_noise_shown),
        slide(t, "tool-cells", "Cells along a side", n.cells.to_string(), (n.cells as f32 - 1.0) / 63.0, 1.0 / 63.0, |s, v| s.bench.craft.noise.cells = (v * 63.0).round() as u32 + 1),
        slide(t, "tool-layers", "Finer layers", n.layers.to_string(), (n.layers as f32 - 1.0) / 7.0, 1.0 / 7.0, |s, v| s.bench.craft.noise.layers = (v * 7.0).round() as u32 + 1),
        slide(t, "tool-rough", "How strong they are", format!("{:.0}%", n.keep * 100.0), n.keep, 0.05, |s, v| s.bench.craft.noise.keep = (v * 100.0).round() / 100.0),
        slide(t, "tool-contrast", "Contrast", format!("{:.1}", n.contrast), n.contrast / 4.0, 0.025, |s, v| s.bench.craft.noise.contrast = (v * 40.0).round() / 10.0),
        toggle(t, "tool-invert".into(), "Light and dark swapped", n.invert).on_press(|s: &mut State| s.bench.craft.noise.invert ^= true),
        chosen(t, "Size", "tool-side", &counted(&[128, 256, 512, 1024, 2048]), c.side, |s, v| s.bench.craft.side = v),
    ];
    let shown = match c.drawn.as_ref().filter(|d| d.of.starts_with("Noise")).map(|d| &d.result) {
        Some(Ok((p, pixels, _))) => drawn(t, "tool-noise", "The noise", pixels, p.dimensions(), None),
        _ => words(t, "Drawing...", t.ink_muted),
    };
    let head = bar(t, vec![
        text(format!("Seed {}", n.seed)).key("tool-seed").font(t.mono_small).color(t.ink_muted), button(t, "tool-another", "Another", false, true).help("The same kind with another seed").on_press(|s: &mut State| s.another_noise()), spacer(),
        when(!c.working(), save_button(s, t)),
    ]);
    sheet(t, vec![head, beside(t, set, col().w_full().h_full().child(stage(t, shown)).child(line_under(t, text("Repeats on every side without a seam.").font(t.small).color(t.ink_muted))))])
}

// ── Several files ───────────────────────────────────────────────────────────────────────────

/// The files a tool takes, each with what is said about it, and the buttons over them.
fn taken(s: &State, t: &Theme, i: usize, what: &str, said: impl Fn(usize) -> (String, String, bool)) -> El {
    let list = &s.bench.craft.sources[i];
    if list.is_empty() {
        return empty(t, "tool-none-taken", &format!("No {what} yet"), "Press \"Add...\": files of the project, or any from this computer. They are only read.", true);
    }
    let mut out = col().key("tool-taken").role("list").label(what.to_string()).w_full();
    for (at, f) in list.iter().take(s.bench.shown).enumerate() {
        let (to, words, wrong) = said(at);
        out = out.child(row().key(format!("tool-taken:{at}")).role("listitem").w_full().min_h(34.0).px(16.0).py(4.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
            .child(col().grow(1.0).w(0.0).min_w(0.0).gap(2.0).child(text(f.name.clone()).font(t.body).color(t.ink).truncate())
                .children((!to.is_empty()).then(|| text(format!("to {to}")).font(t.small).color(t.ink_muted).truncate_head())))
            .child(text(words).font(t.small).color(if wrong { t.paper_danger } else { t.ink_muted }))
            .child(small_button(t, format!("tool-drop:{at}"), "x", &format!("Take {} off the list", f.name)).on_press(move |s: &mut State| { s.bench.craft.sources[i].remove(at); })));
    }
    shown(t, "tool-taken-scroll", out.children(more(s, t, list.len())))
}

fn add_buttons(s: &State, t: &Theme, i: usize) -> Vec<El> {
    vec![
        when(s.root.is_some(), button(t, "tool-add", "Add...", false, true)).help("Files of the project, or from the disk").on_press(|s: &mut State| s.ask_tool_file(Goes::Tool)),
        when(!s.bench.craft.sources[i].is_empty(), button(t, "tool-clear", "Clear", false, true)).on_press(move |s: &mut State| s.bench.craft.sources[i].clear()),
        spacer(),
    ]
}

fn atlas(s: &State, t: &Theme) -> El {
    let c = &s.bench.craft;
    let p = c.packing;
    let set = vec![
        chosen(t, "Gap between pictures", "tool-gap", &counted(&[0, 1, 2, 4, 8]), p.gap, |s, v| s.bench.craft.packing.gap = v),
        chosen(t, "Edges repeated outwards", "tool-bleed", &counted(&[0, 1, 2, 4]), p.bleed, |s, v| s.bench.craft.packing.bleed = v),
        chosen(t, "Largest side", "tool-max", &counted(&[512, 1024, 2048, 4096]), p.max, |s, v| s.bench.craft.packing.max = v),
        toggle(t, "tool-trim".into(), "Cut clear borders", p.trim).on_press(|s: &mut State| s.bench.craft.packing.trim ^= true),
        toggle(t, "tool-even".into(), "Sides of 2, 4, 8, ... pixels", p.even).on_press(|s: &mut State| s.bench.craft.packing.even ^= true),
        labelled(t, &format!("{} pictures", c.sources[0].len()), col().w_full().children(c.sources[0].iter().take(60).enumerate().map(|(at, f)| row().w_full().min_h(36.0).gap(8.0).items_center()
            .child(el().grow(1.0).w(0.0).min_w(0.0).child(text(f.name.clone()).font(t.small).color(t.ink).truncate()))
            .child(small_button(t, format!("tool-drop:{at}"), "x", &format!("Take {} off the list", f.name)).on_press(move |s: &mut State| { s.bench.craft.sources[0].remove(at); }))))
            .children((c.sources[0].len() > 60).then(|| text(format!("and {} more", c.sources[0].len() - 60)).font(t.small).color(t.ink_muted)))).w_full(),
    ];
    let done = c.drawn.as_ref().filter(|d| d.of.starts_with("Packing")).map(|d| &d.result);
    let (right, fine) = match done {
        _ if c.sources[0].is_empty() => (empty(t, "tool-none-taken", "No pictures yet", "Press \"Add...\" and pick the sprites. The atlas is saved as a PNG, with the place of each sprite in a JSON file beside it.", true), false),
        Some(Ok((p, pixels, placed))) => {
            let used: u64 = placed.iter().map(|p| p.rect[2] as u64 * p.rect[3] as u64).sum();
            let said = format!("{} x {} pixels, {}% in use", p.width(), p.height(), used * 100 / (p.width() as u64 * p.height() as u64));
            let (w, h, line, rects) = (p.width() as f32, p.height() as f32, t.accent.alpha(0.8), placed.iter().map(|p| p.rect).collect::<Vec<_>>());
            let over = el().w_full().h_full().shape_with(move |[sw, sh], _| rects.iter().fold(Shape::new(), |shape, r| framed(shape, [r[0] as f32 * sw / w, r[1] as f32 * sh / h, r[2] as f32 * sw / w, r[3] as f32 * sh / h], 1.0, line)));
            (col().w_full().h_full().child(stage(t, drawn(t, "tool-atlas", "The atlas", pixels, p.dimensions(), Some(over)))).child(line_under(t, text(said).key("tool-atlas-size").font(t.body).color(t.ink_muted))), true)
        }
        Some(Err(e)) => (el().padding(16.0).child(note(t, "tool-atlas-error", e.clone(), true)), false),
        None => (stage(t, words(t, "Packing...", t.ink_muted)), false),
    };
    let mut head = add_buttons(s, t, 0);
    head.push(when(fine && !c.working(), save_button(s, t)));
    sheet(t, vec![bar(t, head), beside(t, set, right)])
}

/// The four sides of a rectangle.
fn framed(shape: Shape, [x, y, w, h]: [f32; 4], wide: f32, color: rune::Color) -> Shape {
    shape.rect([x, y, w, wide], color).rect([x, y + h - wide, w, wide], color).rect([x, y, wide, h], color).rect([x + w - wide, y, wide, h], color)
}

// ── Sprites ─────────────────────────────────────────────────────────────────────────────────

fn sprites(s: &State, t: &Theme) -> El {
    let c = &s.bench.craft;
    let Some(l) = &c.sheet else {
        return sheet(t, vec![bar(t, vec![open_button(s, t, "tool-open", Goes::Tool)]), empty(t, "tool-sheet-none", "Open a sprite sheet", "See it play, find its frames, and save them as pictures of their own.", true)]);
    };
    let cut = c.cutting();
    let frames = c.frames();
    let (a, b) = c.span();
    let now = c.frame.clamp(a, b.max(a));
    let n = |i: usize, key: &str, label: &str, get: Edit| field(t, &c.cut[i], key, label, "0", get);
    let names = if c.by_size { ["Frame width", "Frame height"] } else { ["Columns", "Rows"] };
    let mut set = vec![
        segments(t, "How the sheet is cut")
            .child(segment(t, "tool-cut:grid", "By number", !c.by_size).on_press(|s: &mut State| s.bench.craft.by_size = false))
            .child(segment(t, "tool-cut:size", "By size", c.by_size).on_press(|s: &mut State| s.bench.craft.by_size = true)),
        pair(n(0, "tool-cut-a", names[0], |s| &mut s.bench.craft.cut[0]), n(1, "tool-cut-b", names[1], |s| &mut s.bench.craft.cut[1])),
        pair(n(2, "tool-cut-left", "Margin left", |s| &mut s.bench.craft.cut[2]), n(3, "tool-cut-top", "Margin top", |s| &mut s.bench.craft.cut[3])),
        pair(n(4, "tool-cut-gap-x", "Gap across", |s| &mut s.bench.craft.cut[4]), n(5, "tool-cut-gap-y", "Gap down", |s| &mut s.bench.craft.cut[5])),
        slide(t, "tool-fps", "Frames a second", format!("{:.0}", c.fps), (c.fps - 1.0) / 59.0, 1.0 / 59.0, |s, v| s.bench.craft.fps = (v * 59.0).round() + 1.0),
        labelled(t, "What plays", row().gap(6.0).flex_wrap()
            .child(small_button(t, "tool-from".into(), "From here", "The shown frame is the first that plays").on_press(move |s: &mut State| s.bench.craft.range = Some((now, b.max(now)))))
            .child(small_button(t, "tool-to".into(), "To here", "The shown frame is the last that plays").on_press(move |s: &mut State| s.bench.craft.range = Some((a.min(now), now))))
            .child(small_button(t, "tool-whole".into(), "All", "Every frame plays").on_press(|s: &mut State| s.bench.craft.range = None))),
    ];
    if let Err(e) = &cut { set.insert(4, note(t, "tool-cut-error", e.clone(), true)); }
    let size = l.picture.dimensions();
    let top = match frames.get(now) {
        Some(frame) => {
            let pixels = c.shot.of(&[&l.source.path.to_string_lossy(), &format!("{frame:?}")], || craft::frame_pixels(&l.picture, *frame));
            drawn(t, "tool-frame", &format!("Frame {now}"), &pixels, (frame[2], frame[3]), None)
        }
        None => words(t, "No frame fits on the sheet.", t.ink_muted),
    };
    let over = {
        let (w, h, quiet, hot, all) = (size.0 as f32, size.1 as f32, t.accent.alpha(0.45), t.warn, frames.clone());
        el().w_full().h_full().shape_with(move |[sw, sh], _| {
            let place = |r: &[u32; 4]| [r[0] as f32 * sw / w, r[1] as f32 * sh / h, r[2] as f32 * sw / w, r[3] as f32 * sh / h];
            let shape = all.iter().enumerate().filter(|(i, _)| (a..=b).contains(i)).fold(Shape::new(), |shape, (_, r)| framed(shape, place(r), 1.0, quiet));
            match all.get(now) { Some(r) => framed(shape, place(r), 2.0, hot), None => shape }
        })
    };
    let all = frames.clone();
    let whole = drawn(t, "tool-sheet", "The sheet", &l.pixels, size, Some(over)).help("Press a frame to see it").on_drag(move |s: &mut State, d: &mut Drag, _: &mut Tx| {
        if d.w <= 0.0 || d.h <= 0.0 { return; }
        let (x, y) = (d.x / d.w * size.0 as f32, d.y / d.h * size.1 as f32);
        if let Some(i) = all.iter().position(|r| x >= r[0] as f32 && y >= r[1] as f32 && x < (r[0] + r[2]) as f32 && y < (r[1] + r[3]) as f32) {
            let c = &mut s.bench.craft;
            (c.frame, c.playing) = (i, false);
            if let Some((a, b)) = c.range && !(a..=b).contains(&i) { c.range = None; }
        }
    });
    let some = !frames.is_empty();
    let head = bar(t, vec![
        open_button(s, t, "tool-open", Goes::Tool),
        el().shrink().min_w(0.0).child(text(l.source.name.clone()).font(t.strong).color(t.ink).truncate()), spacer(),
        when(some, icon_button(t, "tool-frame-back", "The frame before", icon(icons::CHEVRON_LEFT, (3.0, 5.0), 2.0, t.ink), true)).on_press(|s: &mut State| { s.bench.craft.playing = false; s.bench.craft.step(-1); }),
        when(some, button(t, "tool-play", if c.playing { "Stop" } else { "Play" }, true, true)).on_press(|s: &mut State| s.bench.craft.playing ^= true),
        when(some, icon_button(t, "tool-frame-next", "The next frame", icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 2.0, t.ink), true)).on_press(|s: &mut State| { s.bench.craft.playing = false; s.bench.craft.step(1); }),
        when(some && s.root.is_some() && !c.working(), button(t, "tool-frames-save", "Save frames...", false, true)).help("Each frame that plays as a PNG of its own, in a folder beside the sheet").on_press(|s: &mut State| s.save_frames()),
    ]);
    let said = match &cut { Ok(k) if some => format!("Frame {now} of {}, {} x {} pixels. {a} to {b} play.", frames.len(), k.cell[0], k.cell[1]), _ => format!("{} x {} pixels", size.0, size.1) };
    let right = col().w_full().h_full().child(stage(t, top)).child(stage(t, whole).border_sides([1.0, 0.0, 0.0, 0.0], t.edge)).child(line_under(t, text(said).key("tool-frame-said").font(t.body).color(t.ink_muted)));
    sheet(t, vec![head, beside(t, set, right)])
}

// ── Other files of the same ─────────────────────────────────────────────────────────────────

fn resize(s: &State, t: &Theme) -> El {
    let c = &s.bench.craft;
    let to = number(&c.size.text);
    let targets = s.craft_targets();
    let fine = targets.is_ok() && to.is_some_and(|v| v > 0.0) && !c.sources[1].is_empty() && !c.working();
    let formats: Vec<(Option<Format>, String)> = std::iter::once((None, "As it is".to_string())).chain(Format::ALL.map(|f| (Some(f), f.label().to_string()))).collect();
    let set = vec![
        chosen(t, "Size by", "tool-fit", &Fit::ALL.map(|f| (f, f.label().to_string())), c.fit, |s, v| s.bench.craft.fit = v),
        field(t, &c.size, "tool-size", if c.fit == Fit::Percent { "Percent" } else { "Pixels" }, "50", |s| &mut s.bench.craft.size),
        toggle(t, "tool-sharp".into(), "Pixel art: keep hard edges", c.sharp).on_press(|s: &mut State| s.bench.craft.sharp ^= true),
        chosen(t, "Format", "tool-format", &formats, c.format, |s, v| s.bench.craft.format = v),
        field(t, &c.out[0].1, "tool-end", "End of the new names", "-small", |s| &mut s.bench.craft.out[0].1),
        field(t, &c.out[0].0, "tool-into", "Folder", "beside the old ones", |s| &mut s.bench.craft.out[0].0),
    ];
    let mut head = add_buttons(s, t, 1);
    head.push(when(fine, button(t, "tool-batch", if c.working() { "Making..." } else { "Make..." }, true, true)).help("Shows the new files before any is written").on_press(|s: &mut State| s.craft_batch()));
    let said = |i: usize| {
        let from = c.sources[1][i].size;
        let path = targets.as_ref().ok().and_then(|t| t.get(i)).map(|(_, to)| slashed(to)).unwrap_or_default();
        match (from, to) {
            (None, _) => (path, "cannot be read".to_string(), true),
            (Some((w, h)), None) => (path, format!("{w} x {h}"), false),
            (Some((w, h)), Some(to)) => match c.fit.size((w, h), to) {
                Ok((nw, nh)) => (path, format!("{w} x {h}, then {nw} x {nh}"), false),
                Err(e) => (path, e, true),
            },
        }
    };
    sheet(t, vec![bar(t, head), beside(t, set, col().w_full().h_full().child(taken(s, t, 1, "pictures", said)).children(targets.as_ref().err().map(|e| line_under(t, note(t, "tool-batch-error", e.clone(), true)))))])
}

fn sounds(s: &State, t: &Theme) -> El {
    let c = &s.bench.craft;
    let m = c.make;
    let targets = s.craft_targets();
    let rates: Vec<(Option<u32>, String)> = vec![(None, "As it is".into()), (Some(48000), "48000".into()), (Some(44100), "44100".into()), (Some(22050), "22050".into()), (Some(11025), "11025".into())];
    let set = vec![
        chosen(t, "Into", "tool-kind", &Kind::ALL.map(|k| (k, k.label().to_string())), m.kind, |s, v| s.bench.craft.make.kind = v),
        chosen(t, "Frames a second", "tool-rate", &rates, m.rate, |s, v| s.bench.craft.make.rate = v),
        toggle(t, "tool-mono".into(), "One channel", m.mono).on_press(|s: &mut State| s.bench.craft.make.mono ^= true),
        toggle(t, "tool-level".into(), "Loudest place to -1 dB", m.level).on_press(|s: &mut State| s.bench.craft.make.level ^= true),
        toggle(t, "tool-silence".into(), "Cut silence at both ends", m.trim).on_press(|s: &mut State| s.bench.craft.make.trim ^= true),
        field(t, &c.out[1].1, "tool-end", "End of the new names", "-new", |s| &mut s.bench.craft.out[1].1),
        field(t, &c.out[1].0, "tool-into", "Folder", "beside the old ones", |s| &mut s.bench.craft.out[1].0),
        note(t, "tool-sounds-about", "WAV, OGG, MP3, FLAC, AIFF and M4A are read. MP3 is not written: Unity and FMOD compress WAV themselves.".to_string(), false),
    ];
    let mut head = add_buttons(s, t, 2);
    head.push(when(targets.is_ok() && !c.sources[2].is_empty() && !c.working(), button(t, "tool-batch", if c.working() { "Making..." } else { "Make..." }, true, true)).help("Shows the new files before any is written").on_press(|s: &mut State| s.craft_batch()));
    let said = |i: usize| (targets.as_ref().ok().and_then(|t| t.get(i)).map(|(_, to)| slashed(to)).unwrap_or_default(), String::new(), false);
    sheet(t, vec![bar(t, head), beside(t, set, col().w_full().h_full().child(taken(s, t, 2, "sounds", said)).children(targets.as_ref().err().map(|e| line_under(t, note(t, "tool-batch-error", e.clone(), true)))))])
}

fn rename(s: &State, t: &Theme) -> El {
    let c = &s.bench.craft;
    let n = &c.naming;
    let plan = c.renames();
    let dir = if c.dir.as_os_str().is_empty() { "The project folder".to_string() } else { slashed(&c.dir) };
    let locked = s.locked(&c.dir);
    let changed = plan.as_ref().map_or(0, |p| p.iter().filter(|(a, b)| a != b).count());
    let set = vec![
        field(t, &c.only, "tool-only", "Only files with", "every file", |s| &mut s.bench.craft.only),
        field(t, &c.rule[0], "tool-find", if n.regex { "Find (expression)" } else { "Find" }, "nothing", |s| &mut s.bench.craft.rule[0]),
        field(t, &c.rule[1], "tool-put", "Put in its place", "nothing", |s| &mut s.bench.craft.rule[1]),
        toggle(t, "tool-as-regex".into(), "Find is a regular expression", n.regex).on_press(|s: &mut State| s.bench.craft.naming.regex ^= true),
        chosen(t, "Letters", "tool-case", &Case::ALL.map(|v| (v, v.label().to_string())), n.case, |s, v| s.bench.craft.naming.case = v),
        pair(field(t, &c.rule[2], "tool-before", "Before", "sfx_", |s| &mut s.bench.craft.rule[2]), field(t, &c.rule[3], "tool-after", "After", "_", |s| &mut s.bench.craft.rule[3])),
        chosen(t, "Number at the end", "tool-digits", &[(0, "None".to_string()), (1, "1".to_string()), (2, "01".to_string()), (3, "001".to_string())], n.digits, |s, v| s.bench.craft.naming.digits = v),
    ];
    let mut list = col().key("tool-names").role("list").label("Names").w_full();
    let mut under = None;
    match &plan {
        Err(e) => {
            under = Some(line_under(t, note(t, "tool-names-error", e.clone(), true)));
            for name in c.named().iter().take(s.bench.shown) { list = list.child(el().px(16.0).py(6.0).child(text(name.clone()).font(t.mono_small).color(t.ink_muted).truncate())); }
        }
        Ok(plan) => {
            for (i, (old, new)) in plan.iter().take(s.bench.shown).enumerate() {
                let same = old == new;
                list = list.child(row().key(format!("tool-name:{i}")).role("listitem").w_full().min_h(28.0).px(16.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
                    .child(el().grow(1.0).w(0.0).min_w(0.0).child(text(old.clone()).font(t.mono_small).color(if same { t.ink_muted } else { t.ink }).truncate()))
                    .child(el().grow(1.0).w(0.0).min_w(0.0).child(text(if same { "stays".to_string() } else { new.clone() }).font(t.mono_small).color(if same { t.ink_muted } else { t.paper_good }).truncate())));
            }
            list = list.children(more(s, t, plan.len()));
        }
    }
    if c.names.is_empty() { list = empty(t, "tool-names-none", "No files here", "Pick a folder of the project. Extensions stay, links of tasks and blocks follow, and nothing is replaced.", true); }
    let head = bar(t, vec![
        when(s.root.is_some(), button(t, "tool-dir", "Folder...", false, true)).on_press(|s: &mut State| s.ask_names_dir()),
        el().shrink().min_w(0.0).child(text(dir).key("tool-dir-name").font(t.strong).color(t.ink).truncate_head()), spacer(),
        when(changed > 0 && !locked, button(t, "tool-rename", &if changed == 1 { "Rename 1 file".to_string() } else { format!("Rename {changed} files") }, true, true)).help("To the names shown").on_press(|s: &mut State| s.rename_files()),
    ]);
    sheet(t, vec![head, beside(t, set, col().w_full().h_full().child(shown(t, "tool-names-scroll", list)).children(under))])
}

// ── Numbers ─────────────────────────────────────────────────────────────────────────────────

fn units(s: &State, t: &Theme) -> El {
    let c = &s.bench.craft;
    let units = c.measure.units();
    let from = c.unit.min(units.len() - 1);
    let mut measures = segments(t, "What is measured");
    for m in Measure::ALL { measures = measures.child(segment(t, &format!("tool-measure:{}", m.label()), m.label(), c.measure == m).on_press(move |s: &mut State| { s.bench.craft.measure = m; s.bench.craft.unit = 0; })); }
    let scale: [(&str, &str, &str, Edit); 6] = [
        ("tool-scale-pixels", "Pixels in a unit", "100", |s| &mut s.bench.craft.scale[0]), ("tool-scale-tile", "Units in a tile", "1", |s| &mut s.bench.craft.scale[1]),
        ("tool-scale-metres", "Metres in a unit", "1", |s| &mut s.bench.craft.scale[2]), ("tool-scale-fps", "Frames a second", "60", |s| &mut s.bench.craft.scale[3]),
        ("tool-scale-fixed", "Fixed step, seconds", "0.02", |s| &mut s.bench.craft.scale[4]), ("tool-scale-bpm", "Beats a minute", "120", |s| &mut s.bench.craft.scale[5]),
    ];
    let mut set = vec![field(t, &c.amount, "tool-amount", units[from].0, "1", |s| &mut s.bench.craft.amount), note(t, "tool-amount-about", "Also 3/4 or 2*16. Press a line at the right to type in that unit.".to_string(), false)];
    for (i, (key, label, hint, get)) in scale.into_iter().enumerate() { set.push(field(t, &c.scale[i], key, label, hint, get)); }
    let mut list = col().key("tool-units").role("listbox").label("In other units").w_full();
    match number(&c.amount.text) {
        None => list = el().padding(16.0).child(note(t, "tool-amount-error", "Type a number.".to_string(), true)),
        Some(v) => for (i, (name, v)) in c.measure.all(v, from, &c.scale()).into_iter().enumerate() {
            let said = short(v, 4);
            let copy = said.clone();
            list = list.child(row().key(format!("tool-unit:{name}")).role("option").label(format!("{said} {name}")).checked(i == from).focusable(true).w_full().min_h(42.0).px(16.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
                .fill(if i == from { t.paper_line } else { t.paper_line.alpha(0.0) }).hover_fill(t.paper_line).focus_ring(2.0, -2.0, t.focus)
                .child(el().w(150.0).child(text(name).font(t.body).color(t.ink_muted))).child(el().grow(1.0).w(0.0).min_w(0.0).child(text(said).font(t.mono).color(t.ink).truncate()))
                .child(small_button(t, format!("tool-unit-copy:{name}"), if s.bench.copied == name { "Copied" } else { "Copy" }, "Copy the number").on_press_tx(move |s: &mut State, tx: &mut Tx| s.bench_copy(name, copy.clone(), tx)))
                .on_press_tx({ let said = short(v, 6); move |s: &mut State, tx: &mut Tx| { let c = &mut s.bench.craft; (c.unit, c.amount) = (i, TextEdit::new(&said)); tx.focus("tool-amount", true); } }));
        },
    }
    sheet(t, vec![bar(t, vec![measures]), beside(t, set, shown(t, "tool-units-scroll", list))])
}

fn vectors(s: &State, t: &Theme, room: f32) -> El {
    let c = &s.bench.craft;
    let set = vec![
        field(t, &c.a, "tool-a", "A", "0, 0", |s| &mut s.bench.craft.a), field(t, &c.b, "tool-b", "B", "3, 4, 0", |s| &mut s.bench.craft.b),
        pair(field(t, &c.t, "tool-t", "t", "0.5", |s| &mut s.bench.craft.t), field(t, &c.cell, "tool-cell", "Size of a cell", "1", |s| &mut s.bench.craft.cell)),
        field(t, &c.euler, "tool-euler", "Rotation in degrees", "0, 90, 0", |s| &mut s.bench.craft.euler),
    ];
    let v = |v: V3| format!("{}, {}, {}", short(v[0], 4), short(v[1], 4), short(v[2], 4));
    let mut list = col().key("tool-answers").role("list").label("What they give").w_full();
    let mut lines: Vec<(&'static str, String, String)> = Vec::new();
    let both = vector(&c.a.text).zip(vector(&c.b.text));
    match (both, number(&c.t.text), number(&c.cell.text)) {
        (Some((a, b)), Some(at), Some(cell)) => for (name, said, code) in between(a, b, at, cell) {
            let said = match said { Said::Number(n) => short(n, 4), Said::Vector(p) => v(p), Said::None => "none".to_string() };
            lines.push((name, said, code.to_string()));
        },
        _ => list = list.child(el().padding(16.0).child(note(t, "tool-vector-error", "A vector is two or three numbers, such as 1.5, 0, -3. t and the cell are one number each.".to_string(), true))),
    }
    if let Some(e) = vector(&c.euler.text) {
        let q = quaternion(e);
        lines.push(("Quaternion", q.map(|v| short(v, 5)).join(", "), format!("new Quaternion({})", q.map(|v| format!("{}f", short(v, 5))).join(", "))));
    }
    for (name, said, code) in lines {
        let copy = said.clone();
        let mut line = row().key(format!("tool-answer:{name}")).role("listitem").label(format!("{name}: {said}")).w_full().min_h(36.0).px(16.0).py(5.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
            .child(el().w(150.0).child(text(name).font(t.body).color(t.ink_muted))).child(el().grow(1.0).w(0.0).min_w(0.0).child(text(said).font(t.mono_small).color(t.ink).w_full().wrap_anywhere()));
        if room > 820.0 { line = line.child(el().grow(1.0).w(0.0).min_w(0.0).child(text(code).font(t.mono_small).color(t.ink_muted).truncate())); }
        list = list.child(line.child(small_button(t, format!("tool-answer-copy:{name}"), if s.bench.copied == name { "Copied" } else { "Copy" }, "Copy the answer").on_press_tx(move |s: &mut State, tx: &mut Tx| s.bench_copy(name, copy.clone(), tx))));
    }
    let mut set = set;
    if let Some((a, b)) = both {
        // The two seen from the front: x to the right, y up.
        let most = [a[0], a[1], b[0], b[1]].into_iter().fold(0.0f64, |m, v| m.max(v.abs())).max(1e-9) as f32;
        let (grid, one, other) = (t.ink_muted.alpha(0.5), t.accent, t.paper_warn);
        set.push(labelled(t, "Seen from the front", el().key("tool-plot").role("img").label("A and B as arrows").size(SIDE - 34.0, 180.0).shape_with(move |[w, h], _| {
            let (x, y, k) = (w / 2.0, h / 2.0, (w.min(h) / 2.0 - 8.0) / most);
            let at = |p: V3| [x + p[0] as f32 * k, y - p[1] as f32 * k];
            let shape = Shape::new().rect([0.0, y.floor(), w, 1.0], grid).rect([x.floor(), 0.0, 1.0, h], grid);
            [(a, one), (b, other)].into_iter().fold(shape, |shape, (p, color)| { let [px, py] = at(p); shape.stroke(vec![[x, y], [px, py]], 2.0, color).rect([px - 3.0, py - 3.0, 6.0, 6.0], color) })
        })));
        set.push(row().gap(14.0).child(text("A").font(t.strong).color(t.accent)).child(text("B").font(t.strong).color(t.paper_warn)));
    }
    sheet(t, vec![beside(t, set, shown(t, "tool-answers-scroll", list))])
}
