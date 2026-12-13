//! The Log tab: what happened by day, week or month, and the commits of the project.

use rune::{Color, El, ScrollSpec, Tx, col, el, row, spacer, text};
use rune_kit::ScrollBar;

use super::icons::{self, icon};
use super::kit::{button, caption, empty, segment, segments, tag, tiny_button};
use super::overview::short_date;
use super::shell;
use super::sprites::sprite;
use super::tasks::check;
use super::theme::{Cut, Theme};
use super::view::{bars, path_key};
use crate::app::{COMMIT_DAYS, Day, LogView, State};
use crate::find::Ref;
use crate::gitlog::{Change, Commit};
use crate::store::{self, Kind};

/// What the log shows, and Refresh, at the right of the page's name.
pub fn head(s: &State, t: &Theme) -> Vec<El> {
    let mut views = segments(t, "What the log shows").key("log-views");
    for (id, name, view) in [("days", "Days", LogView::Days), ("weeks", "Weeks", LogView::Weeks), ("months", "Months", LogView::Months), ("commits", "Commits", LogView::Commits)] {
        views = views.child(segment(t, &format!("log-view:{id}"), name, s.log_view == view).on_press(move |s: &mut State| s.set_log_view(view)));
    }
    vec![views, button(t, "log-refresh", "Refresh", false, false).help("Read tasks, commits and files again").on_press(|s: &mut State| s.refresh_log())]
}

/// The weekday of a `YYYY-MM-DD` day.
fn weekday(date: &str) -> Option<&'static str> {
    let mut parts = date.split('-').map(|p| p.parse::<u32>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    let first = (1..=12).contains(&month).then(|| store::month_shape(year as i32, month).1)?;
    ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"].get(((first + day.checked_sub(1)?) % 7) as usize).copied()
}

pub fn page(s: &State, t: &Theme) -> El {
    let whole = |inner: El| col().grow(1.0).h_full().min_w(0.0).child(inner);
    if s.root.is_none() {
        return whole(t.frame(t.line_dim, t.panel, col().w_full().grow(1.0).center().child(empty(t, "log-none", "No project yet", "Choose a project folder first.", false))));
    }
    if s.log_view == LogView::Commits {
        return whole(commits(s, t));
    }
    if s.log.is_empty() {
        let inner = col().w_full().grow(1.0)
            .child(col().w_full().grow(1.0).center().child(empty(t, "log-empty", "A quiet time", "No task made or done, no commit, no generated file in this time.", false)))
            .child(shell::treeline(t));
        return whole(t.frame(t.line_dim, t.panel, inner));
    }
    let span = match s.log_view { LogView::Weeks => "The last 12 weeks.", LogView::Months => "The last 12 months.", _ => "The last 30 days." };
    let source = match &s.repo {
        Some(repo) => format!("{span} Commits from {}.", repo.display()),
        None => format!("{span} No git repository in the project folder: tasks and generated files only."),
    };
    let days = col().key("log").role("list").label("Days").w_full().gap(12.0).children(s.log.iter().map(|d| day(s, t, d)));
    whole(col().key("log-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
        .child(col().w_full().pr(10.0).pb(12.0).gap(12.0)
            .child(el().w_full().px(4.0).child(text(source).key("log-source").font(t.body).color(t.muted).w_full().wrap_anywhere()))
            .child(days))
        .scroll_bar_styled(bars(t, false)))
}

/// A group of lines of a day: its picture, its name with the count, its lines.
fn group(t: &Theme, art: &str, name: &str, count: usize, lines: Vec<El>) -> El {
    col().w_full().gap(1.0)
        .child(row().h(26.0).gap(8.0).items_center().child(sprite(art, 16.0, t.scale)).child(caption(t, name, t.ink_muted)).child(text(count.to_string()).font(t.mono_small).color(t.ink_muted)))
        .children(lines)
}

fn day(s: &State, t: &Theme, day: &Day) -> El {
    let now = match &day.span {
        Some((from, to)) => (from <= &s.today && &s.today <= to).then_some("so far"),
        None => (day.date == s.today).then_some("today"),
    };
    let what = match s.log_view { LogView::Weeks => "week", LogView::Months => "month", _ => "day" };
    // A month can hold very much: the card shows the first lines, the note and the AI get all.
    let shown = if day.span.is_some() { 12 } else { usize::MAX };
    let rest = |count: usize| (count > shown).then(|| el().pl(8.0).child(text(format!("+{} more", count - shown)).font(t.small).color(t.ink_muted)));
    let (date, entry) = (day.date.clone(), day.date.clone());
    let about = match &day.span {
        Some((from, to)) => format!("{} to {}", short_date(from, &s.today), short_date(to, &s.today)),
        None => weekday(&day.date).unwrap_or_default().to_string(),
    };
    let head = row().w_full().gap(10.0).items_center().flex_wrap()
        .child(text(if day.span.is_some() { day.date.clone() } else { short_date(&day.date, &s.today) }).font(t.heading).color(if t.dark_paper { t.title } else { t.ink }))
        .child(text(about).font(t.body).color(t.ink_muted))
        .children(now.map(|n| tag(t, n, t.paper_good)))
        .children((day.focus > 0).then(|| text(format!("{} in focus", crate::focus::spoken(day.focus))).key(format!("log-focus:{}", day.date)).font(t.small).color(t.ink_muted)))
        .child(spacer())
        .children((!day.commits.is_empty() || !day.done.is_empty()).then(|| button(t, &format!("log-ai:{}", day.date), "AI dev log...", false, true).label(format!("AI dev log of the {what}"))
            .help("The AI provider writes an entry for players from the commits and the finished tasks. Shows what is sent and asks first.")
            .on_press(move |s: &mut State| s.ask_log_devlog(&entry))))
        .child(button(t, &format!("log-note:{}", day.date), if day.note.is_some() { "Open note" } else { "Write note" }, false, true).label(format!("{} the note of the {what}", if day.note.is_some() { "Open" } else { "Write" }))
            .help(format!("devlog/{}.md: made from everything of this {what}, then yours to edit. An existing note is only opened.", day.date))
            .on_press_tx(move |s: &mut State, tx| s.open_log_note(&date, tx)));

    let mut groups = Vec::new();
    for (id, name, art, list) in [("done", "Done", "flag", &day.done), ("new tasks", "New tasks", "tasks", &day.added)] {
        if list.is_empty() {
            continue;
        }
        let mut lines: Vec<El> = list.iter().take(shown).map(|(number, title, task)| {
            let open = task.clone();
            row().key(format!("log-task:{id}:{task}")).role("link").label(format!("Open {title}")).focusable(true)
                .w_full().min_h(28.0).px(8.0).gap(10.0).items_center().hover_fill(t.paper_inset).focus_ring(2.0, -1.0, t.focus)
                .child(text(format!("#{number}")).font(t.mono_small).color(t.ink_muted))
                .child(el().grow(1.0).min_w(0.0).child(text(title.clone()).font(t.body).color(t.ink).truncate()))
                .on_press_tx(move |s: &mut State, tx| s.go(&Ref::Record(Kind::Task, open.clone()), tx))
        }).collect();
        lines.extend(rest(list.len()));
        groups.push(group(t, art, name, list.len(), lines));
    }
    let tasks = groups.len();
    if !day.commits.is_empty() {
        let mut lines: Vec<El> = day.commits.iter().take(shown).map(|c| commit_line(s, t, c)).collect();
        lines.extend(rest(day.commits.len()));
        groups.push(group(t, "code", "Commits", day.commits.len(), lines));
    }
    if !day.generated.is_empty() {
        let mut files = row().w_full().px(8.0).gap(6.0).flex_wrap();
        for rel in day.generated.iter().take(12) {
            let open = rel.clone();
            files = files.child(el().key(path_key("log-file", rel)).role("link").label(format!("Open {}", crate::workspace::slashed(rel))).focusable(true)
                .h(28.0).px(8.0).center().max_w(275.0).cut(t.paper_inset, t.edge).hot(t).focus_ring(2.0, 2.0, t.focus)
                .child(text(rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).font(t.small).color(t.ink).truncate())
                .on_press_tx(move |s: &mut State, tx| s.go(&Ref::File(open.clone()), tx)));
        }
        if day.generated.len() > 12 {
            files = files.child(text(format!("+{} more", day.generated.len() - 12)).font(t.small).color(t.ink_muted));
        }
        groups.push(group(t, "media", "Generated", day.generated.len(), vec![files]));
    }
    // Tasks at the left, commits and files at the right, where there is room for both.
    let body = if tasks > 0 && tasks < groups.len() && shell::content_width(s, t) >= 860.0 {
        let right = groups.split_off(tasks);
        let half = |groups: Vec<El>| col().w(0.0).grow(1.0).min_w(0.0).gap(12.0).children(groups);
        row().w_full().gap(24.0).items_start().child(half(groups)).child(half(right))
    } else {
        col().w_full().gap(12.0).children(groups)
    };
    col().key(format!("log-day:{}", day.date)).role("group").label(day.date.clone()).w_full().px(18.0).pt(12.0).pb(16.0).gap(12.0).cut(t.paper, t.edge)
        .child(head).child(body)
}

/// The commits of the repository: the working folder's state, a period, and the commits to
/// look into and to tick for a dev log.
fn commits(s: &State, t: &Theme) -> El {
    let desk = &s.commit_desk;
    let Some(repo) = &s.repo else {
        let inner = col().w_full().grow(1.0)
            .child(col().w_full().grow(1.0).center().gap(8.0)
                .child(empty(t, "git-none", "Not a git repository yet", "Git keeps the history of the project: what changed, when and why. With it the log shows your commits, and a dev log can be made from them.", false))
                .child(button(t, "git-init", "Create repository...", true, false).on_press(|s: &mut State| s.ask_git_init())))
            .child(shell::treeline(t));
        return t.frame(t.line_dim, t.panel, inner);
    };
    let (mark, state) = match &desk.status {
        None => (t.muted, "reading the folder".to_string()),
        Some(status) if status.changes.is_empty() => (t.good, format!("{}, everything is committed", status.branch)),
        Some(status) => (t.warn, format!("{}, {} not committed yet", status.branch, if status.changes.len() == 1 { "1 file".to_string() } else { format!("{} files", status.changes.len()) })),
    };
    let all = s.period_commits();
    let count = desk.picked.len();
    let mut periods = segments(t, "Commits of").key("commit-periods");
    for days in COMMIT_DAYS {
        let (id, name) = days.map_or(("all".to_string(), "All".to_string()), |d| (d.to_string(), format!("{d} days")));
        periods = periods.child(segment(t, &format!("commit-days:{id}"), &name, desk.days == days).on_press(move |s: &mut State| s.set_commit_days(days)));
    }
    let off = |b: El, on: bool| if on { b } else { b.disabled(true).opacity(0.45) };
    let bar = row().w_full().pb(10.0).gap(10.0).items_center().flex_wrap()
        .child(periods)
        .child(row().shrink().min_w(0.0).gap(8.0).items_center().child(el().size(8.0, 8.0).fill(mark))
            .child(text(format!("{}: {state}", repo.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())).key("git-state").font(t.body).color(t.muted).truncate()))
        .child(spacer())
        .child(text(if count == 0 { format!("{} commits", all.len()) } else { format!("{count} of {} ticked", all.len()) }).key("commit-count").font(t.body).color(if count == 0 { t.muted } else { t.text }))
        .child(off(button(t, "commit-all", if count > 0 && count == all.len() { "Select none" } else { "Select all" }, false, false), !all.is_empty()).on_press(|s: &mut State| s.pick_all_commits()))
        .child(off(button(t, "devlog-list", "Dev log as a list", false, false).help("Writes the ticked commits by day into a new file of devlog/ and opens it. No AI."), count > 0).on_press_tx(|s: &mut State, tx| s.devlog_list(tx)))
        .child(off(button(t, "devlog-ai", "AI dev log...", true, false).help("The AI provider writes an entry for players from the ticked commits. Shows what is sent and asks first."), count > 0).on_press(|s: &mut State| s.ask_devlog()));
    let mut list = col().key("commits").role("list").label("Commits").w_full().px(14.0).py(10.0).gap(1.0);
    let change = |c: &Change| {
        let color = match c.what { 'A' | '?' => t.paper_good, 'D' => t.paper_danger, _ => t.paper_warn };
        row().w_full().px(8.0).gap(10.0)
            .child(text(c.what.to_string()).font(t.mono_small).color(color))
            .child(text(c.path.clone()).font(t.small).color(t.ink).w(0.0).grow(1.0).min_w(0.0).wrap_anywhere())
    };
    let more = |n: usize| (n > 0).then(|| el().pl(8.0).child(text(format!("and {n} more")).font(t.small).color(t.ink_muted)));
    if let Some(status) = desk.status.as_ref().filter(|st| !st.changes.is_empty()) {
        list = list.child(col().key("git-changes").w_full().px(6.0).py(8.0).mb(6.0).gap(3.0).cut(t.paper_warn.alpha(0.08), t.paper_warn.alpha(0.6))
            .child(el().px(8.0).pb(3.0).child(caption(t, "Not committed yet", t.paper_warn)))
            .children(status.changes.iter().take(8).map(change)).children(more(status.changes.len().saturating_sub(8))));
    }
    if all.is_empty() {
        list = list.child(empty(t, "commits-empty", "No commits in this period", "", true));
    }
    let mut day = "";
    for c in all.iter().take(desk.shown) {
        if c.day != day {
            day = &c.day;
            list = list.child(row().w_full().h(34.0).pt(6.0).gap(8.0).items_center()
                .child(text(short_date(day, &s.today)).font(t.card).color(if t.dark_paper { t.title } else { t.ink }))
                .child(text(if *day == s.today { "today" } else { weekday(day).unwrap_or_default() }).font(t.small).color(t.ink_muted)));
        }
        let ticked = desk.picked.contains(&c.hash);
        let (pick, open) = (c.hash.clone(), c.hash.clone());
        let opened = desk.open.as_ref().filter(|(hash, _)| *hash == c.hash);
        list = list.child(row().w_full().pl(4.0).gap(4.0).items_center().fill(if ticked { t.selected } else { Color::TRANSPARENT }).hover_fill(t.paper_inset)
            .child(check(t, format!("commit-pick:{}", c.hash), "", ticked, true).label(format!("Tick {}", c.subject))
                .on_press_tx(move |s: &mut State, tx: &mut Tx| { let range = tx.mods().shift; s.pick_commit(&pick, range) }))
            .child(commit_line(s, t, c).w(0.0).grow(1.0).min_w(0.0))
            .child(tiny_button(t, format!("commit-open:{}", c.hash), if opened.is_some() { "Hide the files" } else { "Show the whole message and the files" },
                if opened.is_some() { icon(icons::CHEVRON_UP, (5.0, 3.0), 2.0, t.ink) } else { icon(icons::CHEVRON_DOWN, (5.0, 3.0), 2.0, t.ink_muted) }).expanded(opened.is_some())
                .on_press(move |s: &mut State| s.open_commit(&open))));
        if let Some((_, files)) = opened {
            list = list.child(col().key("commit-files").w_full().ml(28.0).pl(8.0).py(8.0).gap(4.0).border_sides([0.0, 0.0, 0.0, 2.0], t.edge)
                .child(el().px(8.0).child(text(format!("{}, {} {}", c.author, c.day, c.time)).font(t.small).color(t.ink_muted)))
                .children((!c.body.is_empty()).then(|| el().px(8.0).pb(4.0).child(text(c.body.clone()).font(t.body).color(t.ink).w_full().wrap_anywhere())))
                .children(files.iter().take(40).map(change)).children(more(files.len().saturating_sub(40))));
        }
    }
    if all.len() > desk.shown {
        list = list.child(row().pt(8.0).child(button(t, "commits-more", &format!("More ({} left)", all.len() - desk.shown), false, true).on_press(|s: &mut State| s.commit_desk.shown += crate::app::MEDIA_PAGE)));
    }
    col().w_full().grow(1.0).min_h(0.0).child(bar)
        .child(t.frame(t.line_dim, t.paper, col().key("commits-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, true))))
}

/// One commit on paper: its hash, time and first line, and the tasks its message names.
fn commit_line(s: &State, t: &Theme, c: &Commit) -> El {
    let mut line = row().key(format!("commit:{}", c.hash)).w_full().min_h(28.0).px(8.0).gap(10.0).items_center()
        .child(text(c.hash.clone()).font(t.mono_small).color(t.paper_violet))
        .child(text(c.time.clone()).font(t.mono_small).color(t.ink_muted))
        .child(text(c.subject.clone()).font(t.body).color(t.ink).shrink().min_w(0.0).truncate());
    for number in &c.tasks {
        if let Some(task) = s.tasks.iter().find(|x| x.number == *number) {
            let open = task.id.clone();
            line = line.child(tag(t, &format!("#{number}"), t.paper_good).key(format!("commit-task:{}:{number}", c.hash)).role("link").label(format!("Open the task {}", task.title)).help(task.title.clone()).focusable(true)
                .hot(t).focus_ring(2.0, 2.0, t.focus)
                .on_press_tx(move |s: &mut State, tx| s.go(&Ref::Record(Kind::Task, open.clone()), tx)));
        }
    }
    line
}
