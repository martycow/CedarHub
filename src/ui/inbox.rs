//! The Inbox: what AI clients and AI tools propose, and the two buttons that decide.

use std::path::Path;

use rune::{El, ScrollSpec, TextEdit, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;

use super::kit::{button, caption, empty, tag};
use super::record::line;
use super::shell;
use super::sprites::sprite;
use super::theme::{Cut, Theme};
use super::view::{bars, decorated};
use crate::app::State;
use crate::store::Action;

/// Reads the proposals again, at the right of the page's name.
pub fn head(t: &Theme) -> Vec<El> {
    vec![button(t, "inbox-refresh", "Refresh", false, false).help("Read the proposals again").on_press(|s: &mut State| s.refresh_inbox())]
}

/// Whether the page is one calm place: nothing waits.
pub fn alone(s: &State) -> bool {
    s.proposals.is_empty()
}

fn art(action: Action) -> &'static str {
    match action {
        Action::NewTask => "tasks",
        Action::NewBlock | Action::EditBlock => "block",
    }
}

fn when(at: &str) -> String {
    at.replace('T', " ").replace('Z', " UTC")
}

/// The proposals, oldest first.
pub fn list(s: &State, t: &Theme) -> El {
    let mut list = col().key("inbox-list").role("list").label("Proposals").w_full().gap(2.0).padding(8.0);
    for p in &s.proposals {
        let (here, id) = (s.proposal.as_ref() == Some(&p.id), p.id.clone());
        let short = match p.action {
            Action::NewTask => "New task",
            Action::NewBlock => "New block",
            Action::EditBlock => "Edit of a block",
        };
        list = list.child(line(t, here, row().key(format!("proposal:{}", p.id)).role("button").label(format!("{}: {}", p.action.label(), p.title)).focusable(true)
            .w_full().min_h(52.0).px(8.0).gap(10.0).items_center().focus_ring(2.0, -2.0, t.focus)
            .child(sprite(art(p.action), 16.0, t.scale))
            .child(col().grow(1.0).min_w(0.0).gap(3.0)
                .child(text(p.title.clone()).font(if here { t.strong } else { t.body }).color(t.text).truncate())
                .child(text(format!("{short}, {}", p.source)).font(t.small).color(t.muted).truncate()))
            .on_press(move |s: &mut State| s.select_proposal(&id))));
    }
    let inner = col().key("inbox-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false));
    col().key("tree-panel").w(s.settings.tree_width as f32).h_full().child(t.frame(t.line_dim, t.panel, inner))
}

/// One proposal: who sent it, what it would do, its text and, for a block edit, the text it
/// would replace. Apply and Reject are the only things that act on it.
pub fn panel(s: &State, t: &Theme) -> El {
    let Some(p) = s.open_proposal() else {
        let (title, about) = if s.root.is_none() { ("No project yet", "Choose a project folder first.") } else { ("Nothing is waiting", "AI tools leave tasks and blocks here, and so does an AI client connected through the MCP server (Settings). They change nothing until you apply them.") };
        let inner = col().w_full().grow(1.0).child(col().w_full().grow(1.0).center().child(empty(t, "inbox-none", title, about, true))).child(shell::treeline(t));
        return col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.paper, inner));
    };
    let block = s.proposal_block(p);
    let head = row().w_full().min_h(54.0).px(16.0).gap(10.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
        .child(tag(t, p.action.label(), t.paper_violet))
        .child(spacer())
        .child(button(t, "proposal-reject", "Reject", false, true).help("Drop this proposal; nothing else changes").on_press(|s: &mut State| s.reject_proposal()))
        .child(button(t, "proposal-apply", "Apply", true, true).help("Do what the proposal asks").on_press(|s: &mut State| s.apply_proposal()));
    let effect = match (p.action, block) {
        (Action::NewTask, _) => "Apply adds a task with this title and these notes.".to_string(),
        (Action::NewBlock, _) => "Apply adds a design block with this title and text.".to_string(),
        (Action::EditBlock, Some(b)) => format!("Apply replaces the text of the block \"{}\" as version {}. The earlier versions stay in its history.", b.title, b.version + 1),
        (Action::EditBlock, None) => "The block of this proposal is gone.".to_string(),
    };
    let mut about = col().w_full().px(22.0).pt(16.0).pb(14.0).gap(8.0)
        .child(text(p.title.clone()).key("proposal-title").font(t.heading).color(if t.dark_paper { t.title } else { t.ink }).w_full().wrap_anywhere().max_lines(3))
        .child(text(format!("From {} (as the client names itself), {}", p.source, when(&p.created_at))).key("proposal-source").font(t.small).color(t.ink_muted).w_full().wrap_anywhere())
        .child(text(effect).key("proposal-effect").font(t.body).color(t.ink).w_full().wrap_anywhere());
    if !p.note.is_empty() {
        about = about.child(col().w_full().px(12.0).py(8.0).fill(t.paper_inset).border_sides([0.0, 0.0, 0.0, 3.0], t.paper_violet)
            .child(text(format!("Its reason: {}", p.note)).key("proposal-note").font(t.body).color(t.ink).w_full().wrap_anywhere()));
    }
    if let (Some(b), Some(base)) = (block, p.base_version)
        && b.version != base
    {
        about = about.child(row().w_full().gap(8.0).child(el().mt(5.0).size(8.0, 8.0).fill(t.paper_warn))
            .child(el().grow(1.0).min_w(0.0).child(text(format!("The block changed after this was proposed (v{base} then, v{} now). Compare the texts before applying.", b.version))
                .key("proposal-stale").font(t.body).color(t.ink).w_full().wrap_anywhere())));
    }

    // Read-only texts: no edit handler.
    let pane = |key: &str, title: String, edit: &TextEdit, color| {
        let field = text_input(edit, t.body).key(key.to_string()).label(format!("{title} (read-only)")).color(t.ink).w_full().caret(t.accent_hi, t.focus.alpha(0.45));
        col().grow(1.0).min_w(0.0).min_h(0.0).gap(6.0)
            .child(row().gap(8.0).items_center().child(el().size(8.0, 8.0).fill(color)).child(caption(t, &title, t.ink_muted)))
            .child(col().key(format!("{key}-scroll")).w_full().grow(1.0).min_h(0.0).px(12.0).py(10.0).cut(t.paper_inset, t.edge)
                .scroll(ScrollSpec { stick_bottom: false }).child(decorated(field, edit, Path::new(""), t, s)).scroll_bar_styled(bars(t, true)))
    };
    let beside = shell::content_width(s, t) - s.settings.tree_width as f32 >= 620.0;
    let mut texts = if beside { row() } else { col() }.w_full().grow(1.0).min_h(0.0).px(22.0).gap(14.0);
    let place = |pane: El| if beside { pane.w(0.0).h_full() } else { pane.h(0.0).w_full() };
    if let (Action::EditBlock, Some(b)) = (p.action, block) {
        texts = texts.child(place(pane("proposal-now", format!("Now (v{})", b.version), &s.proposed_now, t.ink_muted)));
    }
    texts = texts.child(place(pane("proposal-text", "Proposed".to_string(), &s.proposed, t.paper_good)));
    let inner = col().w_full().grow(1.0).min_h(0.0).child(head).child(about).child(texts)
        .child(row().w_full().px(22.0).py(10.0).child(text("Written by an AI client. It is shown as text only; nothing in it is run.").font(t.small).color(t.ink_muted).w_full().wrap_anywhere()));
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.paper, inner))
}
