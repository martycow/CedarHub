//! The tools of `crate::workshop`: the terminal, the HTTP client, the script playground, and
//! the user's own scripts and macros.

use std::rc::Rc;

use rune::{Align, Color, El, Key, ScrollSpec, Span, TextStyle, Tx, WheelEvent, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;
use rune_psychoscript::{LogLevel, Palette};

use super::dialog::{pick, when, words};
use super::icons::{self, icon};
use super::kit::{Item, boxed_input, button, caption, empty, icon_button, in_box, menu, menu_button, segment, segments, small_button, tag, toggle};
use super::theme::{Cut as _, Theme};
use super::tools::{area, bar, copy_button, line_under, part, place, save_button, sheet, shown, two};
use super::view::{bars, busy};
use crate::app::{Busy, State};
use crate::bench::Tool;
use crate::http::{self, METHODS};
use crate::macros::{Lang, MAX_STEPS};
use crate::play::SAMPLES;
use crate::term::{Ink, Line, Look};
use crate::workshop::Pick;

pub fn page(s: &State, t: &Theme, room: f32) -> El {
    match s.bench.tool {
        Tool::Terminal => terminal(s, t),
        Tool::Http => web(s, t, room),
        Tool::Play => playground(s, t, room),
        _ => shelf(s, t, room),
    }
}

pub fn open_menu(s: &State, t: &Theme, id: &str) -> El {
    match id {
        "web-method" => menu(t, "web-method", "Method", Align::Start, METHODS.into_iter().map(|m| Item::new(format!("web-method:{m}"), m, move |s, _| s.web.method = m).mark(s.web.method == m)).collect()),
        "web-as" => {
            let copy = |key: &str, name: &str, make: fn(&http::Ask) -> String| Item::new(key, name, move |s: &mut State, tx: &mut Tx| match s.web.ask() { Ok(ask) => s.bench_copy("web-as", make(&ask), tx), Err(e) => s.web.error = e });
            menu(t, "web-as", "Copy the request", Align::End, vec![Item::head("With the secrets that are typed"), copy("web-as:curl", "As curl", http::Ask::curl), copy("web-as:csharp", "As C# for Unity", http::Ask::csharp)])
        }
        "play-open" => {
            let mut items = vec![Item::head("Samples")];
            items.extend(SAMPLES.iter().map(|(name, source)| Item::new(format!("play-sample:{name}"), *name, move |s, _| { crate::bench::refill(&mut s.play.source, source); s.play.name = None; s.play_typed(); })));
            let own: Vec<&String> = s.shelf.scripts.iter().filter(|n| Lang::of(n) == Some(Lang::Js)).take(12).collect();
            if !own.is_empty() { items.push(Item::head("Mine")); }
            items.extend(own.into_iter().map(|name| { let name = name.clone(); Item::new(format!("play-own:{name}"), name.clone(), move |s, _| s.run_script(&name)) }));
            menu(t, "play-open", "Open", Align::Start, items)
        }
        _ => {
            let mut items: Vec<Item> = Lang::ALL.into_iter().map(|l| Item::new(format!("shelf-new:{}", l.ext()), format!("{} script", l.label()), move |s, _| s.shelf_new(Some(l))).note(format!(".{}", l.ext()))).collect();
            items.push(Item::new("shelf-new:macro", "Macro", |s, _| s.shelf_new(None)));
            menu(t, "shelf-new", "Make", Align::End, items)
        }
    }
}

fn hex(v: u32) -> Color {
    rune::color::hex(&format!("#{v:06X}")).expect("six digits are a colour")
}

// ── Terminal ────────────────────────────────────────────────────────────────────────────────

/// The terminal is dark in every skin: programs choose their colours for a dark ground.
const GROUND: u32 = 0x14121F;
const PLAIN: u32 = 0xD9D4E7;
/// The sixteen colours programs go by, dim ones first.
const SIXTEEN: [u32; 16] = [
    0x3B3654, 0xF0717B, 0x7FD6A4, 0xF2C572, 0x7FA7F5, 0xC79BF2, 0x74D3E0, 0xC9C4DA,
    0x7D769C, 0xFF9AA2, 0xA6F0C4, 0xFFDF9E, 0xA9C6FF, 0xE0C2FF, 0xA5EEF7, 0xFFFFFF,
];

fn paint(ink: Ink, usual: u32, bold: bool) -> Color {
    hex(match ink {
        Ink::Usual => usual,
        // The font has one weight: bold is the bright one of a pair, as terminals did it once.
        Ink::Of(i @ 0..=7) if bold => SIXTEEN[i as usize + 8],
        Ink::Of(i @ 0..=15) => SIXTEEN[i as usize],
        Ink::Of(i @ 16..=231) => {
            let (n, step) = (i as u32 - 16, |v: u32| if v == 0 { 0 } else { 55 + 40 * v });
            step(n / 36) << 16 | step(n / 6 % 6) << 8 | step(n % 6)
        }
        Ink::Of(i) => (8 + 10 * (i as u32 - 232)) * 0x010101,
        Ink::Rgb(r, g, b) => (r as u32) << 16 | (g as u32) << 8 | b as u32,
    })
}

fn span(range: &std::ops::Range<usize>, look: &Look) -> Span {
    let bright = if look.bold && look.ink == Ink::Usual { 0xFFFFFF } else { PLAIN };
    let (mut ink, mut back) = (paint(look.ink, bright, look.bold), paint(look.back, GROUND, false));
    if look.inverse { std::mem::swap(&mut ink, &mut back); }
    let mut out = Span::new(range.start, range.end);
    out.color = Some(if look.dim { ink.alpha(0.6) } else { ink });
    if look.back != Ink::Usual || look.inverse { out.bg = Some(back); }
    if look.underline { out.underline = Some(ink); }
    out
}

/// The font of the terminal with the size of one character.
fn cell(s: &State, t: &Theme) -> (TextStyle, (f32, f32)) {
    let font = if s.terms.large { t.mono.lh(21.0) } else { t.mono_small.lh(14.0) };
    // Departure Mono is 350 units wide in 550.
    (font, (font.size * 350.0 / 550.0, if s.terms.large { 21.0 } else { 14.0 }))
}

fn terminal(s: &State, t: &Theme) -> El {
    let terms = &s.terms;
    let mut tabs = row().key("terms").role("tablist").label("Terminals").gap(4.0).items_center().flex_wrap();
    for (id, term) in &terms.open {
        let (id, on) = (*id, *id == terms.at);
        let name = match term.over() { None => term.launch.name.clone(), Some(0) => format!("{} (ended)", term.launch.name), Some(code) => format!("{} (ended with {code})", term.launch.name) };
        tabs = tabs.child(row().h(32.0).items_center().cut(if on { t.selected } else { t.panel }, if on { t.accent } else { t.line_dim })
            .child(el().key(format!("term:{id}")).role("tab").label(name.clone()).checked(on).focusable(true).h_full().px(10.0).center().focus_ring(2.0, -2.0, t.focus)
                .child(text(name.clone()).font(if on { t.strong } else { t.body }).color(if on { t.text } else { t.muted }).truncate())
                .on_press_tx(move |s: &mut State, tx: &mut Tx| { s.terms.at = id; tx.focus("term-type", false); }))
            .child(super::kit::tiny_button(t, format!("term-close:{id}"), &format!("Close {name}: what runs in it ends"), icons::art(icons::CROSS, 1.5, t.muted)).on_press(move |s: &mut State| s.close_term(id))));
    }
    let some = terms.now().is_some();
    let head = bar(t, vec![
        tabs, when(s.root.is_some(), button(t, "term-new", if some { "New" } else { "Start a shell" }, !some, true)).help("Your shell in the project folder").on_press_tx(|s: &mut State, tx: &mut Tx| s.open_shell(tx)), spacer(),
        toggle(t, "term-large".into(), "Larger", terms.large).on_press(|s: &mut State| s.terms.large ^= true),
        copy_button(s, t, "term", "Copy all", some, |s| s.terms.now().map(|t| t.all()).unwrap_or_default()),
    ]);
    let Some(term) = terms.now() else {
        return sheet(t, vec![head, empty(t, "term-none", "No terminal is open", if s.root.is_some() { "It runs your own shell in the project folder, with everything you may do there. Nothing starts before you press the button; closing CedarHub ends what runs in it." } else { "Choose a project folder first." }, true)]);
    };
    let (font, (w, h)) = cell(s, t);
    let (lines, caret) = term.lines();
    let mut grid = col().w_full().selection_group(true);
    for Line { text: line, runs } in &lines {
        grid = grid.child(text(line.clone()).font(font).color(hex(PLAIN)).h(h).nowrap().spans(runs.iter().map(|(range, look)| span(range, look)).collect::<Vec<_>>()).selectable(true).selection_color(hex(0x5A4F8C)));
    }
    let mut screen = el().w_full().h_full().child(grid);
    let at = caret.map_or((0.0, 0.0), |(row, col)| (col as f32 * w, row as f32 * h));
    if caret.is_some() { screen = screen.child(el().key("term-caret").pin(Some(at.0), Some(at.1), None, None).size(w, h).border(1.0, t.accent_hi).fill(t.accent_hi.alpha(0.35))); }
    // What is typed is caught by a field at the caret: so the system's own ways of typing
    // (accents, other alphabets) work, and its small windows come up in the right place.
    screen = screen.child(el().key("term-catch").pin(Some(at.0), Some(at.1), None, None).size(if terms.typed.preedit().is_some() { 16.0 * w } else { w }, h).clip_rounded(0.0)
        .child(text_input(&terms.typed, font).key("term-type").label(format!("Terminal {}", term.launch.name)).w_full().color(hex(PLAIN)).caret(hex(0xFFFFFF), t.focus.alpha(0.4))
            .on_edit(|s: &mut State| &mut s.terms.typed)
            .on_input_change(|s: &mut State, _: &mut Tx| s.term_typed())
            .on_input_key(|s: &mut State, ev: &rune::KeyEvent, _: &mut Tx| s.terms.now_mut().is_some_and(|term| term.key(ev)))
            .on_input_paste(|s: &mut State, content: &rune::ClipboardContent, _: &mut Tx| { if let Some(term) = s.terms.now_mut() { term.paste(content.text()); } true })));
    let place = el().key("term-screen").role("log").label("What the terminal shows").w_full().grow(1.0).min_h(0.0).px(12.0).py(10.0).fill(hex(GROUND)).clip_rounded(0.0)
        .on_press_tx(|_: &mut State, tx: &mut Tx| tx.focus("term-type", false))
        .on_wheel(move |s: &mut State, e: WheelEvent, _: &mut Tx| { s.term_wheel(e.dy, h); true })
        .child(el().w_full().h_full().on_layout(move |s: &mut State, r| s.term_room(r[2], r[3], (w, h))).child(screen));
    let mut out = vec![head, place];
    if term.back > 0 {
        out.push(line_under(t, text(format!("{} lines back", term.back)).font(t.body).color(t.ink_muted)).child(spacer()).child(small_button(t, "term-down".into(), "To the newest line", "Show the newest line").on_press(|s: &mut State| if let Some(t) = s.terms.now_mut() { t.back = 0; })));
    } else if term.over().is_some() {
        out.push(line_under(t, text("The program has ended. Its lines stay until you close the tab.").font(t.body).color(t.ink_muted)));
    }
    sheet(t, out)
}

// ── HTTP client ─────────────────────────────────────────────────────────────────────────────

fn size(n: usize) -> String {
    match n { 0..1024 => format!("{n} bytes"), 1024..1_048_576 => format!("{:.1} KB", n as f32 / 1024.0), _ => format!("{:.1} MB", n as f32 / 1_048_576.0) }
}

fn web(s: &State, t: &Theme, room: f32) -> El {
    let w = &s.web;
    let waits = w.answer.is_pending();
    let go = if waits { button(t, "web-stop", "Cancel", false, true).on_press(|s: &mut State| s.web_stop()) } else { when(!w.url.text.trim().is_empty(), button(t, "web-send", "Send", true, true)).help("Sends the request as it stands here").on_press(|s: &mut State| s.web_go()) };
    let head = row().w_full().min_h(50.0).px(12.0).py(7.0).gap(8.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
        .child(menu_button(s, t, "web-method", w.method, "Method", true))
        .child(in_box(t, boxed_input(t, &w.url, "web-url", "Address", "https://api.example.com/items").on_edit(|s: &mut State| &mut s.web.url).on_submit(|s: &mut State, _| s.web_go())).grow(1.0).w(0.0))
        .child(go).child(menu_button(s, t, "web-as", if s.bench.copied == "web-as" { "Copied" } else { "Copy as" }, "Copy the request for a terminal or for Unity", true));
    let has_body = http::has_body(w.method);
    let body = w.show_body && has_body;
    let which = segments(t, "Part of the request").key("web-parts")
        .child(segment(t, "web-part:headers", "Headers", !body).on_press(|s: &mut State| s.web.show_body = false))
        .children(has_body.then(|| segment(t, "web-part:body", "Body", body).on_press(|s: &mut State| s.web.show_body = true)));
    let field = if body {
        place(s, t, "web-body-scroll", area(s, t, "web-body", "Body", "{ \"name\": \"Lamp\" }", &w.body, |s| &mut s.web.body))
    } else {
        place(s, t, "web-headers-scroll", area(s, t, "web-headers", "Headers", "Name: value, one on a line", &w.headers, |s| &mut s.web.headers))
    };
    let mut kept = col().key("web-kept").role("list").label("Kept requests").w_full().padding(6.0).gap(1.0);
    for (i, ask) in w.kept.iter().enumerate() {
        kept = kept.child(row().w_full().items_center().gap(4.0)
            .child(el().key(format!("web-kept:{i}")).role("button").label(ask.title()).help(ask.url.clone()).focusable(true).grow(1.0).w(0.0).min_h(28.0).px(10.0).items_center().hover_fill(t.paper_inset).focus_ring(2.0, -2.0, t.focus)
                .child(text(ask.title()).font(t.body).color(t.ink).truncate()).on_press(move |s: &mut State| s.web_open(i)))
            .child(if w.armed == Some(i) { small_button(t, format!("web-drop:{i}"), "Sure?", "Take it off the list") } else { super::kit::tiny_button(t, format!("web-drop:{i}"), "Take it off the list", icons::art(icons::CROSS, 1.5, t.ink_muted)) }.on_press(move |s: &mut State| s.web_drop(i))));
    }
    if w.kept.is_empty() { kept = kept.child(el().padding(10.0).child(words(t, "Keep puts the request here for the next time, in every project. Keys, tokens and passwords are left out.", t.ink_muted))); }
    let keep = when(!w.url.text.trim().is_empty(), small_button(t, "web-keep".into(), "Keep", "Keep this request, without its secrets")).on_press(|s: &mut State| s.web_keep());
    let ask = col().w_full().h_full().child(part(t, "Request", vec![which], field)).child(part(t, "Kept", vec![keep], shown(t, "web-kept-scroll", kept)).border_sides([1.0, 0.0, 0.0, 0.0], t.edge));
    let answer = answer(s, t, waits);
    sheet(t, vec![head, two(t, room >= 620.0, ask, answer)])
}

fn answer(s: &State, t: &Theme, waits: bool) -> El {
    let w = &s.web;
    let Some(reply) = &w.reply else {
        let inner = if waits { el().padding(16.0).child(busy(s, t, "web-busy", Busy::Web, "Waiting for an answer", "", t.ink)) }
            else if !w.error.is_empty() { el().padding(16.0).child(words(t, w.error.clone(), t.paper_danger).key("web-error").role("alert")) }
            else { empty(t, "web-none", "No answer yet", "Nothing is sent before you press Send. Only what stands here goes out, to the address above.", true) };
        return part(t, "Answer", vec![], inner);
    };
    let good = match reply.status { 200..300 => t.paper_good, 300..400 => t.paper_warn, _ => t.paper_danger };
    let which = segments(t, "Part of the answer").key("web-answer-parts")
        .child(segment(t, "web-answer:body", "Body", !w.show_heads).on_press(|s: &mut State| s.web.show_heads = false))
        .child(segment(t, "web-answer:headers", "Headers", w.show_heads).on_press(|s: &mut State| s.web.show_heads = true));
    let mut facts = row().key("web-status").role("status").w_full().min_h(40.0).px(16.0).py(5.0).gap(10.0).items_center().flex_wrap().border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
        .child(tag(t, format!("{} {}", reply.status, reply.reason).trim(), good)).child(text(format!("{} ms", reply.millis)).font(t.small).color(t.ink_muted)).child(text(format!("{}{}", size(reply.body.len()), if reply.cut { ", cut" } else { "" })).font(t.small).color(t.ink_muted));
    if let Some(to) = reply.leads_to(&w.went) {
        facts = facts.child(el().shrink().min_w(0.0).child(text(format!("sends on to {to}")).font(t.small).color(t.ink_muted).truncate()))
            .child(small_button(t, "web-follow".into(), "Take it", "Put this address into the field; Send asks it").on_press(move |s: &mut State| s.web.url = rune::TextEdit::new(&to)));
    }
    let inner = if w.show_heads {
        let mut list = col().key("web-heads").role("list").label("Headers of the answer").w_full().px(16.0).py(10.0).gap(4.0);
        for (name, value) in &reply.headers {
            list = list.child(row().w_full().gap(12.0).items_start().child(el().w(150.0).child(text(name.clone()).font(t.mono_small).color(t.ink_muted).w_full().wrap_anywhere())).child(el().grow(1.0).w(0.0).min_w(0.0).child(text(value.clone()).font(t.mono_small).color(t.ink).w_full().wrap_anywhere().selectable(true))));
        }
        shown(t, "web-heads-scroll", list)
    } else {
        let inner = match &w.text {
            Some(text_) if text_.trim().is_empty() => words(t, "The answer has no body.", t.ink_muted),
            Some(text_) => text(text_.clone()).key("web-text").font(t.mono_small).color(t.ink).w_full().wrap_anywhere().selectable(true),
            None => words(t, format!("{} of {}: not a text. Save it to look at it.", size(reply.body.len()), reply.header("content-type").unwrap_or("an unnamed kind")), t.ink_muted).key("web-no-text"),
        };
        shown(t, "web-text-scroll", el().w_full().padding(16.0).child(inner))
    };
    part(t, "Answer", vec![which], col().w_full().grow(1.0).min_h(0.0).child(facts).child(inner)
        .child(line_under(t, spacer()).child(copy_button(s, t, "web", "Copy", w.text.is_some(), |s| s.web.text.clone().unwrap_or_default())).child(save_button(s, t))))
}

// ── Script playground ───────────────────────────────────────────────────────────────────────

/// The colours and the font a script draws with: those of the skin.
pub fn script_look(skin: &str, custom: &str) -> (Palette, TextStyle) {
    let t = Theme::of(2.0, skin, custom);
    let font = t.body;
    let palette: Palette = Rc::new(move |name: &str, _| Some(match name {
        "bg" | "card" => t.paper,
        "card-border" | "separator" => t.paper_line,
        "text" => t.ink,
        "text-secondary" => t.ink_muted,
        "hover" => t.accent.alpha(0.25),
        "press" => t.accent.alpha(0.4),
        "control-off" | "control-track" => t.paper_inset,
        "indicator" | "accent" => t.accent,
        "danger" => t.paper_danger,
        "good" => t.paper_good,
        "warn" => t.paper_warn,
        _ => return None,
    }));
    (palette, font)
}

fn playground(s: &State, t: &Theme, room: f32) -> El {
    let p = &s.play;
    let running = p.run.as_ref();
    let mut parts = vec![
        menu_button(s, t, "play-open", "Open", "A sample or a script of yours", true),
        button(t, "play-run", "Run", true, true).help("From its beginning: Cmd+Return").on_press(|s: &mut State| s.play_run()),
        when(running.is_some(), button(t, "play-stop", "Stop", false, true)).on_press(|s: &mut State| s.play_stop()),
        toggle(t, "play-live".into(), "Run as I type", p.live).on_press(|s: &mut State| { s.play.live ^= true; s.play_typed(); }), spacer(),
    ];
    match &p.name {
        Some(name) => parts.extend([
            el().shrink().min_w(0.0).child(text(name.clone()).key("play-name").font(t.small).color(t.ink_muted).truncate()),
            button(t, "play-keep", "Save", false, true).help("Into your scripts").on_press(|s: &mut State| s.play_keep()),
            icon_button(t, "play-apart", "Not this script any more: save under another name", icons::art(icons::CROSS, 1.5, t.ink_muted), true).on_press(|s: &mut State| s.play.name = None),
        ]),
        None => parts.extend([
            in_box(t, boxed_input(t, &s.shelf.name, "play-as", "Name for the script", "name").on_edit(|s: &mut State| &mut s.shelf.name).on_submit(|s: &mut State, _| s.play_keep_as())).w(130.0),
            when(!s.shelf.name.text.trim().is_empty(), button(t, "play-keep-as", "Save", false, true)).help("Into your scripts").on_press(|s: &mut State| s.play_keep_as()),
        ]),
    }
    let source = area(s, t, "play-source", "Script", "const cedar = require(\"cedar\");", &p.source, |s| &mut s.play.source)
        .on_input_change(|s: &mut State, _: &mut Tx| s.play_typed())
        .on_input_key(|s: &mut State, ev: &rune::KeyEvent, _: &mut Tx| { let run = ev.key == Key::Enter && ev.mods.cmd; if run { s.play_run(); } run });
    let source = part(t, "JavaScript", vec![], place(s, t, "play-source-scroll", source));

    let failed = running.and_then(|r| r.error());
    let mut lines = col().key("play-console").role("log").label("Console").w_full().px(16.0).py(10.0).gap(3.0);
    let said = running.map(|r| r.console.borrow());
    for (level, line) in said.iter().flat_map(|l| l.iter()) {
        let color = match level { LogLevel::Info => t.ink, LogLevel::Warn => t.paper_warn, LogLevel::Error => t.paper_danger };
        lines = lines.child(text(line.chars().take(2000).collect::<String>()).font(t.mono_small).color(color).w_full().wrap_anywhere().selectable(true));
    }
    if let Some(e) = &failed && !said.as_ref().is_some_and(|l| l.iter().any(|(_, line)| line == e)) {
        lines = lines.child(text(e.clone()).key("play-error").role("alert").font(t.mono_small).color(t.paper_danger).w_full().wrap_anywhere());
    } else if said.as_ref().is_none_or(|l| l.is_empty()) {
        lines = lines.child(words(t, if running.is_some() { "Nothing was written to the console." } else { "Press Run." }, t.ink_muted));
    }
    let console = part(t, "Console", vec![], shown(t, "play-console-scroll", lines));
    let mut beside = col().w_full().h_full();
    if let Some(run) = running.filter(|r| r.draws && failed.is_none()) {
        let drawn = run.script.render_uncached::<State>("render", t.dark_paper);
        beside = beside.child(part(t, "What it draws", vec![], shown(t, "play-drawn-scroll", el().key("play-drawn").w_full().child(drawn))).grow(1.6)).child(console.border_sides([1.0, 0.0, 0.0, 0.0], t.edge));
    } else {
        beside = beside.child(console);
    }
    if let Some(run) = running {
        let wishes = run.wishes.borrow();
        if !wishes.files.is_empty() {
            beside = beside.child(line_under(t, el().grow(1.0).min_w(0.0).child(text(format!("It wants to write {}", plural(wishes.files.len(), "file"))).font(t.body).color(t.ink).truncate()))
                .child(when(s.root.is_some(), button(t, "play-write", "Write...", true, true)).help("Shows the list of files first").on_press(|s: &mut State| s.play_write())));
        }
        if !wishes.tasks.is_empty() {
            beside = beside.child(line_under(t, el().grow(1.0).min_w(0.0).child(text(format!("It proposes {}", plural(wishes.tasks.len(), "task"))).font(t.body).color(t.ink).truncate()))
                .child(when(s.root.is_some(), button(t, "play-propose", "Send to Inbox", true, true)).on_press(|s: &mut State| s.play_propose())));
        }
    }
    sheet(t, vec![bar(t, parts), two(t, room >= 560.0, source, beside)])
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

// ── Scripts and macros ──────────────────────────────────────────────────────────────────────

fn shelf(s: &State, t: &Theme, room: f32) -> El {
    let f = &s.shelf;
    let named = !f.name.text.trim().is_empty();
    let head = bar(t, vec![
        in_box(t, boxed_input(t, &f.name, "shelf-name", "Name of a new one", "name of a new one").on_edit(|s: &mut State| &mut s.shelf.name)).w(190.0),
        when(named, menu_button(s, t, "shelf-new", "Make", "Make a script or a macro of this name", true)), spacer(),
    ]).children(f.march.as_ref().map(|m| row().key("shelf-march").role("status").gap(10.0).items_center()
        .child(text(format!("{} is running, {} left", m.name, plural(m.left.len(), "step"))).font(t.body).color(t.ink))
        .child(button(t, "shelf-stop", "Stop", false, true).on_press(|s: &mut State| s.stop_macro()))));
    let mut list = col().key("shelf").role("listbox").label("Scripts and macros").w_full().padding(6.0).gap(1.0);
    let line = |key: String, name: &str, note: String, on: bool, to: Pick| pick(t, key, name.to_string(), on)
        .fill(if on { t.paper_inset } else { t.paper_inset.alpha(0.0) }).hover_fill(t.paper_inset)
        .child(el().grow(1.0).min_w(0.0).child(text(name.to_string()).font(if on { t.strong } else { t.body }).color(t.ink).truncate())).child(text(note).font(t.small).color(t.ink_muted)).on_press(move |s: &mut State| s.shelf_pick(to.clone()));
    let title = |name: &str| el().px(10.0).pt(8.0).pb(3.0).child(caption(t, name, t.ink_muted));
    if !f.macros.is_empty() { list = list.child(title("Macros")); }
    for m in &f.macros {
        let to = Pick::Macro(m.name.clone());
        list = list.child(line(format!("shelf-macro:{}", m.name), &m.name, plural(m.steps.len(), "step"), f.pick.as_ref() == Some(&to), to));
    }
    if !f.scripts.is_empty() { list = list.child(title("Scripts")); }
    for name in &f.scripts {
        let to = Pick::Script(name.clone());
        list = list.child(line(format!("shelf-script:{name}"), name, String::new(), f.pick.as_ref() == Some(&to), to));
    }
    if !f.broken.is_empty() { list = list.child(el().padding(10.0).child(words(t, f.broken.clone(), t.paper_danger).role("alert"))); }
    if f.macros.is_empty() && f.scripts.is_empty() { list = list.child(el().padding(10.0).child(words(t, "Nothing here yet. Type a name and press Make.", t.ink_muted).key("shelf-none"))); }
    let wide = if room >= 620.0 { 240.0 } else { 170.0 };
    let side = col().w(wide).h_full().border_sides([0.0, 1.0, 0.0, 0.0], t.edge).child(shown(t, "shelf-scroll", list));
    let inner = match &f.pick {
        None => empty(t, "shelf-about", "Your own scripts and macros", "A script is JavaScript in a sandbox, or a shell script that may do everything you may. A macro does commands of CedarHub and scripts one after another. They belong to you, not to a project, and are found by name in the search (Cmd+K).", true),
        Some(Pick::Script(name)) => script(s, t, name),
        Some(Pick::Macro(name)) => steps(s, t, name),
    };
    sheet(t, vec![head, row().w_full().grow(1.0).min_h(0.0).child(side).child(col().grow(1.0).w(0.0).min_w(0.0).h_full().child(inner))])
}

fn delete(s: &State, t: &Theme) -> El {
    if s.shelf.armed { super::kit::danger_button(t, "shelf-delete", "Delete for good", true) } else { button(t, "shelf-delete", "Delete", false, true) }.on_press(|s: &mut State| s.shelf_delete())
}

fn script(s: &State, t: &Theme, name: &str) -> El {
    let f = &s.shelf;
    let js = Lang::of(name) == Some(Lang::Js);
    let (run, open) = (name.to_string(), name.to_string());
    let mut parts = vec![
        when(!f.dirty() && s.root.is_some(), button(t, "shelf-run", "Run", true, true)).help(if js { "In the playground" } else { "In a terminal, in the project folder" }).on_press(move |s: &mut State| s.run_script(&run)),
        when(f.dirty(), button(t, "shelf-save", "Save", true, true)).on_press(|s: &mut State| s.shelf_save()),
        when(f.dirty(), button(t, "shelf-revert", "Revert", false, true)).on_press(|s: &mut State| s.shelf_revert()),
    ];
    if js { parts.push(when(!f.dirty(), button(t, "shelf-play", "Edit in playground", false, true)).on_press(move |s: &mut State| { let text = s.shelf.saved.clone(); s.play_open(&open, &text); s.open_tool(Tool::Play); })); }
    parts.extend([spacer(), delete(s, t)]);
    let about = if js { "Runs in a sandbox: it reads the project, and what it wants to write waits for you." } else { "Runs with everything you may do on this computer, without a question. The project folder is where it starts and in CEDARHUB_PROJECT." };
    col().w_full().h_full().child(bar(t, parts))
        .child(place(s, t, "shelf-text-scroll", area(s, t, "shelf-text", name, "", &f.text, |s| &mut s.shelf.text)))
        .child(line_under(t, words(t, about, t.ink_muted)))
}

fn steps(s: &State, t: &Theme, name: &str) -> El {
    let f = &s.shelf;
    let Some(m) = f.picked() else { return el() };
    let run = name.to_string();
    let head = bar(t, vec![when(!m.steps.is_empty() && f.march.is_none(), button(t, "shelf-run", "Run", true, true)).on_press(move |s: &mut State| s.run_macro(&run)), spacer(), delete(s, t)]);
    let mut list = col().key("shelf-steps").role("list").label("Steps").w_full().px(16.0).py(12.0).gap(4.0);
    let last = m.steps.len().saturating_sub(1);
    for (i, step) in m.steps.iter().enumerate() {
        let move_button = |key: &str, name: &str, glyph: &str, on: bool| when(on, super::kit::tiny_button(t, format!("{key}:{i}"), name, icon(glyph, (5.0, 3.0), 1.5, t.ink_muted)));
        list = list.child(row().key(format!("shelf-step:{i}")).role("listitem").w_full().min_h(34.0).px(10.0).gap(8.0).items_center().cut(t.paper_inset, t.edge)
            .child(text(format!("{}", i + 1)).font(t.mono_small).color(t.ink_muted).w(16.0))
            .child(el().grow(1.0).min_w(0.0).child(text(step.label()).font(t.body).color(t.ink).truncate()))
            .child(move_button("shelf-up", "Earlier", icons::CHEVRON_UP, i > 0).on_press(move |s: &mut State| s.shelf_steps(|l| if i > 0 && i < l.len() { l.swap(i, i - 1) })))
            .child(move_button("shelf-down", "Later", icons::CHEVRON_DOWN, i < last).on_press(move |s: &mut State| s.shelf_steps(|l| if i + 1 < l.len() { l.swap(i, i + 1) })))
            .child(super::kit::tiny_button(t, format!("shelf-cut:{i}"), "Take the step out", icons::art(icons::CROSS, 1.5, t.ink_muted)).on_press(move |s: &mut State| s.shelf_steps(|l| if i < l.len() { l.remove(i); }))));
    }
    if m.steps.is_empty() { list = list.child(words(t, "No steps yet. Type below what it should do first.", t.ink_muted)); }
    let mut add = col().w_full().px(16.0).py(12.0).gap(6.0).border_sides([1.0, 0.0, 0.0, 0.0], t.edge)
        .child(in_box(t, boxed_input(t, &f.find, "shelf-find", "Add a step", "Add a step: a command, a section, a tool or a script").on_edit(|s: &mut State| &mut s.shelf.find)
            .on_submit(|s: &mut State, _| if let Some(step) = s.shelf.choices().into_iter().next() { s.shelf_add(step) })).w_full());
    let choices = if m.steps.len() < MAX_STEPS { f.choices() } else { Vec::new() };
    for step in &choices {
        let (to, name) = (step.clone(), step.label());
        add = add.child(el().key(format!("shelf-add:{name}")).role("button").label(format!("Add: {name}")).focusable(true).w_full().min_h(28.0).px(10.0).items_center().hover_fill(t.paper_inset).focus_ring(2.0, -2.0, t.focus)
            .child(text(name).font(t.body).color(t.ink).truncate()).on_press(move |s: &mut State| s.shelf_add(to.clone())));
    }
    if choices.is_empty() && !f.find.text.trim().is_empty() { add = add.child(words(t, if m.steps.len() < MAX_STEPS { "Nothing goes by these words." } else { "A macro has 50 steps at most." }, t.ink_muted)); }
    add = add.child(words(t, "The next step waits until a dialog of the one before is closed, or its script has ended. A script that fails stops the macro.", t.ink_muted));
    col().w_full().h_full().child(head).child(col().key("shelf-steps-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, true))).child(add)
}
