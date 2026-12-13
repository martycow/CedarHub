//! A terminal inside CedarHub: a shell (or one script) on a pseudo terminal, and the grid of
//! characters it draws. What a program prints is only drawn: the ways a terminal has to reach
//! the clipboard or the window from inside a program are not given. No UI.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use rune::{Key, KeyEvent, Waker};

/// Lines kept above the screen.
pub const KEPT: usize = 5000;
/// How many may be open at once.
pub const MAX: usize = 8;
/// The longest text one paste puts in.
const MAX_PASTE: usize = 1024 * 1024;

/// What a terminal runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    pub name: String,
    pub dir: PathBuf,
    /// The program with its arguments; none is the user's own shell.
    pub command: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// A colour a program asked for: one of the 256, or its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ink {
    #[default]
    Usual,
    Of(u8),
    Rgb(u8, u8, u8),
}

/// How a run of characters is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub ink: Ink,
    pub back: Ink,
    pub bold: bool,
    pub dim: bool,
    pub underline: bool,
    pub inverse: bool,
}

/// A line of the screen: its text, and the looks of its parts by bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub runs: Vec<(std::ops::Range<usize>, Look)>,
}

/// Answers what programs ask the terminal about itself; everything else they ask is passed over.
#[derive(Default)]
struct Asked(Vec<u8>);

impl vt100::Callbacks for Asked {
    fn unhandled_csi(&mut self, screen: &mut vt100::Screen, first: Option<u8>, _: Option<u8>, params: &[&[u16]], c: char) {
        let n = params.first().and_then(|p| p.first()).copied().unwrap_or(0);
        match (first, c, n) {
            (None, 'c', 0) => self.0.extend(b"\x1b[?6c"),
            (None, 'n', 5) => self.0.extend(b"\x1b[0n"),
            (None, 'n', 6) => {
                let (row, col) = screen.cursor_position();
                self.0.extend(format!("\x1b[{};{}R", row + 1, col + 1).bytes());
            }
            _ => {}
        }
    }
}

struct Seen {
    parser: vt100::Parser<Asked>,
    /// The program is gone, with its exit code.
    over: Option<u32>,
}

pub struct Term {
    pub launch: Launch,
    seen: Arc<Mutex<Seen>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Box<dyn MasterPty + Send>,
    killer: Box<dyn portable_pty::ChildKiller + Send + Sync>,
    size: (u16, u16),
    /// Lines the view stands above the newest ones.
    pub back: usize,
}

/// A lock whose holder panicked is still good to read.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Term {
    /// Starts the program. `wake` is called whenever it printed something or ended.
    pub fn start(launch: Launch, rows: u16, cols: u16, wake: Option<Waker>) -> Result<Term, String> {
        let size = (rows.max(2), cols.max(10));
        let cannot = |what: &str, e: &dyn std::fmt::Display| format!("Cannot {what}: {e}");
        let pair = native_pty_system().openpty(PtySize { rows: size.0, cols: size.1, pixel_width: 0, pixel_height: 0 }).map_err(|e| cannot("open a terminal", &e))?;
        let mut command = match launch.command.split_first() {
            Some((program, args)) => { let mut c = CommandBuilder::new(program); c.args(args); c }
            None => CommandBuilder::new_default_prog(),
        };
        command.cwd(&launch.dir);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        command.env("TERM_PROGRAM", "CedarHub");
        // An application started from the Finder says no language, and then letters other than
        // Latin come out as question marks.
        if cfg!(unix) && ["LC_ALL", "LC_CTYPE", "LANG"].iter().all(|n| std::env::var_os(n).is_none_or(|v| v.is_empty())) { command.env("LANG", "en_US.UTF-8"); }
        for (name, value) in &launch.env { command.env(name, value); }
        let mut child = pair.slave.spawn_command(command).map_err(|e| cannot(&format!("start {}", launch.command.first().map_or("the shell", String::as_str)), &e))?;
        // The other end must be closed here, or the reader never sees that the program ended.
        drop(pair.slave);
        let killer = child.clone_killer();
        let mut reader = pair.master.try_clone_reader().map_err(|e| cannot("read the terminal", &e))?;
        let writer = Arc::new(Mutex::new(pair.master.take_writer().map_err(|e| cannot("write to the terminal", &e))?));
        let seen = Arc::new(Mutex::new(Seen { parser: vt100::Parser::new_with_callbacks(size.0, size.1, KEPT, Asked::default()), over: None }));
        let (to, answers) = (seen.clone(), writer.clone());
        std::thread::spawn(move || {
            let mut buffer = [0u8; 16 * 1024];
            while let Ok(n) = reader.read(&mut buffer) {
                if n == 0 { break; }
                let asked = {
                    let mut seen = lock(&to);
                    seen.parser.process(&buffer[..n]);
                    std::mem::take(&mut seen.parser.callbacks_mut().0)
                };
                if !asked.is_empty() { let _ = lock(&answers).write_all(&asked); }
                if let Some(wake) = &wake { wake(); }
            }
            lock(&to).over = Some(code(&mut *child));
            if let Some(wake) = &wake { wake(); }
        });
        Ok(Term { launch, seen, writer, master: pair.master, killer, size, back: 0 })
    }

    pub fn over(&self) -> Option<u32> {
        lock(&self.seen).over
    }

    pub fn size(&self) -> (u16, u16) {
        self.size
    }

    /// Fits the grid to the room it has.
    pub fn resize(&mut self, rows: u16, cols: u16) {
        let size = (rows.max(2), cols.max(10));
        if size == self.size { return; }
        self.size = size;
        lock(&self.seen).parser.screen_mut().set_size(size.0, size.1);
        let _ = self.master.resize(PtySize { rows: size.0, cols: size.1, pixel_width: 0, pixel_height: 0 });
    }

    /// What was typed goes to the program, and the view back to the newest lines.
    pub fn send(&mut self, bytes: &[u8]) {
        self.back = 0;
        if self.over().is_none() {
            let mut writer = lock(&self.writer);
            let _ = writer.write_all(bytes).and_then(|()| writer.flush());
        }
    }

    /// A pasted text. Its control characters are left out, so a copied text cannot press keys
    /// of its own; a program that asks for it is told where the paste begins and ends.
    pub fn paste(&mut self, text: &str) {
        let marked = lock(&self.seen).parser.screen().bracketed_paste();
        let clean: String = text.replace("\r\n", "\n").chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).take(MAX_PASTE).map(|c| if c == '\n' { '\r' } else { c }).collect();
        self.send(if marked { format!("\x1b[200~{clean}\x1b[201~") } else { clean }.as_bytes());
    }

    /// A key that is no plain character; false when the terminal has no use for it.
    pub fn key(&mut self, ev: &KeyEvent) -> bool {
        let application = lock(&self.seen).parser.screen().application_cursor();
        let Some(bytes) = bytes_of(ev, application) else { return false };
        self.send(&bytes);
        true
    }

    /// Moves the view over the kept lines; in a program that takes the whole screen (an
    /// editor, a pager) it presses the arrow keys instead.
    pub fn scroll(&mut self, lines: i32) {
        let full = lock(&self.seen).parser.screen().alternate_screen();
        if full {
            let key = KeyEvent { key: if lines > 0 { Key::Up } else { Key::Down }, mods: Default::default() };
            for _ in 0..lines.unsigned_abs().min(20) { self.key(&key); }
            return;
        }
        self.back = (self.back as i64 + lines as i64).clamp(0, KEPT as i64) as usize;
        let mut seen = lock(&self.seen);
        let screen = seen.parser.screen_mut();
        screen.set_scrollback(self.back);
        self.back = screen.scrollback();
    }

    /// The lines in view, and the place of the caret (row, column) when it is in view.
    pub fn lines(&self) -> (Vec<Line>, Option<(u16, u16)>) {
        let mut seen = lock(&self.seen);
        let over = seen.over.is_some();
        let screen = seen.parser.screen_mut();
        screen.set_scrollback(self.back);
        let (rows, cols) = screen.size();
        let lines = (0..rows).map(|row| line(screen, row, cols)).collect();
        let caret = (self.back == 0 && !screen.hide_cursor() && !over).then(|| screen.cursor_position());
        (lines, caret)
    }

    /// The text in view, without the empty end.
    pub fn text(&self) -> String {
        let text = self.lines().0.iter().map(|l| l.text.trim_end().to_string()).collect::<Vec<_>>().join("\n");
        text.trim_end().to_string()
    }

    /// Everything kept, from the oldest line on.
    pub fn all(&self) -> String {
        let mut seen = lock(&self.seen);
        let screen = seen.parser.screen_mut();
        let (rows, cols) = screen.size();
        screen.set_scrollback(usize::MAX);
        let mut at = screen.scrollback();
        let mut out = Vec::new();
        while at > 0 {
            screen.set_scrollback(at);
            let take = at.min(rows as usize);
            out.extend((0..take as u16).map(|row| line(screen, row, cols).text.trim_end().to_string()));
            at -= take;
        }
        screen.set_scrollback(0);
        out.extend((0..rows).map(|row| line(screen, row, cols).text.trim_end().to_string()));
        screen.set_scrollback(self.back);
        out.join("\n").trim_end().to_string()
    }

    /// Ends the program, as closing the window of a terminal does.
    pub fn end(&mut self) {
        if self.over().is_none() { let _ = self.killer.kill(); }
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        self.end();
    }
}

fn code(child: &mut (dyn Child + Send + Sync)) -> u32 {
    child.wait().map_or(1, |status| if status.success() { 0 } else { status.exit_code().max(1) })
}

fn ink(c: vt100::Color) -> Ink {
    match c {
        vt100::Color::Default => Ink::Usual,
        vt100::Color::Idx(i) => Ink::Of(i),
        vt100::Color::Rgb(r, g, b) => Ink::Rgb(r, g, b),
    }
}

fn line(screen: &vt100::Screen, row: u16, cols: u16) -> Line {
    let mut out = Line::default();
    for col in 0..cols {
        let Some(cell) = screen.cell(row, col) else { break };
        if cell.is_wide_continuation() { continue; }
        let look = Look { ink: ink(cell.fgcolor()), back: ink(cell.bgcolor()), bold: cell.bold(), dim: cell.dim(), underline: cell.underline(), inverse: cell.inverse() };
        let from = out.text.len();
        out.text.push_str(if cell.has_contents() { cell.contents() } else { " " });
        let to = out.text.len();
        match out.runs.last_mut() {
            Some((range, last)) if *last == look => range.end = to,
            _ => out.runs.push((from..to, look)),
        }
    }
    out.runs.retain(|(_, look)| *look != Look::default());
    out
}

/// The bytes a terminal sends for a key. Plain characters are not here: they arrive as text.
pub fn bytes_of(ev: &KeyEvent, application: bool) -> Option<Vec<u8>> {
    let m = ev.mods;
    // Command on macOS stays with CedarHub; elsewhere it is reported beside Ctrl.
    if m.cmd && !m.ctrl || m.logo { return None; }
    let held = 1 + m.shift as u8 + 2 * m.alt as u8 + 4 * m.ctrl as u8;
    let arrow = |c: char| Some(if held > 1 { format!("\x1b[1;{held}{c}") } else if application { format!("\x1bO{c}") } else { format!("\x1b[{c}") }.into_bytes());
    let tilde = |n: u8| Some(if held > 1 { format!("\x1b[{n};{held}~") } else { format!("\x1b[{n}~") }.into_bytes());
    match &ev.key {
        Key::Text(t) if m.ctrl => control(t.chars().next()?, m.shift),
        Key::Command(c) if m.ctrl => control(*c, m.shift),
        Key::Enter => Some(if m.alt { b"\x1b\r".to_vec() } else { b"\r".to_vec() }),
        Key::Backspace => Some(if m.alt { b"\x1b\x7f".to_vec() } else if m.ctrl { b"\x08".to_vec() } else { b"\x7f".to_vec() }),
        Key::Tab => Some(if m.shift { b"\x1b[Z".to_vec() } else { b"\t".to_vec() }),
        Key::Escape => Some(b"\x1b".to_vec()),
        // Option with an arrow goes by words, as in the terminals of macOS.
        Key::Left if held == 3 => Some(b"\x1bb".to_vec()),
        Key::Right if held == 3 => Some(b"\x1bf".to_vec()),
        Key::Up => arrow('A'),
        Key::Down => arrow('B'),
        Key::Right => arrow('C'),
        Key::Left => arrow('D'),
        Key::Home => arrow('H'),
        Key::End => arrow('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::Function(n @ 1..=4) => {
            let c = (b'P' + n - 1) as char;
            Some(if held > 1 { format!("\x1b[1;{held}{c}") } else { format!("\x1bO{c}") }.into_bytes())
        }
        Key::Function(n @ 5..=12) => tilde([15, 17, 18, 19, 20, 21, 23, 24][*n as usize - 5]),
        _ => None,
    }
}

/// Ctrl with a letter. Ctrl+Shift+C and V are left to the window, as in other terminals.
fn control(c: char, shift: bool) -> Option<Vec<u8>> {
    match c.to_ascii_lowercase() {
        'c' | 'v' if shift => None,
        c @ 'a'..='z' => Some(vec![c as u8 - b'a' + 1]),
        ' ' | '@' | '2' => Some(vec![0]),
        '[' => Some(vec![27]),
        '\\' => Some(vec![28]),
        ']' => Some(vec![29]),
        '^' | '6' => Some(vec![30]),
        '_' | '-' | '/' => Some(vec![31]),
        _ => None,
    }
}

/// How a script file is started: by the program its first line names, else by the plain shell.
pub fn runner(path: &Path, text: &str) -> Vec<String> {
    let file = path.to_string_lossy().into_owned();
    if cfg!(windows) {
        return ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File"].map(String::from).into_iter().chain([file]).collect();
    }
    let first = text.lines().next().and_then(|l| l.strip_prefix("#!")).map(str::trim).filter(|l| !l.is_empty());
    let mut command: Vec<String> = first.map_or_else(|| vec!["/bin/sh".to_string()], |l| l.split_whitespace().map(String::from).collect());
    command.push(file);
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    fn press(key: Key, mods: Mods) -> Option<Vec<u8>> {
        bytes_of(&KeyEvent { key, mods }, false)
    }

    #[test]
    fn keys_become_what_a_terminal_sends() {
        let ctrl = Mods { ctrl: true, ..Default::default() };
        assert_eq!(press(Key::Text("c".into()), ctrl), Some(vec![3]));
        assert_eq!(press(Key::Command('c'), Mods { cmd: true, ctrl: true, ..Default::default() }), Some(vec![3]), "Windows");
        assert_eq!(press(Key::Command('c'), Mods { cmd: true, ..Default::default() }), None, "Cmd stays with the window");
        assert_eq!(press(Key::Text("a".into()), Mods::default()), None, "characters arrive as text");
        assert_eq!(press(Key::Up, Mods::default()), Some(b"\x1b[A".to_vec()));
        assert_eq!(bytes_of(&KeyEvent { key: Key::Up, mods: Mods::default() }, true), Some(b"\x1bOA".to_vec()));
        assert_eq!(press(Key::Right, Mods { shift: true, ..Default::default() }), Some(b"\x1b[1;2C".to_vec()));
        assert_eq!(press(Key::Left, Mods { alt: true, ..Default::default() }), Some(b"\x1bb".to_vec()));
        assert_eq!(press(Key::Function(5), Mods::default()), Some(b"\x1b[15~".to_vec()));
        assert_eq!(press(Key::Backspace, Mods::default()), Some(vec![0x7f]));
    }

    #[test]
    fn a_screen_becomes_lines_with_their_looks() {
        let mut p = vt100::Parser::new_with_callbacks(3, 12, 10, Asked::default());
        p.process("a\x1b[31mred\x1b[0m \x1b[1;48;5;4mB\x1b[0m\r\n\u{4f60}x\x1b[6n\x1b[c".as_bytes());
        let first = line(p.screen(), 0, 12);
        assert_eq!(first.text, "ared B      ");
        assert_eq!(first.runs, [(1..4, Look { ink: Ink::Of(1), ..Default::default() }), (5..6, Look { back: Ink::Of(4), bold: true, ..Default::default() })]);
        assert!(line(p.screen(), 1, 12).text.starts_with("\u{4f60}x"), "a wide character counts once");
        assert_eq!(p.callbacks().0, b"\x1b[2;4R\x1b[?6c");
    }

    #[test]
    fn a_script_names_the_program_that_runs_it() {
        if cfg!(windows) { return; }
        assert_eq!(runner(Path::new("/x/a.sh"), "echo 1"), ["/bin/sh", "/x/a.sh"]);
        assert_eq!(runner(Path::new("/x/a b.sh"), "#!/usr/bin/env python3\n"), ["/usr/bin/env", "python3", "/x/a b.sh"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_runs_answers_and_ends() {
        let dir = std::env::temp_dir();
        let launch = |line: &str| Launch { name: "t".into(), dir: dir.clone(), command: vec!["/bin/sh".into(), "-c".into(), line.into()], env: vec![("LAMP".into(), "lit".into())] };
        let until = |t: &Term, done: &dyn Fn(&Term) -> bool| { for _ in 0..500 { if done(t) { return; } std::thread::sleep(std::time::Duration::from_millis(10)); } panic!("waited too long: {:?}", t.text()); };
        let mut t = Term::start(launch("stty size; echo $LAMP; read a; echo got $a; exit 3"), 10, 40, None).unwrap();
        until(&t, &|t| t.text().contains("lit"));
        assert!(t.text().contains("10 40"), "{:?}", t.text());
        t.paste("one\u{7}\n");
        until(&t, &|t| t.over().is_some());
        assert!(t.text().contains("got one"), "{:?}", t.text());
        assert_eq!(t.over(), Some(3));
        // More lines than the screen has are kept, and can be gone back to.
        let mut t = Term::start(launch("for i in 1 2 3 4 5 6 7 8 9; do echo line $i; done"), 4, 20, None).unwrap();
        until(&t, &|t| t.over().is_some());
        assert!(!t.text().contains("line 1"));
        assert!(t.all().starts_with("line 1\nline 2"), "{:?}", t.all());
        assert!(t.all().ends_with("line 8\nline 9"), "{:?}", t.all());
        t.scroll(100);
        assert!(t.text().starts_with("line 1"), "{:?}", t.text());
        // A closed terminal takes its program along.
        let mut t = Term::start(launch("sleep 60"), 4, 20, None).unwrap();
        t.end();
        until(&t, &|t| t.over().is_some());
        assert!(Term::start(Launch { command: vec!["/no/such/program".into()], dir, ..Default::default() }, 4, 20, None).is_err());
    }
}
