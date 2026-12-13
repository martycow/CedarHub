//! Milestones: a card for each, with what it is for, how far it has come and what is in its way.

use rune::{El, ScrollSpec, Tx, col, el, row, spacer, text};
use rune_kit::ScrollBar;

use super::kit::{boxed_input, button, caption, choice, empty, in_box, tag};
use super::overview::due;
use super::shell;
use super::sprites::sprite;
use super::tasks::check;
use super::theme::{Cut, Theme};
use super::view::bars;
use crate::app::{Intent, State};
use crate::goals::{Goal, Why};
use crate::store::{Kind, Task};

/// The milestones under the bar of Tasks.
pub fn page(s: &State, t: &Theme) -> El {
    let goals = s.goals();
    let (open, closed): (Vec<&Goal>, Vec<&Goal>) = goals.iter().partition(|g| g.task.status != "done");
    let field = boxed_input(t, &s.goal_new, "goal-new", "New milestone", "New milestone, then Return")
        .on_edit(|s: &mut State| &mut s.goal_new).on_submit(|s: &mut State, _| s.add_goal());
    let mut list = col().key("goals").role("list").label("Milestones").w_full().gap(12.0).pb(16.0)
        .child(in_box(t, field).w_full().max_w(420.0));
    if goals.is_empty() {
        list = list.child(empty(t, "goals-none", "No milestones yet", "A milestone is a point the game has to reach: a demo, a vertical slice, a release. Put tasks under it and see what stands in its way.", false));
    }
    let wide = shell::content_width(s, t) >= 900.0;
    for g in open {
        list = list.child(card(s, t, g, wide));
    }
    if !closed.is_empty() {
        list = list.child(caption(t, "Reached", t.muted));
        for g in closed {
            let go = g.task.id.clone();
            list = list.child(row().key(format!("goal:{}", g.task.id)).role("button").label(format!("Open {}", g.task.title)).focusable(true)
                .w_full().h(40.0).px(14.0).gap(12.0).items_center().cut(t.panel, t.line_dim).hot(t).focus_ring(2.0, 2.0, t.focus)
                .child(sprite("flag", 16.0, t.scale))
                .child(el().grow(1.0).min_w(0.0).child(text(g.task.title.clone()).font(t.body).color(t.muted).truncate()))
                .child(text(format!("{} of {} tasks", g.done, g.tasks.len())).font(t.small).color(t.muted))
                .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, go.clone()), tx)));
        }
    }
    col().key("goals-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false))
}

fn card(s: &State, t: &Theme, g: &Goal, wide: bool) -> El {
    let (id, open) = (g.task.id.clone(), g.task.id.clone());
    let left = g.task.due_date.as_deref().and_then(|d| s.days_to(d));
    let left = left.map(|n| match n {
        0 => ("today".to_string(), t.warn),
        1 => ("1 day left".to_string(), t.warn),
        n if n < 0 => (format!("{} day{} late", -n, if n == -1 { "" } else { "s" }), t.danger),
        n => (format!("{n} days left"), t.muted),
    });
    let head = row().w_full().gap(12.0).items_center()
        .child(sprite("flag", 24.0, t.scale))
        .child(el().key(format!("goal:{}", g.task.id)).role("button").label(format!("Open {}", g.task.title)).help("Open the milestone: its goal is the first paragraph of its notes").focusable(true)
            .grow(1.0).w(0.0).min_w(0.0).focus_ring(2.0, 2.0, t.focus)
            .child(text(g.task.title.clone()).font(t.heading).color(t.title).truncate())
            .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, open.clone()), tx)))
        .children(g.task.due_date.as_deref().map(|d| due(t, d, &s.today, false)))
        .children(left.map(|(words, color)| text(words).font(t.strong).color(color)));
    let purpose = g.purpose();
    let purpose = if purpose.is_empty() {
        text("No goal is written yet. Open the milestone and say in its notes what has to be true when it is reached.").font(t.body).color(t.muted)
    } else {
        text(purpose).key(format!("goal-purpose:{}", g.task.id)).font(t.body).color(t.text).max_lines(4)
    }.w_full().wrap_anywhere();
    let full = if g.tasks.is_empty() { 0.0 } else { g.done as f32 / g.tasks.len() as f32 };
    let progress = row().w_full().gap(12.0).items_center().role("progressbar").label(format!("{} of {} tasks done", g.done, g.tasks.len()))
        .child(row().grow(1.0).h(10.0).fill(t.line_dim).child(el().grow(full.max(0.0001)).w(0.0).h_full().fill(t.accent)).child(el().grow((1.0 - full).max(0.0001)).w(0.0)))
        .child(text(format!("{}/{} tasks, {}%", g.done, g.tasks.len(), (full * 100.0).round())).key(format!("goal-progress:{}", g.task.id)).font(t.mono_small).color(t.muted));

    let mut way = col().w_full().gap(4.0).child(caption(t, "In the way", t.muted));
    for (task, why, words) in &g.way {
        let go = task.id.clone();
        let color = if *why == Why::Waiting { t.warn } else { t.danger };
        way = way.child(col().key(format!("goal-way:{}", task.id)).role("button").label(format!("Open {}: {}", task.title, why.label())).focusable(true)
            .w_full().px(8.0).py(5.0).gap(3.0).hover_fill(t.selected).focus_ring(2.0, -1.0, t.focus)
            .child(row().w_full().gap(8.0).items_center().child(tag(t, why.label(), color)).child(el().grow(1.0).min_w(0.0).child(text(task.title.clone()).font(t.strong).color(t.text).truncate())))
            .child(text(words.clone()).font(t.small).color(t.muted).w_full().wrap_anywhere())
            .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, go.clone()), tx)));
    }
    if g.way.is_empty() {
        let words = if g.tasks.is_empty() { "Nothing can be told before it has tasks." } else if g.ready() { "Nothing. Every task is done." } else { "Nothing is blocked or late." };
        way = way.child(el().px(8.0).child(text(words).font(t.body).color(t.muted)));
    }
    if g.ready() {
        let close = id.clone();
        way = way.child(row().pt(4.0).child(button(t, &format!("goal-close:{}", g.task.id), "Mark as reached", true, false).on_press(move |s: &mut State| s.set_status(Kind::Task, &close, "done"))));
    }

    let mut tasks = col().w_full().gap(1.0).child(el().pb(3.0).child(caption(t, "Tasks", t.muted)));
    let spread = s.open_cards.contains(&g.task.id);
    let shown = if spread { usize::MAX } else { 8 };
    for task in g.tasks.iter().take(shown) {
        tasks = tasks.child(line(t, task));
    }
    if g.tasks.len() > 8 {
        let toggle = id.clone();
        tasks = tasks.child(row().child(choice(t, format!("goal-more:{}", g.task.id), &if spread { "Show less".to_string() } else { format!("+{} more", g.tasks.len() - 8) }, false).role("button")
            .on_press(move |s: &mut State| if !s.open_cards.remove(&toggle) { s.open_cards.insert(toggle.clone()); })));
    }
    // The field opens under the card it was asked for on.
    tasks = tasks.child(match s.goal_task.as_ref().filter(|(goal, _)| *goal == g.task.id) {
        Some((_, edit)) => in_box(t, boxed_input(t, edit, "goal-task-new", "New task of the milestone", "New task, then Return")
            .on_edit(|s: &mut State| match &mut s.goal_task { Some((_, edit)) => edit, None => &mut s.scratch })
            .on_submit(|s: &mut State, _| s.add_goal_task())).w_full().mt(4.0),
        None => {
            let goal = id.clone();
            row().pt(4.0).child(button(t, &format!("goal-add:{}", g.task.id), "+ Task", false, false).h(28.0).px(10.0).on_press_tx(move |s: &mut State, tx: &mut Tx| {
                s.goal_task = Some((goal.clone(), rune::TextEdit::new("")));
                tx.focus("goal-task-new", true);
            }))
        }
    });
    let body = if wide {
        row().w_full().gap(28.0).items_start().child(col().grow(1.0).w(0.0).min_w(0.0).child(way)).child(col().grow(1.0).w(0.0).min_w(0.0).child(tasks))
    } else {
        col().w_full().gap(14.0).child(way).child(tasks)
    };
    col().key(format!("goal-card:{}", g.task.id)).role("group").label(g.task.title.clone()).w_full().px(18.0).pt(14.0).pb(16.0).gap(12.0).cut(t.panel, t.line_dim)
        .child(head).child(purpose).child(progress).child(body)
}

fn line(t: &Theme, task: &Task) -> El {
    let done = task.status == "done";
    let (id, go, next) = (task.id.clone(), task.id.clone(), if done { "todo" } else { "done" });
    row().w_full().pl(8.0).gap(8.0).items_center()
        .child(check(t, format!("goal-check:{}", task.id), &task.title, done, false).on_press(move |s: &mut State| s.set_status(Kind::Task, &id, next)))
        .child(row().key(format!("goal-task:{}", task.id)).role("link").label(format!("Open {}", task.title)).focusable(true)
            .grow(1.0).w(0.0).min_w(0.0).h(28.0).px(4.0).gap(8.0).items_center().hover_fill(t.selected).focus_ring(2.0, 0.0, t.focus)
            .child(el().shrink().min_w(0.0).child(text(task.title.clone()).font(t.body).color(if done { t.muted } else { t.text }).truncate()))
            .child(spacer())
            .children((task.status == "doing").then(|| text("In progress").font(t.small).color(t.warn)))
            .on_press_tx(move |s: &mut State, tx| s.request(Intent::Record(Kind::Task, go.clone()), tx)))
}

/// The milestones to pick from for the open task.
pub fn menu(s: &State, t: &Theme) -> El {
    use super::kit::Item;
    let now = s.task_draft.as_ref().and_then(|d| s.tasks.iter().find(|x| x.id == d.id)).and_then(|x| x.goal.clone());
    let mut items = vec![Item::new("goal-pick:none", "No milestone", |s, _| s.pick_goal(None)).mark(now.is_none())];
    for g in s.goals().into_iter().filter(|g| g.task.status != "done" || Some(&g.task.id) == now.as_ref()) {
        let id = g.task.id.clone();
        items.push(Item::new(format!("goal-pick:{}", g.task.id), g.task.title.clone(), move |s, _| s.pick_goal(Some(id.clone()))).mark(now.as_ref() == Some(&g.task.id)));
    }
    super::kit::menu(t, "task-goal", "Milestone of the task", rune::Align::Start, items)
}
