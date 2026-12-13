//! The tools that run something: the terminals, the HTTP client, the user's own scripts and
//! macros. What they do to the state of the window; how each works is in `crate::term`,
//! `crate::http`, `crate::play` and `crate::macros`.

use std::collections::VecDeque;
use std::time::Duration;

use rune::{Latest, TextEdit, Tx};

use crate::app::{Notice, State, Tab};
use crate::bench::Tool;
use crate::http::{self, Ask, Reply};
use crate::macros::{self, Lang, Macro, Step};
use crate::term::{self, Launch, Term};

/// Looks again at a macro that waits this often.
const LOOK: Duration = Duration::from_millis(150);

// ── Terminals ───────────────────────────────────────────────────────────────────────────────

pub struct Terms {
    /// The open terminals with their numbers.
    pub open: Vec<(u64, Term)>,
    pub at: u64,
    next: u64,
    /// Catches what is typed; emptied as soon as it went to the program.
    pub typed: TextEdit,
    pub large: bool,
    /// Lines and columns that fit the place, as it was drawn last.
    pub grid: (u16, u16),
    /// What is left of a turn of the wheel that was shorter than a line.
    pub rest: f32,
    /// The program in place of the user's shell; tests give one.
    pub shell: Vec<String>,
}

impl Default for Terms {
    fn default() -> Terms {
        Terms { open: Vec::new(), at: 0, next: 1, typed: TextEdit::new(""), large: false, grid: (24, 80), rest: 0.0, shell: Vec::new() }
    }
}

impl Terms {
    pub fn now(&self) -> Option<&Term> {
        self.of(self.at)
    }

    pub fn of(&self, id: u64) -> Option<&Term> {
        self.open.iter().find(|(i, _)| *i == id).map(|(_, t)| t)
    }

    pub fn now_mut(&mut self) -> Option<&mut Term> {
        let at = self.at;
        self.open.iter_mut().find(|(i, _)| *i == at).map(|(_, t)| t)
    }
}

impl State {
    /// A new terminal with the user's shell in the project folder.
    pub fn open_shell(&mut self, tx: &mut Tx) {
        let n = self.terms.open.iter().filter(|(_, t)| t.launch.name.starts_with("Shell")).count();
        let launch = Launch { name: if n == 0 { "Shell".to_string() } else { format!("Shell {}", n + 1) }, command: self.terms.shell.clone(), ..Default::default() };
        if self.start_term(launch).is_some() { tx.focus("term-type", false); }
    }

    /// Starts a program in a terminal of its own and shows it. Gives its number.
    pub fn start_term(&mut self, mut launch: Launch) -> Option<u64> {
        if self.terms.open.len() >= term::MAX {
            // A terminal whose program is gone makes room.
            match self.terms.open.iter().position(|(_, t)| t.over().is_some()) {
                Some(i) => drop(self.terms.open.remove(i)),
                None => { self.error(format!("{} terminals are open. Close one first.", term::MAX)); return None; }
            }
        }
        let Some(dir) = self.root.as_ref().map(|r| r.path().to_path_buf()) else { self.error("Choose a project folder first."); return None };
        launch.env.push(("CEDARHUB_PROJECT".to_string(), dir.to_string_lossy().into_owned()));
        launch.dir = dir;
        match Term::start(launch, self.terms.grid.0, self.terms.grid.1, self.waker.clone()) {
            Ok(term) => {
                let id = self.terms.next;
                self.terms.next += 1;
                self.terms.open.push((id, term));
                self.terms.at = id;
                Some(id)
            }
            Err(e) => { self.error(e); None }
        }
    }

    /// Closes a terminal and ends what runs in it.
    pub fn close_term(&mut self, id: u64) {
        let Some(i) = self.terms.open.iter().position(|(n, _)| *n == id) else { return };
        self.terms.open.remove(i);
        if self.terms.at == id { self.terms.at = self.terms.open.get(i.min(self.terms.open.len().saturating_sub(1))).map_or(0, |(n, _)| *n); }
    }

    /// Sends what was typed into the hidden field. A letter that is still being put together
    /// (an accent, a Chinese word) waits until it is whole.
    pub fn term_typed(&mut self) {
        if self.terms.typed.preedit().is_some() || self.terms.typed.text.is_empty() { return; }
        let text = self.terms.typed.text.clone();
        // The focus lives in the field itself: an empty one takes it over.
        let focused = self.terms.typed.focused;
        self.terms.typed = TextEdit::new("");
        self.terms.typed.focused = focused;
        if let Some(term) = self.terms.now_mut() { term.send(text.replace('\n', "\r").as_bytes()); }
    }

    /// The place of the grid has this size: every terminal is fitted to it.
    pub fn term_room(&mut self, width: f32, height: f32, cell: (f32, f32)) {
        let fits = |room: f32, one: f32| (room / one).floor().clamp(2.0, 500.0) as u16;
        self.terms.grid = (fits(height, cell.1), fits(width, cell.0));
        let (rows, cols) = self.terms.grid;
        for (_, term) in &mut self.terms.open { term.resize(rows, cols); }
    }

    pub fn term_wheel(&mut self, dy: f32, line: f32) {
        let all = self.terms.rest + dy;
        let lines = (all / line).trunc();
        self.terms.rest = all - lines * line;
        if lines != 0.0 && let Some(term) = self.terms.now_mut() { term.scroll(lines as i32); }
    }
}

// ── HTTP client ─────────────────────────────────────────────────────────────────────────────

pub struct Web {
    pub method: &'static str,
    pub url: TextEdit,
    pub headers: TextEdit,
    pub body: TextEdit,
    /// The body is in sight in place of the headers; the same for the answer.
    pub show_body: bool,
    pub show_heads: bool,
    pub error: String,
    pub reply: Option<Reply>,
    /// The answer as it is read, made once.
    pub text: Option<String>,
    /// Where the request that was answered went.
    pub went: String,
    pub kept: Vec<Ask>,
    pub armed: Option<usize>,
    pub answer: Latest<Result<Reply, String>>,
}

impl Default for Web {
    fn default() -> Web {
        let empty = || TextEdit::new("");
        Web { method: "GET", url: empty(), headers: TextEdit::new("Accept: application/json\n"), body: empty(), show_body: false, show_heads: false, error: String::new(), reply: None, text: None, went: String::new(), kept: Vec::new(), armed: None, answer: Latest::default() }
    }
}

impl Web {
    pub fn ask(&self) -> Result<Ask, String> {
        Ask::read(self.method, &self.url.text, &self.headers.text, &self.body.text)
    }
}

impl State {
    pub fn web_load(&mut self) {
        if let Some(dir) = self.config_dir() { self.web.kept = http::load(&dir); }
        self.web.armed = None;
    }

    /// Sends the request as it is typed. Only a press does this.
    pub fn web_go(&mut self) {
        if self.web.answer.is_pending() { return; }
        match self.web.ask() {
            Ok(ask) => {
                (self.web.error, self.web.reply, self.web.text) = Default::default();
                self.web.went = ask.url.clone();
                self.web.answer.request((self.web_send, ask), |(send, ask)| send(&ask));
                self.busy_sync();
            }
            Err(e) => self.web.error = e,
        }
    }

    pub fn web_stop(&mut self) {
        self.web.answer.cancel();
        self.busy_sync();
    }

    pub fn web_poll(&mut self) -> bool {
        let Some(answer) = self.web.answer.take() else { return false };
        match answer {
            Ok(reply) => (self.web.text, self.web.reply) = (reply.text(), Some(reply)),
            Err(e) => self.web.error = e,
        }
        self.bench.copied = "";
        true
    }

    /// Keeps the request, without what looks like a secret.
    pub fn web_keep(&mut self) {
        let Some(dir) = self.config_dir() else { return };
        let (ask, left) = match self.web.ask() { Ok(ask) => ask.bare(), Err(e) => { self.web.error = e; return; } };
        self.web.kept = http::load(&dir);
        self.web.kept.retain(|k| (&k.method, &k.url) != (&ask.method, &ask.url));
        self.web.kept.insert(0, ask);
        self.web.kept.truncate(http::MAX_KEPT);
        match http::store(&dir, &self.web.kept) {
            Ok(()) => self.notice = Some(Notice::Info(if left == 0 { "The request is kept".to_string() } else { format!("The request is kept without its secrets ({left}): type them again when you use it") })),
            Err(e) => self.error(e),
        }
    }

    pub fn web_open(&mut self, i: usize) {
        let Some(ask) = self.web.kept.get(i).cloned() else { return };
        self.web.method = http::METHODS.into_iter().find(|m| *m == ask.method).unwrap_or("GET");
        (self.web.url, self.web.headers, self.web.body) = (TextEdit::new(&ask.url), TextEdit::new(ask.header_lines()), TextEdit::new(&ask.body));
        self.web.show_body = !ask.body.is_empty();
        (self.web.error, self.web.reply, self.web.text, self.web.armed) = Default::default();
    }

    /// Takes a kept request off the list, on the second press.
    pub fn web_drop(&mut self, i: usize) {
        if self.web.armed != Some(i) { self.web.armed = Some(i); return; }
        self.web.armed = None;
        let Some(dir) = self.config_dir() else { return };
        if i < self.web.kept.len() { self.web.kept.remove(i); }
        if let Err(e) = http::store(&dir, &self.web.kept) { self.error(e); }
    }
}

// ── Scripts and macros ──────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Script(String),
    Macro(String),
}

/// A macro on its way.
pub struct March {
    pub name: String,
    pub left: VecDeque<Step>,
    /// The terminal whose script has to end before the next step.
    pub waits: Option<u64>,
}

pub struct Shelf {
    pub scripts: Vec<String>,
    pub macros: Vec<Macro>,
    /// The list of macros could not be read: it is not written over.
    pub broken: String,
    pub pick: Option<Pick>,
    /// The text of the picked script, and as it is in its file.
    pub text: TextEdit,
    pub saved: String,
    /// The name of a new script or macro.
    pub name: TextEdit,
    pub find: TextEdit,
    pub armed: bool,
    pub march: Option<March>,
}

impl Default for Shelf {
    fn default() -> Shelf {
        let empty = || TextEdit::new("");
        Shelf { scripts: Vec::new(), macros: Vec::new(), broken: String::new(), pick: None, text: empty(), saved: String::new(), name: empty(), find: empty(), armed: false, march: None }
    }
}

impl Shelf {
    pub fn dirty(&self) -> bool {
        matches!(self.pick, Some(Pick::Script(_))) && self.text.text != self.saved
    }

    pub fn picked(&self) -> Option<&Macro> {
        match &self.pick { Some(Pick::Macro(name)) => self.macros.iter().find(|m| m.name == *name), _ => None }
    }

    /// What can be added to a macro, by the words typed.
    pub fn choices(&self) -> Vec<Step> {
        let words = crate::find::words(&self.find.text);
        if words.is_empty() { return Vec::new(); }
        self.scripts.iter().map(|n| Step::Script(n.clone()))
            .chain(crate::app::ACTS.iter().map(|(a, _, _)| Step::Act(*a))).chain(Tool::all().map(Step::Tool)).chain(Tab::ALL.map(Step::Tab))
            .filter(|s| crate::find::in_title(&words, &format!("{} {}", s.label(), s.words()))).take(8).collect()
    }
}

impl State {
    /// Reads the scripts and macros from their folder: they may be changed outside CedarHub.
    pub fn shelf_load(&mut self) {
        let Some(dir) = self.config_dir() else { return };
        self.shelf.scripts = macros::scripts(&dir);
        match macros::load(&dir) {
            Ok(list) => (self.shelf.macros, self.shelf.broken) = (list, String::new()),
            Err(e) => (self.shelf.macros, self.shelf.broken) = (Vec::new(), e),
        }
    }

    /// Says that the text of the picked script is not saved; true when it is so.
    fn shelf_held(&mut self) -> bool {
        let held = self.shelf.dirty();
        if held { self.error("The script has changes. Save or revert them first."); }
        held
    }

    pub fn shelf_pick(&mut self, pick: Pick) {
        if self.shelf.pick.as_ref() == Some(&pick) || self.shelf_held() { return; }
        let Some(dir) = self.config_dir() else { return };
        (self.shelf.armed, self.shelf.find) = (false, TextEdit::new(""));
        if let Pick::Script(name) = &pick {
            match macros::read_script(&dir, name) {
                Ok(text) => (self.shelf.text, self.shelf.saved) = (TextEdit::new(&text), text),
                Err(e) => return self.error(e),
            }
        }
        self.shelf.pick = Some(pick);
    }

    /// A new script of this language, or a new macro, by the name typed.
    pub fn shelf_new(&mut self, lang: Option<Lang>) {
        if self.shelf_held() { return; }
        let Some(dir) = self.config_dir() else { return };
        let name = match macros::check_name(&self.shelf.name.text) { Ok(name) => name, Err(e) => return self.error(e) };
        let pick = match lang {
            Some(lang) => {
                let name = if Lang::of(&name) == Some(lang) { name } else { format!("{name}.{}", lang.ext()) };
                if self.shelf.scripts.len() >= macros::MAX_SCRIPTS { return self.error(format!("{} scripts are the most.", macros::MAX_SCRIPTS)); }
                if let Err(e) = macros::save_script(&dir, &name, lang.first(), true) { return self.error(e); }
                Pick::Script(name)
            }
            None => {
                self.shelf_load();
                if self.shelf.macros.iter().any(|m| m.name.eq_ignore_ascii_case(&name)) { return self.error(format!("There is a macro {name} already.")); }
                if self.shelf.macros.len() >= macros::MAX_MACROS { return self.error(format!("{} macros are the most.", macros::MAX_MACROS)); }
                self.shelf.macros.push(Macro { name: name.clone(), steps: Vec::new() });
                if !self.shelf_store() { return; }
                Pick::Macro(name)
            }
        };
        self.shelf.name = TextEdit::new("");
        self.shelf_load();
        self.shelf_pick(pick);
    }

    /// Writes the macros; false when that failed.
    fn shelf_store(&mut self) -> bool {
        let Some(dir) = self.config_dir() else { return false };
        let done = if self.shelf.broken.is_empty() { macros::store(&dir, &self.shelf.macros) } else { Err(format!("Nothing was written: {}", self.shelf.broken)) };
        match done { Ok(()) => true, Err(e) => { self.error(e); false } }
    }

    pub fn shelf_save(&mut self) {
        let (Some(dir), Some(Pick::Script(name))) = (self.config_dir(), self.shelf.pick.clone()) else { return };
        match macros::save_script(&dir, &name, &self.shelf.text.text, false) {
            Ok(()) => { self.shelf.saved = self.shelf.text.text.clone(); self.notice = Some(Notice::Info(format!("Saved {name}"))); }
            Err(e) => self.error(e),
        }
    }

    pub fn shelf_revert(&mut self) {
        self.shelf.text = TextEdit::new(&self.shelf.saved);
    }

    /// Deletes the picked script or macro, on the second press.
    pub fn shelf_delete(&mut self) {
        if !self.shelf.armed { self.shelf.armed = true; return; }
        self.shelf.armed = false;
        let Some(dir) = self.config_dir() else { return };
        match self.shelf.pick.clone() {
            Some(Pick::Script(name)) => if let Err(e) = macros::delete_script(&dir, &name) { return self.error(e); },
            Some(Pick::Macro(name)) => {
                self.shelf.macros.retain(|m| m.name != name);
                self.shelf_store();
            }
            None => return,
        }
        self.shelf.pick = None;
        self.shelf_load();
    }

    /// Changes the steps of the picked macro and writes them.
    pub fn shelf_steps(&mut self, change: impl FnOnce(&mut Vec<Step>)) {
        let Some(Pick::Macro(name)) = &self.shelf.pick else { return };
        let Some(m) = self.shelf.macros.iter_mut().find(|m| m.name == *name) else { return };
        change(&mut m.steps);
        m.steps.truncate(macros::MAX_STEPS);
        self.shelf_store();
    }

    pub fn shelf_add(&mut self, step: Step) {
        self.shelf_steps(|steps| steps.push(step));
        self.shelf.find = TextEdit::new("");
    }

    /// Runs a script of the user's: JavaScript in the playground, a shell script in a terminal.
    pub fn run_script(&mut self, name: &str) {
        let _ = self.start_script(name);
    }

    /// The same; gives the terminal it runs in, and an error when it did not start.
    fn start_script(&mut self, name: &str) -> Result<Option<u64>, ()> {
        let Some(dir) = self.config_dir() else { return Err(()) };
        let text = match macros::read_script(&dir, name) { Ok(text) => text, Err(e) => { self.error(e); return Err(()); } };
        match Lang::of(name) {
            Some(Lang::Shell) => {
                let path = dir.join(macros::SCRIPTS).join(name);
                let dirs = std::env::join_paths(crate::paths::program_dirs(&[])).unwrap_or_default().to_string_lossy().into_owned();
                let launch = Launch { name: name.to_string(), command: term::runner(&path, &text), env: vec![("PATH".to_string(), dirs)], ..Default::default() };
                self.open_tool(Tool::Terminal);
                self.start_term(launch).map(Some).ok_or(())
            }
            _ => {
                self.play_open(name, &text);
                self.play_run();
                self.open_tool(Tool::Play);
                match self.play.run.as_ref().and_then(|r| r.error()) { Some(e) => { self.error(format!("{name}: {}", e.lines().next().unwrap_or_default())); Err(()) } None => Ok(None) }
            }
        }
    }

    /// Puts a script of the user's into the playground; what was there comes back with Undo.
    pub fn play_open(&mut self, name: &str, text: &str) {
        if self.play.source.text != text { crate::bench::refill(&mut self.play.source, text); }
        self.play.name = Some(name.to_string());
    }

    /// Keeps the text of the playground as a script of the user's.
    pub fn play_keep(&mut self) {
        let (Some(dir), Some(name)) = (self.config_dir(), self.play.name.clone()) else { return };
        match macros::save_script(&dir, &name, &self.play.source.text, false) {
            Ok(()) => {
                if self.shelf.pick == Some(Pick::Script(name.clone())) && !self.shelf.dirty() { self.shelf.pick = None; }
                self.notice = Some(Notice::Info(format!("Saved {name}")));
            }
            Err(e) => self.error(e),
        }
    }

    /// The same under a name typed beside the script.
    pub fn play_keep_as(&mut self) {
        let Some(dir) = self.config_dir() else { return };
        let name = match macros::check_name(&self.shelf.name.text) { Ok(n) => if Lang::of(&n) == Some(Lang::Js) { n } else { format!("{n}.js") }, Err(e) => return self.error(e) };
        match macros::save_script(&dir, &name, &self.play.source.text, true) {
            Ok(()) => {
                (self.play.name, self.shelf.name) = (Some(name.clone()), TextEdit::new(""));
                self.shelf_load();
                self.notice = Some(Notice::Info(format!("Saved {name}")));
            }
            Err(e) => self.error(e),
        }
    }

    pub fn run_macro(&mut self, name: &str) {
        if let Some(march) = &self.shelf.march { return self.error(format!("{} is still running.", march.name)); }
        let Some(m) = self.shelf.macros.iter().find(|m| m.name == name) else { return };
        if m.steps.is_empty() { return self.error(format!("{name} has no steps yet.")); }
        self.shelf.march = Some(March { name: m.name.clone(), left: m.steps.iter().cloned().collect(), waits: None });
        if let Some(wake) = &self.waker { wake(); }
    }

    pub fn stop_macro(&mut self) {
        if let Some(march) = self.shelf.march.take() { self.notice = Some(Notice::Info(format!("{} was stopped", march.name))); }
    }

    /// Takes the next step of a running macro when the one before is done: its dialog closed,
    /// its script ended. Returns whether something changed, and when to look again.
    pub fn macro_tick(&mut self, tx: &mut Tx) -> (bool, Option<Duration>) {
        let Some(march) = &mut self.shelf.march else { return (false, None) };
        let name = march.name.clone();
        if let Some(id) = march.waits {
            match self.terms.open.iter().find(|(n, _)| *n == id).map(|(_, t)| t.over()) {
                Some(None) => return (false, Some(LOOK)),
                Some(Some(0)) => march.waits = None,
                end => {
                    self.shelf.march = None;
                    self.error(match end { Some(Some(code)) => format!("{name} stopped: its script ended with {code}"), _ => format!("{name} stopped: the terminal of its script was closed") });
                    return (true, None);
                }
            }
        }
        if self.prompt.is_some() || self.settings_open { return (false, Some(LOOK)); }
        let Some(step) = march.left.pop_front() else {
            self.shelf.march = None;
            self.notice = Some(Notice::Info(format!("{name} is done")));
            return (true, None);
        };
        match step {
            Step::Act(act) => self.act(act, tx),
            Step::Tab(tab) => self.set_tab(tab),
            Step::Tool(tool) => { self.open_tool(tool); tx.scroll_into_view(format!("tool:{}", tool.id())); }
            Step::Script(script) => match self.start_script(&script) {
                Ok(Some(id)) => if let Some(march) = &mut self.shelf.march { march.waits = Some(id); },
                Ok(None) => {
                    let (files, tasks) = self.play.run.as_ref().map_or((false, false), |r| { let w = r.wishes.borrow(); (!w.files.is_empty(), !w.tasks.is_empty()) });
                    if tasks { self.play_propose(); }
                    if files { self.play_write(); }
                }
                Err(()) => self.shelf.march = None,
            },
        }
        (true, Some(LOOK))
    }
}
