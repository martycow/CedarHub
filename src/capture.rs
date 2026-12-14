//! Quick capture: one dialog over any section that takes a thought before it is gone. An idea
//! and a decision become design blocks, a task and a bug become tasks: nothing new to look in.

use rune::{TextEdit, Tx};

use crate::app::{Intent, Notice, Prompt, State};
use crate::find::Ref;
use crate::store::Kind;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum What {
    #[default]
    Idea,
    Task,
    Bug,
    Decision,
}

impl What {
    pub const ALL: [What; 4] = [What::Idea, What::Task, What::Bug, What::Decision];

    pub fn id(self) -> &'static str {
        match self {
            What::Idea => "idea",
            What::Task => "task",
            What::Bug => "bug",
            What::Decision => "decision",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            What::Idea => "Idea",
            What::Task => "Task",
            What::Bug => "Bug",
            What::Decision => "Decision",
        }
    }

    /// What is asked for in the field, and where it goes.
    pub fn hint(self) -> &'static str {
        match self {
            What::Idea => "The idea in one line, then as much more as you like",
            What::Task => "What has to be done, then notes",
            What::Bug => "What goes wrong, then how to make it happen and what should happen instead",
            What::Decision => "What was decided, then why, and what was turned down",
        }
    }

    pub fn place(self) -> &'static str {
        match self {
            What::Idea => "Becomes a block in the category Ideas.",
            What::Task => "Becomes a task in Backlog.",
            What::Bug => "Becomes a task in To do with the tag bug.",
            What::Decision => "Becomes a block in the category Decisions, with today's date.",
        }
    }

    fn kind(self) -> Kind {
        if matches!(self, What::Task | What::Bug) { Kind::Task } else { Kind::Block }
    }
}

/// What is being typed. It stays until it is kept, also when the dialog is closed.
#[derive(Default)]
pub struct Capture {
    pub what: What,
    pub text: TextEdit,
    /// Link it to what was on the screen.
    pub tie: bool,
    pub error: Option<String>,
}

/// The first line is the title, the rest the text. A very long line gives only its start to
/// the title and stays whole in the text.
pub fn split(text: &str) -> Option<(String, String)> {
    const TITLE: usize = 90;
    let text = text.trim();
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let first = first.trim().trim_start_matches('#').trim();
    if first.is_empty() {
        return None;
    }
    if first.chars().count() <= TITLE {
        return Some((first.to_string(), rest.trim().to_string()));
    }
    let start: String = first.chars().take(TITLE).collect();
    let cut = start.rsplit_once(' ').map_or(start.as_str(), |(head, _)| head);
    Some((format!("{}...", cut.trim_end_matches([',', '.', ';', ':'])), text.to_string()))
}

impl State {
    pub fn ask_capture(&mut self) {
        if self.prompt.is_some() || self.root.is_none() {
            return;
        }
        self.settings_open = false;
        self.menu = None;
        self.capture.error = None;
        self.capture.tie = false;
        self.prompt = Some(Prompt::Capture);
    }

    /// What is on the screen and can be linked to: its name.
    pub fn capture_about(&self) -> Option<(Ref, String)> {
        let here = self.here().filter(|r| !matches!(r, Ref::Record(Kind::Block, id) if id.starts_with(crate::app::CATEGORY_PAGE)))?;
        let title = self.ref_title(&here)?;
        Some((here, title))
    }

    /// Keeps what was typed, and opens it when asked to.
    pub fn capture_keep(&mut self, open: bool, tx: &mut Tx) {
        if self.prompt != Some(Prompt::Capture) {
            return;
        }
        let Some((title, body)) = split(&self.capture.text.text) else {
            self.capture.error = Some("Write a line first.".to_string());
            return tx.focus("capture-text", true);
        };
        let what = self.capture.what;
        let about = self.capture_about().filter(|_| self.capture.tie).map(|(to, _)| to);
        let made = self.db(|store| {
            let id = match what {
                What::Idea => store.add_block_with(&title, "Ideas", &body)?,
                What::Decision => store.add_block_with(&title, "Decisions", format!("Decided {}.\n\n{body}", store.today()?).trim())?,
                What::Task | What::Bug => {
                    let id = store.add_task(&title)?;
                    if let Some(mut task) = store.tasks()?.into_iter().find(|t| t.id == id) {
                        task.notes_md = body.clone();
                        task.status = if what == What::Bug { "todo" } else { "backlog" }.to_string();
                        store.save_task(&task)?;
                    }
                    if what == What::Bug {
                        store.tag_task(&id, "bug")?;
                    }
                    id
                }
            };
            match &about {
                Some(Ref::File(rel)) => store.link(&id, &store.file_ref(rel)?)?,
                Some(Ref::Record(_, other) | Ref::Document(other)) => store.link(&id, other)?,
                None => {}
            }
            Ok(id)
        });
        let Some(id) = made else {
            self.capture.error = match &self.notice { Some(Notice::Error(e)) => Some(e.clone()), _ => None };
            return;
        };
        self.capture = Capture { what, ..Capture::default() };
        self.prompt = None;
        self.reload_records();
        self.notice = Some(Notice::Info(format!("{} kept: {title}", what.label())));
        if open {
            self.set_tab(if what.kind() == Kind::Task { crate::app::Tab::Tasks } else { crate::app::Tab::Blocks });
            self.request(Intent::Record(what.kind(), id), tx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_line_is_the_title() {
        assert_eq!(split(" \n"), None);
        assert_eq!(split("# Fog\n\nIt hides the gate.\n"), Some(("Fog".into(), "It hides the gate.".into())));
        let long = "a fog that ".repeat(12);
        let (title, body) = split(&long).unwrap();
        assert!(title.ends_with("...") && title.chars().count() <= 93);
        assert_eq!(body, long.trim(), "nothing typed is lost");
    }
}
