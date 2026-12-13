//! The dialog that makes a new task: what is filled in there, and the task it becomes.

use rune::{TextEdit, Tx};

use crate::app::{Intent, Notice, Prompt, State};
use crate::store::{Kind, MAX_TAG_CHARS, TASK_STATUSES, valid_date};

/// A task that is being filled in. Nothing of it is stored before Create.
#[derive(Default)]
pub struct NewTask {
    pub title: TextEdit,
    pub notes: TextEdit,
    pub due: TextEdit,
    pub tag: TextEdit,
    pub status: &'static str,
    pub priority: i64,
    pub tags: Vec<String>,
    /// The milestone it goes under.
    pub goal: Option<String>,
    pub error: Option<String>,
}

impl NewTask {
    fn touched(&self) -> bool {
        [&self.title, &self.notes, &self.tag].iter().any(|e| !e.text.trim().is_empty())
    }
}

/// A tag as it is stored, or why it cannot be one.
fn tag_name(typed: &str) -> Result<String, String> {
    let name = typed.trim().trim_start_matches('#').trim();
    if name.is_empty() || name.chars().count() > MAX_TAG_CHARS || name.contains(',') {
        return Err(format!("A tag is 1 to {MAX_TAG_CHARS} characters, without commas."));
    }
    Ok(name.to_string())
}

impl State {
    /// Opens the dialog of a new task, with the status of a column or the milestone it is made
    /// for. What was typed there before it was closed is still there.
    pub fn ask_new_task(&mut self, status: Option<&'static str>, goal: Option<String>) {
        if self.prompt.is_some() || self.root.is_none() {
            return;
        }
        let mut task = std::mem::take(&mut self.new_task);
        if !task.touched() {
            task = NewTask::default();
        }
        if let Some(status) = status.or(task.status.is_empty().then_some(TASK_STATUSES[1].0)) {
            task.status = status;
        }
        // A milestone that was deleted meanwhile takes no tasks.
        task.goal = goal.or(task.goal).filter(|id| self.tasks.iter().any(|t| t.milestone && t.id == *id));
        task.error = None;
        self.new_task = task;
        self.calendar = None;
        self.prompt = Some(Prompt::NewTask);
    }

    /// The milestones a new task can go under: those not reached yet.
    pub fn new_task_goals(&self) -> Vec<(String, String)> {
        self.tasks.iter().filter(|t| t.milestone && t.status != "done").map(|t| (t.id.clone(), t.title.clone())).collect()
    }

    /// The tags to offer: what is typed narrows them. The ones put on stay in sight.
    pub fn new_task_tags(&self) -> Vec<(String, bool)> {
        let (on, typed) = (&self.new_task.tags, self.new_task.tag.text.trim().trim_start_matches('#').to_lowercase());
        let rest = self.tags.iter().map(|g| g.name.clone()).filter(|n| !on.iter().any(|o| o.eq_ignore_case(n)) && n.to_lowercase().contains(&typed));
        on.iter().map(|n| (n.clone(), true)).chain(rest.take(12).map(|n| (n, false))).collect()
    }

    /// Puts the tag on the new task, or takes it off.
    pub fn new_task_tag(&mut self, name: &str) {
        let tags = &mut self.new_task.tags;
        match tags.iter().position(|t| t.eq_ignore_case(name)) {
            Some(at) => { tags.remove(at); }
            None => tags.push(name.to_string()),
        }
    }

    /// Puts the typed tag on the new task. It is made with the task.
    pub fn new_task_tag_typed(&mut self) {
        match tag_name(&self.new_task.tag.text) {
            Ok(name) => {
                let known = self.tags.iter().map(|g| &g.name).find(|n| n.eq_ignore_case(&name)).cloned().unwrap_or(name);
                if !self.new_task.tags.iter().any(|t| t.eq_ignore_case(&known)) {
                    self.new_task.tags.push(known);
                }
                self.new_task.tag = TextEdit::new("");
                self.new_task.error = None;
            }
            Err(e) => self.new_task.error = Some(e),
        }
    }

    /// Makes the task, and opens it when asked to. What is wrong is said before anything is
    /// stored.
    pub fn new_task_create(&mut self, open: bool, tx: &mut Tx) {
        if self.prompt != Some(Prompt::NewTask) {
            return;
        }
        if !self.new_task.tag.text.trim().is_empty() {
            self.new_task_tag_typed();
            if self.new_task.error.is_some() {
                return;
            }
        }
        let due = self.new_task.due.text.trim().to_string();
        if self.new_task.title.text.trim().is_empty() {
            self.new_task.error = Some("Give the task a title.".to_string());
            return tx.focus("new-task-title", true);
        }
        if !due.is_empty() && !valid_date(&due) {
            self.new_task.error = Some("The due date is written YYYY-MM-DD.".to_string());
            return tx.focus("new-task-due", true);
        }
        let Some(id) = self.create_record(Kind::Task, &self.new_task.title.text.clone()) else {
            self.new_task.error = match &self.notice { Some(Notice::Error(e)) => Some(e.clone()), _ => None };
            return;
        };
        let new = std::mem::take(&mut self.new_task);
        self.prompt = None;
        self.calendar = None;
        if let Some(mut task) = self.tasks.iter().find(|t| t.id == id).cloned() {
            let number = task.number;
            (task.notes_md, task.status, task.priority, task.due_date) = (new.notes.text.clone(), new.status.to_string(), new.priority, (!due.is_empty()).then_some(due));
            let done = self.db(|store| {
                store.save_task(&task)?;
                for tag in &new.tags {
                    store.tag_task(&id, tag)?;
                }
                if new.goal.is_some() {
                    store.set_goal(&id, new.goal.as_deref())?;
                }
                Ok(())
            });
            self.reload_records();
            if done.is_some() {
                self.notice = Some(Notice::Info(format!("Task #{number} is made")));
            }
        }
        if open {
            self.set_tab(crate::app::Tab::Tasks);
            self.request(Intent::Record(Kind::Task, id), tx);
        }
    }
}

trait SameWord {
    fn eq_ignore_case(&self, other: &str) -> bool;
}

impl SameWord for String {
    fn eq_ignore_case(&self, other: &str) -> bool {
        self.to_lowercase() == other.to_lowercase()
    }
}
