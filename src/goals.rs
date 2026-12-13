//! Milestones: what each one is for, how far it has come, and what stands in its way.

use crate::app::State;
use crate::store::{Kind, Task};

/// Why a task stands in the way of its milestone, the worst first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    /// The user said what blocks it.
    Blocked,
    Overdue,
    /// It is due after the milestone itself.
    TooLate,
    /// High priority, and nobody began.
    Waiting,
}

impl Why {
    pub fn label(self) -> &'static str {
        match self {
            Why::Blocked => "Blocked",
            Why::Overdue => "Overdue",
            Why::TooLate => "Due too late",
            Why::Waiting => "Not started",
        }
    }
}

/// A milestone with its tasks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goal {
    pub task: Task,
    /// Its tasks: the ones put under it and its own subtasks, open ones first.
    pub tasks: Vec<Task>,
    pub done: usize,
    /// What stands in its way: the task, why, and the words for it.
    pub way: Vec<(Task, Why, String)>,
}

impl Goal {
    /// The milestone, from all tasks of the project.
    fn of(task: &Task, all: &[Task], today: &str) -> Goal {
        let mut tasks: Vec<Task> = all.iter().filter(|t| t.goal.as_deref() == Some(&task.id) || t.parent.as_deref() == Some(&task.id)).cloned().collect();
        tasks.sort_by_key(|t| (t.status == "done", -t.priority, t.due_date.is_none(), t.due_date.clone(), t.number));
        let done = tasks.iter().filter(|t| t.status == "done").count();
        let mut way = Vec::new();
        for t in std::iter::once(task).chain(&tasks).filter(|t| t.status != "done") {
            let due = t.due_date.as_deref();
            let own = t.id == task.id;
            if !t.blocked.is_empty() {
                way.push((t.clone(), Why::Blocked, t.blocked.clone()));
            } else if let Some(due) = due.filter(|d| *d < today) {
                way.push((t.clone(), Why::Overdue, format!("was due {due}")));
            } else if let (false, Some(due), Some(end)) = (own, due, task.due_date.as_deref()) && due > end {
                way.push((t.clone(), Why::TooLate, format!("due {due}, after the milestone")));
            } else if !own && t.priority >= 3 && matches!(t.status.as_str(), "backlog" | "todo") {
                way.push((t.clone(), Why::Waiting, "high priority, not started".to_string()));
            }
        }
        way.sort_by_key(|(t, why, _)| (*why, t.number));
        Goal { task: task.clone(), tasks, done, way }
    }

    /// Whether everything under it is done, so it can be closed.
    pub fn ready(&self) -> bool {
        self.task.status != "done" && self.done == self.tasks.len() && !self.tasks.is_empty()
    }

    /// What it is for: the first paragraph of its notes, as plain words.
    pub fn purpose(&self) -> String {
        self.task.notes_md.split("\n\n").map(str::trim).find(|p| !p.is_empty() && !p.starts_with('#'))
            .map(|p| p.lines().map(str::trim).collect::<Vec<_>>().join(" ")).unwrap_or_default()
    }
}

impl State {
    /// The milestones: open ones by their date, then the closed ones, the newest first.
    pub fn goals(&self) -> Vec<Goal> {
        let mut goals: Vec<Goal> = self.tasks.iter().filter(|t| t.milestone).map(|t| Goal::of(t, &self.tasks, &self.today)).collect();
        goals.sort_by(|a, b| {
            let closed = |g: &Goal| g.task.status == "done";
            closed(a).cmp(&closed(b)).then_with(|| if closed(a) { b.task.done_at.cmp(&a.task.done_at) } else {
                (a.task.due_date.is_none(), &a.task.due_date, a.task.number).cmp(&(b.task.due_date.is_none(), &b.task.due_date, b.task.number))
            })
        });
        goals
    }

    /// Makes a milestone with the title typed, or opens the field.
    pub fn add_goal(&mut self) {
        let title = self.goal_new.text.clone();
        let Some(id) = self.create_record(Kind::Task, &title) else { return };
        self.db(|store| store.set_milestone(&id, true));
        self.goal_new = rune::TextEdit::new("");
        self.reload_records();
    }

    /// Makes a task under the milestone whose field is typed in.
    pub fn add_goal_task(&mut self) {
        let Some((goal, title)) = self.goal_task.as_ref().map(|(id, edit)| (id.clone(), edit.text.clone())) else { return };
        let Some(id) = self.create_record(Kind::Task, &title) else { return };
        self.db(|store| store.set_goal(&id, Some(&goal)));
        self.goal_task = Some((goal, rune::TextEdit::new("")));
        self.reload_records();
    }

    /// Puts the open task under a milestone, or under none.
    pub fn pick_goal(&mut self, goal: Option<String>) {
        let Some(id) = self.task_draft.as_ref().map(|d| d.id.clone()) else { return };
        self.db(|store| store.set_goal(&id, goal.as_deref()));
        self.reload_records();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn a_milestone_counts_its_tasks_and_names_what_stands_in_its_way() {
        let s = Store::in_memory().unwrap();
        let goal = s.add_task("Demo").unwrap();
        s.set_milestone(&goal, true).unwrap();
        let ids: Vec<String> = ["Walk", "Doors", "Lights", "Music"].iter().map(|t| s.add_task(t).unwrap()).collect();
        for id in &ids {
            s.set_goal(id, Some(&goal)).unwrap();
        }
        let change = |id: &str, f: &dyn Fn(&mut Task)| {
            let mut t = s.tasks().unwrap().into_iter().find(|t| t.id == id).unwrap();
            f(&mut t);
            s.save_task(&t).unwrap();
        };
        change(&goal, &|t| { t.due_date = Some("2026-12-20".into()); t.notes_md = "# Demo\n\nTen minutes\nof play.\n\nMore.".into(); });
        change(&ids[0], &|t| t.status = "done".into());
        change(&ids[1], &|t| t.due_date = Some("2026-12-01".into()));
        change(&ids[2], &|t| t.due_date = Some("2026-12-24".into()));
        s.set_blocked(&ids[3], " no composer ").unwrap();
        let all = s.tasks().unwrap();
        let g = Goal::of(all.iter().find(|t| t.id == goal).unwrap(), &all, "2026-12-12");
        assert_eq!((g.done, g.tasks.len(), g.ready()), (1, 4, false));
        assert_eq!(g.purpose(), "Ten minutes of play.");
        let way: Vec<_> = g.way.iter().map(|(t, why, _)| (t.title.as_str(), *why)).collect();
        assert_eq!(way, [("Music", Why::Blocked), ("Doors", Why::Overdue), ("Lights", Why::TooLate)]);
        // A milestone takes no milestone, and lets its tasks go when it is one no more.
        assert!(s.set_goal(&goal, Some(&goal)).is_err());
        s.set_milestone(&goal, false).unwrap();
        assert!(s.tasks().unwrap().iter().all(|t| t.goal.is_none()));
    }
}
