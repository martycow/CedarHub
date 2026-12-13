//! The Tasks tab while no task is open: the bar over it, the board, the list and the timeline.

use rune::{El, PayloadHover, PayloadHoverPhase, ScrollSpec, Tx, col, el, row, spacer, text};
use rune_kit::ScrollBar;

use super::icons::{self, icon};
use super::kit::{Item, boxed_input, choice, empty, in_box, menu, menu_button, new_button, on_accent, segment, segments, tag, tag_chip};
use super::overview::{due, status_colors};
use super::shell;
use super::sprites::{self, sprite};
use super::theme::{Cut, Theme};
use super::view::{bars, track};
use crate::app::{CardDrag, Intent, State, TaskOnly, TaskSort, TaskView};
use crate::store::{self, Kind, Task};

/// The narrowest a column of the board gets; below that the board scrolls sideways.
const COLUMN: f32 = 232.0;

/// The picture on a card, from what the task is about: a milestone, else its tags.
fn art(task: &Task) -> Option<&'static str> {
    if task.milestone {
        return Some("flag");
    }
    const KNOWN: [(&str, &[&str]); 8] = [
        ("bug", &["bug", "fix", "баг"]),
        ("note", &["sound", "audio", "music", "звук", "музык"]),
        ("code", &["code", "coding", "script", "tech", "код"]),
        ("cube", &["model", "3d", "mesh", "asset", "модел"]),
        ("media", &["art", "concept", "texture", "visual", "арт", "ui"]),
        ("pad", &["game", "play", "mechanic", "геймпл"]),
        ("gdd", &["design", "story", "lore", "дизайн", "сюжет"]),
        ("doc", &["research", "doc", "text", "текст"]),
    ];
    task.tags.iter().find_map(|tag| {
        let tag = tag.to_lowercase();
        KNOWN.iter().find(|(_, words)| words.iter().any(|w| tag.contains(w))).map(|(art, _)| *art)
    })
}

/// The priority in a word and a colour; nothing for a task without one.
pub fn priority(t: &Theme, level: i64, on_paper: bool) -> Option<El> {
    let color = match level {
        3.. => if on_paper { t.paper_danger } else { t.danger },
        2 => if on_paper { t.paper_warn } else { t.warn },
        1 => if on_paper { t.ink_muted } else { t.muted },
        _ => return None,
    };
    let name = store::PRIORITIES.iter().find(|(v, _)| *v == level.min(3)).map_or("", |(_, n)| n);
    Some(tag(t, name, color).label(format!("Priority: {name}")))
}

/// The bar over the tasks: how they are shown, what is shown, the field that makes one.
pub fn toolbar(s: &State, t: &Theme) -> El {
    let part = |view: TaskView, id: &str, name: &str| segment(t, &format!("task-view:{id}"), name, s.task_view == view).on_press(move |s: &mut State| s.set_task_view(view));
    let views = segments(t, "View").key("task-views")
        .child(part(TaskView::Board, "board", "Board")).child(part(TaskView::List, "list", "List")).child(part(TaskView::Timeline, "timeline", "Timeline")).child(part(TaskView::Milestones, "milestones", "Milestones"));
    // A milestone shows every task it has, so nothing narrows it.
    if s.task_view == TaskView::Milestones {
        return row().key("task-bar").w_full().pb(10.0).child(views);
    }
    let only = TaskOnly::ALL.iter().find(|(o, ..)| *o == s.task_only).map_or("", |(_, _, n)| n);
    let filter = menu_button(s, t, "task-filter", if s.task_only == TaskOnly::All { "Filter" } else { only }, "Which tasks are shown", false);
    let sort = menu_button(s, t, "task-sort", "Sort", "The order of the tasks", false);
    let mut bar = row().key("task-bar").w_full().pb(10.0).gap(10.0).items_center().flex_wrap().child(views);
    // Narrow the tasks to one tag; a second press shows everything again.
    if !s.tags.is_empty() {
        let mut chips = row().key("tag-filter").role("group").label("Show one tag").gap(5.0).items_center().flex_wrap();
        for g in &s.tags {
            let (name, on) = (g.name.clone(), s.tag_filter.as_ref() == Some(&g.name));
            chips = chips.child(tag_chip(t, &g.name, g.color).key(format!("filter:{}", g.name)).role("button").label(format!("Show only {} ({} tasks)", g.name, g.tasks))
                .checked(on).focusable(true).hot(t).focus_ring(2.0, 2.0, t.focus).opacity(if on || s.tag_filter.is_none() { 1.0 } else { 0.4 })
                .on_press(move |s: &mut State| s.set_tag_filter(Some(name.clone()))));
        }
        bar = bar.child(chips.child(el().key("tags-edit").role("button").label("Edit tags").help("Rename, recolour or delete tags").focusable(true)
            .h(22.0).px(6.0).center().hover_fill(t.selected).focus_ring(2.0, 2.0, t.focus)
            .child(icon(icons::PENCIL, (7.0, 7.0), 1.5, t.muted))
            .on_press(|s: &mut State| s.open_tag_editor())));
    }
    bar.child(spacer()).child(filter).child(sort)
}

/// The field and the button that make a task, at the right of the page's name.
pub fn new_task(s: &State, t: &Theme) -> Vec<El> {
    let column = s.new_status.and_then(|v| store::TASK_STATUSES.iter().find(|(id, _)| *id == v)).map(|(_, n)| format!("New task in {n}"));
    let field = boxed_input(t, &s.new_title, "record-new", "New task", column.as_deref().unwrap_or("New task"))
        .on_edit(|s: &mut State| &mut s.new_title)
        .on_submit(|s: &mut State, tx| s.add_record(tx));
    let duck = choice(t, "duck-open".to_string(), "Rubber duck", false).role("button").h(34.0)
        .help("Say or type an idea and get tasks from it").on_press(|s: &mut State| s.ask_duck());
    let focus = choice(t, "focus-open".to_string(), "Focus", false).role("button").h(34.0).help("One task on the screen, with a timer").on_press(|s: &mut State| s.open_focus());
    let add = new_button(t, "record-add", "New task")
        .on_press_tx(|s: &mut State, tx: &mut Tx| if s.new_title.text.trim().is_empty() { tx.focus("record-new", true) } else { s.add_record(tx) });
    vec![focus, duck, in_box(t, field).w(if t.window.0 < 1100.0 { 180.0 } else { 260.0 }), add]
}

pub fn filter_menu(s: &State, t: &Theme) -> El {
    menu(t, "task-filter", "Which tasks are shown", rune::Align::End, TaskOnly::ALL.iter().map(|&(only, id, name)| {
        Item::new(format!("task-only:{id}"), name, move |s, _| s.task_only = only).mark(s.task_only == only)
    }).collect())
}

pub fn sort_menu(s: &State, t: &Theme) -> El {
    menu(t, "task-sort", "The order of the tasks", rune::Align::End, TaskSort::ALL.iter().map(|&(by, id, name)| {
        Item::new(format!("task-sort:{id}"), name, move |s, _| s.task_sort = by).mark(s.task_sort == by)
    }).collect())
}

/// A box that marks a task done.
pub fn check(t: &Theme, key: String, name: &str, done: bool, on_paper: bool) -> El {
    let ground = if on_paper { t.paper_inset } else { t.bg };
    el().key(key).role("checkbox").label(format!("Done: {name}")).checked(done).focusable(true)
        .size(18.0, 18.0).center().cut(if done { t.accent } else { ground }, if done { t.accent } else if on_paper { t.ink_muted } else { t.line }).hot(t).focus_ring(2.0, 2.0, t.focus)
        .children(done.then(|| icon(icons::TICK, (7.0, 5.0), 1.5, on_accent(t))))
}

/// The page: the bar, and the tasks as a board, a list or a timeline.
pub fn page(s: &State, t: &Theme) -> El {
    let inner = match s.task_view {
        TaskView::Board => board(s, t),
        TaskView::List => list(s, t),
        TaskView::Timeline => timeline(s, t),
        TaskView::Milestones => super::goals::page(s, t),
    };
    col().grow(1.0).h_full().min_w(0.0).child(toolbar(s, t)).child(inner)
}

/// The board: one column per status, a card per task. A card opens its task; its arrows move
/// it to the next column.
fn board(s: &State, t: &Theme) -> El {
    let last = store::TASK_STATUSES.len() - 1;
    let room = shell::content_width(s, t);
    let wide = (COLUMN * 4.0 + 36.0).max(room);
    let colors = status_colors(t);
    let mut columns = row().key("board").w(wide).h_full().gap(12.0);
    for (i, (status, name)) in store::TASK_STATUSES.into_iter().enumerate() {
        let tasks: Vec<_> = s.board_tasks().filter(|x| x.status == status).collect();
        let mut cards = col().w_full().gap(8.0).py(10.0).px(2.0);
        // While a card is held over another column, its ghost stands where it would land:
        // the columns are ordered by priority, then by age.
        let moved = s.dragging.as_deref().and_then(|id| s.tasks.iter().find(|x| x.id == id)).filter(|x| s.drop_status == Some(status) && x.status != status);
        let landing = |task: &Task| col().key("card-landing").a11y_hidden().w_full().px(12.0).py(10.0).gap(4.0).opacity(0.6).cut(t.selected, t.accent)
            .child(text(task.title.clone()).font(t.strong).color(t.text).w_full().wrap_anywhere().max_lines(3))
            .child(text(format!("moves to {name}")).font(t.small).color(t.muted));
        let mut landed = false;
        for task in &tasks {
            if let Some(m) = moved.filter(|m| !landed && s.task_sort == TaskSort::Priority && (m.priority, &task.created_at) > (task.priority, &m.created_at)) {
                cards = cards.child(landing(m));
                landed = true;
            }
            cards = cards.child(card(s, t, task, i > 0, i < last));
        }
        if let Some(m) = moved.filter(|_| !landed) {
            cards = cards.child(landing(m));
        } else if tasks.is_empty() {
            cards = cards.child(if status == "done" {
                col().w_full().pt(40.0).gap(12.0).items_center().child(sprites::opossum(3.0)).child(text("No completed tasks").font(t.body).color(t.violet))
            } else {
                el().w_full().px(4.0).child(text("Nothing here.").font(t.body).color(t.muted))
            });
        }
        let target = s.drop_status == Some(status) && s.dragging.is_some();
        let line = if target { t.accent } else { t.line_dim };
        columns = columns.child(col().key(format!("column:{status}")).role("list").label(format!("{name}, {} tasks", tasks.len()))
            .grow(1.0).w(0.0).min_w(0.0).h_full()
            .fill(if target { t.panel.alpha(0.7) } else { t.panel.alpha(0.0) })
            .on_payload_hover(move |s: &mut State, hover: &PayloadHover, _| match hover.phase() {
                PayloadHoverPhase::Leave => if s.drop_status == Some(status) { s.drop_status = None },
                _ => {
                    s.drop_status = Some(status);
                    track(s, hover);
                }
            })
            .on_payload_drop_as(move |s: &mut State, card: &CardDrag, _, _| s.drop_task(&card.0, status))
            .child(row().w_full().h(40.0).px(2.0).gap(10.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], line)
                .child(el().size(12.0, 12.0).fill(colors[i % colors.len()]))
                .child(text(name.to_string()).font(t.card).color(t.title))
                .child(text(tasks.len().to_string()).key(format!("column-count:{status}")).font(t.body).color(t.muted))
                .child(spacer())
                .child(el().key(format!("column-add:{status}")).role("button").label(format!("New task in {name}")).help(format!("New task in {name}")).focusable(true)
                    .size(28.0, 28.0).center().hover_fill(t.selected).focus_ring(2.0, 0.0, t.focus)
                    .child(icon(icons::PLUS, (5.0, 5.0), 2.0, t.text))
                    .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                        s.new_status = Some(status);
                        tx.focus("record-new", true);
                    })))
            .child(col().key(format!("column-scroll:{status}")).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(cards).scroll_bar_styled(bars(t, false))));
    }
    // The forest stands behind the foot of the columns, where the window is tall enough.
    let trees = (t.window.1 >= 780.0).then(|| el().pin(Some(0.0), None, Some(0.0), Some(0.0)).child(shell::treeline(t)));
    let board = if wide > room { col().key("board-scroll").w_full().h_full().scroll_x().child(columns).scroll_bar_styled(bars(t, false).horizontal()) } else { columns };
    el().w_full().grow(1.0).min_h(0.0).children(trees).child(el().w_full().h_full().child(board))
}

fn card(s: &State, t: &Theme, task: &Task, left_on: bool, right_on: bool) -> El {
    let done = task.status == "done";
    let arrow = |key: String, path: &'static str, help: &str, on: bool| el().key(key).role("button").label(help.to_string()).help(help.to_string()).focusable(on)
        .disabled(!on).opacity(if on { 1.0 } else { 0.25 })
        .size(22.0, 22.0).center().hover_fill(t.selected).focus_ring(2.0, 0.0, t.focus)
        .child(icon(path, (3.0, 5.0), 2.0, t.muted));
    let (open, left, right) = (task.id.clone(), task.id.clone(), task.id.clone());
    let mut marks = row().w_full().gap(5.0).items_center().flex_wrap();
    if task.milestone {
        marks = marks.child(tag(t, "Milestone", t.good));
    }
    if !task.blocked.is_empty() && !done {
        marks = marks.child(tag(t, "Blocked", t.danger).key(format!("card-blocked:{}", task.id)).help(task.blocked.clone()));
    }
    marks = marks.children(priority(t, task.priority, false));
    for name in &task.tags {
        marks = marks.child(tag_chip(t, name, s.tag_color(name)));
    }
    let subs: Vec<&Task> = s.subtasks(&task.id).collect();
    let subs_done = subs.iter().filter(|sub| sub.status == "done").count();
    let spread = s.open_cards.contains(&task.id);
    let mut body = col().w_full().px(12.0).py(10.0).gap(7.0);
    let title = row().key(format!("card:{}", task.id)).role("button").label(format!("Open {}", task.title)).focusable(true)
        .grow(1.0).w(0.0).min_w(0.0).focus_ring(2.0, 2.0, t.focus)
        .child(text(task.title.clone()).font(t.strong).color(if done { t.muted } else { t.text }).w_full().wrap_anywhere().max_lines(3))
        .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, open.clone()), tx));
    body = body.child(row().w_full().gap(10.0).items_start()
        .children(art(task).map(|art| sprite(art, 24.0, t.scale)))
        .child(title));
    if task.milestone || task.priority > 0 || !task.tags.is_empty() || !task.blocked.is_empty() {
        body = body.child(marks);
    }
    if !subs.is_empty() {
        let toggle = task.id.clone();
        let full = subs_done as f32 / subs.len() as f32;
        body = body.child(row().key(format!("card-subs:{}", task.id)).role("button").label(format!("Subtasks: {subs_done} of {} done", subs.len())).help(if spread { "Hide the subtasks" } else { "Show the subtasks" })
            .expanded(spread).focusable(true).w_full().h(24.0).gap(8.0).items_center().hover_fill(t.selected).focus_ring(2.0, 0.0, t.focus)
            .child(text(format!("{subs_done}/{}", subs.len())).font(t.mono_small).color(t.muted))
            .child(row().grow(1.0).h(6.0).fill(t.line_dim).child(el().w_full().max_w(10_000.0).grow(full.max(0.001)).w(0.0).h_full().fill(t.accent)).child(el().grow((1.0 - full).max(0.001)).w(0.0)))
            .child(icon(if spread { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN }, (5.0, 3.0), 1.5, t.muted))
            .on_press(move |s: &mut State| if !s.open_cards.remove(&toggle) { s.open_cards.insert(toggle.clone()); }));
        if spread {
            for sub in &subs {
                let sub_done = sub.status == "done";
                let (id, go, next) = (sub.id.clone(), sub.id.clone(), if sub_done { "todo" } else { "done" });
                body = body.child(row().w_full().gap(8.0).items_center()
                    .child(check(t, format!("card-sub-check:{}", sub.id), &sub.title, sub_done, false).on_press(move |s: &mut State| s.set_status(Kind::Task, &id, next)))
                    .child(row().key(format!("card-sub:{}", sub.id)).role("link").label(format!("Open {}", sub.title)).focusable(true).grow(1.0).w(0.0).min_w(0.0).hover_fill(t.selected).focus_ring(2.0, 0.0, t.focus)
                        .child(text(sub.title.clone()).font(t.body).color(if sub_done { t.muted } else { t.text }).truncate())
                        .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, go.clone()), tx))));
            }
        }
    }
    let foot = row().w_full().h(22.0).gap(8.0).items_center()
        .child(text(format!("#{}", task.number)).key(format!("card-number:{}", task.id)).font(t.mono_small).color(t.muted))
        .children(task.due_date.as_deref().map(|d| due(t, d, &s.today, done)))
        .child(spacer())
        .child(arrow(format!("card-left:{}", task.id), icons::CHEVRON_LEFT, "Move to the column on the left", left_on).on_press(move |s: &mut State| s.move_task(&left, -1)))
        .child(arrow(format!("card-right:{}", task.id), icons::CHEVRON_RIGHT, "Move to the column on the right", right_on).on_press(move |s: &mut State| s.move_task(&right, 1)));
    // The whole card can be dragged to another column; a plain press still opens it.
    let (drag_id, start_id, lift_title, press_id) = (task.id.clone(), task.id.clone(), task.title.clone(), task.id.clone());
    let lifted = s.dragging.as_deref() == Some(task.id.as_str());
    body.key(format!("card-box:{}", task.id)).cut(t.panel, t.line_dim).hover_brightness(1.14)
        .opacity(if lifted { 0.45 } else { 1.0 })
        // A press anywhere on the card opens the task, not only on its title.
        .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, press_id.clone()), tx))
        .drag_payload(CardDrag(drag_id)).drag_preview_label(task.title.clone())
        .on_payload_drag_start(move |s: &mut State, _, _| {
            s.lift(&lift_title, None);
            s.dragging = Some(start_id.clone());
        })
        .on_payload_drag_end(|s: &mut State, _, _| {
            s.dragging = None;
            s.drop_status = None;
            s.drop_ghost();
        })
        .child(foot)
}

/// The tasks as a table: one line each, subtasks set in under their task.
fn list(s: &State, t: &Theme) -> El {
    let rows: Vec<&Task> = s.board_tasks().flat_map(|task| std::iter::once(task).chain(s.subtasks(&task.id))).collect();
    let roomy = shell::content_width(s, t) > 820.0;
    let mut table = col().key("task-table").role("list").label("Tasks").w_full();
    if rows.is_empty() {
        table = table.child(empty(t, "tasks-none", if s.tasks.is_empty() { "No tasks yet" } else { "No task fits the filter" }, "Type a title into the field above and press Return.", false));
    }
    let colors = status_colors(t);
    for task in rows {
        let done = task.status == "done";
        let (id, go, next) = (task.id.clone(), task.id.clone(), if done { "todo" } else { "done" });
        let at = store::TASK_STATUSES.iter().position(|(v, _)| *v == task.status).unwrap_or(0);
        let mut line = row().key(format!("record:{}", task.id)).role("button").label(format!("Open {}", task.title)).focusable(true)
            .grow(1.0).min_w(0.0).h(40.0).px(8.0).gap(12.0).items_center().hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, go.clone()), tx))
            .child(el().w(34.0).child(text(format!("#{}", task.number)).font(t.mono_small).color(t.muted)))
            .child(el().grow(1.0).min_w(0.0).child(text(task.title.clone()).font(if task.parent.is_none() { t.strong } else { t.body }).color(if done { t.muted } else { t.text }).truncate()));
        if roomy {
            line = line.child(row().gap(4.0).children(task.tags.iter().take(3).map(|name| tag_chip(t, name, s.tag_color(name)))))
                .child(row().w(66.0).children(priority(t, task.priority, false)));
        }
        line = line.child(row().w(96.0).children(task.due_date.as_deref().map(|d| due(t, d, &s.today, done))))
            .child(row().w(86.0).gap(8.0).items_center().child(el().size(10.0, 10.0).fill(colors[at % colors.len()])).child(text(store::TASK_STATUSES[at].1).font(t.small).color(t.muted)));
        table = table.child(row().w_full().pl(if task.parent.is_some() { 38.0 } else { 12.0 }).gap(8.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.line_dim.alpha(0.5))
            .child(check(t, format!("task-check:{}", task.id), &task.title, done, false).on_press(move |s: &mut State| s.set_status(Kind::Task, &id, next)))
            .child(line));
    }
    let inner = col().key("task-table-scroll").w_full().grow(1.0).min_h(0.0).py(4.0).scroll(ScrollSpec { stick_bottom: false }).child(table).scroll_bar_styled(bars(t, false));
    col().w_full().grow(1.0).min_h(0.0).child(t.frame(t.line_dim, t.panel, inner))
}

/// The timeline: the tasks that have a due date on a line of days, a bar from the day a task
/// was made to the day it is due, milestones as filled marks, today as a column.
fn timeline(s: &State, t: &Theme) -> El {
    const DAY: f32 = 12.0;
    const NAMES: f32 = 264.0;
    let line = s.timeline();
    let frame = |inner: El| col().w_full().grow(1.0).min_h(0.0).child(t.frame(t.line_dim, t.panel, inner));
    if line.rows.is_empty() {
        return frame(col().w_full().grow(1.0).center()
            .child(empty(t, "timeline-empty", "Nothing is dated yet", "Give a task a due date and it stands on the timeline; a milestone is a task marked \"Milestone\".", false)));
    }
    let width = line.days as f32 * DAY;
    // The head: a label at every Monday, the day of the month, and the month where it changes.
    let store_day = |offset: i64| s.day_of(&line.start, offset);
    let mut head = row().w(width).h(34.0);
    let mut at = 0;
    while at < line.days {
        let (date, weekday) = store_day(at);
        let to_monday = (7 - weekday) % 7;
        if to_monday > 0 {
            head = head.child(el().w(to_monday.min(line.days - at) as f32 * DAY));
            at += to_monday;
            continue;
        }
        let label = if date.get(8..10).is_some_and(|d| d <= "07") || at < 7 { format!("{}-{}", &date[5..7], &date[8..10]) } else { date[8..10].to_string() };
        head = head.child(el().w(7.0 * DAY).h_full().border_sides([0.0, 0.0, 0.0, 2.0], t.line_dim).pl(4.0).items_center().child(text(label).font(t.small).color(t.muted)));
        at += 7;
    }
    let mut names = col().w(NAMES).child(el().h(34.0).pl(8.0).items_center().child(text("TASK").font(t.small).color(t.muted)));
    let mut tracks = col().w(width).child(head);
    for (task, made, due) in &line.rows {
        let done = task.status == "done";
        let late = !done && *due < line.today;
        let color = if done { t.muted } else if late { t.danger } else { t.text };
        let open = task.id.clone();
        names = names.child(row().key(format!("timeline:{}", task.id)).role("button").label(format!("Open {}", task.title)).focusable(true)
            .w_full().h(34.0).px(8.0).gap(8.0).items_center().hover_fill(t.selected).focus_ring(2.0, -2.0, t.accent_hi)
            .child(text(format!("#{}", task.number)).font(t.small).color(t.muted))
            .child(text(task.title.clone()).font(t.body).color(color).truncate())
            .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, open.clone()), tx)));
        // The bar ends in the due day; a milestone is one tall filled mark on its day.
        let bar = if task.milestone {
            row().w_full().h_full().items_center().child(el().w(*due as f32 * DAY))
                .child(el().key(format!("milestone:{}", task.id)).size(DAY, 22.0).fill(if done { t.muted } else { t.accent }).border(1.0, t.line_dim))
                .child(text(task.due_date.clone().unwrap_or_default()).font(t.small).color(t.muted).ml(6.0))
        } else {
            row().w_full().h_full().items_center().child(el().w(*made as f32 * DAY))
                .child(el().w((*due - *made + 1) as f32 * DAY).h(11.0).fill(if done { t.line_dim } else { color }))
                .child(text(if late { format!("late {}", task.due_date.clone().unwrap_or_default()) } else { task.due_date.clone().unwrap_or_default() }).font(t.small).color(if late { t.danger } else { t.muted }).ml(6.0))
        };
        tracks = tracks.child(el().w(width).h(34.0).border_sides([1.0, 0.0, 0.0, 0.0], t.line_dim).child(bar));
    }
    // Today: one column through every row.
    let today = (0..line.days).contains(&line.today).then(|| el().key("timeline-today").a11y_hidden().pin(Some(line.today as f32 * DAY), Some(0.0), None, Some(0.0)).w(DAY).fill(t.accent_hi.alpha(0.3)));
    let chart = row().key("timeline").role("list").label(format!("Timeline, {} tasks", line.rows.len())).padding(16.0)
        .child(names.border_sides([0.0, 2.0, 0.0, 0.0], t.line_dim))
        .child(el().w(width).child(tracks).children(today));
    let mut foot = String::from("The marked column is today. A bar runs from the day a task was made to its due date.");
    if line.undated > 0 {
        foot.push_str(&format!(" {} open tasks have no due date and are not shown.", line.undated));
    }
    frame(col().w_full().grow(1.0).min_h(0.0)
        .child(col().key("timeline-scroll").w_full().grow(1.0).min_h(0.0).scroll_xy().child(chart).scroll_bars_xy_styled(bars(t, false), bars(t, false).horizontal()))
        .child(text(foot).key("timeline-foot").font(t.small).color(t.muted).px(16.0).py(8.0).w_full().wrap_anywhere()))
}
