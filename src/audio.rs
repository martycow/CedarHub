//! The sound of the Music section: a mixer that plays the loops of a piece and goes from state
//! to state, the MIDI messages that go with them, and a recorder. [`Rig`] is what touches the
//! devices of the computer; a run without a window has a silent one.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::music::{Enter, Event, Frames, RATE};

/// One state of the piece, ready to be played.
#[derive(Clone, Default)]
pub struct Loop {
    pub frames: usize,
    pub beat: f64,
    pub beats: usize,
    pub enter: Option<Enter>,
    pub fade: f32,
    /// A sound per part; `None` where the part is silent or goes to the synth.
    pub beds: Vec<Option<Arc<Frames>>>,
    /// Per part the messages to the synth.
    pub midi: Vec<Vec<Event>>,
    pub stinger: Option<Arc<Frames>>,
}

/// Where the music is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub state: usize,
    /// The frame within the loop.
    pub at: usize,
    /// Goes up at every turn of a loop and every change of the state.
    pub round: u64,
    pub next: Option<usize>,
}

/// Mixes the loops. It knows nothing of devices: [`Mixer::fill`] is called with the room the
/// sound card has.
#[derive(Default)]
pub struct Mixer {
    pub loops: Vec<Loop>,
    /// How loud each part should be, and how loud it is now: changes slide, they do not jump.
    pub want: Vec<f32>,
    now: Vec<f32>,
    pub place: Place,
    /// The state that fades out: which, its frame, and how far the fade is, of how long.
    out: Option<(usize, usize, usize, usize)>,
    sting: Option<(Arc<Frames>, usize)>,
    /// When `place` was true, for those who count the time between two calls.
    stamp: Option<Instant>,
    pub peak: f32,
}

impl Mixer {
    /// The frame at which a change asked for now would happen.
    fn gate(&self, to: usize) -> usize {
        let here = &self.loops[self.place.state];
        let unit = match self.loops[to].enter {
            Some(Enter::Beat) => here.beat,
            Some(Enter::Bar) => here.beat * here.beats as f64,
            _ => here.frames as f64,
        };
        ((((self.place.at as f64 + 1.0) / unit).ceil() * unit).round() as usize).min(here.frames)
    }

    /// Asks for a state; it comes when its own rule says so.
    pub fn go(&mut self, to: usize) {
        self.place.next = (to < self.loops.len() && to != self.place.state).then_some(to);
    }

    pub fn fill(&mut self, out: &mut [f32], channels: usize) {
        out.fill(0.0);
        let Some(_) = self.loops.get(self.place.state).filter(|l| l.frames > 0) else { return };
        self.now.resize(self.want.len(), 0.0);
        let mut gate = self.place.next.map(|to| self.gate(to));
        let mut peak = 0f32;
        for frame in out.chunks_mut(channels) {
            let mut sum = [0f32; 2];
            let mut add = |bed: &Frames, at: usize, gain: f32| {
                if let Some(v) = bed.get(at) {
                    sum[0] += v[0] * gain;
                    sum[1] += v[1] * gain;
                }
            };
            // The old state goes as the new one comes.
            let part = self.out.map_or(1.0, |(_, _, n, long)| n as f32 / long.max(1) as f32);
            for (i, now) in self.now.iter_mut().enumerate() {
                *now += (self.want[i] - *now) * 0.0008;
                if let Some(Some(bed)) = self.loops[self.place.state].beds.get(i) {
                    add(bed, self.place.at, *now * (part * std::f32::consts::FRAC_PI_2).sin());
                }
                if let Some((old, at, ..)) = self.out
                    && let Some(Some(bed)) = self.loops[old].beds.get(i)
                {
                    add(bed, at, *now * (part * std::f32::consts::FRAC_PI_2).cos());
                }
            }
            if let Some((sound, at)) = &mut self.sting {
                add(sound, *at, 0.9);
                *at += 1;
                if *at >= sound.len() { self.sting = None; }
            }
            // Loud sums are bent, not cut.
            let bend = |v: f32| if v.abs() > 0.8 { v.signum() * (0.8 + 0.2 * ((v.abs() - 0.8) / 0.2).tanh()) } else { v };
            let sum = sum.map(bend);
            peak = peak.max(sum[0].abs()).max(sum[1].abs());
            match frame {
                [one] => *one = (sum[0] + sum[1]) / 2.0,
                [left, right, ..] => (*left, *right) = (sum[0], sum[1]),
                [] => {}
            }
            if let Some((old, at, n, long)) = &mut self.out {
                *at = (*at + 1) % self.loops[*old].frames.max(1);
                *n += 1;
                if *n >= *long { self.out = None; }
            }
            self.place.at += 1;
            if gate == Some(self.place.at) {
                let to = self.place.next.take().unwrap_or(self.place.state);
                let long = (self.loops[to].fade.clamp(0.005, 10.0) * RATE as f32) as usize;
                let old = self.place.state;
                self.out = Some((old, self.place.at % self.loops[old].frames.max(1), 0, long));
                self.sting = self.loops[to].stinger.clone().map(|s| (s, 0));
                self.place = Place { state: to, at: 0, round: self.place.round + 1, next: None };
                gate = None;
            } else if self.place.at >= self.loops[self.place.state].frames {
                (self.place.at, self.place.round) = (0, self.place.round + 1);
                gate = self.place.next.map(|to| self.gate(to));
            }
        }
        self.peak = self.peak.max(peak);
        self.stamp = Some(Instant::now());
    }

    /// Where the music is right now: the last known place and the time since, within the loop.
    pub fn clock(&self, now: Instant) -> Place {
        let since = self.stamp.map_or(0.0, |s| now.saturating_duration_since(s).as_secs_f64().min(0.1));
        let end = self.loops.get(self.place.state).map_or(0, |l| l.frames);
        Place { at: (self.place.at + (since * RATE as f64) as usize).min(end), ..self.place }
    }

    /// The frame of the loop that was playing at `when`, a moment ago.
    pub fn heard_at(&self, when: Instant) -> usize {
        let end = self.loops.get(self.place.state).map_or(1, |l| l.frames.max(1)) as i64;
        let ago = self.stamp.map_or(0.0, |s| s.saturating_duration_since(when).as_secs_f64() - when.saturating_duration_since(s).as_secs_f64());
        (self.place.at as i64 - (ago * RATE as f64) as i64).rem_euclid(end) as usize
    }

    /// A mixer that begins with `state`, every part as loud as it should be from the start.
    pub fn begin(&mut self, loops: Vec<Loop>, want: Vec<f32>, state: usize) {
        let round = self.place.round + 1;
        *self = Mixer { loops, now: want.clone(), want, place: Place { state, round, ..Place::default() }, ..Mixer::default() };
    }

    /// Puts changed loops in the place of the old ones while they play.
    pub fn change(&mut self, loops: Vec<Loop>, want: Vec<f32>, state: usize) -> Vec<Loop> {
        let old = std::mem::replace(&mut self.loops, loops);
        if self.want.len() != want.len() { self.now = want.clone(); }
        self.want = want;
        let frames = self.loops.get(state).map_or(0, |l| l.frames);
        let round = self.place.round + u64::from(state != self.place.state);
        self.place = Place { state, at: self.place.at % frames.max(1), round, next: self.place.next.filter(|n| *n < self.loops.len() && *n != state) };
        self.out = None;
        old
    }
}

/// Goes through the messages of a piece in step with the mixer. Pure: the time comes in, the
/// messages come out.
#[derive(Default)]
pub struct Sender {
    round: Option<u64>,
    state: usize,
    /// The first frame whose messages were not sent yet.
    from: usize,
    held: Vec<(u8, u8)>,
}

impl Sender {
    /// The messages due at `place`. `on` says which parts are heard.
    pub fn due(&mut self, loops: &[Loop], place: Place, on: &[bool]) -> Vec<[u8; 3]> {
        let mut out = Vec::new();
        if self.round != Some(place.round) {
            if self.round.is_some() {
                if self.state == place.state { self.take(loops, usize::MAX, on, &mut out); }
                out.extend(self.hush());
            }
            (self.round, self.state, self.from) = (Some(place.round), place.state, 0);
        }
        self.take(loops, place.at + 1, on, &mut out);
        out
    }

    fn take(&mut self, loops: &[Loop], to: usize, on: &[bool], out: &mut Vec<[u8; 3]>) {
        let Some(here) = loops.get(self.state) else { return };
        let mut due: Vec<Event> = here.midi.iter().enumerate().flat_map(|(i, events)| {
            let silent = !on.get(i).copied().unwrap_or(true);
            events[events.partition_point(|e| e.at < self.from)..].iter().take_while(|e| e.at < to).filter(move |e| !silent || e.bytes[0] & 0xf0 == 0x80).copied()
        }).collect();
        due.sort();
        for Event { bytes, .. } in due {
            let note = (bytes[0] & 0x0f, bytes[1]);
            self.held.retain(|n| *n != note);
            if bytes[0] & 0xf0 == 0x90 { self.held.push(note); }
            out.push(bytes);
        }
        self.from = self.from.max(to);
    }

    /// Ends every note that still sounds.
    pub fn hush(&mut self) -> Vec<[u8; 3]> {
        self.held.drain(..).map(|(ch, key)| [0x80 | ch, key, 0]).collect()
    }
}

/// How the devices are to be used.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wires {
    /// The MIDI port the notes go to; empty for none.
    pub midi_out: String,
    pub midi_in: String,
    /// Send the beat too (MIDI clock), so the arpeggios and delays of the synth keep time.
    pub clock: bool,
    pub audio_in: String,
    /// The first channel of the input that is recorded, from 0.
    pub channel: u16,
    pub stereo: bool,
}

/// The names of what is plugged in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ports {
    pub midi_out: Vec<String>,
    pub midi_in: Vec<String>,
    /// Sound inputs with their number of channels.
    pub audio_in: Vec<(String, u16)>,
}

/// What a recording caught: the sound at [`RATE`], and how many frames of it came before the
/// music was at the start of its first round.
#[derive(Clone, Debug, Default)]
pub struct Take {
    pub frames: Frames,
    pub lead: usize,
}

/// A key pressed on the synth: when, and the message.
pub type Pressed = (Instant, [u8; 3]);

/// What the Music section asks of the computer.
pub trait Rig: Send {
    fn ports(&self) -> Ports;
    /// Starts playing what the mixer holds; with `record` the input is recorded too.
    fn start(&mut self, mixer: Arc<Mutex<Mixer>>, on: Arc<Mutex<Vec<bool>>>, wires: &Wires, record: bool) -> Result<(), String>;
    /// Stops, and gives what was recorded.
    fn stop(&mut self) -> Option<Take>;
    /// The keys pressed since the last call.
    fn keys(&mut self) -> Vec<Pressed> { Vec::new() }
    /// The loudest the input has been since the last call, 0 to 1.
    fn heard(&mut self) -> f32 { 0.0 }
    /// Why the sound stopped on its own, once.
    fn trouble(&mut self) -> Option<String> { None }
}

/// No devices at all.
pub struct Silent;

impl Rig for Silent {
    fn ports(&self) -> Ports { Ports::default() }
    fn start(&mut self, _: Arc<Mutex<Mixer>>, _: Arc<Mutex<Vec<bool>>>, _: &Wires, _: bool) -> Result<(), String> { Ok(()) }
    fn stop(&mut self) -> Option<Take> { None }
}

/// Holds a lock even when another thread fell while it held it.
pub fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
struct Caught {
    frames: Frames,
    /// When the first frame was played into the input.
    began: Option<Instant>,
    peak: f32,
}

/// The devices of this computer.
#[derive(Default)]
pub struct Devices {
    running: Option<Running>,
    trouble: Arc<Mutex<Option<String>>>,
}

struct Running {
    _out: cpal::Stream,
    _input: Option<cpal::Stream>,
    _midi_in: Option<midir::MidiInputConnection<()>>,
    alive: Arc<AtomicBool>,
    sender: Option<std::thread::JoinHandle<()>>,
    keys: Arc<Mutex<Vec<Pressed>>>,
    caught: Option<(Arc<Mutex<Caught>>, u32)>,
    /// When the music began.
    began: Arc<Mutex<Option<Instant>>>,
}

const CLIENT: &str = "CedarHub";

fn device_name(d: &cpal::Device) -> String {
    d.description().map(|d| d.name().to_string()).unwrap_or_default()
}

impl Devices {
    fn open(&self, mixer: &Arc<Mutex<Mixer>>, on: &Arc<Mutex<Vec<bool>>>, wires: &Wires, record: bool) -> Result<Running, String> {
        let host = cpal::default_host();
        let fail = |what: &str, e: &dyn std::fmt::Display| format!("{what}: {e}");
        let keys = Arc::new(Mutex::new(Vec::new()));
        let alive = Arc::new(AtomicBool::new(true));

        // The input first: what is recorded must begin before the music does.
        let mut caught = None;
        let mut input = None;
        if record {
            let device = host.input_devices().map_err(|e| fail("The sound inputs could not be read", &e))?.find(|d| device_name(d) == wires.audio_in)
                .ok_or_else(|| if wires.audio_in.is_empty() { "Pick the input the synth is plugged into first (Devices)".to_string() } else { format!("The input \"{}\" is not there. Is it plugged in?", wires.audio_in) })?;
            let config = device.default_input_config().map_err(|e| fail("The input could not be opened", &e))?;
            let (channels, rate) = (config.channels() as usize, config.sample_rate());
            let (first, second) = (wires.channel as usize, wires.channel as usize + wires.stereo as usize);
            let shared = Arc::new(Mutex::new(Caught::default()));
            let (into, trouble) = (shared.clone(), self.trouble.clone());
            let stream = device.build_input_stream(config.config(), move |data: &[f32], _: &cpal::InputCallbackInfo| {
                let mut c = hold(&into);
                let long = Duration::from_secs_f64((data.len() / channels.max(1)) as f64 / rate as f64);
                c.began.get_or_insert_with(|| Instant::now().checked_sub(long).unwrap_or_else(Instant::now));
                for frame in data.chunks_exact(channels.max(1)) {
                    let v = [frame.get(first).copied().unwrap_or(0.0), frame.get(second).or(frame.get(first)).copied().unwrap_or(0.0)];
                    c.peak = c.peak.max(v[0].abs()).max(v[1].abs());
                    // Ten minutes are more than any loop needs.
                    if c.frames.len() < rate as usize * 600 { c.frames.push(v); }
                }
            }, move |e| *hold(&trouble) = Some(format!("The input stopped: {e}")), None).map_err(|e| fail("The input could not be opened", &e))?;
            stream.play().map_err(|e| fail("The input could not be started", &e))?;
            // The first sound has to arrive before the music starts.
            let wait = Instant::now();
            while hold(&shared).began.is_none() {
                if wait.elapsed() > Duration::from_secs(3) {
                    return Err("No sound came from the input. macOS may not let CedarHub hear it: System Settings, Privacy & Security, Microphone.".to_string());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            (input, caught) = (Some(stream), Some((shared, rate)));
        }

        let midi_in = if wires.midi_in.is_empty() { None } else {
            let port = midir::MidiInput::new(CLIENT).map_err(|e| fail("MIDI could not be opened", &e))?;
            let found = port.ports().into_iter().find(|p| port.port_name(p).is_ok_and(|n| n == wires.midi_in));
            let keys = keys.clone();
            // A keyboard that is off is no reason not to play.
            found.and_then(|p| port.connect(&p, CLIENT, move |_, bytes, _| {
                if let [a, b, c] = bytes && matches!(a & 0xf0, 0x80 | 0x90) { hold(&keys).push((Instant::now(), [*a, *b, *c])); }
            }, ()).ok())
        };
        let mut midi_out = if wires.midi_out.is_empty() { None } else {
            let port = midir::MidiOutput::new(CLIENT).map_err(|e| fail("MIDI could not be opened", &e))?;
            let found = port.ports().into_iter().find(|p| port.port_name(p).is_ok_and(|n| n == wires.midi_out)).ok_or_else(|| format!("The synth \"{}\" is not there. Is it on and plugged in?", wires.midi_out))?;
            Some(port.connect(&found, CLIENT).map_err(|e| fail("The synth could not be reached", &e))?)
        };

        let device = host.default_output_device().ok_or("There is no sound output")?;
        let config = device.default_output_config().map_err(|e| fail("The sound output could not be opened", &e))?;
        let (channels, rate) = (config.channels() as usize, config.sample_rate());
        let began = Arc::new(Mutex::new(None));
        let (first, play, trouble) = (began.clone(), mixer.clone(), self.trouble.clone());
        // The mixer counts at its own rate; another rate of the card is met by stretching.
        let mut stretch = Stretch::new(rate);
        let stream = device.build_output_stream(config.config(), move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
            let mut mixer = hold(&play);
            hold(&first).get_or_insert_with(Instant::now);
            stretch.fill(&mut mixer, data, channels);
        }, move |e| *hold(&trouble) = Some(format!("The sound stopped: {e}")), None).map_err(|e| fail("The sound output could not be opened", &e))?;
        stream.play().map_err(|e| fail("The sound could not be started", &e))?;

        let sender = midi_out.take().map(|mut out| {
            let (alive, mixer, on, beat) = (alive.clone(), mixer.clone(), on.clone(), wires.clock);
            std::thread::spawn(move || {
                let mut sender = Sender::default();
                let mut ticks = Ticks::default();
                if beat { let _ = out.send(&[0xfa]); }
                while alive.load(Ordering::Relaxed) {
                    let (due, beats) = {
                        let mixer = hold(&mixer);
                        let place = mixer.clock(Instant::now());
                        (sender.due(&mixer.loops, place, &hold(&on)), if beat { ticks.due(&mixer.loops, place) } else { 0 })
                    };
                    for _ in 0..beats { let _ = out.send(&[0xf8]); }
                    for bytes in due { let _ = out.send(&bytes); }
                    std::thread::sleep(Duration::from_millis(1));
                }
                for bytes in sender.hush() { let _ = out.send(&bytes); }
                // All notes off, for a synth that missed one.
                for ch in 0..16u8 { let _ = out.send(&[0xb0 | ch, 123, 0]); }
                if beat { let _ = out.send(&[0xfc]); }
            })
        });
        Ok(Running { _out: stream, _input: input, _midi_in: midi_in, alive, sender, keys, caught, began })
    }
}

/// The 24 ticks of every beat that MIDI clock counts.
#[derive(Default)]
struct Ticks {
    round: u64,
    sent: usize,
}

impl Ticks {
    fn due(&mut self, loops: &[Loop], place: Place) -> usize {
        let Some(here) = loops.get(place.state) else { return 0 };
        if place.round != self.round { (self.round, self.sent) = (place.round, 0); }
        let want = (place.at as f64 / here.beat.max(1.0) * 24.0) as usize + 1;
        let due = want.saturating_sub(self.sent);
        self.sent = self.sent.max(want);
        due
    }
}

/// Plays the mixer, which counts at [`RATE`], on a card of another rate.
struct Stretch {
    step: f64,
    at: f64,
    room: Vec<f32>,
}

impl Stretch {
    fn new(rate: u32) -> Stretch {
        Stretch { step: RATE as f64 / rate.max(1) as f64, at: 0.0, room: vec![0.0; 2] }
    }
    fn fill(&mut self, mixer: &mut Mixer, out: &mut [f32], channels: usize) {
        if self.step == 1.0 {
            return mixer.fill(out, channels);
        }
        let frames = out.len() / channels.max(1);
        // `room` begins with the last frame of the call before.
        let need = (self.at + frames as f64 * self.step).floor() as usize;
        let last = self.room[self.room.len() - 2..].to_vec();
        self.room.clear();
        self.room.extend(last);
        self.room.resize(2 + need * 2, 0.0);
        mixer.fill(&mut self.room[2..], 2);
        for (i, frame) in out.chunks_mut(channels.max(1)).enumerate() {
            let at = self.at + i as f64 * self.step;
            let (n, part) = (at as usize, at.fract() as f32);
            let get = |n: usize, c: usize| self.room.get(n * 2 + c).copied().unwrap_or(0.0);
            for (c, v) in frame.iter_mut().enumerate() {
                let c = c.min(1);
                *v = get(n, c) + (get(n + 1, c) - get(n, c)) * part;
            }
        }
        self.at = (self.at + frames as f64 * self.step) - need as f64;
    }
}

impl Rig for Devices {
    fn ports(&self) -> Ports {
        let host = cpal::default_host();
        let midi_out = midir::MidiOutput::new(CLIENT).map(|m| m.ports().iter().filter_map(|p| m.port_name(p).ok()).collect()).unwrap_or_default();
        let midi_in = midir::MidiInput::new(CLIENT).map(|m| m.ports().iter().filter_map(|p| m.port_name(p).ok()).collect()).unwrap_or_default();
        let audio_in = host.input_devices().map(|all| all.map(|d| (device_name(&d), d.default_input_config().map_or(1, |c| c.channels()))).filter(|(n, _)| !n.is_empty()).collect()).unwrap_or_default();
        Ports { midi_out, midi_in, audio_in }
    }

    fn start(&mut self, mixer: Arc<Mutex<Mixer>>, on: Arc<Mutex<Vec<bool>>>, wires: &Wires, record: bool) -> Result<(), String> {
        self.stop();
        *hold(&self.trouble) = None;
        self.running = Some(self.open(&mixer, &on, wires, record)?);
        Ok(())
    }

    fn stop(&mut self) -> Option<Take> {
        let mut run = self.running.take()?;
        run.alive.store(false, Ordering::Relaxed);
        if let Some(thread) = run.sender.take() { let _ = thread.join(); }
        let (caught, rate) = run.caught.take()?;
        let began = *hold(&run.began);
        drop(run);
        let mut c = hold(&caught);
        let lead = began.zip(c.began).map_or(0.0, |(music, input)| music.saturating_duration_since(input).as_secs_f64());
        let frames = std::mem::take(&mut c.frames);
        Some(Take { frames: crate::music::resample(&frames, rate, RATE), lead: (lead * RATE as f64) as usize })
    }

    fn keys(&mut self) -> Vec<Pressed> {
        self.running.as_ref().map(|r| std::mem::take(&mut *hold(&r.keys))).unwrap_or_default()
    }
    fn heard(&mut self) -> f32 {
        self.running.as_ref().and_then(|r| r.caught.as_ref()).map_or(0.0, |(c, _)| std::mem::take(&mut hold(c).peak))
    }
    fn trouble(&mut self) -> Option<String> {
        hold(&self.trouble).take()
    }
}

/// Reads a sound file: at [`RATE`], in two channels, ten minutes at most.
pub fn read(bytes: Vec<u8>, name: &Path) -> Result<Frames, String> {
    let (frames, rate, _) = read_whole(bytes, name)?;
    Ok(crate::music::resample(&frames, rate, RATE))
}

/// Reads a sound file as it is: its frames in two channels, its rate and how many channels it
/// has. Ten minutes at most.
pub fn read_whole(bytes: Vec<u8>, name: &Path) -> Result<(Frames, u32, usize), String> {
    use symphonia::core::{audio::SampleBuffer, codecs::DecoderOptions, errors::Error, formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint};
    let fail = |e: Error| format!("{} could not be read: {e}", name.display());
    let mut hint = Hint::new();
    if let Some(ext) = name.extension() { hint.with_extension(&ext.to_string_lossy()); }
    let stream = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut format = symphonia::default::get_probe().format(&hint, stream, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default()).map_err(fail)?.format;
    let track = format.default_track().ok_or_else(|| format!("{} holds no sound", name.display()))?;
    let id = track.id;
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(fail)?;
    let (mut out, mut rate): (Frames, u32) = (Vec::new(), track.codec_params.sample_rate.unwrap_or(RATE));
    let mut room: Option<SampleBuffer<f32>> = None;
    let mut has = 1;
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != id { continue; }
        let sound = match decoder.decode(&packet) {
            Ok(sound) => sound,
            // One spoilt packet is passed over.
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(fail(e)),
        };
        rate = sound.spec().rate;
        let channels = sound.spec().channels.count().max(1);
        has = channels;
        if room.as_ref().is_none_or(|r| r.capacity() < sound.capacity() * channels) { room = Some(SampleBuffer::new(sound.capacity() as u64, *sound.spec())); }
        let Some(room) = &mut room else { continue };
        room.copy_interleaved_ref(sound);
        out.extend(room.samples().chunks_exact(channels).map(|f| [f[0], f[channels.min(2) - 1]]));
        if out.len() > rate as usize * 600 { return Err(format!("{} is longer than 10 minutes", name.display())); }
    }
    if out.is_empty() { return Err(format!("{} holds no sound", name.display())); }
    Ok((out, rate, has))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(frames: usize, v: f32, enter: Enter) -> Loop {
        Loop { frames, beat: 100.0, beats: 4, enter: Some(enter), fade: 0.005, beds: vec![Some(Arc::new(vec![[v; 2]; frames]))], midi: vec![vec![Event { at: 0, bytes: [0x90, 60, 100] }, Event { at: 90, bytes: [0x80, 60, 0] }, Event { at: 790, bytes: [0x90, 62, 100] }]], stinger: None }
    }
    fn run(m: &mut Mixer, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        m.fill(&mut out, 2);
        out
    }

    #[test]
    fn a_state_waits_for_its_beat_bar_or_the_end() {
        for (enter, at) in [(Enter::Beat, 300), (Enter::Bar, 400), (Enter::End, 800)] {
            let mut m = Mixer { loops: vec![flat(800, 0.2, Enter::Bar), flat(800, 0.4, enter)], want: vec![1.0], ..Mixer::default() };
            run(&mut m, 250);
            m.go(1);
            run(&mut m, at - 250 - 1);
            assert_eq!((m.place.state, m.place.next), (0, Some(1)), "{enter:?}");
            run(&mut m, 1);
            assert_eq!((m.place.state, m.place.at, m.place.next, m.place.round), (1, 0, None, 1), "{enter:?}");
        }
        // A state that plays already is not asked for; asking again for it takes the wish back.
        let mut m = Mixer { loops: vec![flat(800, 0.2, Enter::Bar), flat(800, 0.4, Enter::End)], want: vec![1.0], ..Mixer::default() };
        m.go(1);
        m.go(0);
        assert_eq!(m.place.next, None);
    }

    #[test]
    fn loudness_slides_and_loops_go_round() {
        let mut m = Mixer { loops: vec![flat(800, 0.5, Enter::Bar)], want: vec![1.0], ..Mixer::default() };
        let first = run(&mut m, 800);
        assert!(first[0] < 0.01 && first[1598] > 0.2 && first.windows(4).all(|w| (w[0] - w[2]).abs() < 0.01));
        assert_eq!((m.place.at, m.place.round), (0, 1));
        run(&mut m, 8000);
        assert!((run(&mut m, 1)[0] - 0.5).abs() < 0.01);
        // However much comes together, it stays within what a card can play.
        m.want = vec![9.0];
        run(&mut m, 8000);
        assert!(run(&mut m, 10).iter().all(|v| v.abs() <= 1.0));
    }

    #[test]
    fn messages_go_once_and_no_note_hangs() {
        let loops = vec![flat(800, 0.0, Enter::Bar), flat(800, 0.0, Enter::Bar)];
        let mut s = Sender::default();
        let mut at = |state, at, round| s.due(&loops, Place { state, at, round, next: None }, &[true]);
        assert_eq!(at(0, 0, 0), [[0x90, 60, 100]]);
        assert_eq!(at(0, 50, 0), [[0u8; 3]; 0]);
        assert_eq!(at(0, 95, 0), [[0x80, 60, 0]]);
        // The loop went round between two looks: what was left is sent, and its note ended.
        assert_eq!(at(0, 3, 1), [[0x90, 62, 100], [0x80, 62, 0], [0x90, 60, 100]]);
        // Another state: the note that sounds is ended, the rest of the old state is not played.
        assert_eq!(at(1, 0, 2), [[0x80, 60, 0], [0x90, 60, 100]]);
        // A part that is not heard starts no notes.
        let mut s = Sender::default();
        assert!(s.due(&loops, Place::default(), &[false]).is_empty());
    }

    #[test]
    fn the_beat_is_counted_24_times() {
        let loops = vec![flat(800, 0.0, Enter::Bar)];
        let mut t = Ticks::default();
        let all: usize = (0..800).map(|at| t.due(&loops, Place { at, ..Place::default() })).sum();
        assert_eq!(all, 8 * 24);
        assert_eq!(t.due(&loops, Place { round: 1, ..Place::default() }), 1);
    }

    #[test]
    fn another_rate_of_the_card_keeps_the_time() {
        let mut m = Mixer { loops: vec![flat(48_000, 0.5, Enter::Bar)], want: vec![1.0], ..Mixer::default() };
        let mut s = Stretch::new(44_100);
        for _ in 0..441 {
            s.fill(&mut m, &mut [0.0; 200], 2);
        }
        let place = m.place.round as usize * 48_000 + m.place.at;
        assert!((47_999..=48_001).contains(&place), "{place}");
    }

    #[test]
    fn a_written_wav_is_read_back() {
        let sound: Frames = (0..4800).map(|i| [(i as f32 * 0.05).sin() * 0.5, 0.25]).collect();
        let back = read(crate::music::wav(&sound, RATE), Path::new("a.wav")).unwrap();
        assert_eq!(back.len(), sound.len());
        assert!(back.iter().zip(&sound).all(|(a, b)| (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5));
        assert!(read(b"not a sound".to_vec(), Path::new("a.mp3")).is_err());
    }

    /// Opens the real output with a piece that makes no sound, and lists what is plugged in.
    #[test]
    #[ignore = "touches the sound card of this computer"]
    fn real_rig_runs_silently() {
        let mut rig = Devices::default();
        println!("{:?}", rig.ports());
        let mixer = Arc::new(Mutex::new(Mixer { loops: vec![flat(48_000, 0.0, Enter::Bar)], want: vec![1.0], ..Mixer::default() }));
        rig.start(mixer.clone(), Arc::new(Mutex::new(vec![true])), &Wires::default(), false).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        rig.stop();
        let place = hold(&mixer).place;
        println!("{place:?} {:?}", rig.trouble());
        assert!(place.round == 1 && place.at > 10_000);
    }
}
