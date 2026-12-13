//! The Music section: the pieces, the grid of parts and states, the roll of notes, the mixer
//! with the states to try, and what plays where.

use rune::{Align, El, Key, KeyEvent, ScrollSpec, Shape, Tx, col, el, row, spacer, text};
use rune::{Drag, Phase};
use rune_kit::ScrollBar;

use super::dialog::{Dialog, close, gap, well, words};
use super::icons::{self, icon};
use super::kit::{Item, ai_button, boxed_input, button, caption, choice, empty, icon_button, in_box, menu, menu_button, more_button, new_button, segment, segments, small_button, toggle};
use super::shell;
use super::theme::{Cut, Theme};
use super::view::bars;
use crate::app::State;
use crate::music::{self, Enter, KEYS, PATTERNS, PROGRESSIONS, Part, Role, STEPS, Scale, Section, Voice};
use crate::studio::{SoundFor, Taking, View, rows};

/// The width of the part's name in the grid, and of the keys of the roll.
const NAMES: f32 = 150.0;
const KEYS_W: f32 = 64.0;
/// The line of chords over the roll, the height of a key and how much of the keys is in sight.
const CHORDS_H: f32 = 22.0;
const KEY_H: f32 = 14.0;
const ROLL_H: f32 = 28.0 * KEY_H;
/// The panel of the part and the state in hand.
const SIDE: f32 = 300.0;
const PLAY: &str = "M0 0h1v9h-1zM1 1h1v7h-1zM2 1h1v7h-1zM3 2h1v5h-1zM4 3h1v3h-1zM5 3h1v3h-1zM6 4h1v1h-1z";
const STOP: &str = "M0 0h8v8h-8z";

pub fn head(s: &State, t: &Theme) -> Vec<El> {
    let field = boxed_input(t, &s.music.name, "piece-new", "New piece", "New piece")
        .on_edit(|s: &mut State| &mut s.music.name).on_submit(|s: &mut State, _| s.add_piece());
    let add = new_button(t, "piece-add", "New piece")
        .on_press_tx(|s: &mut State, tx: &mut Tx| if s.music.name.text.trim().is_empty() { tx.focus("piece-new", true) } else { s.add_piece() });
    let mut out = vec![in_box(t, field).w(if t.window.0 < 1100.0 { 150.0 } else { 220.0 }), add];
    if s.music.open.is_some() {
        out.insert(0, button(t, "music-export", "Export...", false, false).help("Stems, a script that builds the event in FMOD Studio, MIDI and names for the code. Shows the files first.").on_press(|s: &mut State| s.export_music()));
    }
    out
}

// ── Menus ───────────────────────────────────────────────────────────────────────────────────

pub fn is_menu(id: &str) -> bool {
    id.starts_with("music-")
}

pub fn open_menu(s: &State, t: &Theme, id: &str) -> El {
    let song = &s.music.song;
    let left = Align::Start;
    if let Some(bar) = id.strip_prefix("music-chord:").and_then(|n| n.parse::<usize>().ok()) {
        let here = song.state(s.music.state).and_then(|s| s.chords.get(bar)).copied();
        return menu(t, id, "The chord of this bar", left, (0..7u8).map(|step| Item::new(format!("chord:{step}"), song.chord_name(step), move |s, _| s.section_edit(|x| if let Some(c) = x.chords.get_mut(bar) { *c = step })).mark(here == Some(step)).note(format!("{}", step + 1))).collect());
    }
    if let Some(target) = id.strip_prefix("music-cue:") {
        let here = s.music.cue(target);
        let mut items = vec![{
            let target = target.to_string();
            Item::new("cue-none", "Nothing", move |s, _| s.set_cue(&target, None)).mark(here.is_none())
        }];
        for (piece, name) in &s.music.list {
            let song = if s.music.open == Some(*piece) { Some(song.clone()) } else { s.store.as_ref().and_then(|x| x.piece(*piece).ok().flatten()) };
            items.push(Item::head(name));
            for state in song.iter().flat_map(|x| &x.states) {
                let (target, to) = (target.to_string(), (*piece, state.id));
                items.push(Item::new(format!("cue:{name}:{}", state.name), state.name.clone(), move |s, _| s.set_cue(&target, Some(to))).mark(here.is_some_and(|c| (c.piece, c.state) == to)));
            }
        }
        return menu(t, id, "What plays here", Align::End, items);
    }
    match id {
        "music-list" => menu(t, id, "Pieces", left, s.music.list.iter().map(|(id, name)| { let id = *id; Item::new(format!("piece:{name}"), name.clone(), move |s, _| s.open_piece(id)).mark(Some(id) == s.music.open) }).collect()),
        "music-more" => {
            let armed = s.armed == "piece";
            menu(t, id, "The piece", Align::End, vec![
                Item::new("music-devices", "Devices...", |s, _| s.ask_devices()).note("MIDI, input"),
                Item::new("piece-rename", "Rename...", |s, tx| { s.music.rename = s.music.title().map(rune::TextEdit::new); tx.focus("piece-rename-field", true); }),
                Item::new("piece-delete", if armed { "Delete it with every note" } else { "Delete the piece..." }, |s, _| if s.second_press("piece") { s.delete_piece() } else { s.menu = Some("music-more".to_string()); s.say_again("the piece"); }).danger(),
            ])
        }
        "music-key" => menu(t, id, "Key", left, KEYS.iter().enumerate().map(|(i, k)| Item::new(format!("key:{k}"), *k, move |s, _| s.song_edit(|x| x.root = i as u8)).mark(song.root as usize == i)).collect()),
        "music-scale" => menu(t, id, "Scale", left, Scale::ALL.into_iter().map(|x| Item::new(format!("scale:{}", x.label()), x.label(), move |s, _| s.song_edit(|song| song.scale = x)).mark(song.scale == x)).collect()),
        "music-beats" => menu(t, id, "Beats in a bar", left, (2..=7u8).map(|n| Item::new(format!("beats:{n}"), format!("{n}/4"), move |s, _| s.song_edit(|x| x.beats = n)).mark(song.beats == n)).collect()),
        "music-swing" => menu(t, id, "Swing", left, [0.0f32, 0.15, 0.3, 0.45].into_iter().zip(["Straight", "A little", "Swing", "Much"]).map(|(v, name)| Item::new(format!("swing:{name}"), name, move |s, _| s.song_edit(|x| x.swing = v)).mark((song.swing - v).abs() < 0.01)).collect()),
        "music-part-add" => menu(t, id, "New part", left, Role::ALL.into_iter().map(|r| Item::new(format!("part-add:{}", r.label()), r.label(), move |s, _| s.add_part(r))).collect()),
        "music-voice" => menu(t, id, "Voice", left, Voice::ALL.into_iter().map(|v| Item::new(format!("voice:{}", v.label()), v.label(), move |s, _| { s.part_edit(|p| p.voice = v); s.try_here(); }).mark(song.part(s.music.part).is_some_and(|p| p.voice == v))).collect()),
        "music-channel" => menu(t, id, "MIDI channel", left, (1..=16u8).map(|n| Item::new(format!("channel:{n}"), format!("Channel {n}"), move |s, _| s.part_edit(|p| p.channel = n)).mark(song.part(s.music.part).is_some_and(|p| p.channel == n)).note(if n == 10 { "drums" } else { "" })).collect()),
        "music-pattern" => {
            let role = song.part(s.music.part).map(|p| p.role);
            menu(t, id, "Patterns", left, PATTERNS.iter().enumerate().filter(|(_, p)| Some(p.role) == role).map(|(i, p)| Item::new(format!("pattern:{}", p.name), p.name, move |s, _| s.put_pattern(i))).collect())
        }
        "music-chords" => menu(t, id, "Chords", left, PROGRESSIONS.iter().map(|(name, steps)| {
            let words: Vec<String> = steps.iter().map(|c| song.chord_name(*c)).collect();
            let steps = steps.to_vec();
            Item::new(format!("chords:{name}"), words.join("  "), move |s, _| s.section_edit(|x| x.chords = steps.clone())).mark(song.state(s.music.state).is_some_and(|x| x.chords == PROGRESSIONS.iter().find(|p| p.0 == *name).map_or(&[][..], |p| p.1))).note(*name)
        }).collect()),
        "music-cell" => {
            let clip = s.music.clip();
            let (notes, file) = (clip.is_some_and(|c| !c.notes.is_empty()), clip.is_some_and(|c| !c.file.is_empty()));
            menu(t, id, "The cell", Align::End, vec![
                Item::new("cell-copy", "Put the notes into every state", |s, _| s.copy_cell()).on(notes),
                Item::new("cell-clear", "Take the notes out", |s, _| s.clear_cell()).on(notes),
                Item::head("Sound"),
                Item::new("cell-file", "Play a sound file...", |s, _| s.ask_sound(SoundFor::Cell)),
                Item::new("cell-unfile", "Play the notes again", |s, _| s.drop_sound()).on(file),
            ])
        }
        _ => el(),
    }
}

/// A menu button whose id is made up as it goes.
fn drop(s: &State, t: &Theme, id: String, label: String, name: String, on: bool) -> El {
    let open = s.menu.as_deref() == Some(id.as_str());
    row().key(format!("menu:{id}")).role("button").label(name.clone()).help(name).expanded(open).focusable(true)
        .h(28.0).px(9.0).gap(7.0).items_center().cut(if open || on { t.selected } else { t.bg }, if open || on { t.accent } else { t.line }).hot(t).focus_ring(2.0, 2.0, t.focus)
        .child(text(label).font(t.body).color(t.text).truncate()).child(icon(icons::CHEVRON_DOWN, (5.0, 3.0), 1.5, t.muted))
        .on_press(move |s: &mut State| s.toggle_menu(&id))
}

// ── The page ────────────────────────────────────────────────────────────────────────────────

pub fn page(s: &State, t: &Theme) -> El {
    let Some(title) = s.music.title() else {
        let words = if s.root.is_none() { "Choose a project folder first." } else { "A piece is a grid: parts (drums, bass, chords, lead) across the states of the game (explore, danger, combat). Fill a cell with a ready pattern or write your own, play it here or on your synth, record the synth, and hand it all to FMOD. Type a name above." };
        return col().w_full().h_full().child(t.frame(t.line_dim, t.panel, col().w_full().grow(1.0).center().child(empty(t, "pieces-none", "No music yet", words, false))));
    };
    let song = &s.music.song;
    let name = match &s.music.rename {
        Some(edit) => row().gap(8.0).items_center().child(in_box(t, boxed_input(t, edit, "piece-rename-field", "Name of the piece", "Name")
            .on_edit(|s: &mut State| match &mut s.music.rename { Some(e) => e, None => &mut s.scratch }).on_submit(|s: &mut State, _| s.rename_piece())).w(200.0))
            .child(button(t, "piece-rename-ok", "Save", true, false).on_press(|s: &mut State| s.rename_piece()))
            .child(button(t, "piece-rename-no", "Cancel", false, false).on_press(|s: &mut State| s.music.rename = None)),
        None => menu_button(s, t, "music-list", title, "Pieces: open another one", false),
    };
    let part = |view: View, id: &str, name: &str| segment(t, &format!("music-view:{id}"), name, s.music.view == view).on_press(move |s: &mut State| s.set_music_view(view));
    let play = row().key("music-play").role("button").label(if s.music.playing { "Stop" } else { "Play" }).help(if s.music.playing { "Stop (Space)" } else { "Play the state in hand, round and round (Space)" }).focusable(true)
        .h(34.0).px(14.0).gap(9.0).items_center().cut(t.accent, t.accent).hot(t).focus_ring(2.0, 2.0, t.focus)
        .child(if s.music.playing { icon(STOP, (8.0, 8.0), 1.5, super::kit::on_accent(t)) } else { icon(PLAY, (7.0, 9.0), 1.5, super::kit::on_accent(t)) })
        .child(text(if s.music.playing { "Stop" } else { "Play" }).font(t.strong).color(super::kit::on_accent(t)))
        .on_press(|s: &mut State| s.music_toggle());
    let top = row().w_full().px(14.0).py(10.0).gap(10.0).items_center().flex_wrap().border_sides([0.0, 0.0, 1.0, 0.0], t.line_dim)
        .child(play).child(name)
        .child(segments(t, "View").child(part(View::Arrange, "arrange", "Arrange")).child(part(View::Mix, "mix", "Mix")).child(part(View::Cues, "cues", "Cues")))
        .child(spacer())
        .child(button(t, "music-undo", "Undo", false, false).opacity(if s.music.can_undo() { 1.0 } else { 0.45 }).on_press(|s: &mut State| s.song_undo(false)))
        .child(button(t, "music-redo", "Redo", false, false).opacity(if s.music.can_redo() { 1.0 } else { 0.45 }).on_press(|s: &mut State| s.song_undo(true)))
        .child(more_button(s, t, "music-more", "Devices, rename, delete", false));
    let bpm = in_box(t, boxed_input(t, &s.music.bpm, "music-bpm", "Beats per minute", "96").on_edit(|s: &mut State| &mut s.music.bpm).on_submit(|s: &mut State, _| s.keep_music()).on_focus_change(|s: &mut State, on, _| if !on { s.keep_music() })).w(64.0);
    let tempo = row().w_full().px(14.0).py(8.0).gap(8.0).items_center().flex_wrap().border_sides([0.0, 0.0, 1.0, 0.0], t.line_dim)
        .child(caption(t, "Tempo", t.muted)).child(bpm)
        .child(drop(s, t, "music-beats".into(), format!("{}/4", song.beats), "Beats in a bar".into(), false))
        .child(drop(s, t, "music-swing".into(), if song.swing < 0.01 { "Straight".into() } else { "Swing".into() }, "Swing: how late every second sixteenth comes".into(), false))
        .child(el().w(8.0)).child(caption(t, "Key", t.muted))
        .child(drop(s, t, "music-key".into(), KEYS[song.root as usize].into(), "Key".into(), false))
        .child(drop(s, t, "music-scale".into(), song.scale.label().into(), "Scale".into(), false))
        .child(spacer()).child(now(s, t));
    let body = match s.music.view {
        View::Arrange => arrange(s, t),
        View::Mix => mix(s, t),
        View::Cues => cues(s, t),
    };
    let inner = col().w_full().grow(1.0).min_h(0.0).child(top).children((s.music.view != View::Cues).then_some(tempo)).child(body);
    col().w_full().h_full().child(t.frame(t.line_dim, t.panel, inner))
}

/// Where the music is, in words.
fn now(s: &State, t: &Theme) -> El {
    let song = &s.music.song;
    let said = |words: String, color| text(words).key("music-now").font(t.mono_small).color(color);
    match &s.music.taking {
        Some(Taking::Sound(..)) => {
            let long = song.seconds(s.music.state).max(0.01);
            let done = (s.music.place.round.saturating_sub(1) as f64 * long + s.music.drawn as f64 * song.beat_frames() / STEPS as f64 / music::RATE as f64) / long;
            let cells = row().gap(2.0).children((0..12).map(|i| el().size(4.0, 10.0).fill(if (i as f32) < s.music.level * 12.0 { if i > 10 { t.danger } else { t.good } } else { t.line_dim })));
            row().gap(10.0).items_center().child(cells).child(said(if done < 1.0 { "Bringing the synth in".to_string() } else { format!("Recording {:.0}%", ((done - 1.0) * 100.0).clamp(0.0, 100.0)) }, t.danger))
        }
        Some(Taking::Keys(..)) => said("Recording keys: play on the keyboard".to_string(), t.danger),
        Some(Taking::Delay) => said("Listening for the synth".to_string(), t.danger),
        None if s.music.playing => {
            let bar = song.bar_steps().max(1);
            let name = |i: usize| song.states.get(i).map_or(String::new(), |x| x.name.clone());
            let next = s.music.place.next.map(|n| format!(", then {}", name(n))).unwrap_or_default();
            said(format!("{} {}.{}{next}", name(s.music.place.state), s.music.drawn / bar + 1, s.music.drawn % bar / STEPS + 1), t.good)
        }
        None => said(format!("{:.1} s", song.seconds(s.music.state)), t.muted),
    }
}

// ── Arrange ─────────────────────────────────────────────────────────────────────────────────

fn arrange(s: &State, t: &Theme) -> El {
    let room = shell::content_width(s, t);
    let wide = room >= 980.0;
    let roll_room = room - 32.0 - if wide { SIDE + 14.0 } else { 0.0 };
    let work = col().w_full().gap(14.0).child(cell_bar(s, t)).child(roll(s, t, roll_room));
    let lower = if wide {
        row().w_full().gap(14.0).items_start().child(work.w(0.0).grow(1.0).min_w(0.0)).child(side(s, t).w(SIDE))
    } else {
        col().w_full().gap(14.0).child(work).child(side(s, t).w_full())
    };
    let inner = col().w_full().padding(14.0).gap(16.0).child(grid(s, t, room - 32.0)).child(lower);
    col().key("music-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(inner).scroll_bar_styled(bars(t, false))
}

/// The parts down, the states across; a press takes a cell.
fn grid(s: &State, t: &Theme, room: f32) -> El {
    let song = &s.music.song;
    let count = song.states.len().max(1) as f32;
    let cell_w = ((room - NAMES - 104.0 - count * 6.0) / count).clamp(92.0, 220.0);
    let mut head = row().gap(6.0).items_center().child(el().w(NAMES));
    for (i, state) in song.states.iter().enumerate() {
        let (id, part) = (state.id, s.music.part);
        let plays = s.music.playing && s.music.place.state == i && s.music.taking != Some(Taking::Delay);
        let here = s.music.state == id;
        head = head.child(row().key(format!("music-state:{}", state.name)).role("button").label(format!("State {}", state.name)).focusable(true).w(cell_w).h(30.0).px(8.0).gap(7.0).items_center().focus_ring(2.0, 0.0, t.focus)
            .border_sides([0.0, 0.0, 2.0, 0.0], if here { t.accent } else { t.line_dim }).hover_fill(t.selected)
            .children(plays.then(|| icon(PLAY, (7.0, 9.0), 1.0, t.good)))
            .child(el().grow(1.0).min_w(0.0).child(text(state.name.clone()).font(t.strong).color(if here { t.text } else { t.muted }).truncate()))
            .child(text(format!("{} bars", state.bars)).font(t.small).color(t.muted))
            .on_press(move |s: &mut State| s.pick_cell(part, id)));
    }
    head = head.child(button(t, "music-state-add", "+ State", false, false).h(30.0).px(10.0).on_press(|s: &mut State| s.add_music_state()));
    let mut out = col().key("music-grid").role("grid").label("Parts and states").gap(6.0).child(head);
    for part in &song.parts {
        let (id, state) = (part.id, s.music.state);
        let here = s.music.part == id;
        let heard = song.heard(part);
        let mut line = row().gap(6.0).items_center()
            .child(row().key(format!("music-part:{}", part.name)).role("button").label(format!("Part {}", part.name)).focusable(true).w(NAMES).h(40.0).px(8.0).gap(8.0).items_center().focus_ring(2.0, 0.0, t.focus).hover_fill(t.selected)
                .border_sides([0.0, 0.0, 0.0, 3.0], role_color(t, part.role))
                .child(el().grow(1.0).min_w(0.0).child(text(part.name.clone()).font(t.strong).color(if here { t.text } else { t.muted }).truncate()))
                .children(part.synth.then(|| text("MIDI").font(t.mono_small).color(t.violet))).children((!heard).then(|| text("off").font(t.small).color(t.danger)))
                .on_press(move |s: &mut State| s.pick_cell(id, state)));
        for st in &song.states {
            line = line.child(cell(s, t, part, st, cell_w));
        }
        out = out.child(line);
    }
    out = out.child(row().child(menu_button(s, t, "music-part-add", "+ Part", "Add a part", false).h(30.0)));
    col().key("music-grid-scroll").w_full().scroll_x().child(out)
}

fn role_color(t: &Theme, role: Role) -> rune::Color {
    match role { Role::Drums => t.warn, Role::Bass => t.info, Role::Chords => t.violet, Role::Lead => t.good }
}

fn cell(s: &State, t: &Theme, part: &Part, state: &Section, w: f32) -> El {
    let (id, st) = (part.id, state.id);
    let here = (s.music.part, s.music.state) == (id, st);
    let clip = s.music.song.clip(id, st);
    let file = clip.map(|c| c.file.as_str()).filter(|f| !f.is_empty());
    let notes = clip.map_or(&[][..], |c| &c.notes);
    let color = role_color(t, part.role);
    let said = match file { Some(f) => format!("sound {f}"), None if notes.is_empty() => "empty".to_string(), None => format!("{} notes", notes.len()) };
    let (low, high) = part.role.range();
    let steps = s.music.song.steps(st).max(1) as f32;
    let face = match file {
        Some(f) => row().w_full().h_full().px(8.0).gap(7.0).items_center().child(el().size(7.0, 7.0).fill(color))
            .child(text(f.rsplit('/').next().unwrap_or(f).to_string()).font(t.small).color(t.text).truncate()),
        None => {
            let marks: Vec<[f32; 4]> = notes.iter().map(|n| {
                let y = 1.0 - (n.key.clamp(low, high) - low) as f32 / (high - low).max(1) as f32;
                [4.0 + n.at as f32 / steps * (w - 8.0), 5.0 + y * 27.0, (n.len as f32 / steps * (w - 8.0) - 0.5).max(1.5), 3.0]
            }).collect();
            el().w_full().h_full().shape_with(move |_, _| marks.iter().fold(Shape::new(), |shape, r| shape.rect(*r, color)))
        }
    };
    el().key(format!("cell:{}:{}", part.name, state.name)).role("gridcell").label(format!("{} in {}: {said}", part.name, state.name)).checked(here).focusable(true)
        .w(w).h(40.0).cut(if here { t.selected } else { t.bg }, if here { t.accent } else { t.line_dim }).hot(t).focus_ring(2.0, 1.0, t.focus)
        .child(face).on_press(move |s: &mut State| s.pick_cell(id, st))
}

/// What can be done with the cell in hand.
fn cell_bar(s: &State, t: &Theme) -> El {
    let song = &s.music.song;
    let (Some(part), Some(state)) = (song.part(s.music.part), song.state(s.music.state)) else { return el() };
    let drums = part.role == Role::Drums;
    let mut bar = row().w_full().gap(8.0).items_center().flex_wrap()
        .child(text(format!("{}, {}", part.name, state.name)).key("music-cell-name").font(t.heading).color(t.title).truncate())
        .child(el().w(4.0))
        .child(menu_button(s, t, "music-pattern", "Patterns", "Fill the cell with a ready pattern, on the chords of the state", false))
        .child(button(t, "music-idea", "Idea", false, false).help("Writes something of its own in the key and on the chords, another one at every press. No AI.").on_press(|s: &mut State| s.put_idea()));
    if !drums {
        bar = bar.child(small_button(t, "music-down".into(), "- Oct", "An octave lower").on_press(|s: &mut State| s.transpose(-12))).child(small_button(t, "music-up".into(), "+ Oct", "An octave higher").on_press(|s: &mut State| s.transpose(12)));
        let mut lengths = row().role("radiogroup").label("Length of a new note").focus_group().gap(4.0).items_center();
        for (n, name) in [(1u16, "1/16"), (2, "1/8"), (4, "1/4"), (8, "1/2"), (16, "1")] {
            lengths = lengths.child(choice(t, format!("brush:{n}"), name, s.music.brush == n).on_press(move |s: &mut State| s.music.brush = n));
        }
        bar = bar.child(lengths);
    }
    let keys_on = matches!(s.music.taking, Some(Taking::Keys(..)));
    bar.child(spacer())
        .child(button(t, "music-keys", if keys_on { "Stop keys" } else { "Record keys" }, keys_on, false).help("Play on a MIDI keyboard over the loop: the notes land on sixteenths.").on_press(|s: &mut State| s.record_keys()))
        .child(button(t, "music-record", "Record synth", false, false).help("The synth plays this cell; the second round becomes a sound file the cell plays from then on.").on_press(|s: &mut State| s.record_sound()))
        .child(ai_button(t, "music-stem", "AI stem", "Opens AI Concepts with a description of this part. Nothing is sent before Send.").on_press(|s: &mut State| s.ask_stem()))
        .child(more_button(s, t, "music-cell", "More for this cell", false))
}

/// The notes of the cell: steps across, keys down.
fn roll(s: &State, t: &Theme, room: f32) -> El {
    let song = &s.music.song;
    let Some(part) = song.part(s.music.part) else { return el() };
    let clip = s.music.clip();
    let file = clip.map(|c| c.file.clone()).filter(|f| !f.is_empty());
    let role = part.role;
    let rows = rows(role);
    let steps = song.steps(s.music.state);
    let drums = role == Role::Drums;
    let row_h = if drums { 20.0 } else { KEY_H };
    let step_w = ((room - KEYS_W - 4.0) / steps.max(1) as f32).floor().clamp(9.0, 40.0);
    let (w, h) = (steps as f32 * step_w, rows.len() as f32 * row_h);
    let at_row = |key: u8| rows.iter().position(|k| *k == key);
    let (bar, color) = (song.bar_steps(), role_color(t, role));
    let faint = if file.is_some() { 0.45 } else { 1.0 };

    let mut ground = Shape::new();
    for (i, key) in rows.iter().enumerate() {
        let y = i as f32 * row_h;
        let fill = if drums { if i % 2 == 0 { t.bg } else { t.bar } } else if key % 12 == song.root { t.selected } else if song.in_scale(*key) { t.bg } else { t.bar };
        ground = ground.rect([0.0, y, w, row_h], fill).rect([0.0, y + row_h - 1.0, w, 1.0], t.line_dim.alpha(0.5));
    }
    for step in 0..=steps {
        let line = if step % bar == 0 { t.muted.alpha(0.6) } else if step % STEPS == 0 { t.line_dim } else { t.line_dim.alpha(0.35) };
        ground = ground.rect([step as f32 * step_w, 0.0, 1.0, h], line);
    }
    for n in clip.iter().flat_map(|c| &c.notes) {
        let Some(i) = at_row(n.key) else { continue };
        let held = s.music.held.as_ref().is_some_and(|_| s.music.at.0 == n.at && s.music.at.1 == n.key);
        let fill = (if held { t.accent_hi } else { color }).alpha(if n.vel > 80 { faint } else { 0.55 * faint });
        let (x, y, long) = (n.at as f32 * step_w, i as f32 * row_h, n.len as f32 * step_w);
        ground = ground.rect([x + 1.0, y + 1.0, long - 2.0, row_h - 3.0], fill).rect([x + long - 3.0, y + 1.0, 2.0, row_h - 3.0], t.text.alpha(0.5 * faint));
    }
    let shown = song.states.get(s.music.place.state).is_some_and(|x| x.id == s.music.state);
    if s.music.playing && shown {
        ground = ground.rect([s.music.drawn as f32 * step_w, 0.0, step_w, h], t.accent.alpha(0.22));
    }
    let (at, key) = s.music.at;
    let cursor = at_row(key).filter(|_| (at as usize) < steps).map(|i| el().absolute(at as f32 * step_w, i as f32 * row_h).key("roll-at").size(step_w + 1.0, row_h).border(1.0, t.focus.alpha(0.7)));
    let find = { let rows = rows.clone(); move |x: f32, y: f32| ((x / step_w).floor() as i32, rows[((y / row_h).floor().max(0.0) as usize).min(rows.len() - 1)] as i32) };
    let ends: Vec<(u16, u8, u16)> = clip.iter().flat_map(|c| &c.notes).map(|n| (n.at, n.key, n.len)).collect();
    let name = music::key_name(role, key);
    let field = el().key("music-roll").role("application").label(format!("Notes: step {}, {name}, {} notes", at + 1, ends.len()))
        .help("Press to put a note, drag to make it longer. Press a note to take it out, drag it to move it, drag its end for its length. Shift: soft or loud. Keys: arrows and Return.")
        .focusable(true).size(w + 1.0, h).shape(ground).children(cursor).focus_ring(2.0, 0.0, t.focus)
        .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| match d.phase {
            Phase::Down => {
                let (step, key) = find(d.x, d.y);
                let end = ends.iter().any(|(at, k, len)| *k as i32 == key && *len > 1 && { let right = (at + len) as f32 * step_w; d.x < right && d.x > right - 6.0 });
                s.roll_down(step, key, end, tx.mods().shift);
            }
            Phase::Move => { let (step, key) = find(d.x, d.y); s.roll_move(step, key) }
            Phase::Up => s.roll_up(d.cancelled()),
        })
        .on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods.cmd || ev.mods.alt { return false; }
            match ev.key {
                Key::Left => s.roll_walk(-1, 0),
                Key::Right => s.roll_walk(1, 0),
                Key::Up => s.roll_walk(0, 1),
                Key::Down => s.roll_walk(0, -1),
                Key::Enter => s.roll_toggle(),
                _ => return false,
            }
            tx.scroll_into_view("roll-at");
            true
        });
    let mut keys = col().w(KEYS_W).sticky_left(0.0);
    for key in &rows {
        let (k, root) = (*key, key % 12 == song.root);
        // Every key of the drums has its word; of the others only the ones of the scale.
        let label = if drums || song.in_scale(k) { music::key_name(role, k) } else { String::new() };
        keys = keys.child(el().w_full().h(row_h).px(4.0).justify_center().fill(if !drums && !song.in_scale(k) { t.bar } else { t.panel }).hover_fill(t.selected)
            .child(text(label).font(t.mono_small).color(if root && !drums { t.accent_hi } else { t.muted }).truncate()).on_press(move |s: &mut State| s.try_note(k)));
    }
    let mut chords = row().h(CHORDS_H).fill(t.panel).sticky_top(0.0).child(el().w(KEYS_W));
    for b in 0..steps / bar.max(1) {
        chords = chords.child(row().w(bar as f32 * step_w).h_full().px(4.0).items_center().child(text(format!("{}  {}", b + 1, song.chord_name(song.chord(s.music.state, b)))).font(t.mono_small).color(t.muted).truncate()));
    }
    let mut out = col().w_full().gap(8.0);
    if let Some(file) = file {
        let long = s.music.seconds(&file).map(|n| format!(", {n:.1} s")).unwrap_or_default();
        out = out.child(row().key("music-file").w_full().min_h(34.0).px(10.0).gap(10.0).items_center().cut(t.selected, t.accent)
            .child(el().size(8.0, 8.0).fill(color)).child(el().grow(1.0).min_w(0.0).child(text(format!("Plays {file}{long}")).font(t.body).color(t.text).truncate_head()))
            .child(button(t, "music-unfile", "Play the notes", false, false).h(26.0).px(10.0).on_press(|s: &mut State| s.drop_sound())));
    }
    out.child(col().key("music-roll-scroll").w_full().h((CHORDS_H + h).min(CHORDS_H + ROLL_H) + 2.0).border(1.0, t.line_dim).scroll_xy().child(col().child(chords).child(row().child(keys).child(field))).scroll_bar_styled(bars(t, false)))
}

/// Brings the notes of the cell in hand into the sight of the roll.
pub fn show_notes(s: &State, tx: &mut Tx) {
    let Some(part) = s.music.song.part(s.music.part) else { return };
    let rows = rows(part.role);
    let keys: Vec<u8> = s.music.clip().iter().flat_map(|c| &c.notes).map(|n| n.key).collect();
    let (low, high) = (keys.iter().min().copied(), keys.iter().max().copied());
    let middle = low.zip(high).map_or(s.music.at.1, |(l, h)| ((l as u16 + h as u16) / 2) as u8);
    let row = rows.iter().position(|k| *k == middle).unwrap_or(rows.len() / 2);
    let y = if part.role == Role::Drums { 0.0 } else { row as f32 * KEY_H - ROLL_H / 2.0 };
    tx.scroll_to_instant("music-roll-scroll", 0.0, y.max(0.0));
}

/// The part and the state in hand.
fn side(s: &State, t: &Theme) -> El {
    let song = &s.music.song;
    let (Some(part), Some(state)) = (song.part(s.music.part), song.state(s.music.state)) else { return el() };
    let line = |name: &str, control: El| row().w_full().min_h(30.0).gap(10.0).items_center().child(el().w(86.0).child(text(name.to_string()).font(t.body).color(t.muted))).child(el().grow(1.0).min_w(0.0).child(control));
    let card = || col().w_full().padding(12.0).gap(8.0).cut(t.bg, t.line_dim);
    let field = |edit, key: &'static str, label: &str, to: fn(&mut State) -> &mut rune::TextEdit| in_box(t, boxed_input(t, edit, key, label, label).on_edit(to).on_submit(|s: &mut State, _| s.keep_music()).on_focus_change(|s: &mut State, on, _| if !on { s.keep_music() })).w_full();
    let (pid, sid, on) = (part.id, state.id, part.synth);
    let gone = |id: u32, key: &str, name: &str| {
        let what = format!("music:{id}");
        let armed = s.armed == what;
        small_button(t, key.to_string(), if armed { "Really?" } else { "Delete" }, &format!("Delete {name} with its notes. Undo brings it back.")).on_press(move |s: &mut State| if s.second_press(&what) { s.remove_music(id) })
    };
    let first = card().child(row().w_full().items_center().child(caption(t, "Part", role_color(t, part.role))).child(spacer()).child(gone(pid, "part-delete", &part.name)))
        .child(field(&s.music.part_name, "part-name", "Name of the part", |s| &mut s.music.part_name))
        .child(toggle(t, "part-synth".into(), "Play it on the synth (MIDI)", on).on_press(move |s: &mut State| s.part_edit(|p| p.synth = !on)))
        .child(if on {
            line("Channel", row().gap(8.0).child(drop(s, t, "music-channel".into(), part.channel.to_string(), "MIDI channel".into(), false)).child(small_button(t, "music-devices-open".into(), "Devices...", "Pick the synth and the input").on_press(|s: &mut State| s.ask_devices())))
        } else {
            line("Voice", drop(s, t, "music-voice".into(), part.voice.label().into(), "CedarHub's own voice for this part".into(), false))
        })
        .child(words(t, if on { if s.settings.midi_out.is_empty() { "No synth is picked yet: open Devices.".to_string() } else { format!("Goes to {}.", s.settings.midi_out) } } else { format!("Comes in at intensity {:.0}%. Mix has the levels.", part.from * 100.0) }, t.muted));
    let bars_now = state.bars;
    let step = |key: &str, label: &str, name: &str| small_button(t, key.to_string(), label, name);
    let longer = row().gap(6.0).items_center()
        .child(step("bars-less", "-", "Half as long").on_press(|s: &mut State| s.section_edit(|x| x.bars = (x.bars / 2).max(1))))
        .child(text(format!("{bars_now} bars")).key("music-bars").font(t.mono).color(t.text))
        .child(step("bars-more", "+", "Twice as long").on_press(|s: &mut State| s.section_edit(|x| x.bars = (x.bars * 2).min(music::MAX_BARS))));
    let mut chords = row().w_full().gap(5.0).flex_wrap();
    for (i, c) in state.chords.iter().enumerate() {
        chords = chords.child(drop(s, t, format!("music-chord:{i}"), song.chord_name(*c), format!("Chord of bar {}", i + 1), false));
    }
    let count = state.chords.len();
    chords = chords.children((count < 8).then(|| step("chord-more", "+", "One chord more").h(28.0).on_press(|s: &mut State| s.section_edit(|x| x.chords.push(0)))))
        .children((count > 1).then(|| step("chord-less", "-", "One chord less").h(28.0).on_press(|s: &mut State| s.section_edit(|x| { x.chords.pop(); }))));
    let mut enter = row().role("radiogroup").label("When it comes").focus_group().w_full().gap(5.0).flex_wrap();
    for e in Enter::ALL {
        enter = enter.child(choice(t, format!("enter:{}", e.label()), e.label(), state.enter == e).on_press(move |s: &mut State| s.section_edit(|x| x.enter = e)));
    }
    let fade = row().gap(6.0).items_center().child(step("fade-less", "-", "A shorter fade").on_press(|s: &mut State| s.section_edit(|x| x.fade = (x.fade - 0.25).max(0.0))))
        .child(text(format!("{:.2} s", state.fade)).font(t.mono).color(t.text)).child(step("fade-more", "+", "A longer fade").on_press(|s: &mut State| s.section_edit(|x| x.fade = (x.fade + 0.25).min(8.0))));
    let stinger = if state.stinger.is_empty() { row().child(step("stinger-pick", "Pick...", "A short sound played once as the state begins").on_press(|s: &mut State| s.ask_sound(SoundFor::Stinger))) } else {
        row().w_full().gap(6.0).items_center().child(el().grow(1.0).min_w(0.0).child(text(state.stinger.clone()).font(t.small).color(t.text).truncate_head())).child(super::dialog::cross(t, "stinger-drop".into(), "Take the stinger off").on_press(|s: &mut State| s.section_edit(|x| x.stinger.clear())))
    };
    let second = card().child(row().w_full().items_center().child(caption(t, "State", t.accent_hi)).child(spacer()).child(gone(sid, "state-delete", &state.name)))
        .child(field(&s.music.state_name, "state-name", "Name of the state", |s| &mut s.music.state_name))
        .child(line("Length", longer))
        .child(row().w_full().items_center().child(text("Chords, one a bar").font(t.body).color(t.muted)).child(spacer()).child(drop(s, t, "music-chords".into(), "Ready ones".into(), "Ready chord progressions".into(), false)))
        .child(chords)
        .child(words(t, "Patterns follow the chords when they are put in. Notes that are there already stay.", t.muted))
        .child(text("Comes at").font(t.body).color(t.muted)).child(enter)
        .child(line("Fade", fade)).child(line("Stinger", stinger));
    col().gap(12.0).child(first).child(second)
}

// ── Mix ─────────────────────────────────────────────────────────────────────────────────────

/// A bar that is dragged, 0 to 1. `set` gets the value and whether the hand let go.
fn slider(t: &Theme, key: String, name: String, at: f32, mark: Option<f32>, color: rune::Color, set: impl Fn(&mut State, f32, bool) + Clone + 'static) -> El {
    let by_key = set.clone();
    el().key(key).role("slider").label(format!("{name}: {:.0}%", at * 100.0)).help("Drag, or the arrow keys").focusable(true).w_full().min_w(0.0).h(28.0).focus_ring(2.0, 1.0, t.focus)
        .shape_with({
            let (ground, line, knob) = (t.bg, t.line_dim, t.text);
            move |[w, h], _| {
                let y = (h / 2.0 - 4.0).floor();
                let mut shape = Shape::new().rect([0.0, y, w, 8.0], line).rect([1.0, y + 1.0, w - 2.0, 6.0], ground).rect([1.0, y + 1.0, (w - 2.0) * at.clamp(0.0, 1.0), 6.0], color);
                if let Some(m) = mark { shape = shape.rect([(w * m).floor(), y - 4.0, 2.0, 16.0], line); }
                shape.rect([((w - 6.0) * at.clamp(0.0, 1.0)).floor(), y - 5.0, 6.0, 18.0], knob)
            }
        })
        .on_drag(move |s: &mut State, d: &mut Drag, _: &mut Tx| if d.w > 0.0 { set(s, (d.x / d.w).clamp(0.0, 1.0), d.phase == Phase::Up) })
        .on_key(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let by = match ev.key { Key::Left | Key::Down => -0.05, Key::Right | Key::Up => 0.05, _ => return false };
            by_key(s, (at + by).clamp(0.0, 1.0), true);
            true
        })
}

/// The states to go to, the intensity, and a line per part.
fn mix(s: &State, t: &Theme) -> El {
    let song = &s.music.song;
    let mut states = row().w_full().gap(8.0).flex_wrap();
    for (i, state) in song.states.iter().enumerate() {
        let id = state.id;
        let plays = s.music.playing && s.music.place.state == i;
        let waits = s.music.playing && s.music.place.next == Some(i);
        states = states.child(col().key(format!("go:{}", state.name)).role("button").label(format!("Go to {}", state.name)).checked(plays).focusable(true).min_w(150.0).px(14.0).py(10.0).gap(4.0)
            .cut(if plays { t.selected } else { t.bg }, if plays { t.good } else if waits { t.warn } else { t.line }).hot(t).focus_ring(2.0, 2.0, t.focus)
            .child(text(state.name.clone()).font(t.heading).color(t.text))
            .child(text(if plays { "Plays now".to_string() } else if waits { format!("Comes: {}", state.enter.label().to_lowercase()) } else { format!("{}, fade {:.2} s", state.enter.label(), state.fade) }).font(t.small).color(if plays { t.good } else if waits { t.warn } else { t.muted }))
            .on_press(move |s: &mut State| s.music_go(id)));
    }
    let i = s.music.intensity;
    let intensity = row().w_full().gap(14.0).items_center().child(el().w(110.0).child(text("Intensity").font(t.strong).color(t.text)))
        .child(el().grow(1.0).min_w(0.0).max_w(640.0).child(slider(t, "music-intensity".into(), "Intensity".into(), i, None, t.accent, |s, v, _| s.set_intensity(v))))
        .child(el().w(48.0).child(text(format!("{:.0}%", i * 100.0)).font(t.mono).color(t.text)));
    let narrow = shell::content_width(s, t) < 900.0;
    let mut list = col().key("music-mixer").role("list").label("Parts").w_full().gap(6.0);
    if !narrow {
        let word = |w: &str| text(w.to_string()).font(t.small).color(t.muted);
        list = list.child(row().w_full().px(10.0).gap(14.0).child(el().w(130.0)).child(el().w(120.0)).child(el().grow(1.0).w(0.0).child(word("Level"))).child(el().w(48.0)).child(el().grow(1.0).w(0.0).child(word("Comes in at this intensity"))).child(el().w(48.0)));
    }
    for part in &song.parts {
        let id = part.id;
        let (mute, solo) = (part.mute, part.solo);
        let level = song.level(part, i);
        let edit = move |s: &mut State, done: bool, f: &dyn Fn(&mut Part)| s.song_slide(done, |x| if let Some(p) = x.part_mut(id) { f(p) });
        let name = row().w(130.0).gap(8.0).items_center().child(el().size(8.0, 22.0).fill(role_color(t, part.role).alpha(if level > 0.01 { 1.0 } else { 0.25 })))
            .child(el().grow(1.0).min_w(0.0).child(text(part.name.clone()).font(t.strong).color(if level > 0.01 { t.text } else { t.muted }).truncate()));
        let keys = row().w(120.0).gap(6.0)
            .child(choice(t, format!("mute:{}", part.name), "Mute", mute).role("checkbox").on_press(move |s: &mut State| s.song_edit(|x| if let Some(p) = x.part_mut(id) { p.mute = !mute })))
            .child(choice(t, format!("solo:{}", part.name), "Solo", solo).role("checkbox").on_press(move |s: &mut State| s.song_edit(|x| if let Some(p) = x.part_mut(id) { p.solo = !solo })));
        let gain = slider(t, format!("gain:{}", part.name), format!("Level of {}", part.name), part.gain / 1.5, Some(1.0 / 1.5), role_color(t, part.role), move |s, v, done| edit(s, done, &|p| p.gain = (v * 150.0).round() / 100.0));
        let from = slider(t, format!("from:{}", part.name), format!("{} comes in at intensity", part.name), part.from, Some(i), t.muted, move |s, v, done| edit(s, done, &|p| p.from = ((v * 100.0).round() / 100.0).min(0.95)));
        let number = |n: f32| el().w(48.0).child(text(format!("{:.0}%", n * 100.0)).font(t.mono_small).color(t.muted));
        let line = |inner: El| inner.w_full().px(10.0).py(6.0).gap(14.0).items_center().cut(t.bg, t.line_dim);
        list = list.child(if narrow {
            let small = |w: &str, bar: El, n: f32| row().w_full().gap(10.0).items_center().child(el().w(64.0).child(text(w.to_string()).font(t.small).color(t.muted))).child(el().grow(1.0).min_w(0.0).child(bar)).child(number(n));
            line(col()).items_stretch().gap(4.0).child(row().gap(14.0).child(name).child(keys)).child(small("Level", gain, part.gain)).child(small("Comes in", from, part.from))
        } else {
            line(row()).child(name).child(keys).child(el().grow(1.0).w(0.0).child(gain)).child(number(part.gain)).child(el().grow(1.0).w(0.0).child(from)).child(number(part.from))
        });
    }
    let inner = col().w_full().padding(14.0).gap(18.0)
        .child(col().w_full().gap(8.0).child(caption(t, "States: what the game asks for", t.muted)).child(states)).child(intensity)
        .child(list)
        .child(words(t, "This is how it will go in the game: a state comes when its own rule says so, with its fade and stinger, and the parts come in one after another as the intensity grows. A part on the synth cannot be turned down from here, only on or off, until it is recorded.", t.muted));
    col().key("music-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(inner).scroll_bar_styled(bars(t, false))
}

// ── Cues ────────────────────────────────────────────────────────────────────────────────────

fn cues(s: &State, t: &Theme) -> El {
    let targets = s.cue_targets();
    let mut list = col().key("music-cues").role("list").label("What plays where").w_full().max_w(860.0).gap(4.0);
    let mut kind = "";
    for (target, name) in &targets {
        let here = if target.starts_with("place:") { "Places of the world maps" } else { "Scenes of the game" };
        if here != kind {
            list = list.child(el().pt(if kind.is_empty() { 0.0 } else { 12.0 }).pb(4.0).child(caption(t, here, t.muted)));
            kind = here;
        }
        let words = s.cue_words(target);
        let to = target.clone();
        list = list.child(row().key(format!("cue-line:{name}")).w_full().min_h(40.0).px(10.0).gap(10.0).items_center().cut(t.bg, t.line_dim)
            .child(el().grow(1.0).min_w(0.0).child(text(name.clone()).font(t.strong).color(t.text).truncate()))
            .children(words.is_some().then(|| icon_button(t, &format!("cue-play:{name}"), &format!("Play what {name} asks for"), icon(PLAY, (7.0, 9.0), 1.5, t.good), false).on_press(move |s: &mut State| s.play_cue(&to))))
            .child(drop(s, t, format!("music-cue:{target}"), words.clone().unwrap_or_else(|| "Nothing".to_string()), format!("What plays at {name}"), words.is_some())));
    }
    if targets.is_empty() {
        list = list.child(empty(t, "cues-none", "No places and no scenes yet", "Places of a world map (blocks of the category Place) and the scenes in the build settings of the Unity project stand here, each with the piece and the state it asks for.", false));
    }
    let inner = col().w_full().padding(14.0).gap(12.0)
        .child(words(t, "What the game should play at a place or in a scene. It goes into CedarHubMusic.cs with the export, and the world map shows it.", t.muted)).child(list);
    col().key("music-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(inner).scroll_bar_styled(bars(t, false))
}

// ── Dialogs ─────────────────────────────────────────────────────────────────────────────────

/// The synth, the keyboard and the input it is recorded from.
pub fn devices(s: &State, t: &Theme) -> El {
    let (set, ports) = (&s.settings, &s.music.ports);
    // What was picked stays in the list when it is not plugged in.
    let picks = |key: &str, name: &str, there: Vec<String>, now: &str, put: fn(&mut crate::settings::Settings, String)| {
        let mut line = row().role("radiogroup").label(name.to_string()).focus_group().w_full().gap(6.0).flex_wrap()
            .child(choice(t, format!("{key}:none"), "None", now.is_empty()).on_press(move |s: &mut State| s.set_devices(|x| put(x, String::new()))));
        for port in &there {
            let to = port.clone();
            line = line.child(choice(t, format!("{key}:{port}"), port, port == now).on_press(move |s: &mut State| s.set_devices(|x| put(x, to.clone()))));
        }
        if !now.is_empty() && !there.iter().any(|p| p == now) {
            line = line.child(choice(t, format!("{key}:gone"), &format!("{now} (not plugged in)"), true));
        }
        line
    };
    let part = |name: &str, about: &str, body: El| col().w_full().gap(7.0).child(text(name.to_string()).font(t.strong).color(t.text)).child(words(t, about, t.muted)).child(body);
    let inputs = ports.audio_in.iter().map(|(n, _)| n.clone()).collect();
    let channels = ports.audio_in.iter().find(|(n, _)| *n == set.audio_in).map_or(0, |(_, c)| *c);
    let stereo = set.audio_stereo;
    let mut input = col().w_full().gap(8.0).child(picks("audio-in", "Sound input", inputs, &set.audio_in, |x, v| { x.audio_in = v; x.audio_channel = 0; }));
    if channels > 1 {
        let mut line = row().w_full().gap(6.0).items_center().flex_wrap().child(text("Channel").font(t.body).color(t.muted));
        for c in 0..channels.min(16) {
            line = line.child(choice(t, format!("audio-channel:{}", c + 1), &if stereo && c + 1 < channels { format!("{} and {}", c + 1, c + 2) } else { format!("{}", c + 1) }, set.audio_channel == c).on_press(move |s: &mut State| s.set_devices(|x| x.audio_channel = c)));
        }
        input = input.child(line).child(toggle(t, "audio-stereo".into(), "Stereo: two channels", stereo).on_press(move |s: &mut State| s.set_devices(|x| x.audio_stereo = !stereo)));
    }
    let clock = set.midi_clock;
    let listens = s.music.taking == Some(Taking::Delay);
    let late = row().w_full().gap(8.0).items_center().flex_wrap()
        .child(small_button(t, "delay-less".into(), "-", "One millisecond less").on_press(|s: &mut State| s.set_devices(|x| x.audio_delay = x.audio_delay.saturating_sub(1))))
        .child(text(format!("{} ms", set.audio_delay)).key("audio-delay").font(t.mono).color(t.text))
        .child(small_button(t, "delay-more".into(), "+", "One millisecond more").on_press(|s: &mut State| s.set_devices(|x| x.audio_delay = (x.audio_delay + 1).min(crate::settings::MAX_DELAY))))
        .child(button(t, "delay-measure", if listens { "Listening..." } else { "Measure" }, false, false).on_press(|s: &mut State| s.measure_delay()));
    let body = col().w_full().gap(18.0).padding(14.0)
        .child(part("Synth (MIDI out)", "Parts marked \"Play it on the synth\" send their notes here.", col().w_full().gap(8.0).child(picks("midi-out", "Synth", ports.midi_out.clone(), &set.midi_out, |x, v| x.midi_out = v))
            .child(toggle(t, "midi-clock".into(), "Send the beat too (MIDI clock)", clock).on_press(move |s: &mut State| s.set_devices(|x| x.midi_clock = !clock)))))
        .child(part("Keyboard (MIDI in)", "\"Record keys\" listens to it. It can be the synth itself.", picks("midi-in", "Keyboard", ports.midi_in.clone(), &set.midi_in, |x, v| x.midi_in = v)))
        .child(part("Recorder (sound in)", "Where the sound of the synth comes into the computer. The first recording asks macOS for the microphone: any sound input counts as one.", input))
        .child(part("Delay", "How late the sound of the synth comes back. Measure plays one note and listens; recordings are moved by that.", late));
    let note = match &s.notice { Some(crate::app::Notice::Error(e)) => Some(words(t, e.clone(), t.danger).role("alert")), Some(crate::app::Notice::Info(e)) if e.contains("ms late") => Some(words(t, e.clone(), t.good)), _ => None };
    let body = col().w_full().gap(10.0).child(well(t, "devices-scroll", (t.window.1 - 260.0).clamp(160.0, 560.0), col().w_full().child(body))).children(note);
    Dialog::new("Devices", "music", 680.0).about("The synth you play on and the input it is recorded from. Nothing is sent or recorded until you press Play or Record.").open(t, |s: &mut State| { s.music_stop(); s.prompt_cancel() }, body,
        vec![button(t, "devices-again", "Look again", false, false).on_press(|s: &mut State| s.devices_again()), gap(), close(t, "Done").autofocus()])
}

/// The sounds of the project.
pub fn sounds(s: &State, t: &Theme) -> El {
    let found = s.sound_choices();
    let mut list = col().key("sound-list").role("listbox").label("Sounds").w_full().gap(1.0).padding(6.0);
    for rel in &found {
        let (to, name) = ((*rel).clone(), crate::workspace::slashed(rel));
        list = list.child(super::dialog::pick(t, format!("sound:{name}"), name.clone(), false).child(text(name).font(t.body).color(t.text).truncate_head()).on_press(move |s: &mut State| s.pick_sound(&to)));
    }
    if found.is_empty() {
        list = list.child(words(t, if s.music.files.is_empty() { "The project has no sound files yet (MP3, WAV, OGG, FLAC, AIFF, M4A)." } else { "No sound goes by these words." }, t.muted).key("sounds-none"));
    }
    let field = in_box(t, boxed_input(t, &s.music.query, "sound-query", "Find a sound", "Find a sound").on_edit(|s: &mut State| &mut s.music.query).autofocus()).w_full();
    let about = if s.music.sound_for == SoundFor::Cell { "The cell plays it in place of its notes, cut to the length of the loop. The file is only read." } else { "It plays once as the state begins." };
    Dialog::new("Pick a sound", "sound", 640.0).about(about).open(t, |s: &mut State| s.prompt_cancel(), col().w_full().gap(10.0).child(field).child(well(t, "sounds-scroll", (t.window.1 - 320.0).clamp(140.0, 420.0), list)), vec![close(t, "Cancel")])
}
