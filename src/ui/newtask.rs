//! The dialog of a new task.

use rune::{El, TextEdit, col, el, row, text, text_input};

use super::dialog::{Dialog, close, gap, words};
use super::icons::{self, icon};
use super::kit::{boxed_input, button, caption, choice, icon_button, in_box, tag_chip};
use super::theme::{Cut, Theme};
use super::overview::status_colors;
use crate::app::State;
use crate::store;

pub fn dialog(s: &State, t: &Theme) -> El {
    let new = &s.new_task;
    let part = |name: &str, inner: El| col().w_full().gap(7.0).child(caption(t, name, t.muted)).child(inner);
    let field = |edit: &TextEdit, key: &str, label: &str, hint: &str| boxed_input(t, edit, key, label, hint);
    let title = field(&new.title, "new-task-title", "Title", "What has to be done").autofocus()
        .on_edit(|s: &mut State| &mut s.new_task.title)
        .on_submit(|s: &mut State, tx| s.new_task_create(false, tx));
    let notes = text_input(&new.notes, t.body).key("new-task-notes").label("Notes").color(t.ink).placeholder("Notes (Markdown), if there is more to say".to_string(), t.ink_muted)
        .w_full().min_h(if t.window.1 < 720.0 { 44.0 } else { 88.0 }).caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(|s: &mut State| &mut s.new_task.notes);
    let colors = status_colors(t);
    let mut status = row().role("radiogroup").label("Status").focus_group().gap(5.0).items_center().flex_wrap();
    for (i, (value, name)) in store::TASK_STATUSES.into_iter().enumerate() {
        let on = new.status == value;
        status = status.child(choice(t, format!("new-task-status:{value}"), name, on).gap(6.0).children(on.then(|| el().size(8.0, 8.0).fill(colors[i % colors.len()])))
            .on_press(move |s: &mut State| s.new_task.status = value));
    }
    let mut level = row().role("radiogroup").label("Priority").focus_group().gap(5.0).items_center().flex_wrap();
    for (value, name) in store::PRIORITIES {
        level = level.child(choice(t, format!("new-task-priority:{value}"), name, new.priority == value).on_press(move |s: &mut State| s.new_task.priority = value));
    }
    let due = field(&new.due, "new-task-due", "Due date", "YYYY-MM-DD").on_edit(|s: &mut State| &mut s.new_task.due).on_submit(|s: &mut State, tx| s.new_task_create(false, tx));
    let due = row().key("due-box").w_full().gap(6.0).items_center().child(in_box(t, due).grow(1.0))
        .child(icon_button(t, "due-calendar", "Calendar: pick the due date", icon(icons::CLOCK, (7.0, 7.0), 2.0, t.text), false).on_press(|s: &mut State| s.open_calendar()));
    let tag = field(&new.tag, "new-task-tag", "Tag: type one and press Return, or press one below", "+ Tag, then Return")
        .on_edit(|s: &mut State| &mut s.new_task.tag)
        .on_submit(|s: &mut State, tx| { s.new_task_tag_typed(); tx.focus("new-task-tag", false); });
    let mut tags = row().key("new-task-tags").role("group").label("Tags").w_full().gap(6.0).items_center().flex_wrap();
    for (name, on) in s.new_task_tags() {
        let press = name.clone();
        tags = tags.child(row().key(format!("new-task-tag:{name}")).role("checkbox").label(format!("Tag {name}")).checked(on).focusable(true).gap(4.0).items_center().hot(t).focus_ring(2.0, 2.0, t.focus)
            .opacity(if on { 1.0 } else { 0.55 })
            .child(tag_chip(t, &name, s.tag_color(&name)))
            .children(on.then(|| icon(icons::TICK, (7.0, 5.0), 1.5, t.accent)))
            .on_press(move |s: &mut State| s.new_task_tag(&press)));
    }
    let goals = s.new_task_goals();
    let under = (!goals.is_empty()).then(|| {
        let mut line = row().role("radiogroup").label("Milestone").focus_group().gap(5.0).items_center().flex_wrap()
            .child(choice(t, "new-task-goal:none".to_string(), "None", new.goal.is_none()).on_press(|s: &mut State| s.new_task.goal = None));
        for (id, name) in goals.into_iter().take(12) {
            let pick = id.clone();
            line = line.child(choice(t, format!("new-task-goal:{id}"), &name, new.goal.as_ref() == Some(&id)).max_w(260.0).on_press(move |s: &mut State| s.new_task.goal = Some(pick.clone())));
        }
        part("Milestone", line)
    });
    let half = |inner: El| col().grow(1.0).w(0.0).min_w(250.0).child(inner);
    let body = col().w_full().gap(16.0)
        .child(in_box(t, title).w_full()).child(in_box(t, notes).w_full())
        .children(new.error.as_ref().map(|why| words(t, why.clone(), t.danger).key("new-task-error").role("alert")))
        .child(row().w_full().gap(18.0).items_start().flex_wrap().child(half(part("Status", status))).child(half(part("Priority", level))))
        .child(row().w_full().gap(18.0).items_start().flex_wrap().child(half(part("Due", due))).child(half(part("Tags", col().w_full().gap(8.0).child(in_box(t, tag).w_full()).child(tags)))))
        .children(under);
    Dialog::new("New task", "tasks", 700.0).held().open(t, |s: &mut State| s.prompt_cancel(), body, vec![
        close(t, "Cancel").help("What is typed stays here until CedarHub closes"), gap(),
        text("Cmd+Return creates").font(t.small).color(t.muted),
        button(t, "new-task-open", "Create and open", false, false).on_press_tx(|s: &mut State, tx| s.new_task_create(true, tx)),
        button(t, "new-task-create", "Create", true, false).on_press_tx(|s: &mut State, tx| s.new_task_create(false, tx)),
    ])
}
