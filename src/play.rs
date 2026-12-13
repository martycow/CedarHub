//! The Script Playground: JavaScript in the sandbox of the Rune framework. A script reads the
//! project through the module `cedar`, may draw an interface of its own with `@rune/ui`, and
//! changes nothing itself: the files and tasks it asks for are collected, and the user decides.
//! No UI.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use rune::TextEdit;
use rune_psychoscript::{Data, DirectArgs, HostCtx, LogLevel, Palette, Script, ScriptOptions, Sources, Val};

use crate::app::{Notice, State};
use crate::exports::Body;
use crate::store::{Block, Task};
use crate::workspace::{Root, slashed};

/// One entry into a script may take this long, and it may hold this much.
const TIME: Duration = Duration::from_millis(250);
const MEMORY: usize = 64 * 1024 * 1024;
const MAX_LINES: usize = 500;
const MAX_FILES: usize = 200;
const MAX_WRITTEN: usize = 8 * 1024 * 1024;
const MAX_TASKS: usize = 50;

/// What starts: it loads the text of the user as a module and says whether that draws.
const ENTRY: &str = r#"const made = require("./script.js");
const own = typeof made === "function" ? { render: made } : (made || {});
module.exports = { cedarDraws: () => typeof own.render === "function", render: (view) => own.render(view) };
"#;

/// What a script asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wishes {
    pub files: Vec<(PathBuf, String)>,
    /// Titles and notes of new tasks.
    pub tasks: Vec<(String, String)>,
}

/// What a script reads of the project: as it was when the script was started.
#[derive(Clone, Default)]
pub struct Given {
    pub root: Option<Root>,
    pub tasks: Vec<Data>,
    pub blocks: Vec<Data>,
    /// The folder of the game: nothing is written there.
    pub locked: Vec<PathBuf>,
}

pub struct Run {
    pub script: Script,
    pub wishes: Rc<RefCell<Wishes>>,
    pub console: Rc<RefCell<Vec<(LogLevel, String)>>>,
    /// The text that runs.
    pub source: String,
    /// It draws something.
    pub draws: bool,
}

pub struct Play {
    pub source: TextEdit,
    /// The script of the user it came from, by its file name.
    pub name: Option<String>,
    /// Starts anew as the text is typed.
    pub live: bool,
    pub run: Option<Run>,
}

impl Default for Play {
    fn default() -> Play {
        Play { source: TextEdit::new(SAMPLES[0].1), name: None, live: true, run: None }
    }
}

/// Scripts to begin with.
pub const SAMPLES: [(&str, &str); 5] = [
    ("A window of its own", "const ui = require(\"@rune/ui\");\n\nlet oil = 3;\n\nfunction button(key, words, onPress) {\n  return ui.row({ key, px: 12, py: 6, radius: 4, fill: \"control-off\", hover: \"hover\", onPress }, [words]);\n}\n\nmodule.exports = {\n  render(view) {\n    return ui.col({ pad: 16, gap: 12 }, [\n      ui.text(`Oil in the lamp: ${oil}`, { size: 18 }),\n      ui.row({ gap: 8 }, [\n        button(\"burn\", \"Burn\", () => { oil = Math.max(0, oil - 1); }),\n        button(\"fill\", \"Fill\", () => { oil = 3; }),\n      ]),\n      ui.box({ w: 180, h: 12, radius: 4, fill: \"control-track\" }, [\n        ui.box({ w: 60 * oil, h: 12, radius: 4, fill: \"indicator\" }),\n      ]),\n    ]);\n  },\n};\n"),
    ("Read the project", "const cedar = require(\"cedar\");\n\nconst open = cedar.tasks().filter((t) => t.status !== \"done\");\nconsole.log(`${open.length} open tasks`);\nfor (const t of open) console.log(`#${t.number} ${t.title} (${t.status})`);\n\nconst kinds = {};\nfor (const path of cedar.files()) {\n  const end = path.includes(\".\") ? path.split(\".\").pop().toLowerCase() : \"no ending\";\n  kinds[end] = (kinds[end] || 0) + 1;\n}\nconsole.log(kinds);\n"),
    ("Write a file", "const cedar = require(\"cedar\");\n\n// Nothing is written by the script itself: you see the list of files and press Write.\nconst rows = cedar.blocks().map((b) => `| ${b.title} | ${b.category} | ${b.status} |`);\ncedar.write(\"Docs/blocks.md\", [\"# Blocks\", \"\", \"| Block | Category | Status |\", \"|---|---|---|\", ...rows, \"\"].join(\"\\n\"));\n"),
    ("Loot table", "// How often each thing drops in 10,000 tries.\nconst loot = { coin: 60, oil: 25, key: 12, crown: 3 };\nconst all = Object.values(loot).reduce((a, b) => a + b, 0);\n\nfunction drop() {\n  let at = Math.random() * all;\n  for (const [name, weight] of Object.entries(loot)) {\n    at -= weight;\n    if (at < 0) return name;\n  }\n}\n\nconst count = {};\nfor (let i = 0; i < 10000; i++) {\n  const name = drop();\n  count[name] = (count[name] || 0) + 1;\n}\nfor (const name in count) console.log(`${name}: ${(count[name] / 100).toFixed(1)}%`);\n"),
    ("Tasks from a list", "const cedar = require(\"cedar\");\n\n// Every task waits in the Inbox until you apply it.\nfor (const room of [\"Gate\", \"Yard\", \"Watch tower\"]) {\n  cedar.task(`Light the ${room.toLowerCase()}`, \"Lamps, shadows and one thing that glows.\");\n}\n"),
];

fn word(ctx: &mut HostCtx<'_>, args: &DirectArgs<'_>, i: usize, what: &str) -> Result<String, Val> {
    match ctx.as_str(args.get(i)) {
        Some(text) => Ok(text),
        None => Err(ctx.type_error(&format!("{what} must be a text"))),
    }
}

/// A path as a script writes it, when it stays in what CedarHub shows of the project.
fn inside(text: &str) -> Result<PathBuf, String> {
    let rel = PathBuf::from(text.replace('\\', "/"));
    if text.trim().is_empty() || rel.is_absolute() { return Err("the path must start at the project folder".to_string()); }
    for part in rel.iter() {
        let part = part.to_string_lossy();
        Root::check_name(&part).map_err(|e| e.to_string())?;
        if part.starts_with('.') { return Err(format!("{text} is hidden and is not given to scripts")); }
    }
    Ok(rel)
}

impl Run {
    /// Starts `source`. One that fails still has its console and its error.
    pub fn start(name: &str, source: &str, given: Given, palette: Palette, text: rune::TextStyle, wake: Option<rune::Waker>) -> Run {
        let wishes: Rc<RefCell<Wishes>> = Rc::default();
        let console: Rc<RefCell<Vec<(LogLevel, String)>>> = Rc::default();
        let (to, lines) = (wishes.clone(), console.clone());
        let given = Rc::new(given);
        let options = ScriptOptions::new().palette(palette).text(text, [400.0, 500.0, 600.0, 700.0]).time_limit(TIME).memory_limit(MEMORY)
            .on_log(move |level, line| {
                let mut lines = lines.borrow_mut();
                if lines.len() < MAX_LINES { lines.push((level, line.to_string())); }
            })
            .setup(move |host| {
                let module = {
                    let ctx = host.ctx();
                    let module = ctx.new_object(6);
                    let g = given.clone();
                    let f = ctx.new_local_fn("files", move |ctx, _| {
                        let paths = g.root.as_ref().map(|r| crate::find::scan(r).paths).unwrap_or_default();
                        Ok(Data::List(paths.iter().map(|p| Data::String(slashed(p))).collect()).to_val(ctx))
                    });
                    ctx.obj_set_str(module, "files", f);
                    let g = given.clone();
                    let f = ctx.new_local_fn("read", move |ctx, args| {
                        let path = word(ctx, &args, 0, "The path")?;
                        let read = inside(&path).and_then(|rel| g.root.as_ref().ok_or_else(|| "no project is open".to_string())?.read_text(&rel).map_err(|e| e.to_string()));
                        match read { Ok(text) => Ok(ctx.new_str(&text)), Err(e) => Err(ctx.error(&e)) }
                    });
                    ctx.obj_set_str(module, "read", f);
                    for (name, list) in [("tasks", given.tasks.clone()), ("blocks", given.blocks.clone())] {
                        let list = Data::List(list);
                        let f = ctx.new_local_fn(name, move |ctx, _| Ok(list.to_val(ctx)));
                        ctx.obj_set_str(module, name, f);
                    }
                    let (g, w) = (given.clone(), to.clone());
                    let f = ctx.new_local_fn("write", move |ctx, args| {
                        let (path, text) = (word(ctx, &args, 0, "The path")?, word(ctx, &args, 1, "What is written")?);
                        match w.borrow_mut().write(&path, text, &g.locked) { Ok(()) => Ok(Val::UNDEFINED), Err(e) => Err(ctx.error(&e)) }
                    });
                    ctx.obj_set_str(module, "write", f);
                    let w = to.clone();
                    let f = ctx.new_local_fn("task", move |ctx, args| {
                        let title = word(ctx, &args, 0, "The title")?;
                        let notes = ctx.as_str(args.get(1)).unwrap_or_default();
                        match w.borrow_mut().task(&title, notes) { Ok(()) => Ok(Val::UNDEFINED), Err(e) => Err(ctx.error(&e)) }
                    });
                    ctx.obj_set_str(module, "task", f);
                    module
                };
                host.register_module("cedar", module);
                Ok(())
            });
        let script = Script::with_options(name, Sources::new().with(rune_psychoscript::ENTRY, ENTRY).with("script.js", source), options);
        if let Some(wake) = wake { script.set_waker(wake); }
        let draws = script.error().is_none() && matches!(script.query("cedarDraws", []), Ok(Data::Bool(true)));
        Run { script, wishes, console, source: source.to_string(), draws }
    }

    /// Why it stopped, when it did.
    pub fn error(&self) -> Option<String> {
        self.script.error().map(|e| e.message)
    }
}

impl Wishes {
    fn write(&mut self, path: &str, text: String, locked: &[PathBuf]) -> Result<(), String> {
        let rel = inside(path)?;
        if locked.iter().any(|dir| rel.starts_with(dir)) { return Err(format!("{path} is in the folder of the game, which is read-only here")); }
        self.files.retain(|(there, _)| *there != rel);
        if self.files.len() >= MAX_FILES { return Err(format!("a script writes {MAX_FILES} files at most")); }
        if self.files.iter().map(|(_, t)| t.len()).sum::<usize>() + text.len() > MAX_WRITTEN { return Err("a script writes 8 MB at most".to_string()); }
        self.files.push((rel, text));
        Ok(())
    }

    fn task(&mut self, title: &str, notes: String) -> Result<(), String> {
        let title = title.trim();
        if title.is_empty() { return Err("a task needs a title".to_string()); }
        if self.tasks.len() >= MAX_TASKS { return Err(format!("a script proposes {MAX_TASKS} tasks at most")); }
        self.tasks.push((title.to_string(), notes));
        Ok(())
    }
}

fn map(fields: Vec<(&str, Data)>) -> Data {
    Data::Map(fields.into_iter().map(|(n, v)| (n.to_string(), v)).collect())
}

pub fn task_data(t: &Task) -> Data {
    map(vec![
        ("number", Data::Integer(t.number)), ("title", t.title.as_str().into()), ("status", t.status.as_str().into()), ("priority", Data::Integer(t.priority)),
        ("due", t.due_date.as_deref().map_or(Data::Nil, Data::from)), ("notes", t.notes_md.as_str().into()), ("tags", Data::List(t.tags.iter().map(|g| g.as_str().into()).collect())), ("milestone", Data::Bool(t.milestone)),
    ])
}

pub fn block_data(b: &Block) -> Data {
    map(vec![("title", b.title.as_str().into()), ("category", b.category.as_str().into()), ("status", b.status.as_str().into()), ("text", b.body_md.as_str().into()), ("version", Data::Integer(b.version))])
}

impl State {
    /// Runs the text of the playground from its beginning.
    pub fn play_run(&mut self) {
        let given = Given {
            root: self.root.clone(), tasks: self.tasks.iter().map(task_data).collect(), blocks: self.blocks.iter().map(block_data).collect(), locked: self.game_dirs.clone(),
        };
        let (palette, text) = crate::ui::script_look(&self.settings.skin, &self.palette_live());
        let name = self.play.name.clone().unwrap_or_else(|| "playground".to_string());
        self.play.run = Some(Run::start(&name, &self.play.source.text, given, palette, text, self.waker.clone()));
    }

    /// The text was typed in: it runs anew when the playground is told to keep up.
    pub fn play_typed(&mut self) {
        if self.play.live && self.play.run.as_ref().is_none_or(|r| r.source != self.play.source.text) { self.play_run(); }
    }

    pub fn play_stop(&mut self) {
        (self.play.run, self.play.live) = (None, false);
    }

    /// The files the script asked for, through the usual list before anything is written.
    pub fn play_write(&mut self) {
        let Some(run) = &self.play.run else { return };
        let files: Vec<(PathBuf, Body)> = run.wishes.borrow().files.iter().map(|(rel, text)| (rel.clone(), Body::Text(text.clone()))).collect();
        if let Some(e) = files.iter().find_map(|(rel, _)| self.writable(rel).err().map(|e| format!("{}: {e}", slashed(rel)))) { return self.error(e); }
        if let Some((rel, _)) = files.iter().find(|(rel, _)| self.doc.as_ref().is_some_and(|d| d.rel == **rel && d.dirty())) {
            return self.error(format!("{} is open in Project Files with unsaved changes. Save or discard them first.", slashed(rel)));
        }
        self.ask_export("Files a script of yours made.".to_string(), false, files);
    }

    /// The tasks the script asked for go to the Inbox.
    pub fn play_propose(&mut self) {
        let Some(run) = &self.play.run else { return };
        let wishes = run.wishes.clone();
        let source = format!("Script{}", self.play.name.as_ref().map(|n| format!(" {n}")).unwrap_or_default());
        let mut sent = 0;
        // What the Inbox has no more room for stays with the script.
        loop {
            let next = wishes.borrow().tasks.first().cloned();
            let Some((title, notes)) = next else { break };
            if self.db(|store| store.add_proposal(&source, crate::store::Action::NewTask, None, &title, &notes, "")).is_none() { break; }
            wishes.borrow_mut().tasks.remove(0);
            sent += 1;
        }
        self.reload_records();
        if wishes.borrow().tasks.is_empty() { self.notice = Some(Notice::Info(format!("{sent} task proposals wait in the Inbox"))); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str, given: Given) -> Run {
        Run::start("test", source, given, rune_psychoscript::default_palette(), rune::TextStyle::new(13.0, 400.0), None)
    }

    fn said(r: &Run) -> Vec<String> {
        r.console.borrow().iter().map(|(_, l)| l.clone()).collect()
    }

    #[test]
    fn a_script_reads_the_project_and_only_asks_to_write() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Docs")).unwrap();
        std::fs::write(dir.path().join("Docs/a.md"), "lamp").unwrap();
        std::fs::write(dir.path().join(".env"), "SECRET").unwrap();
        let given = Given { root: Some(Root::open(dir.path()).unwrap()), tasks: vec![map(vec![("title", "Light it".into()), ("number", Data::Integer(3))])], locked: vec!["Game".into()], ..Default::default() };
        let r = run("const c = require('cedar'); console.log(c.files().join(), c.read('Docs/a.md'), c.tasks()[0].title, c.tasks()[0].number);\nfor (const p of ['../x', '/etc/passwd', '.env', 'Game/a.cs']) { try { c.read(p); console.log('read ' + p); } catch (e) { console.log('no'); } try { c.write(p, 'x'); console.log('wrote ' + p); } catch (e) { console.log('no'); } }\nc.write('Docs/b.md', 'one'); c.write('Docs/b.md', 'two'); c.task('Do it', 'soon');", given);
        assert_eq!(r.error(), None);
        assert_eq!(said(&r)[0], "Docs/a.md lamp Light it 3");
        assert!(said(&r)[1..].iter().all(|l| l == "no"), "{:?}", said(&r));
        assert_eq!(*r.wishes.borrow(), Wishes { files: vec![("Docs/b.md".into(), "two".into())], tasks: vec![("Do it".into(), "soon".into())] });
        assert!(!dir.path().join("Docs/b.md").exists(), "a script writes nothing itself");
    }

    #[test]
    fn a_script_that_never_ends_is_stopped() {
        let from = std::time::Instant::now();
        let r = run("while (true) {}", Given::default());
        assert!(r.error().is_some());
        assert!(from.elapsed() < Duration::from_secs(5));
        assert!(run("let a = ;", Given::default()).error().is_some());
        assert!(run("require('fs')", Given::default()).error().is_some(), "there is no way to the disk");
    }

    #[test]
    fn the_samples_run() {
        for (name, source) in SAMPLES {
            let r = run(source, Given::default());
            assert_eq!(r.error(), None, "{name}");
            if r.draws { let _ = r.script.render_uncached::<()>("render", true); assert_eq!(r.error(), None, "{name}"); }
            assert_eq!(r.draws, name == SAMPLES[0].0, "{name}");
        }
    }
}
