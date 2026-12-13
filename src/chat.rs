//! The AI chat as the window sees it: the message being typed, what of the project goes along
//! with it ([`crate::context`]), the `@` picker, and the turns.

use std::path::PathBuf;

use rune::{TextEdit, Tx};

use crate::ai::{self, Ask, Mode};
use crate::app::{ChatTurn, Draft, State, Tab};
use crate::context::{At, Index, Source, Thing, material};
use crate::find::Ref;
use crate::store::{Kind, block_status, PRIORITIES, TASK_STATUSES};
use crate::{cards, find, workspace};

/// Files that are not searched, and go along when they are asked for with `@`.
const ASKABLE: [&str; 15] = ["cs", "json", "yaml", "yml", "toml", "xml", "csv", "js", "ts", "py", "sh", "lua", "shader", "hlsl", "uss"];
/// How many earlier messages of the designer are looked through for names.
const BEFORE: usize = 2;
/// The lines of the `@` picker.
const PICKS: usize = 6;

/// What the chat knows of the project while a message is typed.
#[derive(Default)]
pub struct Context {
    /// Made when a message is begun, and again after the project changed.
    index: Option<Index>,
    /// What goes along with the message as typed now.
    pub found: Vec<Source>,
    /// What the user switched off; kept until the chat is cleared.
    pub off: Vec<At>,
    /// The text `found` was made for.
    seen: String,
    /// The marked line of the `@` picker, and the `@` whose picker was closed with Esc.
    pub pick: usize,
    shut: Option<usize>,
    /// The turn whose sources are shown in full; [`TYPED`] is the message being typed.
    pub open: Option<usize>,
    /// What went along with the request in work.
    pending: Vec<Source>,
}

/// Stands for the message being typed in [`Context::open`].
pub const TYPED: usize = usize::MAX;

impl State {
    /// The project changed: what the chat knows of it is read again when it is needed.
    pub(crate) fn chat_stale(&mut self) {
        self.chat_context.index = None;
    }

    /// Another project is open: nothing of the last one goes along any more.
    pub(crate) fn chat_forget_project(&mut self) {
        self.chat_context = Context::default();
        for turn in &mut self.chat {
            turn.sources.clear();
        }
    }

    /// Everything of the project the chat can be told, as it was saved last.
    fn chat_index(&mut self) -> Index {
        self.refresh_links();
        let exported: Vec<PathBuf> = self.documents.iter().filter_map(|d| d.exported.as_ref()).map(|(path, _)| PathBuf::from(path)).collect();
        let links = |at: &Ref| -> Vec<Ref> {
            let mut out: Vec<Ref> = self.wiki.iter().filter(|(from, _)| from == at).map(|(_, to)| to.clone()).collect();
            if let Ref::Record(_, id) | Ref::Document(id) = at {
                out.extend(self.store.as_ref().and_then(|store| store.linked(id).ok()).unwrap_or_default().into_iter().map(|l| match l.kind {
                    Kind::File => Ref::File(PathBuf::from(l.title)),
                    Kind::Document => Ref::Document(l.id),
                    kind => Ref::Record(kind, l.id),
                }));
            }
            // What names it comes after what it names.
            out.extend(self.wiki.iter().filter(|(_, to)| to == at).map(|(from, _)| from.clone()));
            let mut seen = std::collections::HashSet::new();
            out.retain(|to| seen.insert(to.clone()));
            out
        };
        let names = |title: &str, body: &str| std::iter::once(title.trim().to_string()).chain(cards::aliases(body)).filter(|n| !n.is_empty()).collect::<Vec<_>>();
        let mut things: Vec<Thing> = Vec::new();
        for b in &self.blocks {
            let at = Ref::Record(Kind::Block, b.id.clone());
            let head = if b.category.trim().is_empty() { format!("Status: {}", block_status(&b.status)) } else { format!("Category: {}. Status: {}", b.category.trim(), block_status(&b.status)) };
            things.push(Thing { links: links(&at), at, title: b.title.clone(), kind: "design block", names: names(&b.title, &b.body_md), text: format!("{head}\n\n{}", b.body_md.trim()), weight: 1.0, number: None });
        }
        for d in &self.documents {
            let at = Ref::Document(d.id.clone());
            let list = self.store.as_ref().and_then(|store| store.sections(&d.id).ok()).unwrap_or_default();
            let text = list.iter().map(|s| format!("## {}\n\n{}\n", s.title, s.body_md.trim())).collect::<Vec<_>>().join("\n");
            // A document says what its blocks say: they are searched, and it is not.
            things.push(Thing { links: Vec::new(), at, title: d.title.clone(), kind: "design document", names: vec![d.title.clone()], text, weight: 0.0, number: None });
        }
        let task_line = |t: &crate::store::Task| {
            let name = |list: &[(&'static str, &'static str)]| list.iter().find(|(id, _)| *id == t.status).map_or("", |(_, name)| *name);
            let mut line = name(&TASK_STATUSES).to_string();
            if let Some((_, name)) = PRIORITIES.iter().find(|(n, _)| *n == t.priority && *n > 0) {
                line.push_str(&format!(", {} priority", name.to_lowercase()));
            }
            if let Some(due) = &t.due_date {
                line.push_str(&format!(", due {due}"));
            }
            if !t.blocked.trim().is_empty() {
                line.push_str(&format!(", blocked by: {}", t.blocked.trim()));
            }
            line
        };
        for t in &self.tasks {
            let at = Ref::Record(Kind::Task, t.id.clone());
            let text = format!("Task #{}. {}\n\n{}", t.number, task_line(t), t.notes_md.trim());
            things.push(Thing { links: links(&at), at, title: t.title.clone(), kind: "task", names: vec![t.title.clone()], text, weight: if t.status == "done" { 0.5 } else { 0.9 }, number: Some(t.number) });
        }
        for (rel, text) in self.project.texts.iter().filter(|(_, text)| !text.trim().is_empty()) {
            let at = Ref::File(rel.clone());
            let mut called = names(&find::file_title(rel), text);
            called.push(workspace::slashed(rel));
            // Texts that came with the packages of the game say little about it.
            let weight = if exported.contains(rel) { 0.0 } else if self.locked(rel) { 0.3 } else { 1.0 };
            things.push(Thing { links: links(&at), at, title: find::file_title(rel), kind: "file", names: called, text: text.clone(), weight, number: None });
        }
        for rel in self.project.paths.iter().filter(|p| p.extension().and_then(|x| x.to_str()).is_some_and(|x| ASKABLE.contains(&x.to_lowercase().as_str()))) {
            let title = find::file_title(rel);
            things.push(Thing { at: Ref::File(rel.clone()), names: vec![title.clone(), workspace::slashed(rel)], title, kind: "file", text: String::new(), links: Vec::new(), weight: 0.0, number: None });
        }

        let mut list = String::new();
        if let Some(today) = self.store.as_ref().and_then(|store| store.today().ok()) {
            list.push_str(&format!("Today: {today}\n"));
        }
        let mut categories: Vec<(String, Vec<&str>)> = Vec::new();
        for b in &self.blocks {
            let category = if b.category.trim().is_empty() { "No category" } else { b.category.trim() };
            match categories.iter_mut().find(|(name, _)| name.eq_ignore_ascii_case(category)) {
                Some((_, titles)) => titles.push(&b.title),
                None => categories.push((category.to_string(), vec![&b.title])),
            }
        }
        categories.sort_by_key(|(name, _)| self.category_rank(if name == "No category" { "" } else { name }));
        for (name, titles) in categories {
            list.push_str(&format!("Design blocks, {name}: {}\n", titles.join(", ")));
        }
        if !self.documents.is_empty() {
            list.push_str(&format!("Design documents: {}\n", self.documents.iter().map(|d| d.title.as_str()).collect::<Vec<_>>().join(", ")));
        }
        let open: Vec<String> = self.tasks.iter().filter(|t| t.status != "done").map(|t| format!("- #{} {} ({})", t.number, t.title, task_line(t))).collect();
        if !open.is_empty() {
            list.push_str(&format!("Open tasks:\n{}\n", open.join("\n")));
        }
        let files: Vec<String> = self.project.texts.iter().filter(|(rel, _)| !self.locked(rel)).map(|(rel, _)| workspace::slashed(rel)).collect();
        if !files.is_empty() {
            list.push_str(&format!("Text files: {}\n", files.join(", ")));
        }
        let game = self.root.as_ref().map(|root| crate::game::load(root).text()).unwrap_or_default();
        Index::new(things, game, list)
    }

    /// Looks up what goes along with `message`, asked after the first `turns` turns.
    fn chat_lookup(&mut self, message: &str, turns: usize) -> Vec<Source> {
        if !self.settings.chat_context || self.root.is_none() || message.trim().is_empty() {
            return Vec::new();
        }
        if self.chat_context.index.is_none() {
            self.chat_context.index = Some(self.chat_index());
        }
        let root = self.root.clone();
        let Some(index) = &mut self.chat_context.index else { return Vec::new() };
        // A file that is not searched is read when it is asked for.
        for rel in index.unread(message) {
            let text = root.as_ref().filter(|root| root.size(&rel).is_some_and(|n| n <= find::TEXT_FILE_BYTES)).and_then(|root| root.read_text(&rel).ok());
            index.read(&rel, text.unwrap_or_else(|| "(CedarHub cannot read this file as text, or it is too large.)".to_string()));
        }
        let before: Vec<&str> = self.chat[..turns.min(self.chat.len())].iter().rev().filter(|t| t.user).take(BEFORE).map(|t| t.text.as_str()).collect();
        index.sources(message, &before, &self.chat_context.off)
    }

    /// The message changed, or what may go with it did: looks again at what goes along.
    pub fn chat_look(&mut self) {
        let message = self.chat_edit.text.clone();
        if message != self.chat_context.seen {
            self.chat_context.pick = 0;
            if self.chat_context.shut.is_some_and(|at| !message[at.min(message.len())..].starts_with('@')) {
                self.chat_context.shut = None;
            }
        }
        if message.trim().is_empty() {
            // The next message reads the project anew.
            self.chat_context.index = None;
        }
        self.chat_context.found = self.chat_lookup(&message, self.chat.len());
        self.chat_context.seen = message;
    }

    /// Whether the chat looks in the project by itself; the choice is kept.
    pub fn toggle_chat_context(&mut self) {
        self.settings.chat_context = !self.settings.chat_context;
        self.persist_settings();
        self.chat_look();
    }

    /// Switches a source off, for this and the next messages, or on again.
    pub fn chat_toggle_source(&mut self, at: &At) {
        match self.chat_context.off.iter().position(|off| off == at) {
            Some(n) => { self.chat_context.off.remove(n); }
            None => self.chat_context.off.push(at.clone()),
        }
        self.chat_look();
    }

    /// Goes to a source in its section.
    pub fn chat_open_source(&mut self, at: &At, tx: &mut Tx) {
        match at {
            At::Item(to) => self.go(to, tx),
            At::Game => self.set_tab(Tab::Overview),
            At::List => {}
        }
    }

    /// The `@` the caret stands behind, and what is typed after it.
    fn chat_at(&self) -> Option<(usize, &str)> {
        let caret = self.chat_edit.range().1;
        let before = &self.chat_edit.text[..caret];
        let at = before.rfind('@')?;
        let typed = &before[at + 1..];
        let free = !before[..at].ends_with(char::is_alphanumeric) && !typed.contains('\n') && typed.chars().count() <= 60 && !typed.starts_with(' ');
        (free && self.chat_context.shut != Some(at)).then_some((at, typed))
    }

    /// What the `@` picker offers: the name that is put in, the title and the kind.
    pub fn chat_picks(&self) -> Vec<(String, String, &'static str)> {
        let Some(((_, typed), index)) = self.chat_at().zip(self.chat_context.index.as_ref()) else { return Vec::new() };
        // A name that is there whole, with a space behind it, is done.
        if typed.ends_with(' ') && index.is_name(typed) {
            return Vec::new();
        }
        index.suggest(typed, PICKS).into_iter().map(|thing| {
            // Two things of one name: the file is called by its path.
            let path = thing.kind == "file" && index.suggest(&thing.title, 50).iter().filter(|t| t.title.eq_ignore_ascii_case(&thing.title)).count() > 1;
            let name = if path { thing.names.last().cloned().unwrap_or_default() } else { thing.title.clone() };
            (name.clone(), name, thing.kind)
        }).collect()
    }

    pub fn chat_pick_step(&mut self, by: i32) {
        let count = self.chat_picks().len() as i32;
        if count > 0 {
            self.chat_context.pick = (self.chat_context.pick as i32 + by).rem_euclid(count) as usize;
        }
    }

    /// Puts the picked name behind the `@`.
    pub fn chat_take(&mut self, n: usize) {
        let Some((name, ..)) = self.chat_picks().into_iter().nth(n) else { return };
        let Some((at, _)) = self.chat_at() else { return };
        let caret = self.chat_edit.range().1;
        self.chat_edit.set_selection(at, caret);
        self.chat_edit.insert(&format!("@{name} "));
        self.chat_look();
    }

    /// Closes the `@` picker and leaves what was typed.
    pub fn chat_shut_picks(&mut self) {
        self.chat_context.shut = self.chat_at().map(|(at, _)| at);
    }

    /// What "Attach" would send along: the name and the text of what is open on this screen.
    pub fn chat_attachment(&self) -> Option<(String, String)> {
        let draft = |d: &Draft, what: &str| (format!("{what} \"{}\"", d.title.text.trim()), format!("# {}\n\n{}\n", d.title.text.trim(), d.body.text.trim()));
        let found = match self.tab {
            Tab::Files => self.doc.as_ref().map(|d| (format!("file {}", d.rel.display()), d.edit.text.clone())),
            Tab::Tasks => self.task_draft.as_ref().map(|d| draft(d, "task")),
            Tab::Blocks => self.block_draft.as_ref().map(|d| draft(d, "block")),
            Tab::Documents => self.open_document().map(|d| (format!("document \"{}\"", d.title), self.assembled.text.clone())),
            _ => None,
        };
        found.filter(|(_, text)| !text.trim().is_empty() && text.len() as u64 <= ai::MAX_CONTEXT_BYTES)
    }

    /// Sends the typed message. Send is the confirmation here: the panel shows where the text
    /// goes and what goes along before it is pressed.
    pub fn chat_send(&mut self) {
        let message = self.chat_edit.text.trim().to_string();
        if message.is_empty() || self.chat_waiting {
            return;
        }
        let attached = if self.chat_attach { self.chat_attachment() } else { None };
        self.chat_look();
        let sources = std::mem::take(&mut self.chat_context.found);
        self.chat_ask(message, attached, sources);
        self.chat_edit = TextEdit::new("");
        // The item goes along once; the next message needs the box ticked again.
        self.chat_attach = false;
        self.chat_look();
    }

    /// Whether the last answer was given with a source that is switched off now, or without
    /// one that is on again.
    pub fn chat_differs(&self) -> bool {
        !self.chat_waiting && self.chat.last().is_some_and(|t| !t.user && t.sources.iter().any(|s| s.off != self.chat_context.off.contains(&s.at)))
    }

    /// Asks the last message again, with the sources as they are switched now. The answer
    /// that is there is replaced.
    pub fn chat_again(&mut self) {
        if self.chat_waiting {
            return;
        }
        let Some(at) = self.chat.iter().rposition(|t| t.user) else { return };
        let (message, attached) = (self.chat[at].text.clone(), self.chat[at].attached.clone());
        let sources = self.chat_lookup(&message, at);
        self.chat.truncate(at);
        self.chat_ask(message, attached, sources);
    }

    fn chat_ask(&mut self, message: String, attached: Option<(String, String)>, sources: Vec<Source>) {
        let turns: Vec<(bool, String)> = self.chat.iter().map(|t| (t.user, t.text.clone())).collect();
        let text = ai::chat_text(&turns, &material(&sources), attached.as_ref().map(|(name, text)| (name.as_str(), text.as_str())), &message);
        let provider = self.settings.ai_provider;
        let note = attached.as_ref().map(|(name, _)| format!("with {name}")).unwrap_or_default();
        let ask = Ask { provider, model: self.settings.ai_models[provider.index()].clone(), mode: Mode::Chat, text, images: Vec::new() };
        self.chat.push(ChatTurn { user: true, text: message, note, attached, sources: Vec::new() });
        self.chat_context.pending = sources;
        self.chat_context.open = None;
        self.chat_error = None;
        self.chat_waiting = true;
        let runner = self.ai_runner;
        self.chat_reply.request((ask, self.keys.clone()), move |(ask, keys)| runner(&ask, &keys));
    }

    /// Takes a reply that came.
    pub(crate) fn chat_poll(&mut self) -> bool {
        let Some(reply) = self.chat_reply.take() else { return false };
        if std::mem::take(&mut self.chat_waiting) {
            let sources = std::mem::take(&mut self.chat_context.pending);
            match reply {
                Ok(text) => {
                    let note = self.settings.ai_provider.label().to_string();
                    self.chat.push(ChatTurn { user: false, text: text.trim().to_string(), note, attached: None, sources });
                }
                Err(e) => self.chat_error = Some(e),
            }
        }
        true
    }

    /// Stops waiting; a reply on its way is dropped.
    pub fn chat_cancel(&mut self) {
        self.chat_reply.cancel();
        self.chat_waiting = false;
    }

    /// Forgets the turns and what was switched off. They are kept nowhere else.
    pub fn chat_clear(&mut self) {
        self.chat_cancel();
        self.chat.clear();
        self.chat_error = None;
        self.chat_context = Context::default();
        self.chat_look();
    }
}
