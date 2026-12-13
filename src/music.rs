//! Music of the game: a piece is a grid of parts (rows) and states of the game (columns). A
//! cell holds notes, or a sound file recorded from the synth. Everything here is plain
//! counting on values: no device is touched and nothing is written.

use serde::{Deserialize, Serialize};

/// The rate every sound is brought to.
pub const RATE: u32 = 48_000;
/// Steps of one beat: a step is a sixteenth note.
pub const STEPS: usize = 4;
pub const MAX_PARTS: usize = 10;
pub const MAX_STATES: usize = 8;
pub const MAX_BARS: u8 = 16;
pub const MAX_NOTES: usize = 2000;
/// A part is at its full loudness this far above the intensity it comes in at.
pub const RAMP: f32 = 0.15;

pub const KEYS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scale {
    Minor,
    Major,
    HarmonicMinor,
    Dorian,
    Phrygian,
    Lydian,
}

impl Scale {
    pub const ALL: [Scale; 6] = [Scale::Minor, Scale::Major, Scale::HarmonicMinor, Scale::Dorian, Scale::Phrygian, Scale::Lydian];
    pub fn label(self) -> &'static str {
        match self {
            Scale::Minor => "minor",
            Scale::Major => "major",
            Scale::HarmonicMinor => "harmonic minor",
            Scale::Dorian => "dorian",
            Scale::Phrygian => "phrygian",
            Scale::Lydian => "lydian",
        }
    }
    fn steps(self) -> [i32; 7] {
        match self {
            Scale::Minor => [0, 2, 3, 5, 7, 8, 10],
            Scale::Major => [0, 2, 4, 5, 7, 9, 11],
            Scale::HarmonicMinor => [0, 2, 3, 5, 7, 8, 11],
            Scale::Dorian => [0, 2, 3, 5, 7, 9, 10],
            Scale::Phrygian => [0, 1, 3, 5, 7, 8, 10],
            Scale::Lydian => [0, 2, 4, 6, 7, 9, 11],
        }
    }
}

/// What a part plays; it decides which patterns fit and where its notes lie.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Drums,
    Bass,
    Chords,
    Lead,
}

impl Role {
    pub const ALL: [Role; 4] = [Role::Drums, Role::Bass, Role::Chords, Role::Lead];
    pub fn label(self) -> &'static str {
        match self {
            Role::Drums => "Drums",
            Role::Bass => "Bass",
            Role::Chords => "Chords",
            Role::Lead => "Lead",
        }
    }
    /// The C its patterns are counted from.
    fn home(self) -> i32 {
        match self {
            Role::Drums => 36,
            Role::Bass => 36,
            Role::Chords => 60,
            Role::Lead => 72,
        }
    }
    /// The keys its editor shows, from the lowest.
    pub fn range(self) -> (u8, u8) {
        match self {
            Role::Drums => (36, 51),
            Role::Bass => (24, 60),
            Role::Chords => (48, 84),
            Role::Lead => (55, 96),
        }
    }
    fn voice(self) -> Voice {
        match self {
            Role::Drums => Voice::Noise,
            Role::Bass => Voice::Triangle,
            Role::Chords => Voice::Saw,
            Role::Lead => Voice::Square,
        }
    }
}

/// The drums by their key, as General MIDI has them.
pub const DRUMS: [(u8, &str); 10] = [(36, "Kick"), (38, "Snare"), (39, "Clap"), (41, "Low tom"), (42, "Closed hat"), (45, "Mid tom"), (46, "Open hat"), (48, "High tom"), (49, "Crash"), (51, "Ride")];

pub fn key_name(role: Role, key: u8) -> String {
    match (role, DRUMS.iter().find(|(k, _)| *k == key)) {
        (Role::Drums, Some((_, name))) => name.to_string(),
        _ => format!("{}{}", KEYS[key as usize % 12], key as i32 / 12 - 1),
    }
}

/// The sound CedarHub itself makes for a part, to hear it without a synth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Voice {
    Square,
    Pulse,
    Triangle,
    Saw,
    Noise,
}

impl Voice {
    pub const ALL: [Voice; 5] = [Voice::Square, Voice::Pulse, Voice::Triangle, Voice::Saw, Voice::Noise];
    pub fn label(self) -> &'static str {
        match self {
            Voice::Square => "Square",
            Voice::Pulse => "Thin pulse",
            Voice::Triangle => "Triangle",
            Voice::Saw => "Soft saw",
            Voice::Noise => "Drum kit",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub id: u32,
    pub name: String,
    pub role: Role,
    pub voice: Voice,
    /// Its notes go to the synth over MIDI, in place of CedarHub's own voice.
    pub synth: bool,
    /// 1 to 16.
    pub channel: u8,
    /// 0 to 1.5.
    pub gain: f32,
    pub mute: bool,
    pub solo: bool,
    /// The intensity, 0 to 1, at which the part begins to come in.
    pub from: f32,
}

/// When the music changes to a state after the game asked for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Enter {
    Beat,
    Bar,
    End,
}

impl Enter {
    pub const ALL: [Enter; 3] = [Enter::Beat, Enter::Bar, Enter::End];
    pub fn label(self) -> &'static str {
        match self {
            Enter::Beat => "Next beat",
            Enter::Bar => "Next bar",
            Enter::End => "End of the loop",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub id: u32,
    pub name: String,
    pub bars: u8,
    /// The chord of each bar as a step of the scale, 0 to 6; goes round when the loop is longer.
    pub chords: Vec<u8>,
    pub enter: Enter,
    /// Seconds of the crossfade into it.
    pub fade: f32,
    /// A short sound played once as the state begins: a file of the project, or empty.
    pub stinger: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Note {
    pub at: u16,
    pub key: u8,
    pub len: u16,
    pub vel: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub part: u32,
    pub state: u32,
    pub notes: Vec<Note>,
    /// A sound file of the project that plays in place of the notes, or empty.
    pub file: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Song {
    pub bpm: f32,
    /// Quarter notes in a bar.
    pub beats: u8,
    pub root: u8,
    pub scale: Scale,
    /// How late the second sixteenth of a pair comes: 0 to 0.6 of a step.
    pub swing: f32,
    pub parts: Vec<Part>,
    pub states: Vec<Section>,
    pub clips: Vec<Clip>,
    next: u32,
}

impl Default for Song {
    /// Four parts and the states most games have, with nothing written yet.
    fn default() -> Song {
        let mut song = Song { bpm: 96.0, beats: 4, root: 9, scale: Scale::Minor, swing: 0.0, parts: Vec::new(), states: Vec::new(), clips: Vec::new(), next: 1 };
        for (role, from) in [(Role::Chords, 0.0), (Role::Bass, 0.2), (Role::Drums, 0.45), (Role::Lead, 0.65)] {
            let id = song.add_part(role);
            if let Some(p) = song.part_mut(id) {
                p.from = from;
            }
        }
        for (name, chords) in [("Explore", &[0u8, 5, 2, 6][..]), ("Danger", &[0, 1]), ("Combat", &[0, 0, 5, 4]), ("Calm", &[0, 3])] {
            let id = song.add_state(name);
            if let Some(s) = song.state_mut(id) {
                s.chords = chords.to_vec();
            }
        }
        song
    }
}

impl Song {
    pub fn read(text: &str) -> Result<Song, String> {
        let mut song: Song = serde_json::from_str(text).map_err(|e| e.to_string())?;
        song.bpm = song.bpm.clamp(40.0, 240.0);
        song.beats = song.beats.clamp(2, 7);
        song.root %= 12;
        for s in &mut song.states {
            s.bars = s.bars.clamp(1, MAX_BARS);
        }
        Ok(song)
    }
    pub fn write(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    fn id(&mut self) -> u32 {
        let top = self.parts.iter().map(|p| p.id).chain(self.states.iter().map(|s| s.id)).max().unwrap_or(0);
        self.next = self.next.max(top + 1) + 1;
        self.next - 1
    }
    pub fn add_part(&mut self, role: Role) -> u32 {
        let id = self.id();
        let same = self.parts.iter().filter(|p| p.role == role).count();
        let name = if same == 0 { role.label().to_string() } else { format!("{} {}", role.label(), same + 1) };
        let channel = if role == Role::Drums { 10 } else { (1..=16).find(|c| *c != 10 && !self.parts.iter().any(|p| p.channel == *c)).unwrap_or(1) };
        self.parts.push(Part { id, name, role, voice: role.voice(), synth: false, channel, gain: 0.8, mute: false, solo: false, from: 0.0 });
        id
    }
    pub fn add_state(&mut self, name: &str) -> u32 {
        let id = self.id();
        self.states.push(Section { id, name: name.to_string(), bars: 4, chords: vec![0], enter: Enter::Bar, fade: 0.5, stinger: String::new() });
        id
    }
    pub fn remove(&mut self, id: u32) {
        self.parts.retain(|p| p.id != id);
        self.states.retain(|s| s.id != id);
        self.clips.retain(|c| c.part != id && c.state != id);
    }

    pub fn part(&self, id: u32) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }
    pub fn part_mut(&mut self, id: u32) -> Option<&mut Part> {
        self.parts.iter_mut().find(|p| p.id == id)
    }
    pub fn state(&self, id: u32) -> Option<&Section> {
        self.states.iter().find(|s| s.id == id)
    }
    pub fn state_mut(&mut self, id: u32) -> Option<&mut Section> {
        self.states.iter_mut().find(|s| s.id == id)
    }
    pub fn clip(&self, part: u32, state: u32) -> Option<&Clip> {
        self.clips.iter().find(|c| c.part == part && c.state == state)
    }
    pub fn clip_mut(&mut self, part: u32, state: u32) -> &mut Clip {
        let at = self.clips.iter().position(|c| c.part == part && c.state == state).unwrap_or_else(|| {
            self.clips.push(Clip { part, state, ..Clip::default() });
            self.clips.len() - 1
        });
        &mut self.clips[at]
    }

    pub fn bar_steps(&self) -> usize {
        self.beats as usize * STEPS
    }
    pub fn steps(&self, state: u32) -> usize {
        self.state(state).map_or(0, |s| s.bars as usize * self.bar_steps())
    }
    pub fn beat_frames(&self) -> f64 {
        RATE as f64 * 60.0 / self.bpm as f64
    }
    /// The length of a state's loop in frames.
    pub fn frames(&self, state: u32) -> usize {
        (self.steps(state) as f64 / STEPS as f64 * self.beat_frames()).round() as usize
    }
    pub fn seconds(&self, state: u32) -> f64 {
        self.frames(state) as f64 / RATE as f64
    }
    /// Where a step begins, the swing counted in.
    fn frame_of(&self, step: usize) -> usize {
        let late = if step % 2 == 1 { self.swing.clamp(0.0, 0.6) as f64 } else { 0.0 };
        ((step as f64 + late) / STEPS as f64 * self.beat_frames()).round() as usize
    }

    /// The key `step` steps of the scale above the root, from the C of `home`.
    fn key_at(&self, home: i32, step: i32) -> u8 {
        (home + self.root as i32 - if self.root > 6 { 12 } else { 0 } + step.div_euclid(7) * 12 + self.scale.steps()[step.rem_euclid(7) as usize]).clamp(0, 127) as u8
    }
    pub fn in_scale(&self, key: u8) -> bool {
        self.scale.steps().contains(&((key as i32 - self.root as i32).rem_euclid(12)))
    }
    /// The chord of a bar, as the step of the scale it stands on.
    pub fn chord(&self, state: u32, bar: usize) -> u8 {
        self.state(state).filter(|s| !s.chords.is_empty()).map_or(0, |s| s.chords[bar % s.chords.len()] % 7)
    }
    /// A chord by its name: `Am`, `F`, `B dim`.
    pub fn chord_name(&self, step: u8) -> String {
        let steps = self.scale.steps();
        let at = |n: i32| steps[(n % 7) as usize] + n / 7 * 12;
        let (one, three, five) = (at(step as i32), at(step as i32 + 2), at(step as i32 + 4));
        let name = KEYS[(self.root as i32 + one).rem_euclid(12) as usize];
        match (three - one, five - one) {
            (3, 6) => format!("{name} dim"),
            (4, 8) => format!("{name} aug"),
            (3, _) => format!("{name}m"),
            _ => name.to_string(),
        }
    }

    /// Whether a part is heard, mute and solo taken in.
    pub fn heard(&self, part: &Part) -> bool {
        !part.mute && (part.solo || !self.parts.iter().any(|p| p.solo))
    }
    /// How loud a part is at an intensity.
    pub fn level(&self, part: &Part, intensity: f32) -> f32 {
        if !self.heard(part) { 0.0 } else { part.gain * rise(part.from, intensity) }
    }
}

/// 0 below `from`, 1 at `from` plus [`RAMP`]; a part that comes in at 0 is always there.
pub fn rise(from: f32, intensity: f32) -> f32 {
    if from <= 0.0 { 1.0 } else { ((intensity - from) / RAMP.min(1.0 - from).max(0.01)).clamp(0.0, 1.0) }
}

// ── Patterns ────────────────────────────────────────────────────────────────────────────────

/// A ready pattern. Each row is a drum, or a step of the bar's chord; each letter is a
/// sixteenth: `x` loud, `o` soft, `-` held, `.` silent.
pub struct Pattern {
    pub role: Role,
    pub name: &'static str,
    rows: &'static [(i32, &'static str)],
}

/// The patterns CedarHub comes with: common figures every style shares, written for it.
pub const PATTERNS: [Pattern; 30] = [
    Pattern { role: Role::Drums, name: "Four on the floor", rows: &[(36, "x...x...x...x..."), (42, "..o...o...o...o."), (39, "....x.......x...")] },
    Pattern { role: Role::Drums, name: "Plain beat", rows: &[(36, "x.......x......."), (38, "....x.......x..."), (42, "x.o.x.o.x.o.x.o.")] },
    Pattern { role: Role::Drums, name: "Half time", rows: &[(36, "x.........x....."), (38, "........x......."), (42, "x...o...x...o...")] },
    Pattern { role: Role::Drums, name: "Broken beat", rows: &[(36, "x.....x...x....."), (38, "....x..o.o..x..o"), (42, "x.x.x.x.x.x.x.x.")] },
    Pattern { role: Role::Drums, name: "March", rows: &[(36, "x.......x......."), (38, "x..ox.oox..ox.ox")] },
    Pattern { role: Role::Drums, name: "Battle toms", rows: &[(36, "x..x..x.x..x..x."), (41, "..x..x....x..x.."), (45, "............x.x."), (48, "..............ox")] },
    Pattern { role: Role::Drums, name: "Heartbeat", rows: &[(36, "x..o............"), (41, "........o.......")] },
    Pattern { role: Role::Drums, name: "Hats only", rows: &[(42, "x.ooxoo.x.ooxoo."), (46, "......x.......x.")] },
    Pattern { role: Role::Drums, name: "Slow ride", rows: &[(51, "x...o...x...o..."), (36, "x...............")] },
    Pattern { role: Role::Bass, name: "Long root", rows: &[(0, "x---------------")] },
    Pattern { role: Role::Bass, name: "Pulse", rows: &[(0, "x.x.x.x.x.x.x.x.")] },
    Pattern { role: Role::Bass, name: "Off the beat", rows: &[(0, "..x-..x-..x-..x-")] },
    Pattern { role: Role::Bass, name: "Octaves", rows: &[(0, "x-..x-..x-..x-.."), (7, "..x-..x-..x-..x-")] },
    Pattern { role: Role::Bass, name: "Root and fifth", rows: &[(0, "x-----..x---...."), (4, "......x-....x---")] },
    Pattern { role: Role::Bass, name: "Gallop", rows: &[(0, "x.xxx.xxx.xxx.xx")] },
    Pattern { role: Role::Bass, name: "Walking", rows: &[(0, "x---............"), (2, "....x---........"), (4, "........x---...."), (5, "............x---")] },
    Pattern { role: Role::Chords, name: "Pad", rows: &[(0, "x---------------"), (2, "x---------------"), (4, "x---------------")] },
    Pattern { role: Role::Chords, name: "Open pad", rows: &[(0, "x---------------"), (4, "x---------------"), (9, "x---------------")] },
    Pattern { role: Role::Chords, name: "Stabs", rows: &[(0, "x..x..x.....x..."), (2, "x..x..x.....x..."), (4, "x..x..x.....x...")] },
    Pattern { role: Role::Chords, name: "Off beats", rows: &[(0, "..x-..x-..x-..x-"), (2, "..x-..x-..x-..x-"), (4, "..x-..x-..x-..x-")] },
    Pattern { role: Role::Chords, name: "Arpeggio up", rows: &[(0, "x-......x-......"), (2, "..x-......x-...."), (4, "....x-......x-.."), (7, "......x-......x-")] },
    Pattern { role: Role::Chords, name: "Arpeggio up and down", rows: &[(0, "x-.............."), (2, "..x-........x-.."), (4, "....x-....x-...."), (7, "......x-x-......"), (1, "..............x-")] },
    Pattern { role: Role::Chords, name: "Fast arpeggio", rows: &[(0, "x...x...x...x..."), (2, ".o...o...o...o.."), (4, "..o...o...o...o."), (7, "...o...o...o...o")] },
    Pattern { role: Role::Chords, name: "Waltz of three", rows: &[(0, "x---....x---...."), (2, "....x-......x-.."), (4, "....x-......x-..")] },
    Pattern { role: Role::Lead, name: "Long notes", rows: &[(4, "x-------........"), (2, "........x-------")] },
    Pattern { role: Role::Lead, name: "Call", rows: &[(0, "x-.............."), (2, "..x-............"), (4, "....x-----......")] },
    Pattern { role: Role::Lead, name: "Answer", rows: &[(4, "..x-............"), (3, "....x-.........."), (2, "......x-........"), (0, "........x-------")] },
    Pattern { role: Role::Lead, name: "Bells", rows: &[(7, "x-......o-......"), (4, "...x-......o-..."), (9, "......x-........")] },
    Pattern { role: Role::Lead, name: "Siren", rows: &[(0, "x---....x---...."), (1, "....x---....x---")] },
    Pattern { role: Role::Lead, name: "Run down", rows: &[(7, "x..............."), (6, ".x.............."), (5, "..x............."), (4, "...x............"), (2, "....x---........")] },
];

/// Chords of a loop, one per bar, as steps of the scale.
pub const PROGRESSIONS: [(&str, &[u8]); 9] = [
    ("1", &[0]),
    ("1 4", &[0, 3]),
    ("1 2", &[0, 1]),
    ("1 6 3 7", &[0, 5, 2, 6]),
    ("1 5 6 4", &[0, 4, 5, 3]),
    ("1 7 6 5", &[0, 6, 5, 4]),
    ("1 4 5 1", &[0, 3, 4, 0]),
    ("2 5 1 1", &[1, 4, 0, 0]),
    ("1 1 6 5", &[0, 0, 5, 4]),
];

impl Song {
    /// The notes of a pattern over a whole state, on the chord of each bar.
    pub fn lay(&self, pattern: &Pattern, state: u32) -> Vec<Note> {
        let bar = self.bar_steps();
        let total = self.steps(state);
        let mut notes = Vec::new();
        for (step, letters) in pattern.rows {
            let letters = letters.as_bytes();
            for at in 0..total {
                let here = letters[at % bar % letters.len()];
                if here != b'x' && here != b'o' {
                    continue;
                }
                // A held note ends with its bar.
                let len = 1 + (at + 1..total).take_while(|n| n % bar != 0 && letters[n % bar % letters.len()] == b'-').count();
                let key = match pattern.role {
                    Role::Drums => *step as u8,
                    role => self.key_at(role.home(), self.chord(state, at / bar) as i32 + step),
                };
                notes.push(Note { at: at as u16, key, len: len as u16, vel: if here == b'x' { 104 } else { 64 } });
            }
        }
        notes.sort();
        notes.dedup_by_key(|n| (n.at, n.key));
        notes
    }

    /// A melody of its own making: a short figure, said again with small changes, its strong
    /// beats on the chord. The same `seed` gives the same one.
    pub fn idea(&self, role: Role, state: u32, seed: u64) -> Vec<Note> {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (bar, total) = (self.bar_steps(), self.steps(state));
        if role == Role::Drums {
            // A beat of its own: the kick on one, the snare where it is due, the rest by chance.
            let mut notes = Vec::new();
            let mut hit = |at: usize, key: u8, vel: u8| notes.push((at, key, vel));
            for at in 0..bar {
                let beat = at % STEPS == 0;
                if at == 0 || (at % 2 == 0 && dice.chance(if beat { 30 } else { 22 })) { hit(at, 36, 108); }
                if beat && (at / STEPS) % 2 == 1 { hit(at, 38, 104); } else if dice.chance(9) { hit(at, 38, 50); }
                if at % 2 == 0 || dice.chance(20) { hit(at, 42, if beat { 90 } else { 62 }); }
            }
            return (0..total / bar.max(1)).flat_map(|b| notes.iter().map(move |(at, key, vel)| Note { at: (b * bar + at) as u16, key: *key, len: 1, vel: *vel })).collect();
        }
        // The rhythm of one bar: lengths of one to six steps.
        let lengths: &[usize] = match role { Role::Bass => &[2, 2, 4, 3, 1], Role::Chords => &[4, 8, 4, 6], _ => &[2, 2, 3, 4, 1, 6] };
        let mut rhythm = Vec::new();
        let mut at = 0;
        while at < bar {
            let len = lengths[dice.below(lengths.len())].min(bar - at);
            if at == 0 || !dice.chance(22) { rhythm.push((at, len)); }
            at += len;
        }
        let mut walk = [0i32, 2, 4][dice.below(3)];
        let figure: Vec<i32> = rhythm.iter().map(|(at, _)| {
            walk = if at % STEPS == 0 { [0, 2, 4, 7][dice.below(4)] } else { (walk + dice.below(5) as i32 - 2).clamp(-2, 9) };
            walk
        }).collect();
        let mut notes = Vec::new();
        for b in 0..total / bar.max(1) {
            let chord = self.chord(state, b) as i32;
            for (n, (at, len)) in rhythm.iter().enumerate() {
                // The last bar of four turns the end of the figure.
                let step = if b % 4 == 3 && n + 2 >= rhythm.len() { [0, 2, 4][dice.below(3)] } else { figure[n] };
                let (at, len) = ((b * bar + at) as u16, *len as u16);
                let keys: &[i32] = if role == Role::Chords { &[0, 2, 4] } else { &[0] };
                for k in keys {
                    let step = if role == Role::Bass { step.clamp(0, 4) } else { step };
                    notes.push(Note { at, key: self.key_at(role.home(), chord + if role == Role::Chords { 0 } else { step } + k), len, vel: if (at as usize).is_multiple_of(STEPS) { 104 } else { 84 } });
                }
            }
        }
        notes
    }
}

/// A small source of chance that gives the same numbers for the same seed.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 16
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

// ── MIDI ────────────────────────────────────────────────────────────────────────────────────

/// One message to the synth, at a frame of the loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Event {
    pub at: usize,
    pub bytes: [u8; 3],
}

impl Song {
    /// The messages of one part in a state. A note ends a little early, so the same key struck
    /// again is heard as a new note.
    pub fn events(&self, part: &Part, state: u32) -> Vec<Event> {
        let Some(clip) = self.clip(part.id, state) else { return Vec::new() };
        let (total, steps, ch) = (self.frames(state), self.steps(state), part.channel.clamp(1, 16) - 1);
        let mut out = Vec::new();
        for n in clip.notes.iter().filter(|n| (n.at as usize) < steps) {
            let from = self.frame_of(n.at as usize);
            let to = self.frame_of((n.at as usize + n.len.max(1) as usize).min(steps)).min(total).saturating_sub(RATE as usize / 200).max(from + 1);
            out.push(Event { at: from, bytes: [0x90 | ch, n.key & 0x7f, n.vel.clamp(1, 127)] });
            out.push(Event { at: to, bytes: [0x80 | ch, n.key & 0x7f, 0] });
        }
        // At one frame the ends come before the starts.
        out.sort();
        out
    }

    /// The piece as a MIDI file: a track per part, the states one after another, each with a
    /// marker.
    pub fn midi_file(&self, title: &str) -> Vec<u8> {
        const TICKS: u32 = 480;
        let step = TICKS / STEPS as u32;
        let mut tracks = Vec::new();
        let text = |kind: u8, words: &str| { let words = &words.as_bytes()[..words.len().min(120)]; [&[0xff, kind, words.len() as u8][..], words].concat() };
        let tempo = (60_000_000.0 / self.bpm as f64) as u32;
        let mut head = vec![(0, text(3, title)), (0, vec![0xff, 0x51, 3, (tempo >> 16) as u8, (tempo >> 8) as u8, tempo as u8]), (0, vec![0xff, 0x58, 4, self.beats, 2, 24, 8])];
        let mut at = 0;
        for s in &self.states {
            head.push((at, text(6, &s.name)));
            at += self.steps(s.id) as u32 * step;
        }
        tracks.push(head);
        for p in &self.parts {
            let mut line = vec![(0, text(3, &p.name))];
            let mut at = 0;
            for s in &self.states {
                let steps = self.steps(s.id) as u32;
                for n in self.clip(p.id, s.id).into_iter().flat_map(|c| &c.notes).filter(|n| (n.at as u32) < steps) {
                    let ch = p.channel.clamp(1, 16) - 1;
                    line.push((at + n.at as u32 * step, vec![0x90 | ch, n.key & 0x7f, n.vel.clamp(1, 127)]));
                    line.push((at + (n.at as u32 + n.len.max(1) as u32).min(steps) * step, vec![0x80 | ch, n.key & 0x7f, 0]));
                }
                at += steps * step;
            }
            line.sort_by_key(|(at, bytes)| (*at, bytes[0] != 0xff, bytes[0] >= 0x90));
            tracks.push(line);
        }
        let mut out = [b"MThd".as_slice(), &6u32.to_be_bytes(), &1u16.to_be_bytes(), &(tracks.len() as u16).to_be_bytes(), &(TICKS as u16).to_be_bytes()].concat();
        for track in tracks {
            let mut body = Vec::new();
            let mut last = 0;
            for (at, bytes) in track {
                let mut gap = at - last;
                last = at;
                let mut parts = vec![(gap & 0x7f) as u8];
                while gap > 0x7f {
                    gap >>= 7;
                    parts.push((gap & 0x7f) as u8 | 0x80);
                }
                body.extend(parts.iter().rev());
                body.extend(bytes);
            }
            body.extend([0, 0xff, 0x2f, 0]);
            out.extend(b"MTrk");
            out.extend((body.len() as u32).to_be_bytes());
            out.extend(body);
        }
        out
    }
}

// ── The voice of CedarHub ───────────────────────────────────────────────────────────────────

pub type Frames = Vec<[f32; 2]>;

impl Song {
    /// A part in a state, sung by CedarHub: exactly one loop long, what rings over its end laid
    /// over its beginning, so it goes round without a seam.
    pub fn render(&self, part: &Part, state: u32) -> Frames {
        let total = self.frames(state);
        let mut out = vec![0f32; total];
        let Some(clip) = self.clip(part.id, state) else { return Vec::new() };
        if total == 0 || clip.notes.is_empty() {
            return Vec::new();
        }
        let steps = self.steps(state);
        for n in clip.notes.iter().filter(|n| (n.at as usize) < steps) {
            let from = self.frame_of(n.at as usize);
            let held = self.frame_of((n.at as usize + n.len.max(1) as usize).min(steps)).saturating_sub(from);
            let loud = (n.vel as f32 / 127.0).powi(2);
            let mut put = |i: usize, v: f32| out[(from + i) % total] += v * loud;
            if part.voice == Voice::Noise { drum(n.key, &mut put) } else { tone(part.voice, n.key, held, &mut put) }
        }
        let scale = match part.voice { Voice::Triangle => 0.5, Voice::Noise => 0.6, Voice::Saw => 0.22, _ => 0.2 };
        out.into_iter().map(|v| [(v * scale).tanh(); 2]).collect()
    }
}

/// One note of a plain wave with a quick attack, a slow fall and a short release.
fn tone(voice: Voice, key: u8, held: usize, put: &mut impl FnMut(usize, f32)) {
    let hz = 440.0 * 2f32.powf((key as f32 - 69.0) / 12.0);
    let rate = RATE as f32;
    let (attack, release) = (if voice == Voice::Saw { 0.03 } else { 0.004 }, if voice == Voice::Saw { 0.25 } else { 0.08 });
    let step = hz / rate;
    // Corners of the wave are rounded, else high notes hiss.
    let blep = |p: f32| if p < step { let x = p / step; x + x - x * x - 1.0 } else if p > 1.0 - step { let x = (p - 1.0) / step; x * x + x + x + 1.0 } else { 0.0 };
    let (mut phase, mut low) = (0f32, 0f32);
    for i in 0..held + (release * rate) as usize {
        let t = i as f32 / rate;
        let end = held as f32 / rate;
        let env = (t / attack).min(1.0) * (0.55 + 0.45 * (-t * 3.0).exp()) * if t > end { 1.0 - (t - end) / release } else { 1.0 };
        let width = if voice == Voice::Pulse { 0.2 } else { 0.5 };
        let raw = match voice {
            Voice::Triangle => 4.0 * (phase - 0.5).abs() - 1.0,
            Voice::Saw => 2.0 * phase - 1.0 - blep(phase),
            _ => (if phase < width { 1.0 } else { -1.0 }) + blep(phase) - blep((phase + 1.0 - width).fract()),
        };
        let v = if voice == Voice::Saw { low += (raw - low) * (0.06 + 0.2 * (-t * 2.0).exp()); low } else { raw };
        put(i, v * env);
        phase = (phase + step).fract();
    }
}

/// One stroke of the drum kit.
fn drum(key: u8, put: &mut impl FnMut(usize, f32)) {
    let rate = RATE as f32;
    let mut dice = Dice(key as u64 * 7919 + 1);
    let mut noise = move || (dice.next() & 0xffff) as f32 / 32768.0 - 1.0;
    // The pitch it falls from and to, how long the tone and the noise ring, and how dull the noise is.
    let (from, to, body, hiss, high): (f32, f32, f32, f32, bool) = match key {
        35 | 36 => (150.0, 46.0, 0.22, 0.0, false),
        38 | 40 => (220.0, 170.0, 0.09, 0.14, false),
        39 => (0.0, 0.0, 0.0, 0.12, true),
        42 | 44 => (0.0, 0.0, 0.0, 0.035, true),
        46 => (0.0, 0.0, 0.0, 0.22, true),
        49 | 57 => (0.0, 0.0, 0.0, 0.9, true),
        51 | 59 => (0.0, 0.0, 0.0, 0.4, true),
        k => { let hz = 80.0 + (k.saturating_sub(41) as f32) * 14.0; (hz * 1.6, hz, 0.25, 0.0, false) }
    };
    let long = (body * 4.0).max(hiss * 4.0).min(2.0);
    let (mut phase, mut last) = (0f32, 0f32);
    for i in 0..(long * rate) as usize {
        let t = i as f32 / rate;
        let mut v = 0.0;
        if body > 0.0 {
            phase += (to + (from - to) * (-t * 28.0).exp()) / rate;
            v += (phase * std::f32::consts::TAU).sin() * (-t / body).exp();
        }
        if hiss > 0.0 {
            let n = noise();
            v += if high { (n - last) * 0.5 } else { n * 0.6 } * (-t / hiss).exp() * 0.8;
            last = n;
        }
        put(i, v * (1.0 - t / long));
    }
}

/// A WAV file of 24 bits.
pub fn wav(frames: &[[f32; 2]], rate: u32) -> Vec<u8> {
    let size = frames.len() as u32 * 6;
    let mut out = Vec::with_capacity(size as usize + 44);
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1, 0, 2, 0]);
    out.extend(rate.to_le_bytes());
    out.extend((rate * 6).to_le_bytes());
    out.extend([6, 0, 24, 0]);
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    for v in frames.iter().flatten() {
        out.extend(&((v.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32).to_le_bytes()[..3]);
    }
    out
}

/// The same sound at another rate, by straight lines between its frames.
pub fn resample(frames: &[[f32; 2]], from: u32, to: u32) -> Frames {
    if from == to || frames.is_empty() {
        return frames.to_vec();
    }
    let long = (frames.len() as u64 * to as u64 / from as u64) as usize;
    (0..long).map(|i| {
        let at = i as f64 * from as f64 / to as f64;
        let (n, part) = (at as usize, at.fract() as f32);
        let (a, b) = (frames[n.min(frames.len() - 1)], frames[(n + 1).min(frames.len() - 1)]);
        [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part]
    }).collect()
}

/// A sound made exactly `total` frames long: a longer one is cut with what is left over laid
/// on its beginning (2 seconds at most), a shorter one is followed by silence.
pub fn fit(frames: &[[f32; 2]], total: usize) -> Frames {
    let mut out = frames[..frames.len().min(total)].to_vec();
    out.resize(total, [0.0; 2]);
    if total > 0 && frames.len() > total {
        let tail = (frames.len() - total).min(RATE as usize * 2).min(total);
        for i in 0..tail {
            let fade = 1.0 - i as f32 / tail as f32;
            for c in 0..2 {
                out[i][c] += frames[total + i][c] * fade;
            }
        }
    }
    out
}

/// Where a sound begins: the first frame that stands well over the silence before it.
pub fn onset(frames: &[[f32; 2]]) -> Option<usize> {
    let loud = |f: &[f32; 2]| f[0].abs().max(f[1].abs());
    let peak = frames.iter().map(loud).fold(0.0, f32::max);
    (peak > 0.01).then(|| frames.iter().position(|f| loud(f) > peak * 0.2)).flatten()
}

// ── FMOD ────────────────────────────────────────────────────────────────────────────────────

/// A name FMOD paths and file names can hold.
pub fn plain(name: &str) -> String {
    let kept: String = name.trim().chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') { c } else { '-' }).collect();
    if kept.is_empty() { "Untitled".to_string() } else { kept }
}

/// The name of the file a cell is exported as.
pub fn stem_name(song: &str, state: &str, part: &str) -> String {
    format!("{} - {} - {}.wav", plain(song), plain(state), plain(part))
}

/// The script that builds the event in FMOD Studio: a track per part whose volume follows the
/// intensity, a loop per state, and a way from every state to every other one.
/// `folder` is where the sounds lie; `stems` names the (part, state) that have one.
pub fn fmod_script(name: &str, song: &Song, folder: &str, stems: &[(u32, u32)]) -> String {
    let mut at = 0.0;
    let states: Vec<_> = song.states.iter().map(|s| {
        let long = song.frames(s.id) as f64 / RATE as f64;
        let from = at;
        // The loops stand apart by whole bars, so the beats of the ruler stay true.
        let bar = song.beat_frames() * song.beats as f64 / RATE as f64;
        at += long + bar;
        serde_json::json!({
            "name": s.name, "at": from, "length": long, "fade": s.fade,
            "enter": match s.enter { Enter::Beat => "beat", Enter::Bar => "bar", Enter::End => "end" },
            "stinger": if s.stinger.is_empty() { serde_json::Value::Null } else { serde_json::json!(stinger_name(name, &s.name)) },
        })
    }).collect();
    let parts: Vec<_> = song.parts.iter().map(|p| serde_json::json!({
        "name": p.name, "from": p.from, "to": p.from + RAMP.min(1.0 - p.from).max(0.01), "volume": db(p.gain),
        "files": song.states.iter().map(|s| if stems.contains(&(p.id, s.id)) { serde_json::json!(stem_name(name, &s.name, &p.name)) } else { serde_json::Value::Null }).collect::<Vec<_>>(),
    })).collect();
    let data = serde_json::json!({ "name": plain(name), "folder": folder, "bpm": song.bpm, "beats": song.beats, "states": states, "parts": parts });
    include_str!("../assets/fmod/CedarHubMusic.js").replace("/*CEDARHUB_DATA*/ null", &serde_json::to_string_pretty(&data).unwrap_or_default())
}

pub fn stinger_name(song: &str, state: &str) -> String {
    format!("{} - {} - stinger.wav", plain(song), plain(state))
}

/// A gain as decibels, the way FMOD counts volume.
fn db(gain: f32) -> f64 {
    if gain <= 0.0001 { -80.0 } else { (20.0 * gain.log10() as f64 * 100.0).round() / 100.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(name: &str) -> &'static Pattern {
        PATTERNS.iter().find(|p| p.name == name).unwrap()
    }

    #[test]
    fn a_new_song_is_ready_to_be_written_and_comes_back_whole() {
        let song = Song::default();
        assert_eq!(song.states.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Explore", "Danger", "Combat", "Calm"]);
        assert_eq!(song.parts.iter().map(|p| p.channel).collect::<Vec<_>>(), [1, 2, 10, 3]);
        assert_eq!(Song::read(&song.write()).unwrap(), song);
        assert!(Song::read("{").is_err());
        // 4 bars of 4 beats at 96 a minute are 10 seconds.
        assert_eq!(song.frames(song.states[0].id), 480_000);
        assert_eq!([0, 5, 2, 6].map(|c| song.chord_name(c)), ["Am", "F", "C", "G"]);
        assert_eq!(song.chord_name(1), "B dim");
    }

    #[test]
    fn patterns_follow_the_chords_and_stay_in_the_bar() {
        assert!(PATTERNS.iter().flat_map(|p| p.rows).all(|(_, r)| r.len() == 16 && r.bytes().all(|b| b"xo-.".contains(&b))));
        let mut song = Song::default();
        let state = song.states[0].id;
        let bass = song.lay(pattern("Long root"), state);
        // A, F, C, G under the bars, each held for its bar.
        assert_eq!(bass.iter().map(|n| (n.at, key_name(Role::Bass, n.key), n.len)).collect::<Vec<_>>(), [(0, "A1".into(), 16), (16, "F2".into(), 16), (32, "C2".into(), 16), (48, "G2".into(), 16)]);
        for p in &PATTERNS {
            let notes = song.lay(p, state);
            assert!(!notes.is_empty() && notes.iter().all(|n| p.role == Role::Drums || song.in_scale(n.key)), "{}", p.name);
            let (low, high) = p.role.range();
            assert!(notes.iter().all(|n| n.key >= low && n.key <= high), "{} leaves the editor", p.name);
        }
        // Three beats in a bar: a pattern is cut, not stretched.
        song.beats = 3;
        assert_eq!(song.lay(pattern("Long root"), state).iter().map(|n| (n.at, n.len)).collect::<Vec<_>>(), [(0, 12), (12, 12), (24, 12), (36, 12)]);
    }

    #[test]
    fn ideas_are_repeatable_and_in_the_scale() {
        let song = Song::default();
        let state = song.states[2].id;
        for role in Role::ALL {
            for seed in 1..40 {
                let notes = song.idea(role, state, seed);
                assert_eq!(notes, song.idea(role, state, seed));
                assert!(!notes.is_empty() && notes.iter().all(|n| ((n.at + n.len) as usize) <= song.steps(state) && (role == Role::Drums || song.in_scale(n.key))));
                let (low, high) = role.range();
                assert!(notes.iter().all(|n| n.key >= low && n.key <= high), "{role:?} {seed}");
            }
            assert_ne!(song.idea(role, state, 1), song.idea(role, state, 2));
        }
    }

    #[test]
    fn events_end_a_note_before_the_key_is_struck_again() {
        let mut song = Song::default();
        let (part, state) = (song.parts[1].id, song.states[0].id);
        song.clip_mut(part, state).notes = vec![Note { at: 0, key: 45, len: 2, vel: 100 }, Note { at: 2, key: 45, len: 2, vel: 100 }, Note { at: 999, key: 45, len: 2, vel: 100 }];
        let events = song.events(song.part(part).unwrap(), state);
        assert_eq!(events.iter().map(|e| (e.at, e.bytes[0])).collect::<Vec<_>>(), [(0, 0x91), (14_760, 0x81), (15_000, 0x91), (29_760, 0x81)]);
        song.swing = 0.5;
        song.clip_mut(part, state).notes = vec![Note { at: 1, key: 45, len: 1, vel: 100 }];
        assert_eq!(song.events(song.part(part).unwrap(), state)[0].at, 11_250);
    }

    #[test]
    fn the_midi_file_holds_every_part_and_state() {
        let mut song = Song::default();
        let (part, state) = (song.parts[1].id, song.states[1].id);
        song.clip_mut(part, state).notes = vec![Note { at: 0, key: 45, len: 4, vel: 100 }];
        let file = song.midi_file("Night");
        assert_eq!(&file[..14], [b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 1, 0, 5, 1, 224]);
        assert_eq!(file.windows(4).filter(|w| w == b"MTrk").count(), 5);
        // 64 steps of 120 ticks before the second state: 7680, as two bytes of seven bits.
        assert!(file.windows(5).any(|w| w == [0xbc, 0x00, 0x91, 45, 100]));
        assert!(file.windows(6).any(|w| w == b"Danger"));
    }

    #[test]
    fn the_own_voice_fills_one_loop_without_clipping() {
        let mut song = Song::default();
        let state = song.states[1].id;
        for at in 0..song.parts.len() {
            let part = song.parts[at].clone();
            assert!(song.render(&part, state).is_empty());
            let first = PATTERNS.iter().find(|p| p.role == part.role).unwrap();
            let notes = song.lay(first, state);
            song.clip_mut(part.id, state).notes = notes;
            let sound = song.render(&part, state);
            assert_eq!(sound.len(), song.frames(state));
            let peak = sound.iter().map(|f| f[0].abs()).fold(0.0, f32::max);
            assert!(peak > 0.05 && peak <= 1.0, "{} {peak}", part.name);
        }
    }

    #[test]
    fn sounds_are_fitted_resampled_and_written() {
        let ones = vec![[1.0, -1.0]; 100];
        assert_eq!(fit(&ones, 150)[149], [0.0, 0.0]);
        let cut = fit(&ones, 80);
        assert_eq!((cut.len(), cut[0], cut[79]), (80, [2.0, -2.0], [1.0, -1.0]));
        assert_eq!(resample(&ones, 44_100, 48_000).len(), 108);
        let file = wav(&ones[..1], RATE);
        assert_eq!((file.len(), &file[..4], &file[44..]), (50, &b"RIFF"[..], &[0xff, 0xff, 0x7f, 0x01, 0x00, 0x80][..]));
        let mut quiet = vec![[0.001, 0.0]; 500];
        assert_eq!(onset(&quiet), None);
        quiet.extend([[0.5, 0.0]; 50]);
        assert_eq!(onset(&quiet), Some(500));
    }

    #[test]
    fn parts_come_in_with_the_intensity() {
        let mut song = Song::default();
        let (pad, lead) = (song.parts[0].clone(), song.parts[3].clone());
        assert_eq!((song.level(&pad, 0.0), song.level(&lead, 0.5), song.level(&lead, 1.0)), (0.8, 0.0, 0.8));
        song.parts[3].solo = true;
        assert_eq!(song.level(&pad, 1.0), 0.0);
        assert_eq!(rise(1.0, 1.0), 0.0);
    }

    #[test]
    fn the_fmod_script_names_the_files_that_exist() {
        let song = Song::default();
        let script = fmod_script("Night: one", &song, "/tmp/x", &[(song.parts[1].id, song.states[0].id)]);
        assert!(script.contains("\"Night- one - Explore - Bass.wav\"") && !script.contains("Danger - Bass.wav"));
        assert!(!script.contains("CEDARHUB_DATA"));
    }

    /// Writes the files of a small piece into the folder `CEDARHUB_FMOD_SAMPLE`, to be run in FMOD
    /// Studio: `fmodstudiocl -script <folder>/run.js <copy of a project>.fspro`.
    #[test]
    #[ignore = "writes files for a check in the real FMOD Studio"]
    fn real_fmod_sample() {
        let dir = std::path::PathBuf::from(std::env::var("CEDARHUB_FMOD_SAMPLE").unwrap());
        let mut song = Song::default();
        song.states[1].enter = Enter::Beat;
        song.states[3].enter = Enter::End;
        song.states[2].stinger = "x".to_string();
        let mut stems = Vec::new();
        for part in song.parts.clone() {
            for state in song.states.clone() {
                let first = PATTERNS.iter().find(|p| p.role == part.role).unwrap();
                let notes = song.lay(first, state.id);
                song.clip_mut(part.id, state.id).notes = notes;
                std::fs::write(dir.join(stem_name("Night watch", &state.name, &part.name)), wav(&song.render(&part, state.id), RATE)).unwrap();
                stems.push((part.id, state.id));
            }
        }
        std::fs::write(dir.join(stinger_name("Night watch", "Combat")), wav(&[[0.5; 2]; 4800], RATE)).unwrap();
        std::fs::write(dir.join("Night watch.js"), fmod_script("Night watch", &song, &dir.to_string_lossy(), &stems)).unwrap();
        std::fs::write(dir.join("Night watch.mid"), song.midi_file("Night watch")).unwrap();
    }
}
