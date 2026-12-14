//! The project check, the second page of Stats: what is loose, by rule, each with a way there.

use rune::{El, ScrollSpec, col, el, row, spacer, text};
use rune_kit::ScrollBar;

use super::icons;
use super::kit::{button, empty, icon_button, small_button};
use super::overview::link;
use super::theme::{Cut, Theme};
use super::view::bars;
use crate::app::State;
use crate::check::{At, Checking, Finding, Report, Rule};
use crate::find::Ref;
use crate::store::Kind;

/// How many things are wrong and worth a look, in words.
pub fn summary(report: &Report) -> String {
    let wrong = report.wrong();
    let look = report.findings.len() - wrong;
    match (wrong, look) {
        (0, 0) => "Nothing is loose".to_string(),
        (0, n) => format!("{n} worth a look"),
        (n, 0) => format!("{n} to fix"),
        (n, m) => format!("{n} to fix, {m} worth a look"),
    }
}

fn kind(f: &Finding) -> &'static str {
    match &f.at {
        At::Mirror => "Folder",
        At::Board { map: true, .. } => "Map",
        At::Board { .. } => "Board",
        At::Ref(Ref::File(_)) => "File",
        At::Ref(Ref::Document(_)) => "GDD",
        At::Ref(Ref::Record(Kind::Task, _)) => "Task",
        At::Ref(Ref::Record(..)) => "Block",
    }
}

fn line(t: &Theme, f: &Finding) -> El {
    let (at, key) = (f.at.clone(), f.key.clone());
    let said = col().w(0.0).grow(1.0).min_w(0.0).gap(1.0)
        .child(text(f.what.clone()).font(t.strong).color(t.text).w_full().truncate())
        .children((!f.detail.is_empty()).then(|| text(f.detail.clone()).font(t.small).color(t.muted).w_full().wrap_anywhere()));
    row().w_full().gap(6.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], t.line_dim.alpha(0.6))
        .child(row().key(format!("check-open:{}", f.key)).role("button").label(format!("Open {}", f.what)).focusable(true).grow(1.0).w(0.0).min_w(0.0).px(8.0).py(7.0).gap(12.0).items_center()
            .hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(el().w(46.0).child(text(kind(f)).font(t.small).color(t.violet)))
            .child(said)
            .on_press_tx(move |s: &mut State, tx| s.check_open(&at, tx)))
        .child(icon_button(t, &format!("check-skip:{}", f.key), &format!("Not a problem: {}", f.what), icons::art(icons::CROSS, 1.5, t.muted), false).help("Not a problem: leave it out from now on").on_press(move |s: &mut State| s.check_skip(&key)))
}

fn group(s: &State, t: &Theme, report: &Report, rule: Rule) -> Option<El> {
    let all: Vec<&Finding> = report.of(rule).collect();
    if all.is_empty() {
        return None;
    }
    let whole = s.check.whole.contains(&rule);
    let shown = if whole { all.len() } else { Checking::FIRST.min(all.len()) };
    let more = all.len() - shown;
    Some(col().key(format!("check:{}", rule.id())).role("group").label(rule.title()).w_full().px(16.0).pt(12.0).pb(10.0).gap(6.0).cut(t.panel, t.line_dim)
        .child(row().w_full().gap(10.0).items_center()
            .child(el().size(10.0, 10.0).fill(if rule.wrong() { t.danger } else { t.warn }))
            .child(text(rule.title()).font(t.card).color(t.title))
            .child(text(all.len().to_string()).key(format!("check-count:{}", rule.id())).font(t.strong).color(t.muted)))
        .child(text(rule.advice()).font(t.small).color(t.muted).w_full().wrap_anywhere())
        .child(col().w_full().children(all[..shown].iter().map(|f| line(t, f))))
        .children((more > 0).then(|| row().child(small_button(t, format!("check-more:{}", rule.id()), &format!("{more} more"), &format!("Show {more} more: {}", rule.title())).on_press(move |s: &mut State| { s.check.whole.insert(rule); })))))
}

pub fn page(s: &State, t: &Theme) -> El {
    let working = s.check.answer.is_pending();
    let Some(report) = &s.check.report else {
        let (title, about) = match &s.check.error {
            Some(e) => ("The check did not work", e.as_str()),
            None => ("Looking through the project", "Links, pictures, tasks, blocks, documents and files."),
        };
        let inner = col().w_full().grow(1.0).center().child(empty(t, "check-waits", title, about, false));
        return col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.panel, inner));
    };
    let mut out = col().key("check").w_full().gap(12.0).pr(10.0).pb(12.0);
    out = out.child(row().w_full().gap(14.0).items_center().flex_wrap()
        .child(text(summary(report)).key("check-summary").font(t.card).color(t.title))
        .children(working.then(|| text("Looking again...").font(t.small).color(t.muted)))
        .child(spacer())
        .children((report.skipped > 0).then(|| button(t, "check-unskip", &format!("Show {} left out", report.skipped), false, false).help("The findings you marked as no problem come back").on_press(|s: &mut State| s.check_unskip()))));
    if let Some(e) = &s.check.error {
        out = out.child(text(e.clone()).font(t.body).color(t.danger).w_full().wrap_anywhere());
    }
    if report.findings.is_empty() {
        out = out.child(el().w_full().py(40.0).child(empty(t, "check-none", "Nothing is loose", "Every link and picture leads somewhere, and nothing is late.", false)));
    }
    out = out.children(Rule::ALL.into_iter().filter_map(|rule| group(s, t, report, rule)));
    out = out.children(report.notes.iter().map(|n| text(n.clone()).font(t.small).color(t.muted).w_full().wrap_anywhere()));
    col().grow(1.0).h_full().min_w(0.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(out).scroll_bar_styled(bars(t, false))
}

/// The line of the Overview that leads here; nothing before the first report.
pub fn line_of_overview(s: &State, t: &Theme) -> Option<El> {
    let report = s.check.report.as_ref()?;
    Some(row().key("game-check").w_full().px(18.0).py(8.0).gap(10.0).items_center().cut(t.panel, t.line_dim)
        .child(el().size(10.0, 10.0).fill(if report.wrong() > 0 { t.danger } else if report.findings.is_empty() { t.good } else { t.warn }))
        .child(text("Project check").font(t.strong).color(t.text))
        .child(el().w(0.0).grow(1.0).min_w(0.0).child(text(summary(report)).key("game-check-said").font(t.body).color(t.muted).truncate()))
        .children((!report.findings.is_empty()).then(|| link(t, "game-check-open", "Look").on_press(|s: &mut State| s.show_check(true)))))
}
