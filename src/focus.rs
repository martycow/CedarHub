//! The focus mode: one task on the screen with a timer, and what the day came to.

use std::path::Path;
use std::time::{Duration, Instant};

use rusqlite::params;
use rune::TextEdit;

use crate::app::{LOG_DIR, Notice, Prompt, State};
use crate::store::{Kind, NOW, Store, StoreError, Task};

/// The lengths of a round that can be picked, in minutes.
pub const ROUNDS: [u64; 4] = [15, 25, 45, 60];
/// How often a running round is written to the database.
const KEEP: Duration = Duration::from_secs(30);

/// The task in focus and its timer. It goes on while another screen is looked at.
pub struct Focus {
    pub task: String,
    pub minutes: u64,
    /// The time of this round before the last pause.
    pub passed: Duration,
    /// Since when it runs; `None` while it is paused.
    pub since: Option<Instant>,
    /// The row of the round in the database, made at the first start.
    round: Option<i64>,
    kept: Duration,
    /// Whether its screen is in sight.
    pub shown: bool,
}

impl Focus {
    /// The time of this round, never more than its length.
    pub fn spent(&self) -> Duration {
        (self.passed + self.since.map(|at| at.elapsed()).unwrap_or_default()).min(self.length())
    }
    pub fn length(&self) -> Duration {
        Duration::from_secs(self.minutes * 60)
    }
    pub fn over(&self) -> bool {
        self.spent() >= self.length()
    }
    /// What is left, as `m:ss`.
    pub fn left(&self) -> String {
        let left = (self.length() - self.spent()).as_millis().div_ceil(1000);
        format!("{}:{:02}", left / 60, left % 60)
    }
}

/// Seconds as `1 h 05 min` or `12 min`.
pub fn spoken(seconds: i64) -> String {
    let minutes = (seconds + 30) / 60;
    if minutes >= 60 { format!("{} h {:02} min", minutes / 60, minutes % 60) } else if minutes == 0 { "under a minute".to_string() } else { format!("{minutes} min") }
}

/// The time spent on one task within some days.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spent {
    pub title: String,
    pub task: Option<String>,
    pub seconds: i64,
}

impl Store {
    pub fn start_focus(&self, task: &str, title: &str) -> Result<i64, StoreError> {
        self.conn.execute(&format!("INSERT INTO focus (task_id, title, started_at) VALUES (?1, ?2, {NOW})"), params![task, title])?;
        Ok(self.conn.last_insert_rowid())
    }
    pub fn keep_focus(&self, id: i64, seconds: i64) -> Result<(), StoreError> {
        self.conn.execute("UPDATE focus SET seconds = ?2 WHERE id = ?1", params![id, seconds])?;
        Ok(())
    }
    /// The time spent per task from the local day `from` to the local day `to`, the longest first.
    pub fn focus_between(&self, from: &str, to: &str) -> Result<Vec<Spent>, StoreError> {
        let mut q = self.conn.prepare("SELECT coalesce((SELECT title FROM task WHERE id = f.task_id), f.title) AS name, f.task_id, sum(f.seconds) AS all_seconds FROM focus f
            WHERE date(f.started_at, 'localtime') BETWEEN ?1 AND ?2 GROUP BY coalesce(f.task_id, f.title) HAVING all_seconds > 0 ORDER BY all_seconds DESC, name")?;
        let rows = q.query_map(params![from, to], |r| Ok(Spent { title: r.get(0)?, task: r.get(1)?, seconds: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    /// The seconds in focus per local day, from the day `since`.
    pub fn focus_days(&self, since: &str) -> Result<Vec<(String, i64)>, StoreError> {
        let mut q = self.conn.prepare("SELECT date(started_at, 'localtime') AS day, sum(seconds) AS all_seconds FROM focus GROUP BY day HAVING all_seconds > 0 AND day >= ?1")?;
        let rows = q.query_map([since], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    /// The time spent on one task in all.
    pub fn focus_on(&self, task: &str) -> Result<i64, StoreError> {
        Ok(self.conn.query_row("SELECT coalesce(sum(seconds), 0) FROM focus WHERE task_id = ?1", params![task], |r| r.get(0))?)
    }
    /// The local time now, `HH:MM`.
    pub fn clock(&self) -> Result<String, StoreError> {
        Ok(self.conn.query_row("SELECT strftime('%H:%M', 'now', 'localtime')", [], |r| r.get(0))?)
    }
}

impl State {
    pub fn focus_task(&self) -> Option<&Task> {
        let focus = self.focus.as_ref()?;
        self.tasks.iter().find(|t| t.id == focus.task)
    }

    /// Whether the focus screen stands in place of the sections.
    pub fn focus_shown(&self) -> bool {
        self.focus.as_ref().is_some_and(|f| f.shown) && self.focus_task().is_some()
    }

    /// Opens the focus screen: on the open task, else on the one in focus, else on the task to
    /// take first. The timer starts only on Start.
    pub fn open_focus(&mut self) {
        let open = self.task_draft.as_ref().filter(|_| self.tab == crate::app::Tab::Tasks).map(|d| d.id.clone());
        let first = self.tasks.iter().find(|t| t.status == "doing" && t.parent.is_none()).map(|t| t.id.clone()).or_else(|| self.next_tasks(1).first().map(|t| t.id.clone()));
        match (open, &mut self.focus) {
            (Some(id), _) => self.focus_on(&id),
            (None, Some(focus)) => focus.shown = true,
            (None, None) => match first {
                Some(id) => self.focus_on(&id),
                None => self.error("There is no open task to focus on. Make one in Tasks first."),
            },
        }
        if self.focus_task().is_none() {
            self.focus = None;
        }
        self.menu = None;
    }

    /// Puts another task into focus; a round that runs ends and is kept.
    pub fn focus_on(&mut self, id: &str) {
        let minutes = self.focus.as_ref().map_or(25, |f| f.minutes);
        if self.focus.as_ref().is_some_and(|f| f.task == id) {
            if let Some(focus) = &mut self.focus {
                focus.shown = true;
            }
            return;
        }
        self.focus_keep(true);
        self.focus = Some(Focus { task: id.to_string(), minutes, passed: Duration::ZERO, since: None, round: None, kept: Duration::ZERO, shown: true });
    }

    /// Writes the time of the round; with `stop` the timer stands still from now on.
    fn focus_keep(&mut self, stop: bool) {
        let Some(focus) = &mut self.focus else { return };
        let spent = focus.spent();
        if stop && focus.since.take().is_some() {
            focus.passed = spent;
        }
        let Some(round) = focus.round.filter(|_| spent != focus.kept) else { return };
        focus.kept = spent;
        self.db(|store| store.keep_focus(round, spent.as_secs() as i64));
    }

    /// Start, pause, or go on. A round that is over starts anew.
    pub fn focus_toggle(&mut self) {
        let Some(focus) = &self.focus else { return };
        if focus.since.is_some() && !focus.over() {
            return self.focus_keep(true);
        }
        if focus.over() {
            self.focus_again();
        }
        let Some((id, title, status)) = self.focus_task().map(|t| (t.id.clone(), t.title.clone(), t.status.clone())) else { return };
        if self.focus.as_ref().is_some_and(|f| f.round.is_none()) {
            let Some(round) = self.db(|store| store.start_focus(&id, &title)) else { return };
            if let Some(focus) = &mut self.focus {
                focus.round = Some(round);
            }
            // What is worked on is in progress.
            if matches!(status.as_str(), "backlog" | "todo") {
                self.set_status(Kind::Task, &id, "doing");
            }
        }
        if let Some(focus) = &mut self.focus {
            focus.since = Some(Instant::now());
        }
    }

    /// Ends the round, keeps its time and sets the timer back to its whole length.
    pub fn focus_again(&mut self) {
        self.focus_keep(true);
        if let Some(focus) = &mut self.focus {
            (focus.passed, focus.kept, focus.round) = (Duration::ZERO, Duration::ZERO, None);
        }
    }

    /// Picks the length of the next round. Not while one is under way.
    pub fn focus_minutes(&mut self, minutes: u64) {
        if let Some(focus) = self.focus.as_mut().filter(|f| f.round.is_none()) {
            focus.minutes = minutes;
        }
    }

    /// Hides the screen. The timer goes on, and the top bar shows it.
    pub fn focus_hide(&mut self) {
        if let Some(focus) = &mut self.focus {
            focus.shown = false;
        }
        if self.focus.as_ref().is_some_and(|f| f.round.is_none()) {
            self.focus = None;
        }
    }

    /// Marks the task done, ends the round and goes to the next task, or leaves when there is
    /// none.
    pub fn focus_done(&mut self) {
        let Some(id) = self.focus.as_ref().map(|f| f.task.clone()) else { return };
        self.focus_keep(true);
        self.set_status(Kind::Task, &id, "done");
        match self.next_tasks(1).first().map(|t| t.id.clone()) {
            Some(next) => {
                let minutes = self.focus.as_ref().map_or(25, |f| f.minutes);
                self.focus = None;
                self.focus_on(&next);
                self.focus_minutes(minutes);
                self.notice = Some(Notice::Info("Done. The next task is here.".to_string()));
            }
            None => {
                self.focus = None;
                self.notice = Some(Notice::Info("Done. No open task is left.".to_string()));
            }
        }
    }

    /// The task before or after the one in focus, among the open ones in the order to take them.
    pub fn focus_step(&mut self, by: i32) {
        let order: Vec<String> = self.next_tasks(usize::MAX).iter().map(|t| t.id.clone()).collect();
        let Some(focus) = &self.focus else { return };
        let at = order.iter().position(|id| *id == focus.task).unwrap_or(0) as i32;
        if let Some(id) = order.get((at + by).rem_euclid(order.len().max(1) as i32) as usize).cloned() {
            self.focus_on(&id);
        }
    }

    /// Looks at the timer; returns when to look again while it runs. `true` when the window
    /// has to be drawn anew.
    pub fn focus_tick(&mut self) -> (bool, Option<Duration>) {
        let Some(focus) = self.focus.as_ref().filter(|f| f.since.is_some()) else { return (false, None) };
        let spent = focus.spent();
        if focus.over() {
            self.focus_keep(true);
            self.notice = Some(Notice::Info("The round is over. Take a break.".to_string()));
            return (true, None);
        }
        if spent - focus.kept >= KEEP {
            self.focus_keep(false);
        }
        let second = focus_second(spent);
        let moved = self.focus_drawn != second;
        self.focus_drawn = second;
        // The next full second, a little after it.
        (moved, Some(Duration::from_millis(1010 - u64::from(spent.subsec_millis()))))
    }

    /// Keeps the round when the window closes.
    pub fn focus_end(&mut self) {
        self.focus_keep(true);
    }

    // ── The end of the day ─────────────────────────────────────────────────────────────────

    /// What the day came to, as Markdown: the time on tasks, what was done, the commits.
    fn day_text(&mut self) -> String {
        self.focus_keep(false);
        // The log of days, whatever way it stands on its own page.
        let view = std::mem::replace(&mut self.log_view, crate::app::LogView::Days);
        self.refresh_log();
        let today = self.today.clone();
        let day = self.log.iter().find(|d| d.date == today).cloned();
        self.log_view = view;
        if self.tab == crate::app::Tab::Log {
            self.refresh_log();
        }
        let spent = self.store.as_ref().and_then(|s| s.focus_between(&today, &today).ok()).unwrap_or_default();
        let mut out = String::new();
        if !spent.is_empty() {
            let all: i64 = spent.iter().map(|s| s.seconds).sum();
            out.push_str(&format!("### Focus, {}\n\n", spoken(all)));
            out.extend(spent.iter().map(|s| format!("- {}: {}\n", s.title, spoken(s.seconds))));
        }
        if let Some(day) = day {
            if !day.done.is_empty() {
                out.push_str("\n### Done\n\n");
                out.extend(day.done.iter().map(|(n, title, _)| format!("- #{n} {title}\n")));
            }
            if !day.commits.is_empty() {
                out.push_str("\n### Commits\n\n");
                out.extend(day.commits.iter().map(|c| format!("- `{}` {}\n", c.hash, c.subject)));
            }
        }
        out.trim_start().to_string()
    }

    /// Opens the end of the day: what goes into the dev log, and a place for words of one's own.
    pub fn ask_day(&mut self) {
        if self.prompt.is_some() || self.root.is_none() {
            return;
        }
        let text = self.day_text();
        self.day_text = text;
        self.day_words = TextEdit::new("");
        self.prompt = Some(Prompt::Day);
    }

    /// Where the end of the day is written.
    pub fn day_file(&self) -> std::path::PathBuf {
        Path::new(LOG_DIR).join(format!("{}.md", self.today))
    }

    /// Writes the end of the day into the note of today: a new note, or a section at the end
    /// of the one there is. What is there stays as it is.
    pub fn day_write(&mut self) {
        let (Some(Prompt::Day), Some(root)) = (&self.prompt, self.root.clone()) else { return };
        let rel = self.day_file();
        let open = self.doc.as_ref().is_some_and(|d| d.rel == rel);
        if open && self.doc_dirty() {
            return self.error("The note of today is open with unsaved changes. Save it first.");
        }
        let clock = self.store.as_ref().and_then(|s| s.clock().ok()).unwrap_or_default();
        let words = self.day_words.text.trim();
        let mut section = format!("## End of the day, {clock}\n\n");
        if !words.is_empty() {
            section.push_str(&format!("{words}\n\n"));
        }
        section.push_str(&self.day_text);
        let there = root.size(&rel).is_some();
        let done = if there {
            root.read_text(&rel).and_then(|old| root.write_text(&rel, &format!("{}\n\n{section}", old.trim_end())))
        } else {
            let dir = Path::new(LOG_DIR);
            let made = if root.list(dir).is_err() { root.create_dir(Path::new(""), LOG_DIR).map(|_| ()) } else { Ok(()) };
            made.and_then(|()| root.create_file(dir, &format!("{}.md", self.today))).and_then(|rel| root.write_text(&rel, &format!("# Dev log {}\n\n{section}", self.today)))
        };
        match done {
            Ok(()) => {
                self.prompt = None;
                self.focus_again();
                self.focus = None;
                if open {
                    self.load(&rel);
                }
                self.rebuild_rows();
                if self.tab == crate::app::Tab::Log {
                    self.refresh_log();
                }
                self.notice = Some(Notice::Info(format!("The day is in {}", rel.display())));
            }
            Err(e) => self.error(e),
        }
    }
}

fn focus_second(spent: Duration) -> u64 {
    spent.as_secs()
}
