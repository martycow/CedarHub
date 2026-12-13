//! The Dialogues section: the list, the open dialogue as a tree, as a graph or being played,
//! and the open line.

use rune::{Align, El, ScrollSpec, Tx, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;

use super::icons::{self, icon};
use super::kit::{Item, boxed_input, button, caption, choice, danger_button, empty, icon_button, in_box, menu, more_button, new_button, segment, segments, small_button, tag};
use super::record::line;
use super::shell;
use super::theme::{Cut, Theme};
use super::view::bars;
use crate::app::State;
use crate::dialogue::{self, Node, View, changes_of, short, tests_of, tree};

/// The width of the open line beside the tree.
const SIDE: f32 = 340.0;
/// How far an answer stands in, and how deep that goes on.
const STEP: f32 = 22.0;
const DEEP: usize = 12;

pub fn head(s: &State, t: &Theme) -> Vec<El> {
    let field = boxed_input(t, &s.talk.name, "talk-new", "New dialogue", "New dialogue")
        .on_edit(|s: &mut State| &mut s.talk.name).on_submit(|s: &mut State, tx| { s.add_talk(); tx.focus("node-text", true); });
    let add = new_button(t, "talk-add", "New dialogue")
        .on_press_tx(|s: &mut State, tx: &mut Tx| if s.talk.name.text.trim().is_empty() { tx.focus("talk-new", true) } else { s.add_talk(); tx.focus("node-text", true) });
    let mut out = vec![in_box(t, field).w(if t.window.0 < 1100.0 { 170.0 } else { 240.0 }), add];
    if !s.talk.list.is_empty() {
        out.insert(0, button(t, "talk-export", "Export...", false, false).help("Every dialogue as JSON, with a script that reads it. Shows the files first.").on_press(|s: &mut State| s.export_talk()));
    }
    out
}

pub fn more_menu(s: &State, t: &Theme) -> El {
    let armed = s.armed == "talk";
    menu(t, "talk-more", "The dialogue", Align::End, vec![
        Item::new("talk-rename", "Rename...", |s, tx| {
            s.talk.rename = s.talk.dialogue().map(|d| rune::TextEdit::new(&d.name));
            tx.focus("talk-rename-field", true);
        }),
        Item::new("talk-delete", if armed { "Delete it with every line" } else { "Delete the dialogue..." }, |s, _| if s.second_press("talk") { s.delete_talk() } else {
            s.menu = Some("talk-more".to_string());
            s.say_again("the dialogue");
        }).danger(),
    ])
}

/// Whether the list gives its room to the open dialogue.
pub fn narrow(s: &State, t: &Theme) -> bool {
    shell::content_width(s, t) < 980.0
}

pub fn list(s: &State, t: &Theme) -> El {
    let mut list = col().key("talk-list").role("list").label("Dialogues").w_full().gap(2.0).padding(8.0);
    for d in &s.talk.list {
        let (id, here) = (d.id, Some(d.id) == s.talk.open);
        list = list.child(line(t, here, row().key(format!("talk:{}", d.name)).role("button").label(d.name.clone()).focusable(true).w_full().h(38.0).px(8.0).items_center().focus_ring(2.0, -2.0, t.focus)
            .child(el().grow(1.0).min_w(0.0).child(text(d.name.clone()).font(if here { t.strong } else { t.body }).color(t.text).truncate()))
            .on_press(move |s: &mut State| s.open_talk(id))));
    }
    let inner = col().key("talks-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false));
    col().key("tree-panel").w(s.settings.tree_width as f32).h_full().child(t.frame(t.line_dim, t.panel, inner))
}

pub fn panel(s: &State, t: &Theme) -> El {
    let Some(d) = s.talk.dialogue() else {
        let words = if s.root.is_none() { "Choose a project folder first." } else { "A dialogue is a tree: lines somebody says, and answers the player picks. Conditions decide what comes. Type a name above." };
        let inner = col().w_full().grow(1.0).center().child(empty(t, "talks-none", "No dialogues yet", words, false));
        return col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.panel, inner));
    };
    let title = match &s.talk.rename {
        Some(edit) => row().gap(8.0).items_center().child(in_box(t, boxed_input(t, edit, "talk-rename-field", "Name of the dialogue", "Name")
            .on_edit(|s: &mut State| match &mut s.talk.rename { Some(e) => e, None => &mut s.scratch }).on_submit(|s: &mut State, _| s.rename_talk())).w(220.0))
            .child(button(t, "talk-rename-ok", "Save", true, false).on_press(|s: &mut State| s.rename_talk()))
            .child(button(t, "talk-rename-no", "Cancel", false, false).on_press(|s: &mut State| s.talk.rename = None)),
        None => row().min_w(0.0).child(text(d.name.clone()).key("talk-title").font(t.heading).color(t.title).truncate()),
    };
    let part = |view: View, id: &str, name: &str| segment(t, &format!("talk-view:{id}"), name, s.talk.view == view).on_press(move |s: &mut State| s.set_talk_view(view));
    let top = row().w_full().px(14.0).py(10.0).gap(10.0).items_center().flex_wrap().border_sides([0.0, 0.0, 1.0, 0.0], t.line_dim)
        .child(title).child(spacer())
        .child(segments(t, "View").child(part(View::Tree, "tree", "Tree")).child(part(View::Graph, "graph", "Graph")).child(part(View::Play, "play", "Play")))
        .child(more_button(s, t, "talk-more", "Rename or delete the dialogue", false));
    let picks = narrow(s, t).then(|| row().w_full().px(14.0).pt(8.0).gap(6.0).flex_wrap().children(s.talk.list.iter().map(|x| {
        let id = x.id;
        choice(t, format!("talk:{}", x.name), &x.name, Some(id) == s.talk.open).on_press(move |s: &mut State| s.open_talk(id))
    })));
    let body = match s.talk.view {
        View::Tree => lines(s, t),
        View::Graph => graph(s, t),
        View::Play => play(s, t),
    };
    let inner = col().w_full().grow(1.0).min_h(0.0).child(top).children(picks).child(body);
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.panel, inner))
}

/// The tree of lines, and the open line beside it.
fn lines(s: &State, t: &Theme) -> El {
    let nodes = &s.talk.nodes;
    let mut list = col().key("nodes").role("tree").label("Lines of the dialogue").w_full().gap(2.0).padding(12.0);
    for (n, depth) in tree(nodes) {
        list = list.child(node(s, t, n, depth));
    }
    list = list.child(if nodes.is_empty() {
        col().w_full().items_center().child(empty(t, "nodes-none", "Nothing is said yet", "Begin with a line.", false)).child(button(t, "node-first", "+ Line", true, false).on_press_tx(|s: &mut State, tx| { s.add_node(false, false); tx.focus("node-text", true); }))
    } else {
        el()
    });
    let mut left = col().grow(1.0).w(0.0).min_w(0.0).h_full();
    if s.talk.jumping {
        left = left.child(row().key("jump-hint").w_full().px(14.0).py(8.0).gap(12.0).items_center().fill(t.selected)
            .child(el().grow(1.0).min_w(0.0).child(text("Press the line it leads to.").font(t.body).color(t.text)))
            .child(button(t, "jump-cancel", "Cancel", false, false).h(28.0).px(10.0).on_press(|s: &mut State| s.talk.jumping = false)));
    }
    left = left.child(col().key("nodes-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false))).children(troubles(s, t));
    let room = shell::content_width(s, t) - if narrow(s, t) { 0.0 } else { s.settings.tree_width as f32 + 14.0 };
    match s.talk.picked() {
        None => row().w_full().grow(1.0).min_h(0.0).child(left),
        Some(n) if room >= 620.0 || s.talk.jumping => row().w_full().grow(1.0).min_h(0.0).child(left).children((!s.talk.jumping || room >= 620.0).then(|| side(s, t, n, Some(if room >= 900.0 { SIDE + 40.0 } else { SIDE })))),
        Some(n) => row().w_full().grow(1.0).min_h(0.0).child(side(s, t, n, None)),
    }
}

/// What is wrong, the first lines of it; a press opens the line.
fn troubles(s: &State, t: &Theme) -> Option<El> {
    if s.talk.issues.is_empty() {
        return None;
    }
    let mut list = col().key("talk-issues").role("list").label("What to look at").w_full().px(8.0).py(8.0).gap(1.0).border_sides([1.0, 0.0, 0.0, 0.0], t.line_dim);
    for (i, (id, words)) in s.talk.issues.iter().take(4).enumerate() {
        let id = *id;
        let name = s.talk.nodes.iter().find(|n| n.id == id).map(|n| short(&n.text)).filter(|w| !w.is_empty()).unwrap_or_else(|| "A line".to_string());
        // What only the game can set is a thing to know, not a mistake.
        let color = if words.starts_with("asks for") { t.muted } else { t.danger };
        list = list.child(row().key(format!("talk-issue:{i}")).role("button").label(format!("{name}: {words}")).focusable(true).w_full().min_h(26.0).px(8.0).gap(8.0).items_center().hover_fill(t.selected).focus_ring(2.0, -1.0, t.focus)
            .child(el().size(7.0, 7.0).fill(color)).child(el().grow(1.0).min_w(0.0).child(text(format!("{name}: {words}")).font(t.small).color(color).w_full().wrap_anywhere()))
            .on_press(move |s: &mut State| s.pick_node(id)));
    }
    let more = s.talk.issues.len().saturating_sub(4);
    Some(list.children((more > 0).then(|| el().px(8.0).child(text(format!("{more} more")).font(t.small).color(t.muted)))))
}

fn node(s: &State, t: &Theme, n: &Node, depth: usize) -> El {
    let (id, here) = (n.id, s.talk.node == Some(n.id));
    // The open line shows what is being typed.
    let live = |at: usize, kept: &str| if here { s.talk.fields[at].text.clone() } else { kept.to_string() };
    let (speaker, words, needs, does) = (live(0, &n.speaker), live(1, &n.text), live(2, &n.needs), live(3, &n.does));
    let bad = s.talk.issues.iter().any(|(x, w)| *x == id && !w.starts_with("asks for"));
    let mut body = col().grow(1.0).w(0.0).min_w(0.0).gap(4.0);
    if !n.choice && !speaker.trim().is_empty() {
        body = body.child(text(speaker).font(t.small).color(t.violet).truncate());
    }
    body = body.child(if words.trim().is_empty() { text(if n.choice { "An empty answer" } else { "An empty line" }).font(t.body).color(t.muted) } else { text(words).font(if n.choice { t.strong } else { t.body }).color(t.text) }.w_full().wrap_anywhere().max_lines(3));
    let to = n.jump.and_then(|j| s.talk.nodes.iter().find(|x| x.id == j));
    if !needs.trim().is_empty() || !does.trim().is_empty() || to.is_some() {
        body = body.child(row().w_full().gap(6.0).items_center().flex_wrap()
            .children((!needs.trim().is_empty()).then(|| tag(t, &format!("if {}", needs.trim()), if tests_of(&needs).is_ok() { t.warn } else { t.danger })))
            .children((!does.trim().is_empty()).then(|| tag(t, does.trim(), if changes_of(&does).is_ok() { t.good } else { t.danger })))
            .children(to.map(|to| tag(t, &format!("to: {}", short(&to.text)), t.info))));
    }
    let mark = if n.choice { el().size(9.0, 9.0).mt(6.0).fill(t.accent) } else { el().size(9.0, 9.0).mt(6.0).border(2.0, t.line) };
    row().key(format!("node:{id}")).role("treeitem").label(format!("{}: {}", if n.choice { "Answer" } else { "Line" }, short(&n.text))).focusable(true).checked(here)
        .w_full().pl(10.0 + depth.min(DEEP) as f32 * STEP).pr(12.0).py(7.0).gap(10.0).items_start()
        .fill(if here { t.selected } else { t.panel.alpha(0.0) }).hover_fill(t.selected).border_sides([0.0, 0.0, 0.0, 3.0], if bad { t.danger } else if here { t.accent } else { t.accent.alpha(0.0) }).focus_ring(2.0, -2.0, t.focus)
        .child(mark).child(body)
        .on_press(move |s: &mut State| s.pick_node(id))
}

/// The speakers of the project's dialogues.
pub fn speaker_menu(s: &State, t: &Theme) -> El {
    let now = s.talk.fields[0].text.clone();
    menu(t, "talk-speaker", "Speaker", Align::End, s.talk.speakers.iter().map(|name| {
        let pick = name.clone();
        Item::new(format!("speaker:{name}"), name.clone(), move |s, _| {
            s.talk.fields[0] = rune::TextEdit::new(&pick);
            s.keep_node();
        }).mark(*name == now)
    }).collect())
}

/// The open line: who says what, when it comes, what it changes, what follows.
fn side(s: &State, t: &Theme, n: &Node, width: Option<f32>) -> El {
    let part = |name: &str, inner: El| col().w_full().gap(6.0).child(caption(t, name, t.ink_muted)).child(inner);
    let kind = row().role("radiogroup").label("What it is").focus_group().gap(6.0)
        .child(choice(t, "node-kind:line".to_string(), "Line", !n.choice).on_press(|s: &mut State| s.turn_node(false)))
        .child(choice(t, "node-kind:choice".to_string(), "Answer of the player", n.choice).on_press(|s: &mut State| s.turn_node(true)));
    let single = |at: usize, key: &str, label: &str, hint: &str| boxed_input(t, &s.talk.fields[at], key, label, hint).on_edit(move |s: &mut State| &mut s.talk.fields[at]).on_submit(|s: &mut State, _| s.keep_node());
    let speaker = row().w_full().gap(6.0).items_center().child(in_box(t, single(0, "node-speaker", "Speaker", "Who says it")).grow(1.0))
        .children((!s.talk.speakers.is_empty()).then(|| more_button(s, t, "talk-speaker", "Pick a speaker", true)));
    let said = text_input(&s.talk.fields[1], t.body).key("node-text").label("Text").color(t.ink).placeholder(if n.choice { "What the player can answer" } else { "What is said" }.to_string(), t.ink_muted).w_full().min_h(66.0)
        .caret(t.accent_hi, t.focus.alpha(0.45)).on_edit(|s: &mut State| &mut s.talk.fields[1]);
    // A condition or an effect that cannot be read says so while it is typed.
    let note = |key: &str, error: Option<String>, hint: &str| text(error.clone().unwrap_or_else(|| hint.to_string())).key(key.to_string()).font(t.small).color(if error.is_some() { t.paper_danger } else { t.ink_muted }).w_full().wrap_anywhere();
    let needs = col().w_full().gap(5.0).child(in_box(t, single(2, "node-needs", "Comes when", "always")).w_full())
        .child(note("node-needs-note", tests_of(&s.talk.fields[2].text).err(), "has_key && trust >= 2 || !met_guard"));
    let does = col().w_full().gap(5.0).child(in_box(t, single(3, "node-does", "Changes", "nothing")).w_full())
        .child(note("node-does-note", changes_of(&s.talk.fields[3].text).err(), "has_key, trust += 1, !angry, gold = 5"));
    let to = n.jump.and_then(|j| s.talk.nodes.iter().find(|x| x.id == j));
    let follow = match to {
        Some(to) => {
            let go = to.id;
            row().w_full().gap(6.0).items_center().child(choice(t, "node-jump-go".to_string(), &format!("{} ", short(&to.text)), false).role("link").max_w(210.0).on_press(move |s: &mut State| s.pick_node(go)))
                .child(button(t, "node-jump-off", "Take off", false, true).h(28.0).px(10.0).on_press(|s: &mut State| s.set_jump(None)))
        }
        None => row().child(button(t, "node-jump", "Lead to another line...", false, true).h(30.0).px(10.0).help("For a question asked again, or ways that meet").on_press(|s: &mut State| s.talk.jumping = true)),
    };
    let add = |key: &str, label: &str, choice: bool, beside: bool| button(t, key, label, false, true).h(30.0).px(10.0).on_press_tx(move |s: &mut State, tx| { s.add_node(choice, beside); tx.focus("node-text", true); });
    let adds = row().w_full().gap(6.0).flex_wrap().child(add("node-add-line", "+ Line after", false, false)).child(add("node-add-choice", "+ Answer after", true, false)).child(add("node-add-beside", if n.choice { "+ Answer beside" } else { "+ Line beside" }, n.choice, true));
    let step = |key: &str, name: &str, art: &'static str, size: (f32, f32)| icon_button(t, key, name, icon(art, size, 2.0, t.ink), true);
    let armed = s.armed == "node";
    let below = dialogue::under(&s.talk.nodes, Some(n.id)).count();
    let moves = row().w_full().gap(6.0).items_center()
        .child(step("node-up", "Move up", icons::CHEVRON_UP, (5.0, 3.0)).on_press(|s: &mut State| s.move_node(-1)))
        .child(step("node-down", "Move down", icons::CHEVRON_DOWN, (5.0, 3.0)).on_press(|s: &mut State| s.move_node(1)))
        .child(step("node-out", "Stand beside the line it follows", icons::CHEVRON_LEFT, (3.0, 5.0)).on_press(|s: &mut State| s.shift_node(false)))
        .child(step("node-in", "Follow the line above it", icons::CHEVRON_RIGHT, (3.0, 5.0)).on_press(|s: &mut State| s.shift_node(true)))
        .child(spacer())
        .child(danger_button(t, "node-delete", if armed && below > 0 { "Delete with what follows" } else if armed { "Delete it" } else { "Delete" }, true).on_press(|s: &mut State| if s.second_press("node") { s.delete_node() } else { s.say_again("the line and what stands under it") }));
    let mut inner = col().w_full().padding(16.0).gap(14.0)
        .child(row().w_full().items_center().child(kind).child(spacer()).child(icon_button(t, "node-close", "Close", icons::art(icons::CROSS, 1.5, t.ink), true).on_press(|s: &mut State| { s.keep_node(); s.talk.node = None; })));
    if !n.choice {
        inner = inner.child(part("Speaker", speaker));
    }
    inner = inner.child(part("Text", in_box(t, said).w_full())).child(adds)
        .child(part("Comes when", needs)).child(part("Changes", does)).child(part("Leads to", follow)).child(moves)
        .child(text(format!("Key: {}", n.key())).key("node-key").font(t.mono_small).color(t.ink_muted));
    // Leaving the fields keeps what was typed.
    let outer = col().key("node-side").h_full().min_w(0.0).fill(t.paper).border_sides([0.0, 0.0, 0.0, 1.0], t.edge)
        .on_focus_within_change(|s: &mut State, within, _| if !within { s.keep_node() })
        .child(col().key("node-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(inner).scroll_bar_styled(bars(t, true)));
    match width { Some(w) => outer.w(w), None => outer.grow(1.0) }
}

fn graph(s: &State, t: &Theme) -> El {
    let mut style = super::read::diagram_style(t).min_scale(0.5);
    (style.max_width, style.surface, style.surface_border) = (1600.0, t.paper, t.paper);
    let drawn = if s.talk.nodes.is_empty() {
        empty(t, "talk-graph-none", "Nothing is said yet", "Add lines in the tree first.", true)
    } else {
        match rune_mermaid::try_render(&dialogue::diagram(&s.talk.nodes), &style) {
            Ok(drawn) => col().key("talk-graph").role("img").label("The dialogue as a graph").child(drawn),
            Err(e) => super::dialog::words(t, format!("The graph cannot be drawn: {e}"), t.paper_danger).key("talk-graph-error"),
        }
    };
    col().key("talk-graph-scroll").w_full().grow(1.0).min_h(0.0).fill(t.paper).padding(14.0).scroll_xy().child(drawn).scroll_bars_xy_styled(bars(t, true), bars(t, true).horizontal())
}

/// The dialogue as the player meets it, with the variables it starts from.
fn play(s: &State, t: &Theme) -> El {
    let Some(play) = &s.talk.play else { return el() };
    let mut said = col().key("play-said").role("log").label("What was said").w_full().gap(10.0);
    for (who, words, answer) in &play.said {
        let line = col().max_w(520.0).px(14.0).py(9.0).gap(3.0).cut(if *answer { t.selected } else { t.bar }, if *answer { t.accent } else { t.line_dim })
            .children((!who.is_empty()).then(|| text(who.clone()).font(t.small).color(t.violet))).child(text(if words.is_empty() { "..." } else { words }.to_string()).font(t.body).color(t.text).wrap_anywhere());
        said = said.child(if *answer { row().w_full().justify_end().child(line) } else { row().w_full().child(line) });
    }
    let mut answers = col().key("play-open").role("list").label("Answers").w_full().gap(6.0).pt(8.0);
    for (id, on) in &play.open {
        let (id, on) = (*id, *on);
        let Some(n) = s.talk.nodes.iter().find(|n| n.id == id) else { continue };
        let name = if n.text.is_empty() { "..." } else { &n.text };
        let mut answer = row().key(format!("play:{id}")).role("button").label(name.to_string()).focusable(on).disabled(!on).w_full().min_h(38.0).px(14.0).py(8.0).gap(10.0).items_center().cut(t.panel, if on { t.accent } else { t.line_dim }).opacity(if on { 1.0 } else { 0.55 })
            .child(el().size(9.0, 9.0).fill(if on { t.accent } else { t.line_dim })).child(el().grow(1.0).min_w(0.0).child(text(name.to_string()).font(t.strong).color(t.text).w_full().wrap_anywhere()))
            .children((!on).then(|| text(format!("needs {}", n.needs.trim())).font(t.small).color(t.muted)));
        if on {
            answer = answer.hot(t).focus_ring(2.0, 2.0, t.focus).on_press(move |s: &mut State| s.play_choose(id));
        }
        answers = answers.child(answer);
    }
    if play.open.iter().all(|(_, on)| !on) {
        answers = answers.child(text(if play.round { "It goes round for ever: stopped here." } else if play.said.is_empty() { "Nothing comes: no line at the start has a condition that holds." } else { "The dialogue ends here." }).key("play-end").font(t.body).color(if play.round { t.danger } else { t.muted }));
    }
    let names = s.talk_vars();
    let mut vars = col().key("play-vars").w_full().gap(8.0).child(caption(t, "Starts with", t.muted));
    for name in &names {
        let (start, now) = (s.talk.vars.get(name).copied().unwrap_or(0.0), play.vars.get(name).copied().unwrap_or(0.0));
        let step = |by: f64, sign: &str, word: &str| { let name = name.clone(); small_button(t, format!("play-{word}:{name}"), sign, &format!("{word} {name}")).on_press(move |s: &mut State| s.play_var(&name, start + by)) };
        vars = vars.child(row().w_full().gap(8.0).items_center()
            .child(el().grow(1.0).min_w(0.0).child(text(name.clone()).font(t.mono_small).color(t.text).truncate()))
            .children((now != start).then(|| text(format!("now {now}")).key(format!("play-now:{name}")).font(t.small).color(t.good)))
            .child(step(-1.0, "-", "less")).child(el().min_w(24.0).center().child(text(start.to_string()).key(format!("play-var:{name}")).font(t.mono_small).color(t.text))).child(step(1.0, "+", "more")));
    }
    if names.is_empty() {
        vars = vars.child(text("This dialogue uses no variables.").font(t.small).color(t.muted));
    }
    let again = row().child(button(t, "play-again", "From the start", false, false).on_press(|s: &mut State| s.play_talk()));
    let left = col().key("play-scroll").grow(1.0).w(0.0).min_w(0.0).h_full().padding(18.0).gap(8.0).scroll(ScrollSpec { stick_bottom: true }).child(said).child(answers).scroll_bar_styled(bars(t, false));
    row().w_full().grow(1.0).min_h(0.0).child(left)
        .child(col().w(250.0).h_full().padding(16.0).gap(16.0).border_sides([0.0, 0.0, 0.0, 1.0], t.line_dim).child(vars).child(again))
}
