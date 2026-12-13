//! The Music section: the pieces of the project, the one being written, how it plays, and what
//! is recorded, made by AI or exported from it. The music itself is in [`crate::music`], its
//! sound in [`crate::audio`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::TextEdit;
use rusqlite::{OptionalExtension, params};

use crate::app::{Notice, Prompt, State, Tab};
use crate::audio::{self, Loop, Mixer, Place, Ports, Wires, hold};
use crate::music::{self, Clip, Event, Frames, Note, PATTERNS, Part, RATE, Role, STEPS, Section, Song};
use crate::sheets::taken;
use crate::store::{Store, StoreError};
use crate::workspace::slashed;

/// The folder recordings and exported stems go to.
pub const DIR: &str = "Music";
/// The largest sound file a cell plays.
const MAX_SOUND: u64 = 256 * 1024 * 1024;
const UNDO: usize = 100;
/// A recording goes on this long after the round it keeps, for what comes late.
const AFTER: usize = RATE as usize * 3 / 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Arrange,
    Mix,
    Cues,
}

/// What a place of a world map or a scene of the game plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cue {
    /// `place:<block id>` or `scene:<name>`.
    pub target: String,
    pub piece: i64,
    pub state: u32,
}

/// What is being recorded.
#[derive(Clone, Debug, PartialEq)]
pub enum Taking {
    /// The sound of the synth, into this part and state.
    Sound(u32, u32),
    /// The keys of the keyboard, into this part and state: the keys that are down, each with
    /// the step it went down at and how hard.
    Keys(u32, u32, Vec<(u8, usize, u8)>),
    /// How late the synth comes back.
    Delay,
}

/// What a sound file picked from the list is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SoundFor {
    #[default]
    Cell,
    /// The sound a state begins with.
    Stinger,
}

/// A note in the hand: the notes of the cell as they were, the one held, and what the hand does.
#[derive(Clone, Debug)]
pub struct Held {
    before: Song,
    note: Note,
    /// Where it was taken: the step within the note and the key.
    from: (i32, i32),
    long: bool,
    moved: bool,
    new: bool,
}

/// The sound of a cell: what it was made from, and its frames when it has any.
type Bed = (String, Option<Arc<Frames>>);

#[derive(Default)]
pub struct Desk {
    pub list: Vec<(i64, String)>,
    pub open: Option<i64>,
    pub song: Song,
    pub view: View,
    pub name: TextEdit,
    pub rename: Option<TextEdit>,
    /// The cell in hand.
    pub part: u32,
    pub state: u32,
    /// The fields of the part, the state and the tempo in hand.
    pub part_name: TextEdit,
    pub state_name: TextEdit,
    pub bpm: TextEdit,
    undo: Vec<Song>,
    redo: Vec<Song>,
    /// The length in steps a new note gets.
    pub brush: u16,
    /// The roll has yet to be turned to the notes of the cell.
    pub home: bool,
    /// Where the keyboard stands in the roll: a step and a key.
    pub at: (u16, u8),
    pub held: Option<Held>,
    /// The song before a slider was taken.
    slide: Option<Song>,
    pub intensity: f32,
    pub playing: bool,
    pub place: Place,
    pub drawn: usize,
    pub taking: Option<Taking>,
    /// A single note is being heard; the sound goes off a little after it.
    tried: Option<Instant>,
    /// The loudest the input was since the last look.
    pub level: f32,
    mixer: Arc<Mutex<Mixer>>,
    on: Arc<Mutex<Vec<bool>>>,
    beds: HashMap<(u32, u32), Bed>,
    sounds: HashMap<String, Option<Arc<Frames>>>,
    seed: u64,
    pub cues: Vec<Cue>,
    /// The names of the states of every piece, for what plays where.
    names: HashMap<(i64, u32), String>,
    pub scenes: Vec<String>,
    pub ports: Ports,
    pub files: Vec<PathBuf>,
    pub sound_for: SoundFor,
    pub query: TextEdit,
}

impl Desk {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn title(&self) -> Option<&str> {
        self.list.iter().find(|(id, _)| Some(*id) == self.open).map(|(_, name)| name.as_str())
    }
    pub fn clip(&self) -> Option<&Clip> {
        self.song.clip(self.part, self.state)
    }
    /// How long the sound file of a cell or a stinger is, once it was read.
    pub fn seconds(&self, file: &str) -> Option<f64> {
        self.sounds.get(file)?.as_ref().map(|f| f.len() as f64 / RATE as f64)
    }
    pub fn cue(&self, target: &str) -> Option<&Cue> {
        self.cues.iter().find(|c| c.target == target)
    }
}

impl Store {
    pub fn pieces(&self) -> Result<Vec<(i64, String)>, StoreError> {
        let mut q = self.conn.prepare("SELECT id, name FROM music ORDER BY name COLLATE NOCASE")?;
        Ok(q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
    }
    pub fn piece(&self, id: i64) -> Result<Option<Song>, StoreError> {
        let text: Option<String> = self.conn.query_row("SELECT data FROM music WHERE id = ?1", [id], |r| r.get(0)).optional()?;
        text.map(|t| Song::read(&t).map_err(|e| StoreError::Invalid(format!("The piece cannot be read: {e}")))).transpose()
    }
    pub fn add_piece(&self, name: &str, song: &Song) -> Result<i64, StoreError> {
        self.conn.execute("INSERT INTO music (name, data) VALUES (?1, ?2)", params![piece_name(name)?, song.write()]).map_err(|e| taken(e, "A piece with this name exists already"))?;
        Ok(self.conn.last_insert_rowid())
    }
    pub fn rename_piece(&self, id: i64, name: &str) -> Result<(), StoreError> {
        self.conn.execute("UPDATE music SET name = ?2 WHERE id = ?1", params![id, piece_name(name)?]).map_err(|e| taken(e, "A piece with this name exists already"))?;
        Ok(())
    }
    pub fn save_piece(&self, id: i64, song: &Song) -> Result<(), StoreError> {
        self.conn.execute("UPDATE music SET data = ?2 WHERE id = ?1", params![id, song.write()])?;
        Ok(())
    }
    pub fn delete_piece(&self, id: i64) -> Result<(), StoreError> {
        self.conn.execute("DELETE FROM music WHERE id = ?1", [id])?;
        Ok(())
    }
    pub fn cues(&self) -> Result<Vec<Cue>, StoreError> {
        let mut q = self.conn.prepare("SELECT target, music_id, state FROM music_cue ORDER BY target")?;
        Ok(q.query_map([], |r| Ok(Cue { target: r.get(0)?, piece: r.get(1)?, state: r.get(2)? }))?.collect::<rusqlite::Result<_>>()?)
    }
    pub fn set_cue(&self, target: &str, to: Option<(i64, u32)>) -> Result<(), StoreError> {
        match to {
            Some((piece, state)) => self.conn.execute("INSERT INTO music_cue (target, music_id, state) VALUES (?1, ?2, ?3) ON CONFLICT (target) DO UPDATE SET music_id = ?2, state = ?3", params![target, piece, state])?,
            None => self.conn.execute("DELETE FROM music_cue WHERE target = ?1", [target])?,
        };
        Ok(())
    }
    /// The sounds of the pieces follow a file or folder that was renamed.
    pub(crate) fn rename_music(&self, old: &Path, new: &Path) -> Result<(), StoreError> {
        for (id, _) in self.pieces()? {
            let Ok(Some(mut song)) = self.piece(id) else { continue };
            let mut any = false;
            for file in song.clips.iter_mut().map(|c| &mut c.file).chain(song.states.iter_mut().map(|s| &mut s.stinger)).filter(|f| !f.is_empty()) {
                if let Ok(rest) = Path::new(file.as_str()).strip_prefix(old) {
                    *file = slashed(&if rest.as_os_str().is_empty() { new.to_path_buf() } else { new.join(rest) });
                    any = true;
                }
            }
            if any { self.save_piece(id, &song)?; }
        }
        Ok(())
    }
}

fn piece_name(name: &str) -> Result<&str, StoreError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Err(StoreError::Invalid("Give the piece a name of 1 to 60 characters".to_string()));
    }
    Ok(name)
}

impl State {
    // ── Pieces ─────────────────────────────────────────────────────────────────────────────

    pub fn refresh_music(&mut self) {
        self.music.home = true;
        let desk = &mut self.music;
        desk.sounds.clear();
        desk.beds.clear();
        if desk.brush == 0 {
            (desk.brush, desk.intensity) = (2, 1.0);
        }
        let Some(store) = &self.store else {
            (desk.list, desk.open) = (Vec::new(), None);
            return;
        };
        (desk.list, desk.cues) = (store.pieces().unwrap_or_default(), store.cues().unwrap_or_default());
        desk.names = desk.list.iter().filter_map(|(id, _)| Some((*id, store.piece(*id).ok()??))).flat_map(|(id, song)| song.states.into_iter().map(move |s| ((id, s.id), s.name))).collect();
        if desk.title().is_none() {
            desk.open = desk.list.first().map(|(id, _)| *id);
        }
        if let Some(id) = desk.open {
            match store.piece(id) {
                Ok(Some(song)) => {
                    if song != desk.song {
                        desk.undo.clear();
                        desk.redo.clear();
                    }
                    desk.song = song;
                }
                Ok(None) => desk.open = None,
                Err(e) => {
                    desk.open = None;
                    self.notice = Some(Notice::Error(e.to_string()));
                }
            }
        }
        self.music.scenes = self.root.as_ref().and_then(crate::unity::read).map(|p| p.build_scenes).unwrap_or_default();
        self.music_fields();
    }

    /// Puts the hand on a cell that exists and fills the fields.
    fn music_fields(&mut self) {
        let desk = &mut self.music;
        if desk.song.part(desk.part).is_none() {
            desk.part = desk.song.parts.first().map_or(0, |p| p.id);
        }
        if desk.song.state(desk.state).is_none() {
            desk.state = desk.song.states.first().map_or(0, |s| s.id);
        }
        desk.part_name = TextEdit::new(desk.song.part(desk.part).map_or("", |p| &p.name));
        desk.state_name = TextEdit::new(desk.song.state(desk.state).map_or("", |s| &s.name));
        desk.bpm = TextEdit::new(desk.song.bpm.to_string());
        let role = desk.song.part(desk.part).map_or(Role::Lead, |p| p.role);
        let (low, high) = role.range();
        if desk.at.1 < low || desk.at.1 > high {
            desk.at.1 = low + (high - low) / 2;
        }
    }

    pub fn open_piece(&mut self, id: i64) {
        self.music.home = true;
        self.keep_music();
        self.music_stop();
        self.armed.clear();
        let desk = &mut self.music;
        (desk.open, desk.rename) = (Some(id), None);
        desk.undo.clear();
        desk.redo.clear();
        self.refresh_music();
    }

    pub fn add_piece(&mut self) {
        let name = self.music.name.text.clone();
        let Some(id) = self.db(|store| store.add_piece(&name, &Song::default())) else { return };
        self.music.name = TextEdit::new("");
        self.open_piece(id);
        self.music.view = View::Arrange;
    }

    pub fn rename_piece(&mut self) {
        let (Some(id), Some(name)) = (self.music.open, self.music.rename.as_ref().map(|e| e.text.clone())) else { return };
        if self.db(|store| store.rename_piece(id, &name)).is_some() {
            self.music.rename = None;
            self.refresh_music();
        }
    }

    pub fn delete_piece(&mut self) {
        self.music_stop();
        let Some(id) = self.music.open.take() else { return };
        self.db(|store| store.delete_piece(id));
        self.refresh_music();
    }

    // ── Changes ────────────────────────────────────────────────────────────────────────────

    /// Changes the piece: one step of Undo, written at once, heard at once.
    pub fn song_edit(&mut self, change: impl FnOnce(&mut Song)) {
        if self.music.open.is_none() {
            return;
        }
        let before = self.music.song.clone();
        change(&mut self.music.song);
        self.song_changed(before);
    }

    fn song_changed(&mut self, before: Song) {
        let Some(id) = self.music.open else { return };
        if self.music.song == before {
            return;
        }
        let desk = &mut self.music;
        desk.undo.push(before);
        if desk.undo.len() > UNDO {
            desk.undo.remove(0);
        }
        desk.redo.clear();
        let song = desk.song.clone();
        self.db(|store| store.save_piece(id, &song));
        self.music_again();
    }

    pub fn song_undo(&mut self, redo: bool) {
        let Some(id) = self.music.open else { return };
        let desk = &mut self.music;
        let (from, to) = if redo { (&mut desk.redo, &mut desk.undo) } else { (&mut desk.undo, &mut desk.redo) };
        let Some(song) = from.pop() else { return };
        to.push(std::mem::replace(&mut desk.song, song));
        let song = desk.song.clone();
        self.db(|store| store.save_piece(id, &song));
        self.music_fields();
        self.music_again();
    }

    /// Writes the names and the tempo that were typed.
    pub fn keep_music(&mut self) {
        if self.music.open.is_none() {
            return;
        }
        let desk = &self.music;
        let (part, state) = (desk.part, desk.state);
        let clean = |e: &TextEdit| Some(e.text.trim().chars().filter(|c| !c.is_control()).take(40).collect::<String>()).filter(|n| !n.is_empty());
        let (part_name, state_name) = (clean(&desk.part_name), clean(&desk.state_name));
        let bpm = desk.bpm.text.trim().replace(',', ".").parse::<f32>().ok().filter(|b| b.is_finite()).map(|b| (b.clamp(40.0, 240.0) * 100.0).round() / 100.0);
        self.song_edit(|song| {
            if let (Some(name), Some(p)) = (part_name, song.part_mut(part)) { p.name = name; }
            if let (Some(name), Some(s)) = (state_name, song.state_mut(state)) { s.name = name; }
            if let Some(bpm) = bpm { song.bpm = bpm; }
        });
        self.music_fields();
    }

    pub fn pick_cell(&mut self, part: u32, state: u32) {
        self.music.home = true;
        self.keep_music();
        self.armed.clear();
        (self.music.part, self.music.state) = (part, state);
        self.music_fields();
    }

    pub fn set_music_view(&mut self, view: View) {
        self.music.home = true;
        self.keep_music();
        self.music.view = view;
    }

    pub fn add_part(&mut self, role: Role) {
        self.keep_music();
        if self.music.song.parts.len() >= music::MAX_PARTS {
            return self.error(format!("A piece has {} parts at most.", music::MAX_PARTS));
        }
        let mut id = 0;
        self.song_edit(|song| id = song.add_part(role));
        self.music.part = id;
        self.music_fields();
    }

    pub fn add_music_state(&mut self) {
        self.keep_music();
        if self.music.song.states.len() >= music::MAX_STATES {
            return self.error(format!("A piece has {} states at most.", music::MAX_STATES));
        }
        let name = (1..).map(|n| format!("State {n}")).find(|n| !self.music.song.states.iter().any(|s| s.name == *n)).unwrap_or_default();
        let mut id = 0;
        self.song_edit(|song| id = song.add_state(&name));
        self.music.state = id;
        self.music_fields();
    }

    /// Takes the part or the state `id` out of the piece; the last one stays.
    pub fn remove_music(&mut self, id: u32) {
        let song = &self.music.song;
        if (song.part(id).is_some() && song.parts.len() < 2) || (song.state(id).is_some() && song.states.len() < 2) {
            return self.error("The last one stays.");
        }
        self.song_edit(|song| song.remove(id));
        self.music_fields();
    }

    /// Changes the part in hand.
    pub fn part_edit(&mut self, change: impl FnOnce(&mut Part)) {
        let id = self.music.part;
        self.song_edit(|song| if let Some(p) = song.part_mut(id) { change(p) });
    }
    /// Changes the state in hand.
    pub fn section_edit(&mut self, change: impl FnOnce(&mut Section)) {
        let id = self.music.state;
        self.song_edit(|song| if let Some(s) = song.state_mut(id) { change(s) });
    }
    /// Changes the cell in hand.
    pub fn clip_edit(&mut self, change: impl FnOnce(&Song, &mut Clip)) {
        let (part, state) = (self.music.part, self.music.state);
        self.song_edit(|song| {
            let mut clip = song.clip(part, state).cloned().unwrap_or(Clip { part, state, ..Clip::default() });
            change(song, &mut clip);
            clip.notes.sort();
            clip.notes.truncate(music::MAX_NOTES);
            *song.clip_mut(part, state) = clip;
        });
    }

    /// A slider moves: the change is heard at once, and is one step of Undo once it is let go.
    pub fn song_slide(&mut self, done: bool, change: impl FnOnce(&mut Song)) {
        let desk = &mut self.music;
        if desk.slide.is_none() {
            desk.slide = Some(desk.song.clone());
        }
        change(&mut desk.song);
        self.music_levels();
        if done && let Some(before) = self.music.slide.take() {
            self.song_changed(before);
        }
    }

    pub fn set_intensity(&mut self, to: f32) {
        self.music.intensity = (to.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        self.music_levels();
    }

    pub fn put_pattern(&mut self, index: usize) {
        self.music.home = true;
        let state = self.music.state;
        self.clip_edit(|song, clip| clip.notes = song.lay(&PATTERNS[index], state));
        self.heard_over();
    }
    /// A melody or a beat of CedarHub's own making, another one at every press.
    pub fn put_idea(&mut self) {
        self.music.home = true;
        let Some(role) = self.music.song.part(self.music.part).map(|p| p.role) else { return };
        let state = self.music.state;
        self.music.seed = self.music.seed.wrapping_add(1).max(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64));
        let seed = self.music.seed;
        self.clip_edit(|song, clip| clip.notes = song.idea(role, state, seed));
        self.heard_over();
    }
    /// Notes were put under a sound file, which is what plays.
    fn heard_over(&mut self) {
        if self.music.clip().is_some_and(|c| !c.file.is_empty()) {
            self.notice = Some(Notice::Info("The notes are there, but the cell plays its sound file. Take the file off to hear them.".to_string()));
        }
    }
    pub fn clear_cell(&mut self) {
        self.clip_edit(|_, clip| clip.notes.clear());
    }
    pub fn drop_sound(&mut self) {
        self.clip_edit(|_, clip| clip.file.clear());
    }
    /// Moves every note of the cell; nothing moves when one would leave the keys of the part.
    pub fn transpose(&mut self, by: i32) {
        let Some((low, high)) = self.music.song.part(self.music.part).filter(|p| p.role != Role::Drums).map(|p| p.role.range()) else { return };
        let fits = self.music.clip().is_some_and(|c| c.notes.iter().all(|n| (low as i32..=high as i32).contains(&(n.key as i32 + by))));
        if !fits {
            return self.error("The notes would leave the keys of this part.");
        }
        self.clip_edit(|_, clip| for n in &mut clip.notes { n.key = (n.key as i32 + by) as u8 });
    }
    /// Puts the notes of the cell into the same part of every other state, as long as each is.
    pub fn copy_cell(&mut self) {
        let (part, from) = (self.music.part, self.music.state);
        let notes = self.music.clip().map(|c| c.notes.clone()).unwrap_or_default();
        self.song_edit(|song| {
            let long = song.steps(from).max(1);
            for state in song.states.iter().map(|s| s.id).filter(|s| *s != from).collect::<Vec<_>>() {
                let steps = song.steps(state);
                song.clip_mut(part, state).notes = (0..steps.div_ceil(long)).flat_map(|k| notes.iter().map(move |n| Note { at: n.at + (k * long) as u16, ..*n })).filter(|n| (n.at as usize) < steps).collect();
            }
        });
        self.notice = Some(Notice::Info("The notes are in every state. Undo takes them back.".to_string()));
    }

    // ── The roll ───────────────────────────────────────────────────────────────────────────

    /// The hand comes down on the roll: on a note it takes it, on an empty place it makes one.
    /// `end` says it took the note by its end; `soft` makes a note soft or loud instead.
    pub fn roll_down(&mut self, step: i32, key: i32, end: bool, soft: bool) {
        let steps = self.music.song.steps(self.music.state) as i32;
        if !(0..steps).contains(&step) || !(0..128).contains(&key) {
            return;
        }
        self.music.at = (step as u16, key as u8);
        let drums = self.music.song.part(self.music.part).is_some_and(|p| p.role == Role::Drums);
        let found = self.music.clip().and_then(|c| c.notes.iter().find(|n| n.key as i32 == key && (n.at as i32..(n.at + n.len) as i32).contains(&step)).copied());
        if let Some(note) = found.filter(|_| soft) {
            return self.clip_edit(|_, clip| for n in clip.notes.iter_mut().filter(|n| **n == note) { n.vel = if n.vel > 80 { 64 } else { 104 } });
        }
        let before = self.music.song.clone();
        let new = found.is_none();
        let note = found.unwrap_or(Note { at: step as u16, key: key as u8, len: if drums { 1 } else { self.music.brush.min((steps - step) as u16) }, vel: if soft { 64 } else { 104 } });
        if new {
            let (part, state) = (self.music.part, self.music.state);
            let clip = self.music.song.clip_mut(part, state);
            if clip.notes.len() >= music::MAX_NOTES {
                return self.error("This cell is full.");
            }
            clip.notes.push(note);
            clip.notes.sort();
            self.try_note(note.key);
        }
        self.music.held = Some(Held { before, note, from: (step - note.at as i32, key), long: (end || new) && !drums, moved: false, new });
    }

    /// The hand moves: a note taken by its end (or just made) gets longer, another one goes along.
    pub fn roll_move(&mut self, step: i32, key: i32) {
        let steps = self.music.song.steps(self.music.state) as i32;
        let (low, high) = self.music.song.part(self.music.part).map_or((0, 127), |p| p.role.range());
        let (part, state) = (self.music.part, self.music.state);
        let Some(held) = &mut self.music.held else { return };
        let mut note = held.note;
        if held.long {
            // A note just made keeps its length until the hand goes past it.
            let want = step - note.at as i32 + 1;
            if held.new && !held.moved && want <= note.len as i32 && want > 0 && step == held.from.0 + note.at as i32 {
                return;
            }
            note.len = want.clamp(1, steps - note.at as i32) as u16;
        } else {
            note.at = (step - held.from.0).clamp(0, (steps - note.len as i32).max(0)) as u16;
            let key = key.clamp(low as i32, high as i32) as u8;
            if !drum_gap(low, high, key) { note.key = key; }
        }
        if note == held.note {
            return;
        }
        let old = std::mem::replace(&mut held.note, note);
        held.moved = true;
        let rang = note.key != old.key;
        let clip = self.music.song.clip_mut(part, state);
        if let Some(n) = clip.notes.iter_mut().find(|n| **n == old) { *n = note; }
        clip.notes.sort();
        if rang { self.try_note(note.key); }
    }

    /// The hand lets go. A note that was pressed and not moved is taken out.
    pub fn roll_up(&mut self, cancelled: bool) {
        let Some(held) = self.music.held.take() else { return };
        if cancelled {
            self.music.song = held.before;
            return;
        }
        let (part, state) = (self.music.part, self.music.state);
        let clip = self.music.song.clip_mut(part, state);
        if !held.moved && !held.new {
            clip.notes.retain(|n| *n != held.note);
        }
        clip.notes.dedup_by_key(|n| (n.at, n.key));
        if held.new && held.moved {
            self.music.brush = held.note.len.min(16);
        }
        self.song_changed(held.before);
    }

    /// The arrow keys walk through the roll.
    pub fn roll_walk(&mut self, steps: i32, keys: i32) {
        let total = self.music.song.steps(self.music.state).max(1) as i32;
        let Some(role) = self.music.song.part(self.music.part).map(|p| p.role) else { return };
        let (at, key) = self.music.at;
        let rows = rows(role);
        let row = rows.iter().position(|k| *k == key).unwrap_or(rows.len() / 2) as i32 - keys;
        self.music.at = ((at as i32 + steps).rem_euclid(total) as u16, rows[row.clamp(0, rows.len() as i32 - 1) as usize]);
    }
    /// Puts a note where the keyboard stands, or takes it out.
    pub fn roll_toggle(&mut self) {
        let (at, key) = self.music.at;
        self.roll_down(at as i32, key as i32, false, false);
        self.roll_up(false);
    }

    // ── Sound ──────────────────────────────────────────────────────────────────────────────

    /// The sound file `file` of the project, read once.
    fn music_sound(&mut self, file: &str) -> Option<Arc<Frames>> {
        if let Some(known) = self.music.sounds.get(file) {
            return known.clone();
        }
        let root = self.root.clone()?;
        let rel = Path::new(file);
        let sound = match root.read_bytes(rel, MAX_SOUND).map_err(|e| e.to_string()).and_then(|bytes| audio::read(bytes, rel)) {
            Ok(frames) => Some(Arc::new(frames)),
            Err(e) => {
                self.error(e);
                None
            }
        };
        self.music.sounds.insert(file.to_string(), sound.clone());
        sound
    }

    /// Makes what the cells sound like, those that changed since the last time.
    fn music_beds(&mut self) {
        let song = self.music.song.clone();
        let mut missing = Vec::new();
        for clip in &song.clips {
            let Some(part) = song.part(clip.part) else { continue };
            let total = song.frames(clip.state);
            let mark = if clip.file.is_empty() { format!("{:?} {} {} {total} {:?}", part.voice, song.bpm, song.swing, clip.notes) } else { format!("{total} {}", clip.file) };
            if self.music.beds.get(&(clip.part, clip.state)).is_some_and(|(there, _)| *there == mark) {
                continue;
            }
            if clip.file.is_empty() {
                missing.push((clip.part, clip.state, mark));
            } else {
                let bed = self.music_sound(&clip.file).map(|f| Arc::new(music::fit(&f, total)));
                self.music.beds.insert((clip.part, clip.state), (mark, bed));
            }
        }
        // A cell is some seconds of sound: they are made side by side.
        let made: Vec<_> = std::thread::scope(|scope| {
            let song = &song;
            let runs: Vec<_> = missing.into_iter().map(|(part, state, mark)| scope.spawn(move || {
                let frames = song.part(part).map(|p| song.render(p, state)).filter(|f| !f.is_empty());
                ((part, state), (mark, frames.map(Arc::new)))
            })).collect();
            runs.into_iter().filter_map(|r| r.join().ok()).collect()
        });
        self.music.beds.extend(made);
    }

    /// What the mixer plays. `taken` goes to the synth even when it has a sound already.
    fn music_loops(&mut self, taken: Option<u32>) -> Vec<Loop> {
        self.music_beds();
        let song = self.music.song.clone();
        song.states.iter().map(|s| {
            let stinger = (!s.stinger.is_empty()).then(|| self.music_sound(&s.stinger)).flatten();
            let synth = |p: &Part| taken == Some(p.id) || (p.synth && song.clip(p.id, s.id).is_none_or(|c| c.file.is_empty()));
            Loop {
                frames: song.frames(s.id), beat: song.beat_frames(), beats: song.beats as usize, enter: Some(s.enter), fade: s.fade, stinger,
                beds: song.parts.iter().map(|p| if synth(p) { None } else { self.music.beds.get(&(p.id, s.id)).and_then(|(_, bed)| bed.clone()) }).collect(),
                midi: song.parts.iter().map(|p| if synth(p) { song.events(p, s.id) } else { Vec::new() }).collect(),
            }
        }).collect()
    }

    fn music_wants(&self) -> Vec<f32> {
        self.music.song.parts.iter().map(|p| self.music.song.level(p, self.music.intensity)).collect()
    }

    /// Tells the mixer how loud each part is now.
    fn music_levels(&mut self) {
        if !self.music.playing {
            return;
        }
        let want = self.music_wants();
        if self.music.taking.is_none() {
            *hold(&self.music.on) = want.iter().map(|w| *w > 0.01).collect();
        }
        hold(&self.music.mixer).want = want;
    }

    fn wires(&self) -> Wires {
        let set = &self.settings;
        Wires { midi_out: set.midi_out.clone(), midi_in: set.midi_in.clone(), clock: set.midi_clock, audio_in: set.audio_in.clone(), channel: set.audio_channel, stereo: set.audio_stereo }
    }

    /// The piece changed while it plays: the new sound takes the place of the old one.
    fn music_again(&mut self) {
        if !self.music.playing || matches!(self.music.taking, Some(Taking::Sound(..) | Taking::Delay)) {
            return;
        }
        // The state that plays may have moved in the list, or be gone.
        let loops = self.music_loops(None);
        let want = self.music_wants();
        *hold(&self.music.on) = want.iter().map(|w| *w > 0.01).collect();
        let state = hold(&self.music.mixer).place.state.min(loops.len().saturating_sub(1));
        let old = hold(&self.music.mixer).change(loops, want, state);
        drop(old);
    }

    pub fn music_toggle(&mut self) {
        if self.music.playing { self.music_stop() } else { self.music_play(None) }
    }

    /// Plays from the beginning of a state: the given one, or the one in hand.
    pub fn music_play(&mut self, state: Option<u32>) {
        self.keep_music();
        self.music_stop();
        if self.music.open.is_none() {
            return;
        }
        let state = state.unwrap_or(self.music.state);
        let loops = self.music_loops(None);
        let want = self.music_wants();
        self.music_start(loops, want, state, None);
    }

    fn music_start(&mut self, loops: Vec<Loop>, want: Vec<f32>, state: u32, taking: Option<Taking>) -> bool {
        let at = self.music.song.states.iter().position(|s| s.id == state).unwrap_or(0).min(loops.len().saturating_sub(1));
        let asks = loops.iter().any(|l| l.midi.iter().any(|m| !m.is_empty()));
        *hold(&self.music.on) = match &taking {
            Some(Taking::Sound(part, _)) => self.music.song.parts.iter().map(|p| p.id == *part).collect(),
            Some(Taking::Delay) => vec![true],
            _ => want.iter().map(|w| *w > 0.01).collect(),
        };
        hold(&self.music.mixer).begin(loops, want, at);
        let mut wires = self.wires();
        let record = matches!(taking, Some(Taking::Sound(..) | Taking::Delay));
        if !asks { wires.midi_out.clear(); }
        if !matches!(taking, Some(Taking::Keys(..))) { wires.midi_in.clear(); }
        if asks && wires.midi_out.is_empty() && taking.is_none() {
            self.notice = Some(Notice::Info("Some parts go to the synth, but none is picked. Pick it in Devices.".to_string()));
        }
        let (mixer, on) = (self.music.mixer.clone(), self.music.on.clone());
        let mut begun = self.rig.start(mixer.clone(), on.clone(), &wires, record);
        // A synth that is off is no reason to hear nothing.
        if let Err(e) = &begun && !record && !wires.midi_out.is_empty() {
            let why = e.clone();
            wires.midi_out.clear();
            begun = self.rig.start(mixer, on, &wires, record);
            if begun.is_ok() { self.error(format!("{why} The other parts play without it.")); }
        }
        if let Err(e) = begun {
            self.error(e);
            return false;
        }
        let desk = &mut self.music;
        (desk.playing, desk.taking, desk.tried, desk.level, desk.drawn) = (true, taking, None, 0.0, 0);
        desk.place = hold(&desk.mixer).place;
        self.wake();
        true
    }

    pub fn music_stop(&mut self) {
        let desk = &mut self.music;
        if desk.playing || desk.tried.is_some() {
            self.rig.stop();
            self.music.mixer = Default::default();
        }
        let desk = &mut self.music;
        (desk.playing, desk.taking, desk.tried, desk.level, desk.place) = (false, None, None, 0.0, Place::default());
    }

    /// Asks for a state while the piece plays; it comes by its own rule. Else plays from it.
    pub fn music_go(&mut self, state: u32) {
        let Some(at) = self.music.song.states.iter().position(|s| s.id == state) else { return };
        if !self.music.playing || self.music.taking.is_some() {
            return self.music_play(Some(state));
        }
        let mut mixer = hold(&self.music.mixer);
        mixer.go(at);
        self.music.place = mixer.place;
    }

    /// Lets one key of the part in hand be heard while nothing plays.
    pub fn try_note(&mut self, key: u8) {
        if self.music.playing {
            return;
        }
        let Some(part) = self.music.song.part(self.music.part).cloned() else { return };
        let mut song = self.music.song.clone();
        (song.bpm, song.swing) = (120.0, 0.0);
        (song.parts, song.clips) = (vec![Part { solo: false, mute: false, ..part }], Vec::new());
        let Some(state) = song.states.first().map(|s| s.id) else { return };
        song.states.truncate(1);
        song.states[0].bars = 4;
        let part = song.parts[0].clone();
        song.clip_mut(part.id, state).notes = vec![Note { at: 0, key, len: 2, vel: 104 }];
        let on_synth = part.synth && !self.settings.midi_out.is_empty();
        let one = Loop {
            frames: song.frames(state), beat: song.beat_frames(), beats: song.beats as usize, enter: None, fade: 0.0, stinger: None,
            beds: vec![(!on_synth).then(|| Arc::new(song.render(&part, state)))],
            midi: vec![if on_synth { song.events(&part, state) } else { Vec::new() }],
        };
        *hold(&self.music.on) = vec![true];
        hold(&self.music.mixer).begin(vec![one], vec![part.gain], 0);
        if self.music.tried.is_none() {
            let mut wires = self.wires();
            wires.midi_in.clear();
            if !on_synth { wires.midi_out.clear(); }
            if let Err(e) = self.rig.start(self.music.mixer.clone(), self.music.on.clone(), &wires, false) {
                return self.error(e);
            }
        }
        self.music.tried = Some(Instant::now());
        self.wake();
    }

    /// Lets the part in hand be heard on a key of its own.
    pub fn try_here(&mut self) {
        let Some(part) = self.music.song.part(self.music.part) else { return };
        let key = if part.role == Role::Drums { 38 } else { self.music.at.1 };
        self.try_note(key);
    }

    /// Looks at what plays. Says whether the window shows something new, and when to look again.
    pub fn music_tick(&mut self) -> (bool, Option<Duration>) {
        const LOOK: Duration = Duration::from_millis(30);
        if let Some(e) = self.rig.trouble() {
            self.music_stop();
            self.error(e);
            return (true, None);
        }
        if !self.music.playing {
            return match self.music.tried {
                Some(at) if at.elapsed() > Duration::from_secs(3) => { self.music_stop(); (false, None) }
                Some(_) => (false, Some(Duration::from_millis(200))),
                None => (false, None),
            };
        }
        let keys = self.rig.keys();
        let (place, steps): (Place, Vec<_>) = {
            let mixer = hold(&self.music.mixer);
            let step = mixer.loops.get(mixer.place.state).map_or(1.0, |l| l.beat / STEPS as f64).max(1.0);
            (mixer.place, keys.iter().map(|(at, bytes)| ((mixer.heard_at(*at) as f64 / step), *bytes)).collect())
        };
        let drawn = self.music.drawn;
        let step = self.music.song.beat_frames() / STEPS as f64;
        self.music.drawn = (place.at as f64 / step) as usize;
        let mut changed = self.music.drawn != drawn || place.next != self.music.place.next || place.state != self.music.place.state;
        self.music.place = place;
        match self.music.taking.clone() {
            Some(Taking::Keys(..)) => {
                for (at, bytes) in steps { self.key_taken(at, bytes); changed = true; }
            }
            Some(Taking::Sound(..)) => {
                let loud = self.rig.heard();
                changed |= (loud * 12.0) as i32 != (self.music.level * 12.0) as i32;
                self.music.level = loud;
                // The first round brings the synth in, the second is kept.
                let long = hold(&self.music.mixer).loops.get(place.state).map_or(0, |l| l.frames);
                if self.rounds(place) as usize * long + place.at > 2 * long + AFTER { self.sound_taken(); changed = true; }
            }
            Some(Taking::Delay) if self.rounds(place) >= 1 => {
                self.delay_taken();
                changed = true;
            }
            _ => {}
        }
        (changed, self.music.playing.then_some(LOOK))
    }

    /// How many rounds went by since the start.
    fn rounds(&self, place: Place) -> u64 {
        place.round.saturating_sub(1)
    }

    // ── Recording ──────────────────────────────────────────────────────────────────────────

    /// Records the synth: the part in hand plays on it once to bring it in, and the second
    /// round becomes a new sound file that the cell plays from then on.
    pub fn record_sound(&mut self) {
        self.keep_music();
        self.music_stop();
        let (part, state) = (self.music.part, self.music.state);
        if self.music.clip().is_none_or(|c| c.notes.is_empty()) {
            return self.error("This cell has no notes for the synth to play. Put a pattern in first.");
        }
        if self.settings.midi_out.is_empty() || self.settings.audio_in.is_empty() {
            return self.ask_devices();
        }
        let loops = self.music_loops(Some(part));
        let want = self.music_wants();
        self.music_start(loops, want, state, Some(Taking::Sound(part, state)));
    }

    fn sound_taken(&mut self) {
        let Some(Taking::Sound(part, state)) = self.music.taking.take() else { return };
        let take = self.rig.stop();
        self.music_stop();
        let (Some(take), Some(root)) = (take, self.root.clone()) else { return };
        let long = self.music.song.frames(state);
        let from = take.lead + long + self.settings.audio_delay as usize * RATE as usize / 1000;
        let Some(kept) = take.frames.get(from..from + long) else { return self.error("The recording ended too early. Try again.") };
        if kept.iter().all(|f| f[0].abs().max(f[1].abs()) < 0.003) {
            return self.error("The input was silent, so nothing was saved. Is the synth's output plugged into the input picked in Devices, and its level up?");
        }
        let loud = kept.iter().any(|f| f[0].abs().max(f[1].abs()) > 0.999);
        let song = &self.music.song;
        let (Some(title), Some(p), Some(s)) = (self.music.title(), song.part(part), song.state(state)) else { return };
        let dir = Path::new(DIR).join(music::plain(title)).join("takes");
        let name = format!("{} - {}.wav", music::plain(&s.name), music::plain(&p.name));
        let saved = crate::exports::ensure_dir(&root, &dir).and_then(|()| root.create_bytes(&dir, &name, &music::wav(kept, RATE)));
        match saved {
            Ok(rel) => {
                let file = slashed(&rel);
                self.song_edit(|song| song.clip_mut(part, state).file = file.clone());
                self.rebuild_rows();
                self.notice = Some(Notice::Info(format!("Recorded {file}. The cell plays it now.{}", if loud { " It is too loud in places: turn the input down and record again." } else { "" })));
            }
            Err(e) => self.error(e),
        }
    }

    /// Plays one note on the synth and listens when it comes back.
    pub fn measure_delay(&mut self) {
        self.music_stop();
        if self.settings.midi_out.is_empty() || self.settings.audio_in.is_empty() {
            return self.error("Pick the synth and the input first.");
        }
        let part = self.music.song.parts.iter().find(|p| p.synth).or(self.music.song.part(self.music.part));
        let channel = part.map_or(0, |p| p.channel - 1);
        let key = part.map_or(60, |p| if p.role == Role::Drums { 36 } else { 60 });
        let second = RATE as usize;
        let one = Loop { frames: second * 2, beat: second as f64, beats: 2, midi: vec![vec![Event { at: second, bytes: [0x90 | channel, key, 110] }, Event { at: second * 5 / 4, bytes: [0x80 | channel, key, 0] }]], beds: vec![None], ..Loop::default() };
        self.music_start(vec![one], vec![1.0], 0, Some(Taking::Delay));
    }

    fn delay_taken(&mut self) {
        self.music.taking = None;
        let take = self.rig.stop();
        self.music_stop();
        let Some(take) = take else { return };
        let from = take.lead + RATE as usize;
        let after = take.frames.get(from..(from + RATE as usize / 2).min(take.frames.len())).unwrap_or(&[]);
        match music::onset(after) {
            Some(at) => {
                let ms = (at as f64 * 1000.0 / RATE as f64).round() as u16;
                self.settings.audio_delay = ms.min(crate::settings::MAX_DELAY);
                self.persist_settings();
                self.notice = Some(Notice::Info(format!("The synth comes back {ms} ms late. Recordings are moved by that.")));
            }
            None => self.error("No sound came back. Is the synth's output plugged into the input picked here?"),
        }
    }

    /// Records what is played on the keyboard into the cell in hand, over the loop, until Stop.
    pub fn record_keys(&mut self) {
        if matches!(self.music.taking, Some(Taking::Keys(..))) {
            return self.music_stop();
        }
        self.keep_music();
        self.music_stop();
        if self.settings.midi_in.is_empty() {
            return self.ask_devices();
        }
        let (part, state) = (self.music.part, self.music.state);
        let loops = self.music_loops(None);
        let want = self.music_wants();
        self.music_start(loops, want, state, Some(Taking::Keys(part, state, Vec::new())));
    }

    /// A key went down or up at `at` steps into the loop.
    fn key_taken(&mut self, at: f64, bytes: [u8; 3]) {
        let Some(Taking::Keys(part, state, down)) = &mut self.music.taking else { return };
        let (part, state) = (*part, *state);
        let steps = self.music.song.steps(state).max(1);
        let [kind, key, vel] = bytes;
        if kind & 0xf0 == 0x90 && vel > 0 {
            down.retain(|(k, ..)| *k != key);
            down.push((key, at.round() as usize % steps, vel));
            return;
        }
        let Some(i) = down.iter().position(|(k, ..)| *k == key) else { return };
        let (key, from, vel) = down.remove(i);
        // A key held over the end of the loop ends with it.
        let to = at.round() as usize;
        let len = if to > from { to - from } else if at.round() as usize == from { 1 } else { steps - from };
        let note = Note { at: from as u16, key, len: len.clamp(1, steps - from) as u16, vel };
        self.song_edit(|song| {
            let clip = song.clip_mut(part, state);
            clip.notes.retain(|n| (n.at, n.key) != (note.at, note.key));
            clip.notes.push(note);
            clip.notes.sort();
        });
    }

    // ── Devices and files ──────────────────────────────────────────────────────────────────

    pub fn ask_devices(&mut self) {
        if self.prompt.is_none() {
            self.music_stop();
            self.music.ports = self.rig.ports();
            self.prompt = Some(Prompt::Devices);
        }
    }
    pub fn devices_again(&mut self) {
        self.music.ports = self.rig.ports();
    }
    pub fn set_devices(&mut self, change: impl FnOnce(&mut crate::settings::Settings)) {
        change(&mut self.settings);
        self.persist_settings();
    }

    /// Lists the sounds of the project, to pick one for the cell in hand or the state's start.
    pub fn ask_sound(&mut self, what: SoundFor) {
        if self.prompt.is_some() {
            return;
        }
        self.refresh_media();
        let Some(root) = self.root.clone() else { return };
        let mut found: Vec<_> = self.media_folders.iter().filter(|f| f.items > 0).flat_map(|f| crate::media::items(&root, &f.rel)).filter(|i| i.kind == crate::media::Kind::Sound).collect();
        found.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.rel.cmp(&b.rel)));
        self.music.files = found.into_iter().map(|i| i.rel).collect();
        (self.music.sound_for, self.music.query) = (what, TextEdit::new(""));
        self.prompt = Some(Prompt::Sound);
    }
    pub fn sound_choices(&self) -> Vec<&PathBuf> {
        let words: Vec<String> = self.music.query.text.split_whitespace().map(str::to_lowercase).collect();
        self.music.files.iter().filter(|f| { let path = slashed(f).to_lowercase(); words.iter().all(|w| path.contains(w)) }).take(60).collect()
    }
    pub fn pick_sound(&mut self, rel: &Path) {
        self.prompt = None;
        let file = slashed(rel);
        match self.music.sound_for {
            SoundFor::Cell => self.clip_edit(|_, clip| clip.file = file),
            SoundFor::Stinger => self.section_edit(|s| s.stinger = file),
        }
        self.say_length();
    }
    /// A sound that is not as long as the loop is cut or followed by silence: that is said.
    fn say_length(&mut self) {
        let Some(file) = self.music.clip().map(|c| c.file.clone()).filter(|f| !f.is_empty()) else { return };
        self.music_sound(&file);
        let (Some(long), loops) = (self.music.seconds(&file), self.music.song.seconds(self.music.state)) else { return };
        if (long - loops).abs() > 0.05 {
            self.notice = Some(Notice::Info(format!("The sound is {long:.1} s long, the loop {loops:.1} s: {}.", if long > loops { "the rest is faded over the beginning" } else { "silence follows it" })));
        }
    }

    // ── AI ─────────────────────────────────────────────────────────────────────────────────

    /// Opens the music form of AI Concepts with a description of the part in hand. Nothing is
    /// sent before Send; what is saved from there becomes the sound of the cell.
    pub fn ask_stem(&mut self) {
        self.keep_music();
        self.music_stop();
        let (Some(piece), song) = (self.music.open, &self.music.song) else { return };
        let (part, state) = (self.music.part, self.music.state);
        let (Some(p), Some(s)) = (song.part(part), song.state(state)) else { return };
        let what = match p.role { Role::Drums => "drums and percussion", Role::Bass => "bass line", Role::Chords => "chords and pads", Role::Lead => "lead melody" };
        let chords: Vec<String> = (0..s.bars.min(8) as usize).map(|bar| song.chord_name(song.chord(state, bar))).collect();
        let mut prompt = format!("A loop for a video game: only the {what}, no other instruments. Part: {}. Mood: {}. {} BPM, {}/4, {} bars, ", p.name, s.name, song.bpm, song.beats, s.bars);
        if p.role == Role::Drums { prompt.push_str("a steady beat."); } else { prompt.push_str(&format!("{} {}, one chord per bar: {}.", music::KEYS[song.root as usize], song.scale.label().to_lowercase(), chords.join(", "))); }
        prompt.push_str(" It starts on the first beat and loops without a fade.");
        let long = song.seconds(state);
        let lengths = crate::generate::What::Music.lengths();
        let seconds = lengths.iter().position(|l| *l as f64 >= long).unwrap_or(lengths.len() - 1);
        self.set_tab(Tab::Generate);
        self.ask_generate(crate::generate::What::Music);
        if self.gen_job.as_ref().is_none_or(|j| j.what != crate::generate::What::Music) {
            return;
        }
        self.gen_set(|job| {
            job.prompt = TextEdit::new(&prompt);
            (job.seconds, job.instrumental) = (seconds, true);
        });
        if let Some(job) = &mut self.gen_job { job.stem = Some((piece, part, state)); }
    }

    /// The sound saved from the form becomes the one of its cell, and the piece is shown.
    pub(crate) fn stem_saved(&mut self, (piece, part, state): (i64, u32, u32), rel: &Path) {
        if self.music.open != Some(piece) { self.open_piece(piece); }
        self.set_tab(Tab::Music);
        if self.music.song.part(part).is_none() || self.music.song.state(state).is_none() || self.music.open != Some(piece) {
            return;
        }
        self.pick_cell(part, state);
        let file = slashed(rel);
        self.notice = Some(Notice::Info(format!("{file} is saved, and the cell plays it.")));
        self.clip_edit(|_, clip| clip.file = file);
        self.say_length();
    }

    // ── Cues ───────────────────────────────────────────────────────────────────────────────

    pub fn set_cue(&mut self, target: &str, to: Option<(i64, u32)>) {
        self.db(|store| store.set_cue(target, to));
        self.music.cues = self.store.as_ref().and_then(|s| s.cues().ok()).unwrap_or_default();
    }

    /// What a place or a scene plays, in words: the piece and its state.
    pub fn cue_words(&self, target: &str) -> Option<String> {
        let cue = self.music.cue(target)?;
        let name = self.music.list.iter().find(|(id, _)| *id == cue.piece).map(|(_, n)| n.clone())?;
        let state = if self.music.open == Some(cue.piece) { self.music.song.state(cue.state).map(|s| s.name.clone()) } else {
            self.music.names.get(&(cue.piece, cue.state)).cloned()
        };
        Some(format!("{name}, {}", state.unwrap_or_else(|| "a state that is gone".to_string())))
    }

    /// The places and scenes music can be given to: the target and the name.
    pub fn cue_targets(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self.blocks.iter().filter(|b| b.category.eq_ignore_ascii_case("place")).map(|b| (format!("place:{}", b.id), b.title.clone())).collect();
        out.extend(self.music.scenes.iter().map(|s| (format!("scene:{s}"), s.clone())));
        // What has music keeps its line when its scene is out of the build.
        for cue in &self.music.cues {
            if let Some(scene) = cue.target.strip_prefix("scene:") && !self.music.scenes.iter().any(|s| s == scene) {
                out.push((cue.target.clone(), scene.to_string()));
            }
        }
        out
    }

    pub fn play_cue(&mut self, target: &str) {
        let Some(cue) = self.music.cue(target).cloned() else { return };
        if self.music.open != Some(cue.piece) { self.open_piece(cue.piece); }
        self.music_go(cue.state);
    }

    // ── Export ─────────────────────────────────────────────────────────────────────────────

    /// Shows the files an export of the open piece would write: a sound per cell, the script
    /// that builds the event in FMOD Studio, the notes as MIDI, and the names for the game.
    pub fn export_music(&mut self) {
        self.keep_music();
        self.music_stop();
        let (Some(root), Some(title)) = (self.root.clone(), self.music.title().map(str::to_string)) else { return };
        let song = self.music.song.clone();
        self.music_beds();
        let home = Path::new(DIR).join(music::plain(&title)).join("fmod");
        let (mut files, mut stems, mut silent): (Vec<(PathBuf, crate::exports::Body)>, _, usize) = (Vec::new(), Vec::new(), 0);
        for s in &song.states {
            for p in &song.parts {
                let Some(Some(bed)) = self.music.beds.get(&(p.id, s.id)).map(|(_, bed)| bed.clone()) else { continue };
                if p.synth && song.clip(p.id, s.id).is_none_or(|c| c.file.is_empty()) { silent += 1; }
                stems.push((p.id, s.id));
                files.push((home.join(music::stem_name(&title, &s.name, &p.name)), music::wav(&bed, RATE).into()));
            }
            if !s.stinger.is_empty() {
                let Some(sound) = self.music_sound(&s.stinger) else { return };
                files.push((home.join(music::stinger_name(&title, &s.name)), music::wav(&sound, RATE).into()));
            }
        }
        if stems.is_empty() {
            return self.error("There is nothing to export yet: every cell is empty.");
        }
        let names: std::collections::BTreeSet<_> = files.iter().map(|(f, _)| slashed(f).to_lowercase()).collect();
        if names.len() < files.len() {
            return self.error("Two parts or two states have the same name, so their files would too. Rename one.");
        }
        let script = music::fmod_script(&title, &song, &slashed(&root.path().join(&home)), &stems);
        // FMOD Studio reads scripts from the folder of its project, when that lies in this one.
        let scripts = fmod_project(&root).filter(|dir| !self.locked(dir)).map(|dir| dir.join("Scripts")).unwrap_or_else(|| home.clone());
        files.push((scripts.join(format!("CedarHub {}.js", music::plain(&title))), script.into()));
        files.push((home.join(format!("{}.mid", music::plain(&title))), song.midi_file(&title).into()));
        let (dir, unity) = self.export_dir("Music", "music");
        // One folder by that name is enough where the system does not tell the cases apart.
        let dir = if unity { dir } else { Path::new(DIR).to_path_buf() };
        files.push((dir.join("CedarHubMusic.cs"), self.music_names().into()));
        let mut about = format!("\"{title}\": {} stems for FMOD, the script that builds the event, the notes as MIDI and the names for the game's code. In FMOD Studio: Scripts, Reload, then Scripts, CedarHub, {title}.", stems.len());
        if silent > 0 {
            about.push_str(&format!(" {silent} cells of the synth are not recorded yet: they go out in CedarHub's own voice."));
        }
        self.ask_export(about, false, files);
    }

    /// C# names of every piece, its states, and what plays where.
    fn music_names(&self) -> String {
        let pieces: Vec<(i64, String, Song)> = self.music.list.iter().filter_map(|(id, name)| Some((*id, name.clone(), self.store.as_ref()?.piece(*id).ok()??))).collect();
        let said = |text: &str| serde_json::to_string(text).unwrap_or_default();
        let mut out = String::from("// Written by CedarHub: the music events of FMOD, their states, and what plays where.\n// Start an event once, then ask for a state and an intensity:\n//   var music = FMODUnity.RuntimeManager.CreateInstance(CedarHubMusic.Pieces[0].Event); music.start();\n//   FMODUnity.RuntimeManager.StudioSystem.setParameterByNameWithLabel(CedarHubMusic.State, \"Combat\");\n//   FMODUnity.RuntimeManager.StudioSystem.setParameterByName(CedarHubMusic.Intensity, 0.8f);\nusing System.Collections.Generic;\n\npublic static class CedarHubMusic\n{\n    public const string State = \"Music State\";\n    public const string Intensity = \"Music Intensity\";\n\n    public sealed class Piece\n    {\n        public string Name, Event;\n        public string[] States;\n        /// <summary>The event a state begins with, by the state's name.</summary>\n        public Dictionary<string, string> Stingers;\n    }\n\n    public sealed class Cue\n    {\n        public string Piece, State;\n    }\n\n    public static readonly Piece[] Pieces =\n    {\n");
        for (_, name, song) in &pieces {
            let event = format!("event:/Music/{}", music::plain(name));
            out.push_str(&format!("        new Piece {{ Name = {}, Event = {}, States = new[] {{ {} }}, Stingers = new Dictionary<string, string> {{ {} }} }},\n", said(name), said(&event),
                song.states.iter().map(|s| said(&s.name)).collect::<Vec<_>>().join(", "),
                song.states.iter().filter(|s| !s.stinger.is_empty()).map(|s| format!("[{}] = {}", said(&s.name), said(&format!("{event} {} stinger", s.name)))).collect::<Vec<_>>().join(", ")));
        }
        out.push_str("    };\n");
        let targets = self.cue_targets();
        for (kind, title, about) in [("place:", "Places", "What plays at a place of the world map, by the title of its block."), ("scene:", "Scenes", "What plays in a scene, by the scene as it stands in the build settings.")] {
            out.push_str(&format!("\n    /// <summary>{about}</summary>\n    public static readonly Dictionary<string, Cue> {title} = new Dictionary<string, Cue>\n    {{\n"));
            for (target, name) in targets.iter().filter(|(t, _)| t.starts_with(kind)) {
                let Some(cue) = self.music.cue(target) else { continue };
                let Some((_, piece, song)) = pieces.iter().find(|(id, ..)| *id == cue.piece) else { continue };
                let Some(state) = song.state(cue.state) else { continue };
                out.push_str(&format!("        [{}] = new Cue {{ Piece = {}, State = {} }},\n", said(name), said(piece), said(&state.name)));
            }
            out.push_str("    };\n");
        }
        out.push_str("}\n");
        out
    }
}

/// The keys of the roll from the top down: every key of the part's range, or the drums.
pub fn rows(role: Role) -> Vec<u8> {
    if role == Role::Drums {
        return music::DRUMS.iter().rev().map(|(key, _)| *key).collect();
    }
    let (low, high) = role.range();
    (low..=high).rev().collect()
}

/// Whether `key` is one the kit has no drum for.
fn drum_gap(low: u8, high: u8, key: u8) -> bool {
    (low, high) == Role::Drums.range() && !music::DRUMS.iter().any(|(k, _)| *k == key)
}

/// The folder of an FMOD Studio project inside the root, two folders down at most.
fn fmod_project(root: &crate::workspace::Root) -> Option<PathBuf> {
    let mut dirs = vec![PathBuf::new()];
    for _ in 0..3 {
        let mut next = Vec::new();
        for dir in dirs {
            let Ok(entries) = root.list(&dir) else { continue };
            if entries.iter().any(|e| !e.is_dir && e.name.to_lowercase().ends_with(".fspro")) {
                return Some(dir);
            }
            next.extend(entries.into_iter().filter(|e| e.is_dir && e.name != "Library").map(|e| e.rel));
        }
        dirs = next;
    }
    None
}
