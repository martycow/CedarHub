//! The media of the project: its folders, the tiles of one, and the viewer of one file with
//! what is known about it. The viewer also shows a file opened in Project Files.

use std::path::{Path, PathBuf};

use rune::{Align, Cursor, Drag, El, ImageFilter, Key, KeyEvent, PayloadHover, PayloadHoverPhase, Phase, ScrollSpec, SurfaceFit, Tx, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;

use super::icons::{self, icon};
use super::kit::{Item, boxed_input, button, caption, choice, empty, icon_button, in_box, menu, menu_button, more_button, segment, segments, small_button, tag_chip};
use super::shell;
use super::sprites::sprite;
use super::theme::{Cut, Theme};
use super::view::{bars, busy, game_badge, path_key, track};
use crate::app::{Asset, AssetKind, Busy, MediaDrag, State, Tab};
use crate::media::{Kind, Sort};
use crate::model::View;

/// Minutes and seconds of a clip time.
fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// Play / pause, the time, a bar to seek on and Loop, for a sound or a video.
fn player_controls(t: &Theme, p: &rune::Player) -> El {
    let (time, duration) = (p.time(), p.duration());
    let done = duration.filter(|d| *d > 0.0).map_or(0.0, |d| (time / d).clamp(0.0, 1.0)) as f32;
    let state = match p.state() {
        rune::PlayerState::Loading => "Loading".to_string(),
        rune::PlayerState::Failed(e) => format!("Cannot play: {e}"),
        rune::PlayerState::Ended => "Ended".to_string(),
        rune::PlayerState::Playing => "Playing".to_string(),
        rune::PlayerState::Ready => "Paused".to_string(),
        _ => String::new(),
    };
    let bar = row().key("player-bar").role("slider").label("Position in the clip").help("Press or drag to move through the clip").focusable(true)
        .grow(1.0).min_w(0.0).h(34.0).items_center().focus_ring(2.0, 2.0, t.focus)
        .child(row().w_full().h(10.0).fill(t.paper_line)
            .child(el().grow(done.max(0.0001)).w(0.0).h_full().fill(t.accent))
            .child(el().grow((1.0 - done).max(0.0001)).w(0.0).h_full()))
        .on_drag(|s: &mut State, d: &mut Drag, _: &mut Tx| if d.w > 0.0 { s.player_seek(d.x / d.w) });
    row().w_full().gap(12.0).items_center()
        .child(button(t, "player-play", if p.is_playing() { "Pause" } else { "Play" }, true, true).min_w(84.0).autofocus().on_press(|s: &mut State| s.player_toggle()))
        .child(text(format!("{} / {}", clock(time), duration.map_or("-:--".to_string(), clock))).key("player-time").font(t.mono).color(t.ink))
        .child(bar)
        .child(choice(t, "player-loop".to_string(), "Loop", p.looping()).role("checkbox").h(34.0).on_press(|s: &mut State| s.player_loop()))
        .child(el().w(90.0).child(text(state).key("player-state").font(t.small).color(t.ink_muted).truncate()))
}

/// The folders on the way to `rel`, each a press away.
fn crumbs(s: &State, t: &Theme, rel: &Path) -> El {
    let mut line = row().key("media-crumbs").shrink().min_w(0.0).gap(6.0).items_center();
    let mut at = PathBuf::new();
    let root = s.root.as_ref().map(|r| r.name()).unwrap_or_default();
    let parts = std::iter::once((PathBuf::new(), root)).chain(rel.components().map(|c| {
        at.push(c);
        (at.clone(), c.as_os_str().to_string_lossy().into_owned())
    }));
    for (i, (dir, name)) in parts.enumerate() {
        if i > 0 {
            line = line.child(text("/").font(t.small).color(t.ink_muted));
        }
        line = line.child(el().key(path_key("media-crumb", &dir)).role("link").label(format!("Show the folder {name}")).focusable(true).shrink().min_w(0.0).focus_ring(2.0, 2.0, t.focus)
            .child(text(name).font(t.small).color(t.ink_muted).truncate())
            .on_press(move |s: &mut State| { s.set_tab(Tab::Media); s.open_media_dir(&dir) }));
    }
    line
}

/// Whether the folders give way to the open file: it gets the room in Media.
pub fn alone(s: &State) -> bool {
    s.media_view && s.asset.is_some()
}

/// What the open file can be sent to, and the busy line while it is on its way.
fn exits(s: &State, t: &Theme) -> Vec<El> {
    let mut out = Vec::new();
    if s.to_blender_busy.is_some() {
        out.push(el().w(250.0).child(busy(s, t, "asset-to-blender-busy", Busy::Blender, "Importing into Blender", "", t.ink_muted)));
    } else if s.can_send_to_blender() {
        out.push(button(t, "asset-to-blender", "To Blender", false, true).px(12.0).help("Import this model into the scene open in Blender, through its MCP server. Asks first.").on_press(|s: &mut State| s.ask_to_blender()));
    }
    if s.can_send_to_unity() {
        out.push(button(t, "asset-to-unity", "Export to Unity", true, true).px(12.0).help("Copy this file into Assets/CedarHub of the Unity project. Asks first; nothing is replaced.").on_press(|s: &mut State| s.ask_to_unity()));
    }
    out
}

pub fn asset_menu(s: &State, t: &Theme) -> El {
    let Some(a) = &s.asset else { return el() };
    let mut items = Vec::new();
    if matches!(a.kind, AssetKind::Image(_)) {
        items.push(Item::new("asset-colors", "Colours of the picture...", |s, _| s.ask_swatches()));
        items.push(Item::new("asset-vary", "Like this one, but...", |s, _| s.ask_variation()));
    }
    items.push(Item::new("asset-open-outside", format!("Open in the application {} has for it", crate::paths::SYSTEM), |s, tx| s.open_outside(tx)));
    if !s.locked(&a.rel) {
        items.push(Item::new("asset-delete", "Delete...", |s, _| s.ask_delete_asset()).danger());
    }
    menu(t, "asset-more", "More", Align::End, items)
}

/// The viewer of a file that is not text: a picture, a sound, a video or a 3D model.
pub fn asset_panel(s: &State, a: &Asset, t: &Theme) -> El {
    let (back, back_help) = match s.tab {
        Tab::Media => ("Back", "Back to the folder"),
        Tab::Generate => ("Close", "Close this file; the form and the list stay"),
        _ => ("Close", "Close this file"),
    };
    let width = shell::content_width(s, t) - if s.tab == Tab::Media && alone(s) { 0.0 } else { s.settings.tree_width as f32 + 14.0 };
    let folder = a.rel.parent().unwrap_or(Path::new(""));
    let mut header = row().w_full().min_h(58.0).px(16.0).py(8.0).gap(10.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
        .child(row().key("asset-close").role("button").label(back_help).help(back_help).focusable(true)
            .h(34.0).pl(10.0).pr(14.0).gap(8.0).items_center().cut(t.paper_inset, t.edge).hot(t).focus_ring(2.0, 2.0, t.focus)
            .child(icon(icons::CHEVRON_LEFT, (3.0, 5.0), 2.0, t.ink)).child(text(back).font(t.strong).color(t.ink))
            .on_press(|s: &mut State| s.close_asset()))
        .child(col().grow(1.0).min_w(0.0).gap(1.0)
            .child(text(a.name.clone()).key("asset-name").font(t.card).color(if t.dark_paper { t.title } else { t.ink }).truncate())
            .child(crumbs(s, t, folder)));
    let mut facts = vec![("asset-bytes", "Size", crate::stats::size(a.bytes as u64))];
    let stage = |inner: El| col().w_full().grow(1.0).min_h(0.0).fill(t.paper_inset).child(inner);
    let body = match &a.kind {
        AssetKind::Image(image) => {
            facts.push(("asset-size", "Pixels", format!("{} x {}", a.size[0], a.size[1])));
            // Previous / Next walk the pictures of the same folder.
            if let Some((at, count)) = s.image_place().filter(|(_, count)| *count > 1) {
                header = header.child(icon_button(t, "asset-prev", "Previous picture in this folder (Left)", icon(icons::CHEVRON_LEFT, (3.0, 5.0), 2.0, t.ink), true).on_press_tx(|s: &mut State, tx| s.step_image(-1, tx)))
                    .child(text(format!("{} / {count}", at + 1)).key("asset-place").font(t.mono_small).color(t.ink_muted))
                    .child(icon_button(t, "asset-next", "Next picture in this folder (Right)", icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 2.0, t.ink), true).on_press_tx(|s: &mut State, tx| s.step_image(1, tx)));
            }
            // Small pictures are pixel art: scale them up without blur.
            let filter = if a.size[0].max(a.size[1]) <= 256 { ImageFilter::Nearest } else { ImageFilter::Linear };
            stage(col().w_full().grow(1.0).min_h(0.0).padding(16.0)
                .child(el().key("asset-image").role("img").label(a.name.clone()).focusable(true).focus_ring(2.0, 2.0, t.focus).w_full().grow(1.0).min_h(0.0)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(filter)
                    .on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                        Key::Left => { s.step_image(-1, tx); true }
                        Key::Right => { s.step_image(1, tx); true }
                        _ => false,
                    })))
        }
        AssetKind::Sound(p, _) => stage(col().key("asset-sound").w_full().grow(1.0).min_h(0.0).padding(24.0).gap(24.0).justify_center()
            .child(row().w_full().justify_center().a11y_hidden().gap(6.0).items_end()
                .children([3.0f32, 6.0, 4.0, 8.0, 5.0, 7.0, 3.0, 6.0, 9.0, 4.0, 6.0, 3.0].into_iter().map(|k| el().w(12.0).h(k * 12.0).fill(if p.is_playing() { t.accent } else { t.edge }))))
            .child(player_controls(t, p))),
        AssetKind::Video(p, _) => stage(col().key("asset-video").w_full().grow(1.0).min_h(0.0).padding(16.0).gap(12.0)
            .child(el().role("img").label(a.name.clone()).w_full().grow(1.0).min_h(0.0).fill(t.bar).video(p, SurfaceFit::Fit))
            .child(player_controls(t, p))),
        AssetKind::Model(m) => {
            let size = m.mesh.size();
            facts.push(("model-count", "Triangles", thousands(m.mesh.triangles.len())));
            facts.push(("model-points", "Points", thousands(m.mesh.positions.len())));
            facts.push(("model-size", "Dimensions", format!("{:.2} x {:.2} x {:.2}", size[0], size[1], size[2])));
            let step = |key: &str, art: El, help: &str| icon_button(t, key, help, art, true);
            let side = |key: &str, name: &str, yaw: f32, pitch: f32| {
                let on = (m.view.yaw - yaw).abs() < 0.001 && (m.view.pitch - pitch).abs() < 0.001;
                segment(t, key, name, on).on_press(move |s: &mut State| s.model_view(|v| View { yaw, pitch, ..v }))
            };
            stage(col().w_full().grow(1.0).min_h(0.0)
                .child(el().key("model-view").role("img").label(format!("{}, drag to turn", a.name)).help("Drag to turn the model").focusable(true)
                    .w_full().grow(1.0).min_h(0.0).cursor(Cursor::Grab).focus_ring(2.0, -2.0, t.focus)
                    .pixels_fit(&m.pixels, SurfaceFit::Fit).image_filter(ImageFilter::Linear)
                    .on_layout_tx(|s: &mut State, r, tx| s.model_size(r[2] * tx.scale(), r[3] * tx.scale()))
                    .on_drag(|s: &mut State, d: &mut Drag, _: &mut Tx| match d.phase {
                        Phase::Down => s.model_grab = s.asset.as_ref().and_then(|a| match &a.kind { AssetKind::Model(m) => Some(m.view), _ => None }).unwrap_or_default(),
                        phase => s.model_turn(d.dx * 0.012, d.dy * 0.012, phase == Phase::Up),
                    })
                    .on_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
                        let turn = match ev.key {
                            Key::Left => (-0.2, 0.0),
                            Key::Right => (0.2, 0.0),
                            Key::Up => (0.0, -0.2),
                            Key::Down => (0.0, 0.2),
                            _ => return false,
                        };
                        s.model_view(|v| v.turned(turn.0, turn.1));
                        true
                    }))
                .child(row().key("model-tools").role("toolbar").label("View of the model").w_full().px(12.0).py(10.0).gap(8.0).items_center().justify_center().flex_wrap()
                    .child(step("model-zoom-out", icons::art(icons::MINUS, 2.0, t.ink), "Zoom out").on_press(|s: &mut State| s.model_view(|v| v.zoomed(0.8))))
                    .child(el().w(50.0).center().child(text(format!("{:.0}%", m.view.zoom * 100.0)).key("model-zoom").font(t.mono).color(t.ink)))
                    .child(step("model-zoom-in", icon(icons::PLUS, (5.0, 5.0), 2.0, t.ink), "Zoom in").on_press(|s: &mut State| s.model_view(|v| v.zoomed(1.25))))
                    .child(segments(t, "Side of the model")
                        .child(side("model-front", "Front", 0.0, 0.0))
                        .child(side("model-side", "Side", std::f32::consts::FRAC_PI_2, 0.0))
                        .child(side("model-top", "Top", 0.0, 1.5)))
                    .child(button(t, "model-reset", "Reset", false, true).h(32.0).px(12.0).help("Back to the first view").on_press(|s: &mut State| s.model_view(|_| View::default())))))
        }
        AssetKind::Foreign => {
            let mut note = col().key("asset-foreign").w_full().grow(1.0).min_h(0.0).padding(24.0).gap(12.0).items_center().justify_center();
            if let Some(image) = s.thumb(&a.rel, t.scale) {
                note = note.child(el().key("asset-foreign-picture").role("img").label(a.name.clone()).w_full().grow(1.0).min_h(0.0).pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear));
            }
            let line = |words: &str| el().max_w(520.0).child(text(words.to_string()).font(t.body).color(t.ink_muted).align(Align::Center).wrap_anywhere());
            if s.blender_busy.is_some() {
                note = note.child(el().w_full().max_w(480.0).child(busy(s, t, "asset-blender-busy", Busy::Blender, "Blender is making a copy for the viewer", "", t.ink)));
            } else {
                note = note.child(line("CedarHub does not read this model format itself. It shows OBJ, STL, glTF and GLB."));
                if s.can_preview_with_blender() {
                    note = note
                        .child(line("Blender on this computer can convert it for the viewer. It runs without a window, runs no scripts from the file and does not change the file."))
                        .child(button(t, "asset-blender", "Preview with Blender", true, true).help("Run Blender without a window to show this model here").on_press(|s: &mut State| s.preview_with_blender()));
                } else if crate::blender::converts(&a.name) {
                    note = note.child(line("With Blender installed, CedarHub could show it here."));
                }
            }
            stage(note)
        }
    };
    header = header.children(exits(s, t))
        .child(icon_button(t, "asset-details", if s.details { "Hide the details" } else { "Show the details" }, icons::art(icons::PANEL, 2.0, if s.details { t.accent } else { t.ink }), true)
            .checked(s.details).on_press(|s: &mut State| s.details = !s.details))
        .child(more_button(s, t, "asset-more", "More: open outside, delete", true));
    // In a narrow place the details stand under the file, else beside it.
    let narrow = width < 620.0;
    let view = col().grow(1.0).min_w(0.0).min_h(0.0).child(body);
    let info = col().w_full().px(16.0).py(16.0).gap(18.0).child(details(s, t, &facts));
    let scroll = col().key("asset-info-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(info).scroll_bar_styled(bars(t, true));
    let body = if narrow {
        col().w_full().grow(1.0).min_h(0.0).child(view.w_full())
            .children(s.details.then(|| col().w_full().h(260.0).border_sides([1.0, 0.0, 0.0, 0.0], t.edge).child(scroll)))
    } else {
        row().w_full().grow(1.0).min_h(0.0).child(view.w(0.0).h_full())
            .children(s.details.then(|| col().w(290.0).h_full().border_sides([0.0, 0.0, 0.0, 1.0], t.edge).child(scroll)))
    };
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.paper, col().w_full().grow(1.0).min_h(0.0).child(header).child(body)))
}

/// `34098` as `34,098`.
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// What the project keeps about the file: stars, facts, tags, a description, what it was
/// generated from, comments. All of it is in the project database, not in the file.
fn details(s: &State, t: &Theme, facts: &[(&'static str, &'static str, String)]) -> El {
    let mut stars = row().key("asset-stars").role("group").label(format!("{} of 3 stars", s.asset_meta.rating)).gap(2.0).items_center();
    for n in 1..=crate::store::MAX_STARS {
        let on = s.asset_meta.rating >= n;
        stars = stars.child(el().key(format!("asset-star:{n}")).role("button").label(format!("{n} of 3 stars; the same again takes the stars away")).focusable(true)
            .size(30.0, 30.0).center().hover_brightness(1.2).focus_ring(2.0, 0.0, t.focus)
            .child(icon(icons::STAR, (7.0, 7.0), 3.0, if on { t.paper_warn } else { t.edge }))
            .on_press(move |s: &mut State| s.set_rating(n)));
    }
    let fact = |key: &'static str, name: &str, value: String| row().w_full().py(6.0).gap(8.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.paper_line)
        .child(text(name.to_string()).font(t.body).color(t.ink_muted)).child(spacer())
        .child(text(value).key(key).font(t.body).color(t.ink));
    let mut table = col().w_full();
    for (key, name, value) in facts {
        table = table.child(fact(key, name, value.clone()));
    }
    if !s.asset_created.is_empty() {
        table = table.child(fact("asset-created", "Created", s.asset_created.clone()));
    }
    let part = |name: &str, inner: El| col().w_full().gap(8.0).child(caption(t, name, t.ink_muted)).child(inner);
    let dirty = s.description_dirty();
    let description = col().w_full().gap(8.0)
        .child(row().w_full().h(22.0).items_center().child(caption(t, "Description", t.ink_muted)).child(spacer())
            .children(dirty.then(|| button(t, "asset-desc-save", "Save", true, true).label("Save the description").h(24.0).px(10.0).on_press(|s: &mut State| s.save_description()))))
        .child(col().w_full().min_h(88.0).max_h(200.0).px(10.0).py(8.0).cut(t.paper_inset, t.edge).scroll(ScrollSpec { stick_bottom: false })
            .child(text_input(&s.asset_desc, t.body).key("asset-desc").label("Description of this file").color(t.ink)
                .placeholder("What is in it, what it is for. Kept when you move on.".to_string(), t.ink_muted).w_full()
                .caret(t.accent_hi, t.focus.alpha(0.45))
                .on_edit(|s: &mut State| &mut s.asset_desc))
            .scroll_bar_styled(bars(t, true)));
    let mut info = col().key("asset-info").w_full().gap(18.0).child(stars).child(table).child(part("Tags", tags(s, t))).child(description);
    if let Some(ties) = s.asset.as_ref().and_then(|a| super::view::unity_ties(s, t, &a.rel)) {
        info = info.child(part("In Unity", ties));
    }
    if !s.asset_meta.prompt.is_empty() {
        info = info.child(part("Generated from", col().key("asset-generated").w_full().gap(6.0)
            .child(text(s.asset_meta.prompt.clone()).key("asset-prompt").font(t.body).color(t.ink).w_full().wrap_anywhere())
            .child(text(s.asset_meta.settings.clone()).key("asset-gen-settings").font(t.small).color(t.ink_muted).w_full().wrap_anywhere())));
    }
    // The history of a generated picture: what it was made from, and what was made from it.
    if !s.asset_meta.parent.is_empty() || !s.asset_children.is_empty() {
        let link = |key: String, path: &str| {
            let (go, name) = (PathBuf::from(path), path.rsplit('/').next().unwrap_or(path).to_string());
            row().key(key).role("link").label(format!("Open {path}")).help(path.to_string()).focusable(true)
                .w_full().min_h(30.0).px(10.0).items_center().cut(t.paper_inset, t.edge).hot(t).focus_ring(2.0, 2.0, t.focus)
                .child(text(name).font(t.body).color(t.ink).truncate())
                .on_press_tx(move |s: &mut State, tx| s.open_media(&go, tx))
        };
        let mut history = col().key("asset-history").w_full().gap(8.0);
        if !s.asset_meta.parent.is_empty() {
            history = history.child(caption(t, "Made from", t.ink_muted)).child(link("asset-parent".to_string(), &s.asset_meta.parent));
        }
        if !s.asset_children.is_empty() {
            history = history.child(caption(t, &format!("Variations ({})", s.asset_children.len()), t.ink_muted));
            for (i, path) in s.asset_children.iter().take(12).enumerate() {
                history = history.child(link(format!("asset-child:{i}"), path));
            }
        }
        info = info.child(history);
    }
    let mut comments = col().key("asset-comments").role("list").label("Comments").w_full().gap(8.0);
    for c in &s.asset_comments {
        let id = c.id;
        comments = comments.child(col().w_full().gap(2.0).px(10.0).py(6.0).border_sides([0.0, 0.0, 0.0, 2.0], t.edge)
            .child(row().w_full().items_center()
                .child(text(c.at.clone()).font(t.small).color(t.ink_muted))
                .child(spacer())
                .child(el().key(format!("comment-delete:{id}")).role("button").label("Delete this comment").help("Delete this comment").focusable(true)
                    .size(20.0, 20.0).center().focus_ring(2.0, 0.0, t.focus)
                    .child(icons::art(icons::CROSS, 1.5, t.ink_muted))
                    .on_press(move |s: &mut State| s.delete_comment(id))))
            .child(text(c.body.clone()).font(t.body).color(t.ink).w_full().wrap_anywhere()));
    }
    let new = in_box(t, boxed_input(t, &s.comment_edit, "comment-new", "New comment on this file", "Comment, then Return")
        .on_edit(|s: &mut State| &mut s.comment_edit)
        .on_submit(|s: &mut State, _| s.add_comment())).w_full();
    info.child(part(&format!("Comments ({})", s.asset_comments.len()), col().w_full().gap(8.0).child(comments).child(new)))
}

/// Tags of the open file: kept in the project database, found again by the search in Media.
fn tags(s: &State, t: &Theme) -> El {
    let mut on = row().key("asset-tags").role("group").label("Tags of this file").w_full().gap(6.0).items_center().flex_wrap();
    for name in &s.asset_tags {
        let cut = name.clone();
        on = on.child(row().items_center()
            .child(tag_chip(t, name, s.file_tag_color(name)).key(format!("file-tag:{name}")))
            .child(el().key(format!("file-untag:{name}")).role("button").label(format!("Remove the tag {name}")).help("Remove the tag").focusable(true)
                .size(20.0, 20.0).center().focus_ring(2.0, 0.0, t.focus).child(icons::art(icons::CROSS, 1.5, t.ink_muted))
                .on_press(move |s: &mut State| s.remove_file_tag(&cut))));
    }
    // A press on the field opens the picker: the tags the project has already, narrowed by
    // what is typed; the typed text itself is offered as a new tag when there is no such tag
    // (Return makes it). A press on a tag keeps the field focused, so several can be picked.
    let field = boxed_input(t, &s.file_tag_edit, "file-tag-new", "Tag for this file: pick one, or type a new one and press Return", "+ Tag")
        .on_edit(|s: &mut State| &mut s.file_tag_edit)
        .on_submit(|s: &mut State, tx| { s.add_file_tag(); tx.focus("file-tag-new", false); });
    let mut picker = col().key("file-tag-picker").w_full().gap(6.0)
        .on_focus_within_change(|s: &mut State, within, _| s.tag_picking = within)
        .child(in_box(t, field).w_full());
    if s.tag_picking {
        let (known, fresh) = s.tag_choices();
        let mut offers = row().key("file-tag-offers").role("listbox").label("Tags of the project").gap(6.0).items_center().flex_wrap().preserve_focus_on_press(true);
        if known.is_empty() && fresh.is_none() {
            offers = offers.child(text(if s.file_tag_edit.text.trim().is_empty() { "No other tags yet: type one, Return" } else { "This file has that tag" }).font(t.small).color(t.ink_muted));
        }
        for name in known {
            let pick = name.clone();
            offers = offers.child(tag_chip(t, &name, s.file_tag_color(&name)).key(format!("file-tag-pick:{name}")).role("option").label(format!("Add the tag {name}")).focusable(true).keyboard_focus_only()
                .hot(t).focus_ring(2.0, 2.0, t.focus).on_press(move |s: &mut State| s.pick_file_tag(&pick)));
        }
        if let Some(name) = fresh {
            let pick = name.clone();
            offers = offers.child(choice(t, "file-tag-create".to_string(), &format!("+ new: {name}"), true).role("option").label(format!("Create the tag {name} and add it")).keyboard_focus_only()
                .on_press(move |s: &mut State| s.pick_file_tag(&pick)));
        }
        picker = picker.child(offers);
    }
    col().w_full().gap(8.0).children((!s.asset_tags.is_empty()).then_some(on)).child(picker)
}

/// The folders of the project, with the count of media in each.
pub fn folders(s: &State, t: &Theme) -> El {
    let mut list = col().key("media-folders").role("list").label("Folders").w_full().gap(1.0);
    if s.root.is_none() {
        list = list.child(text("Choose a project folder first.").font(t.body).color(t.muted));
    }
    for (f, parent) in s.media_tree() {
        let (here, target) = (f.rel == s.media_dir, s.media_drag.is_some() && s.media_drop.as_ref() == Some(&f.rel));
        let depth = f.rel.components().count();
        let name = if depth == 0 { s.root.as_ref().map(|r| r.name()).unwrap_or_default() } else { f.rel.file_name().unwrap_or_default().to_string_lossy().into_owned() };
        let (open, hover, leave, drop, fold) = (f.rel.clone(), f.rel.clone(), f.rel.clone(), f.rel.clone(), f.rel.clone());
        let folded = s.media_collapsed.contains(&f.rel);
        let game = s.game_dirs.contains(&f.rel);
        let chevron = if parent {
            el().key(path_key("media-fold", &f.rel)).role("button").label(if folded { format!("Show the folders in {name}") } else { format!("Hide the folders in {name}") }).focusable(true)
                .size(20.0, 30.0).center().focus_ring(2.0, -2.0, t.focus)
                .child(if folded { icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 1.5, t.muted) } else { icon(icons::CHEVRON_DOWN, (5.0, 3.0), 1.5, t.muted) })
                .on_press(move |s: &mut State| s.toggle_media_folder(&fold))
        } else {
            el().size(20.0, 30.0)
        };
        list = list.child(row().key(path_key("media-folder", &f.rel)).role("button").label(format!("{name}, {} media files", f.items)).focusable(true)
            .w_full().h(32.0).pl(2.0 + depth as f32 * 16.0).pr(8.0).gap(6.0).items_center()
            .border_sides(if target { [1.0; 4] } else { [0.0, 0.0, 0.0, 3.0] }, if target || here { t.accent } else { t.accent.alpha(0.0) })
            .fill(if here || target { t.selected } else { t.panel }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(chevron)
            .child(icons::layered(&[(icons::FOLDER, t.folder), (icons::FOLDER_SHADE, t.folder_shade)], (11.0, 8.0), 1.5))
            .child(el().grow(1.0).min_w(0.0).pl(2.0).child(text(name).font(t.body).color(if f.items == 0 && !here { t.muted } else { t.text }).truncate()))
            .children(game.then(|| game_badge(t, &f.rel)))
            .child(text(if f.items == 0 { String::new() } else { f.items.to_string() }).font(t.mono_small).color(t.muted))
            .on_press(move |s: &mut State| s.open_media_dir(&open))
            .on_payload_hover(move |s: &mut State, h: &PayloadHover, _| match h.phase() {
                PayloadHoverPhase::Leave => if s.media_drop.as_ref() == Some(&leave) { s.media_drop = None },
                _ => {
                    track(s, h);
                    s.media_drop = Some(hover.clone());
                }
            })
            .on_payload_drop_as(move |s: &mut State, file: &MediaDrag, _, _| s.move_media(&file.0, &drop)));
    }
    if s.media_partial {
        list = list.child(text("The project has more folders than the list shows.").font(t.small).color(t.danger).w_full().wrap_anywhere());
    }
    let all = if s.media_collapsed.is_empty() { "Fold every folder" } else { "Unfold every folder" };
    let free = !s.media_dir.as_os_str().is_empty() && !s.locked(&s.media_dir);
    let inner = col().w_full().grow(1.0).min_h(0.0)
        .child(row().w_full().px(12.0).py(10.0).gap(6.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.line_dim)
            .child(caption(t, "Folders", t.muted))
            .child(spacer())
            .child(icon_button(t, "media-fold-all", all, icon(icons::COLLAPSE, (7.0, 7.0), 1.5, t.text), false).on_press(|s: &mut State| s.fold_media_tree()))
            .child(icon_button(t, "media-new-folder", "New folder in the shown folder", icon(icons::PLUS, (5.0, 5.0), 2.0, t.text), false).on_press(|s: &mut State| s.ask_media_folder()))
            .children(free.then(|| icon_button(t, "media-delete-folder", "Delete the shown folder and everything in it (asks first)", icon(icons::TRASH, (7.0, 8.0), 1.5, t.danger), false)
                .on_press(|s: &mut State| s.ask_delete_media_folder()))))
        .child(col().key("media-folders-scroll").w_full().grow(1.0).min_h(0.0).px(8.0).py(8.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)));
    col().w(s.settings.tree_width as f32).h_full().child(t.frame(t.line_dim, t.panel, inner))
}

pub fn sort_menu(s: &State, t: &Theme) -> El {
    menu(t, "media-sort", "The order of the files", Align::End, Sort::ALL.iter().map(|&by| {
        let on = s.media_sort == by;
        Item::new(format!("media-sort:{}", by.label()), by.label(), move |s, _| s.set_media_sort(by)).mark(on)
            .note(if !on { "" } else if s.media_desc { "descending, press to turn" } else { "ascending, press to turn" })
    }).collect())
}

const STARS: [(Option<i64>, &str, &str); 5] = [(None, "any", "Any stars"), (Some(1), "1", "One star or more"), (Some(2), "2", "Two stars or more"), (Some(3), "3", "Three stars"), (Some(0), "0", "Without stars")];

pub fn stars_menu(s: &State, t: &Theme) -> El {
    menu(t, "media-stars", "Which files are shown", Align::End, STARS.iter().map(|&(n, id, name)| {
        Item::new(format!("media-stars:{id}"), name, move |s, _| s.set_media_stars(n)).mark(s.media_stars == n)
    }).collect())
}

/// Gallery: the media of the shown folder as tiles, with what narrows and orders them above.
pub fn gallery(s: &State, t: &Theme, scale: f32) -> El {
    // An opened file is shown here, in place of the tiles, until Back.
    if let (true, Some(asset)) = (s.media_view, &s.asset) {
        return asset_panel(s, asset, t);
    }
    let shown: Vec<_> = s.shown_media().collect();
    let searching = s.media_found.is_some();
    let locked = !searching && s.locked(&s.media_dir);
    let picked = s.picked().len();
    let title = if searching { format!("Found: {}", s.media_query.text.trim()) } else if s.media_dir.as_os_str().is_empty() { s.root.as_ref().map(|r| r.name()).unwrap_or_default() } else { s.media_dir.file_name().unwrap_or_default().to_string_lossy().into_owned() };
    let mut head = row().w_full().gap(10.0).items_center()
        .child(col().grow(1.0).min_w(0.0).gap(1.0)
            .child(text(title).key("media-title").font(t.card).color(if t.dark_paper { t.title } else { t.ink }).truncate())
            .children((!searching).then(|| crumbs(s, t, &s.media_dir))))
        .children(locked.then(|| game_badge(t, &s.media_dir)))
        .child(text(format!("{} files, {}", shown.len(), crate::stats::size(shown.iter().map(|i| i.bytes).sum()))).key("media-count").font(t.small).color(t.ink_muted));
    if !locked && !shown.is_empty() {
        head = head.child(small_button(t, "media-pick-all".to_string(), if picked == shown.len() { "Select none" } else { "Select all" }, "Tick every file shown, or none").h(30.0).on_press(|s: &mut State| s.pick_all()));
    }
    // The search goes through the media of the whole project: names and tags.
    let field = boxed_input(t, &s.media_query, "media-search", "Search the project's media by name and tag", "Find media, or #tag")
        .on_edit(|s: &mut State| &mut s.media_query)
        .on_submit(|s: &mut State, _| s.search_media());
    let mut search = row().key("media-search-row").w_full().gap(8.0).items_center().flex_wrap()
        .child(in_box(t, row().w_full().gap(8.0).items_center().child(icon(icons::SEARCH, (8.0, 8.0), 1.5, t.ink_muted)).child(el().grow(1.0).min_w(0.0).child(field))).grow(1.0).min_w(200.0).max_w(440.0))
        .child(button(t, "media-find", "Find", false, true).px(12.0).help("Look through the media of the whole project").on_press(|s: &mut State| s.search_media()));
    if searching {
        search = search.child(button(t, "media-search-clear", "Clear", false, true).px(12.0).help("Back to the folder").on_press(|s: &mut State| s.clear_search()));
    }
    let mut kinds = segments(t, "Kinds of files").child(segment(t, "media-kind:all", "All", s.media_filter.is_none()).on_press(|s: &mut State| s.set_media_filter(None)));
    let mut several = 0;
    for k in Kind::ALL {
        if s.media_items.iter().any(|i| i.kind == k) {
            several += 1;
            kinds = kinds.child(segment(t, &format!("media-kind:{}", k.label()), k.label(), s.media_filter == Some(k)).on_press(move |s: &mut State| s.set_media_filter(Some(k))));
        }
    }
    let mut sizes = segments(t, "Tile size").key("media-tiles");
    for (id, label, help) in [("s", "S", "Small tiles"), ("", "M", "Middle tiles"), ("l", "L", "Large tiles")] {
        sizes = sizes.child(segment(t, &format!("media-tile:{}", if id.is_empty() { "m" } else { id }), label, s.settings.media_tile == id).px(9.0).help(help).on_press(move |s: &mut State| s.set_media_tile(id)));
    }
    let stars = STARS.iter().find(|(n, _, _)| *n == s.media_stars).map_or("Stars", |&(n, _, name)| if n.is_none() { "Stars" } else { name });
    search = search.children((several > 1 || s.media_filter.is_some()).then_some(kinds)).child(spacer())
        .child(menu_button(s, t, "media-stars", stars, "Which files are shown, by their stars", true))
        .child(menu_button(s, t, "media-sort", s.media_sort.label(), "The order of the files", true))
        .child(sizes);
    let mut header = col().w_full().px(16.0).py(12.0).gap(10.0).border_sides([0.0, 0.0, 1.0, 0.0], t.edge).child(head).child(search);
    if !s.media_tags.is_empty() {
        let mut chips = row().key("media-tags").role("group").label("File tags").w_full().gap(6.0).items_center().flex_wrap();
        for (name, count) in s.media_tags.iter().take(40) {
            let (pick, on) = (name.clone(), s.media_query.text.trim().eq_ignore_ascii_case(&format!("#{name}")) && searching);
            chips = chips.child(tag_chip(t, &format!("{name} {count}"), s.file_tag_color(name)).key(format!("media-tag:{name}")).role("button")
                .label(format!("Show the {count} files tagged {name}")).focusable(true).hot(t).focus_ring(2.0, 2.0, t.focus)
                .opacity(if searching && !on { 0.6 } else { 1.0 }).on_press(move |s: &mut State| s.search_tag(&pick)));
        }
        header = header.child(chips.child(small_button(t, "media-tags-edit".to_string(), "Edit tags", "Rename or delete tags").h(22.0).px(8.0).on_press(|s: &mut State| s.open_tag_editor())));
    }

    let mut grid = row().key("media-grid").w_full().flex_wrap().gap(12.0);
    for item in shown.iter().take(s.media_shown) {
        grid = grid.child(tile(s, t, item, locked, scale));
    }
    let mut body = col().key("media-body").w_full().gap(16.0).pr(16.0)
        .on_layout(|s: &mut State, r| s.media_origin = [r[0], r[1]]);
    if !locked && !shown.is_empty() {
        // A drag that starts between the tiles draws a rectangle; the tiles it touches are
        // ticked (added to the ticked ones while Shift or Cmd is held).
        body = body.on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| {
            let at = [s.media_origin[0] + d.x, s.media_origin[1] + d.y];
            match d.phase {
                Phase::Down => {
                    let mods = tx.mods();
                    s.marquee_start(at, mods.shift || mods.cmd || mods.ctrl);
                }
                Phase::Move => s.marquee_move(at),
                Phase::Up => s.marquee = None,
            }
        });
    }
    if shown.is_empty() {
        let (name, about) = if s.root.is_none() { ("No project is open", "Choose a project folder first.") } else if searching { ("Nothing found", "No file has these words in its name or tags.") } else { ("No media here", "No pictures, sounds, videos or models in this folder. Folders with a number have some.") };
        body = body.child(empty(t, "media-empty", name, about, true));
    } else {
        body = body.child(grid);
    }
    if shown.len() > s.media_shown {
        body = body.child(row().w_full().gap(12.0).items_center()
            .child(button(t, "media-more", "Show more", false, true).on_press(|s: &mut State| s.media_shown += crate::app::MEDIA_PAGE))
            .child(text(format!("{} of {}", s.media_shown, shown.len())).font(t.small).color(t.ink_muted)));
    }
    // The rectangle stands over the tiles.
    if let Some(([x0, y0, x1, y1], _)) = s.marquee.as_ref().filter(|_| !locked) {
        let (x, y) = (x0.min(*x1) - s.media_origin[0], y0.min(*y1) - s.media_origin[1]);
        body = body.child(el().key("media-marquee").absolute(x, y).size((x1 - x0).abs(), (y1 - y0).abs())
            .fill(t.accent.alpha(0.15)).border(1.0, t.accent).border_dash(4.0, 4.0));
    }
    let inner = col().w_full().grow(1.0).min_h(0.0)
        .child(header)
        .child(col().key("media-scroll").w_full().grow(1.0).min_h(0.0).px(16.0).py(16.0).scroll(ScrollSpec { stick_bottom: false }).child(body).scroll_bar_styled(bars(t, true)));
    // What can be done with the ticked files stands under the tiles, so nothing moves under
    // the pointer. The Unity project is only read, so it gets no commands.
    let inner = if locked {
        inner.child(el().key("media-read-only").w_full().px(16.0).py(10.0).border_sides([1.0, 0.0, 0.0, 0.0], t.edge)
            .child(text("The Unity project of the game. CedarHub only reads it: change it in Unity.").font(t.small).color(t.ink_muted)))
    } else if picked > 0 {
        inner.child(row().key("media-commands").w_full().px(16.0).py(10.0).gap(8.0).items_center().flex_wrap().fill(t.selected).border_sides([1.0, 0.0, 0.0, 0.0], t.accent)
            .child(text(format!("{picked} selected")).key("media-picked").font(t.strong).color(t.text))
            .child(spacer())
            .child(button(t, "media-rename", "Rename", false, true).px(12.0).disabled(picked != 1).opacity(if picked == 1 { 1.0 } else { 0.45 }).help("Rename the one ticked file").on_press(|s: &mut State| s.ask_media_rename()))
            .child(button(t, "media-batch", "Rename by rule", false, true).px(12.0).help("Rename the ticked files by a rule").on_press(|s: &mut State| s.ask_batch_rename()))
            .child(super::kit::danger_button(t, "media-delete", "Delete", true).px(12.0).help("Delete the ticked files").on_press(|s: &mut State| s.ask_media_delete())))
    } else {
        inner
    };
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.paper, inner))
}

/// One file of the gallery: its picture, its name, its size and stars, and a box to tick it.
/// The face of a model: its picture, or, while its tile is in sight, the model turning. The
/// turntable lies behind the frame as one sheet, and only its place changes.
pub fn model_face(s: &State, rel: &Path, frame: El, wide: f32, live: &rune::Live<[f32; 2]>, scale: f32) -> Option<El> {
    let seen = rel.to_path_buf();
    let frame = frame.on_visible(move |s: &mut State, on, _| s.turn_visible(&seen, on));
    let high = wide * 0.75;
    if let Some(sheet) = s.turntable(rel, wide, scale) {
        let (columns, rows) = crate::previews::TURN;
        let sheet = el().w(wide * columns as f32).h(high * rows as f32).pin(Some(0.0), Some(0.0), None, None).live_offset(live).pixels_fit(sheet.pixels(), SurfaceFit::Fill).image_filter(ImageFilter::Linear);
        return Some(frame.child(el().size(wide, high).clip_rounded(0.0).child(sheet)));
    }
    let image = s.thumb(rel, scale)?;
    Some(frame.child(el().size(wide, high).pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear)))
}

fn tile(s: &State, t: &Theme, item: &crate::media::Item, locked: bool, scale: f32) -> El {
    let size = s.tile();
    let thumb = (item.kind == Kind::Image).then(|| s.thumb(&item.rel, scale)).flatten();
    let frame = el().size(size, size * 0.75).center().fill(t.paper_inset);
    let model = (item.kind == Kind::Model).then(|| model_face(s, &item.rel, el().size(size, size * 0.75).center().fill(t.paper_inset).key(path_key("media-model", &item.rel)), size, &s.turn_tile, scale)).flatten();
    let picture = match (item.kind, thumb) {
        _ if model.is_some() => el().children(model),
        (_, Some(image)) => frame.child(el().w_full().h_full().pixels_fit(image.pixels(), SurfaceFit::Fit)),
        (kind, None) => {
            let (word, art) = match kind {
                Kind::Image => ("Picture", "media"),
                Kind::Sound => ("Sound", "note"),
                Kind::Video => ("Video", "film"),
                Kind::Model if s.preview_waits(&item.rel) => ("Drawing...", "cube"),
                Kind::Model => ("Model", "cube"),
            };
            frame.child(col().gap(6.0).items_center().child(sprite(art, if size < 100.0 { 24.0 } else { 32.0 }, t.scale)).child(text(word).font(t.small).color(t.ink_muted)))
        }
    };
    let (open, drag, start, pick, place) = (item.rel.clone(), item.rel.clone(), item.rel.clone(), item.rel.clone(), item.rel.clone());
    let lift_name = item.name.clone();
    let ticked = s.media_picked.contains(&item.rel);
    let face = col().key(path_key("media", &item.rel)).role("button").label(format!("Open {}", item.name)).help("Press to open; drag onto a folder to move it there").focusable(true)
        .w_full().gap(6.0).focus_ring(2.0, 2.0, t.focus)
        .child(picture)
        .child(text(item.name.clone()).font(t.small).color(t.ink).truncate())
        .child(row().w_full().h(12.0).gap(3.0).items_center().child(text(crate::stats::size(item.bytes)).font(t.small).color(t.ink_muted)).child(spacer())
            .children((0..s.stars(&item.rel)).map(|_| icon(icons::STAR, (7.0, 7.0), 1.5, t.paper_warn))))
        // Shift ticks a range, Cmd ticks this one; a plain press opens.
        .on_press_tx(move |s: &mut State, tx| {
            let mods = tx.mods();
            if locked {
                s.open_media(&open, tx)
            } else if mods.shift {
                s.pick_range(&open)
            } else if mods.cmd || mods.ctrl {
                s.toggle_pick(&open)
            } else {
                s.open_media(&open, tx)
            }
        })
        .drag_payload(MediaDrag(drag)).drag_preview_label(item.name.clone())
        .on_payload_drag_start(move |s: &mut State, _, _| {
            s.lift(&lift_name, Some(&start));
            s.media_drag = Some(start.clone());
        })
        .on_payload_drag_end(|s: &mut State, _, _| {
            (s.media_drag, s.media_drop) = (None, None);
            s.drop_ghost();
        });
    let tick = el().key(path_key("media-pick", &item.rel)).role("checkbox").label(format!("Select {}", item.name)).focusable(true).checked(ticked)
        .absolute(12.0, 12.0).size(18.0, 18.0).center().cut(if ticked { t.accent } else { t.paper }, if ticked { t.accent } else { t.ink_muted }).hot(t).focus_ring(2.0, 2.0, t.focus)
        .children(ticked.then(|| icon(icons::TICK, (7.0, 5.0), 1.5, super::kit::on_accent(t))))
        .on_press_tx(move |s: &mut State, tx| if tx.mods().shift { s.pick_range(&pick) } else { s.toggle_pick(&pick) });
    col().key(path_key("media-tile", &item.rel)).w(size + 16.0).padding(8.0)
        .on_layout(move |s: &mut State, r| { s.media_rects.insert(place.clone(), r); })
        .cut(if ticked { t.selected } else { t.paper }, if ticked { t.accent } else { t.edge }).hot(t)
        .opacity(if s.media_drag.as_ref() == Some(&item.rel) { 0.45 } else { 1.0 })
        .child(face).children((!locked).then_some(tick))
}
