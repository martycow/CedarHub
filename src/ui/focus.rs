//! The focus screen: one task, its goal and its steps, a timer, and nothing else.

use rune::{El, ScrollSpec, TextStyle, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;

use super::dialog::{Dialog, close, gap, paper, words};
use super::kit::{button, caption, choice, icon_button, in_box};
use super::icons::{self, icon};
use super::overview::due;
use super::sprites::sprite;
use super::tasks::check;
use super::theme::{Cut, Theme, snap_size};
use super::view::bars;
use crate::app::State;
use crate::focus::{ROUNDS, spoken};
use crate::store::Kind;

pub fn screen(s: &State, t: &Theme) -> El {
    let (Some(focus), Some(task)) = (&s.focus, s.focus_task()) else { return el() };
    let running = focus.since.is_some();
    let top = row().w_full().gap(10.0).items_center()
        .child(sprite("focus", 24.0, t.scale)).child(caption(t, "Focus", t.muted))
        .child(spacer())
        .child(button(t, "focus-day", "Finish the day...", false, false).help("What you did today goes into the dev log").on_press(|s: &mut State| s.ask_day()))
        .child(button(t, "focus-leave", "Leave", false, false).help("Back to the project. A running timer goes on in the top bar.").on_press(|s: &mut State| s.focus_hide()));
    let step = |key: &str, name: &str, art: &'static str, by: i32| icon_button(t, key, name, icon(art, (3.0, 5.0), 2.0, t.text), false).on_press(move |s: &mut State| s.focus_step(by));
    let head = row().w_full().gap(12.0).items_center()
        .child(step("focus-prev", "The task before", icons::CHEVRON_LEFT, -1))
        .child(col().grow(1.0).w(0.0).min_w(0.0).gap(4.0).items_center()
            .child(text(task.title.clone()).key("focus-title").font(t.display).color(t.title).max_lines(3).align(rune::Align::Center))
            .child(row().gap(12.0).items_center().child(text(format!("#{}", task.number)).font(t.mono_small).color(t.muted)).children(task.due_date.as_deref().map(|d| due(t, d, &s.today, false)))))
        .child(step("focus-next", "The next task", icons::CHEVRON_RIGHT, 1));

    // The digits are the pixel face at four times its grid.
    let size = snap_size(if t.window.1 < 720.0 { 66.0 } else { 99.0 }, t.scale);
    let digits = TextStyle { size, line_height: size * 1.2, ..t.mono };
    let part = focus.spent().as_secs_f32() / focus.length().as_secs_f32().max(1.0);
    let bar = row().w_full().h(10.0).fill(t.line_dim).child(el().grow(part.max(0.0001)).w(0.0).h_full().fill(t.accent)).child(el().grow((1.0 - part).max(0.0001)).w(0.0));
    let fresh = focus.spent().is_zero() && !running;
    let mut lengths = row().key("focus-lengths").role("radiogroup").label("Length of the round").focus_group().gap(6.0);
    for minutes in ROUNDS {
        lengths = lengths.child(choice(t, format!("focus-minutes:{minutes}"), &format!("{minutes} min"), focus.minutes == minutes).disabled(!fresh).opacity(if fresh || focus.minutes == minutes { 1.0 } else { 0.45 })
            .on_press(move |s: &mut State| s.focus_minutes(minutes)));
    }
    let main = if running { "Pause" } else if focus.over() { "One more round" } else if fresh { "Start" } else { "Go on" };
    let timer = col().w_full().px(24.0).py(18.0).gap(14.0).items_center().cut(t.panel, t.line_dim)
        .child(text(focus.left()).key("focus-left").role("timer").label(format!("{} left", focus.left())).font(digits).color(if running { t.accent } else { t.text }))
        .child(bar).child(lengths)
        .child(row().gap(10.0).items_center()
            .child(button(t, "focus-toggle", main, true, false).autofocus().on_press(|s: &mut State| s.focus_toggle()))
            .children((!fresh).then(|| button(t, "focus-again", "Start over", false, false).help("The time so far is kept").on_press(|s: &mut State| s.focus_again())))
            .child(button(t, "focus-done", "Task is done", false, false).on_press(|s: &mut State| s.focus_done())));

    let notes = task.notes_md.trim();
    let about = (!notes.is_empty()).then(|| paper(t, "focus-notes".to_string(), (t.window.1 * 0.2).clamp(90.0, 200.0), super::read::page(s, t, notes, std::path::Path::new(""))));
    let subs: Vec<_> = s.subtasks(&task.id).collect();
    let steps = (!subs.is_empty()).then(|| col().w_full().gap(6.0).child(caption(t, "Steps", t.muted)).children(subs.into_iter().map(|sub| {
        let done = sub.status == "done";
        let (id, next) = (sub.id.clone(), if done { "todo" } else { "done" });
        row().w_full().gap(10.0).items_center()
            .child(check(t, format!("focus-step:{}", sub.id), &sub.title, done, false).on_press(move |s: &mut State| s.set_status(Kind::Task, &id, next)))
            .child(el().grow(1.0).min_w(0.0).child(text(sub.title.clone()).font(t.body).color(if done { t.muted } else { t.text }).truncate()))
    })));
    let all = s.store.as_ref().and_then(|x| x.focus_on(&task.id).ok()).unwrap_or(0);
    let total = (all > 0).then(|| text(format!("{} on this task so far", spoken(all))).key("focus-total").font(t.small).color(t.muted));
    let inner = col().w_full().max_w(680.0).gap(18.0).child(head).child(timer).children(total.map(|w| row().w_full().justify_center().child(w))).children(steps).children(about);
    col().key("focus").role("main").label("Focus").grow(1.0).h_full().min_w(0.0).fill(t.bg).px(20.0).pt(14.0)
        .child(top)
        .child(col().key("focus-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
            .child(col().w_full().items_center().py(if t.window.1 < 720.0 { 12.0 } else { 36.0 }).child(inner)).scroll_bar_styled(bars(t, false)))
}

/// The timer in the top bar, while its screen is hidden.
pub fn chip(s: &State, t: &Theme) -> Option<El> {
    let focus = s.focus.as_ref().filter(|f| !f.shown)?;
    let task = s.focus_task()?;
    let running = focus.since.is_some();
    Some(row().key("focus-chip").role("button").label(format!("Focus: {} left, {}", focus.left(), task.title)).help(format!("Back to the focus on \"{}\"", task.title)).focusable(true)
        .h(34.0).px(9.0).gap(8.0).items_center().cut(t.bar, if running { t.accent } else { t.line_dim }).hot(t).focus_ring(2.0, 2.0, t.focus)
        .child(sprite("focus", 16.0, t.scale)).child(text(focus.left()).font(t.mono).color(if running { t.accent } else { t.muted }))
        .on_press(|s: &mut State| s.open_focus()))
}

/// The end of the day: what goes into the dev log, and words of one's own.
pub fn day(s: &State, t: &Theme) -> El {
    let there = s.root.as_ref().is_some_and(|r| r.size(&s.day_file()).is_some());
    let h = (t.window.1 - 440.0).clamp(120.0, 340.0);
    let own = text_input(&s.day_words, t.body).key("day-words").label("Your words about the day").color(t.ink).placeholder("What went well, what got in the way, what is next (optional)".to_string(), t.ink_muted)
        .w_full().min_h(66.0).caret(t.accent_hi, t.focus.alpha(0.45)).on_edit(|s: &mut State| &mut s.day_words).autofocus();
    let found = if s.day_text.trim().is_empty() { words(t, "No time in focus, no task done and no commit today yet. Your own words can still be written.", t.ink_muted).key("day-none") } else { super::read::page(s, t, &s.day_text, std::path::Path::new("")) };
    let body = col().w_full().gap(12.0).child(in_box(t, own).w_full()).child(paper(t, "day-text".to_string(), h, found));
    let about = if there { format!("A section is added at the end of {}. What stands there stays as it is.", s.day_file().display()) } else { format!("A new note is made: {}.", s.day_file().display()) };
    Dialog::new("Finish the day", "log", 640.0).about(about).held().open(t, |s: &mut State| s.prompt_cancel(), body,
        vec![close(t, "Cancel"), gap(), button(t, "day-write", "Write into the dev log", true, false).on_press(|s: &mut State| s.day_write())])
}

/// The files an export would write, each with what happens to it.
pub fn export(s: &State, t: &Theme) -> El {
    use crate::exports::Fate;
    let Some(plan) = &s.export else { return el() };
    let mut list = col().key("export-files").role("list").label("Files").w_full().gap(2.0);
    for (rel, _, fate) in &plan.files {
        let color = match fate { Fate::New => t.good, Fate::Update => t.info, Fate::Same => t.muted, Fate::Foreign => t.danger };
        list = list.child(row().w_full().min_h(28.0).px(6.0).gap(12.0).items_center()
            .child(el().grow(1.0).min_w(0.0).child(text(crate::workspace::slashed(rel)).font(t.body).color(t.text).truncate_head()))
            .child(text(fate.label()).font(t.small).color(color)));
    }
    let mut body = col().w_full().gap(12.0).child(super::dialog::well(t, "export-scroll", (t.window.1 - 380.0).clamp(120.0, 420.0), list));
    let foreign = plan.foreign();
    if foreign > 0 {
        body = body.child(words(t, format!("{foreign} of the files are not as CedarHub wrote them: somebody changed them by hand, or they were there before. Write replaces them."), t.danger).key("export-foreign").role("alert"));
    }
    if !plan.changes() {
        body = body.child(words(t, "Every file is up to date. There is nothing to write.", t.muted).key("export-same"));
    }
    let go = button(t, "export-write", if foreign > 0 { "Replace and write" } else { "Write" }, true, false).on_press(|s: &mut State| s.export_write());
    Dialog::new(if plan.unity { "Export to Unity" } else { "Export" }, if plan.unity { "unity" } else { "doc" }, 720.0).name("Export").about(plan.about.clone()).held()
        .open(t, |s: &mut State| s.prompt_cancel(), body, vec![close(t, if plan.changes() { "Cancel" } else { "Close" }).autofocus(), gap(), super::dialog::when(plan.changes(), go)])
}
