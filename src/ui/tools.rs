//! The Tools section: the list of the small tools at the left, the one in use beside it.

use rune::{Align, Color, El, LineFill, ScrollSpec, Span, TextEdit, Tx, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;

use super::dialog::{Dialog, close, gap, pick, well, when, words};
use super::icons::{self, icon};
use super::kit::{Item, boxed_input, button, caption, choice, empty, icon_button, in_box, menu, menu_button, segment, segments, small_button, tag, toggle};
use super::theme::Theme;
use super::view::{bars, decorated, live_preview, scroll_text, unwrapped};
use super::{editor, read, shell};
use crate::app::{State, Tab};
use crate::bench::{DIAGRAMS, Goes, SHOWN, Tool, counts};
use crate::formats::{Change, Form};
use crate::scripts::TEMPLATES;
use crate::tools::{Level, OUTLINES, PAGE, Shape, Side};
use crate::workspace::slashed;

const LIST: f32 = 200.0;

pub fn head(_: &State, _: &Theme) -> Vec<El> {
    Vec::new()
}

pub fn is_menu(id: &str) -> bool {
    matches!(id, "tool-turn" | "tool-diagrams" | "tool-logs" | "tool-outlines" | "tool-commit" | "tool-template" | "tool-gradients" | "web-method" | "web-as" | "play-open" | "shelf-new")
}

pub fn open_menu(s: &State, t: &Theme, id: &str) -> El {
    match id {
        "web-method" | "web-as" | "play-open" | "shelf-new" => super::workshop::open_menu(s, t, id),
        "tool-turn" => menu(t, "tool-turn", "Turn into", Align::End, Form::ALL.into_iter().filter(|f| *f != s.bench.form).map(|f| Item::new(format!("tool-turn:{}", f.ext()), f.label(), move |s, _| s.data_turn(f))).collect()),
        "tool-diagrams" => menu(t, "tool-diagrams", "Start from", Align::End, std::iter::once(Item::head("In place of the text")).chain(DIAGRAMS.iter().map(|(name, source)| Item::new(format!("tool-diagram:{name}"), *name, move |s, _| {
            s.bench.mermaid.undo_group(|e| { e.set_selection(0, e.text.len()); e.insert(source); });
            s.bench.from[2] = None;
        }))).collect()),
        "tool-outlines" => menu(t, "tool-outlines", "Start from", Align::End, OUTLINES.iter().map(|(name, outline)| Item::new(format!("tool-outline:{name}"), *name, move |s, _| s.bench.outline.undo_group(|e| { e.set_selection(0, e.text.len()); e.insert(outline); }))).collect()),
        "tool-logs" => {
            let mut items: Vec<Item> = (s.unity_logs)().into_iter().map(|(name, path)| Item::new(format!("tool-log:{name}"), name.clone(), move |s, _| s.open_log(&name, &path))).collect();
            items.push(Item::new("tool-log-file", "A file of the project...", |s, _| s.ask_tool_file(Goes::Tool)).on(s.root.is_some()));
            items.push(Item::new("tool-log-disk", "From disk...", |s, tx| s.ask_tool_disk(tx)));
            menu(t, "tool-logs", "Which log", Align::Start, items)
        }
        "tool-gradients" => menu(t, "tool-gradients", "Start from", Align::End, crate::craft::GRADIENTS.iter().map(|(name, stops)| Item::new(format!("tool-gradient:{name}"), *name, move |s, _| s.craft_preset(stops))).collect()),
        "tool-template" => menu(t, "tool-template", "Template", Align::Start, TEMPLATES.iter().enumerate().map(|(i, d)| Item::new(format!("tool-template:{}", d.id), d.name, move |s, _| s.set_template(i)).mark(s.bench.template == i)).collect()),
        _ => {
            let mut items = vec![Item::new("tool-commit:none", "Not committed yet", |s, _| s.show_commit(None)).mark(s.bench.commit.is_none())];
            items.extend(s.commits.iter().take(30).map(|c| {
                let hash = c.hash.clone();
                Item::new(format!("tool-commit:{hash}"), c.subject.clone(), move |s, _| s.show_commit(Some(hash.clone()))).note(c.day.clone()).mark(s.bench.commit.as_deref() == Some(&c.hash))
            }));
            let name = if t.window.1 < 1200.0 { items.truncate(1 + ((t.window.1 - 220.0) / 34.0) as usize); "The newest commits" } else { "Commits" };
            menu(t, "tool-commit", name, Align::Start, items)
        }
    }
}

pub fn page(s: &State, t: &Theme) -> El {
    let mut list = col().key("tools").role("tablist").label("Tools").focus_group().w_full().gap(1.0).padding(6.0);
    for (name, tools) in Tool::GROUPS {
        list = list.child(el().px(10.0).pt(7.0).pb(3.0).child(caption(t, name, t.muted)));
        for tool in tools {
            let (tool, on) = (*tool, *tool == s.bench.tool);
            list = list.child(pick(t, format!("tool:{}", tool.id()), tool.label().to_string(), on).role("tab").min_h(27.0)
                .child(text(tool.label()).font(if on { t.strong } else { t.body }).color(t.text).truncate())
                .on_press(move |s: &mut State| s.set_tool(tool)));
        }
    }
    let list = col().key("tools-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false));
    let room = shell::content_width(s, t) - LIST - 36.0;
    let tool = match s.bench.tool {
        Tool::Data => data(s, t, room),
        Tool::Diff => diff(s, t),
        Tool::Regex => regex(s, t, room),
        Tool::Markdown => markdown(s, t, room),
        Tool::Mermaid => mermaid(s, t, room),
        Tool::Git => git(s, t, room),
        Tool::Log => log(s, t, room),
        Tool::Sql => sql(s, t),
        Tool::Script => script(s, t),
        Tool::Folders => folders(s, t),
        Tool::Guid => guid(s, t),
        Tool::Terminal | Tool::Http | Tool::Play | Tool::Shelf => super::workshop::page(s, t, room),
        _ => super::crafts::page(s, t, room),
    };
    row().grow(1.0).h_full().min_w(0.0).gap(12.0)
        .child(col().w(LIST).h_full().child(t.frame(t.line_dim, t.panel, list)))
        .child(col().key(format!("tool-panel:{}", s.bench.tool.id())).role("tabpanel").label(s.bench.tool.label()).grow(1.0).w(0.0).min_w(0.0).h_full().child(tool))
}

// ── Parts ───────────────────────────────────────────────────────────────────────────────────

pub(super) type Edit = fn(&mut State) -> &mut TextEdit;

/// The head of a tool: what it opens and what it does, on one line or two.
pub(super) fn bar(t: &Theme, parts: Vec<El>) -> El {
    row().w_full().min_h(50.0).px(12.0).py(7.0).gap(8.0).items_center().flex_wrap().border_sides([0.0, 0.0, 1.0, 0.0], t.edge).children(parts)
}

pub(super) fn sheet(t: &Theme, parts: Vec<El>) -> El {
    t.frame(t.line_dim, t.paper, col().w_full().grow(1.0).min_h(0.0).children(parts))
}

/// A field for a text of many lines in a font of one width.
pub(super) fn area(s: &State, t: &Theme, key: &str, label: &str, hint: &str, edit: &TextEdit, get: Edit) -> El {
    unwrapped(s, text_input(edit, t.mono_small).key(key.to_string()).label(label.to_string()).color(t.ink).placeholder(hint.to_string(), t.ink_muted)).w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(get).on_submit(move |s: &mut State, _| get(s).insert("\n"))
}

/// The scrolled place of an [`area`].
pub(super) fn place(s: &State, t: &Theme, key: &str, field: El) -> El {
    let viewport = col().key(key.to_string()).w_full().grow(1.0).min_h(0.0).child(col().w_full().px(16.0).pt(12.0).pb(30.0).child(field));
    scroll_text(s, t, viewport)
}

/// Something that is only read, scrolling on paper.
pub(super) fn shown(t: &Theme, key: &str, inner: El) -> El {
    col().key(key.to_string()).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(inner).scroll_bar_styled(bars(t, true))
}

/// A part of a tool under its caption.
pub(super) fn part(t: &Theme, name: &str, side: Vec<El>, inner: El) -> El {
    col().w_full().grow(1.0).h(0.0).min_h(0.0)
        .child(row().w_full().min_h(36.0).px(16.0).py(4.0).gap(8.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.edge).child(caption(t, name, t.ink_muted)).child(spacer()).children(side))
        .child(inner)
}

/// Two parts beside each other, or one over the other where they would be too narrow.
pub(super) fn two(t: &Theme, beside: bool, a: El, b: El) -> El {
    if beside {
        row().w_full().grow(1.0).min_h(0.0).child(col().w(0.0).grow(1.0).min_w(0.0).h_full().child(a)).child(col().w(0.0).grow(1.0).min_w(0.0).h_full().border_sides([0.0, 0.0, 0.0, 1.0], t.edge).child(b))
    } else {
        col().w_full().grow(1.0).min_h(0.0).child(col().w_full().h(0.0).grow(1.0).min_h(0.0).child(a)).child(col().w_full().h(0.0).grow(1.0).min_h(0.0).border_sides([1.0, 0.0, 0.0, 0.0], t.edge).child(b))
    }
}

pub(super) fn copy_button(s: &State, t: &Theme, what: &'static str, label: &str, on: bool, text_: impl Fn(&State) -> String + 'static) -> El {
    when(on, button(t, &format!("tool-copy-{what}"), if s.bench.copied == what { "Copied" } else { label }, false, true)).on_press_tx(move |s: &mut State, tx: &mut Tx| { let text = text_(s); s.bench_copy(what, text, tx); })
}

pub(super) fn open_button(s: &State, t: &Theme, key: &str, goes: Goes) -> El {
    when(s.root.is_some(), button(t, key, "Open...", false, true)).help("A file of the project, or one from the disk").on_press(move |s: &mut State| s.ask_tool_file(goes))
}

pub(super) fn save_button(s: &State, t: &Theme) -> El {
    when(s.root.is_some(), button(t, "tool-save", "Save...", true, true)).help("Asks for the name of the file; nothing is replaced without a question").on_press(|s: &mut State| s.ask_tool_save())
}

/// The file a text came from or went to.
fn source(s: &State, t: &Theme) -> El {
    el().shrink().min_w(0.0).child(text(s.bench.source().map(|p| slashed(p)).unwrap_or_default()).key("tool-source").font(t.small).color(t.ink_muted).truncate_head())
}

pub(super) fn line_under(t: &Theme, inner: El) -> El {
    row().w_full().min_h(38.0).px(16.0).py(6.0).gap(10.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], t.edge).child(inner)
}

/// One line about a data text: that it can be read, or what is wrong and where.
pub fn verdict(t: &Theme, key: &str, form: Form, checked: &Result<crate::formats::Node, crate::formats::Wrong>, go: fn(&mut State, &mut Tx)) -> El {
    match checked {
        Ok(_) => row().key(key.to_string()).gap(8.0).items_center().child(icon(icons::TICK, (7.0, 5.0), 1.5, t.paper_good)).child(text(format!("{} is fine", form.label())).font(t.body).color(t.ink_muted)),
        Err(e) => row().key(key.to_string()).role("alert").w_full().gap(10.0).items_center()
            .child(el().grow(1.0).min_w(0.0).child(text(e.to_string()).font(t.body).color(t.paper_danger).w_full().wrap_anywhere()))
            .children(e.at.map(|_| small_button(t, format!("{key}-go"), "Go there", "Put the caret where it is").on_press_tx(go))),
    }
}

// ── Texts ───────────────────────────────────────────────────────────────────────────────────

fn data(s: &State, t: &Theme, room: f32) -> El {
    let b = &s.bench;
    let some = !b.data.text.trim().is_empty();
    let mut forms = segments(t, "What the text is").key("tool-forms");
    for form in Form::ALL {
        forms = forms.child(segment(t, &format!("tool-form:{}", form.ext()), form.label(), b.form == form).on_press(move |s: &mut State| s.bench.form = form));
    }
    let mut parts = vec![forms, when(some, button(t, "tool-tidy", "Format", false, true)).on_press(|s: &mut State| s.data_tidy())];
    if b.form == Form::Json {
        parts.push(when(some, button(t, "tool-tight", "Minify", false, true)).on_press(|s: &mut State| s.data_tight()));
    }
    parts.push(when(some, menu_button(s, t, "tool-turn", "Turn into", "Turn the text into another form", true)));
    parts.push(if room < 900.0 { el() } else { spacer() });
    parts.extend([open_button(s, t, "tool-open", Goes::Tool), copy_button(s, t, "data", "Copy", some, |s| s.bench.data.text.clone()), save_button(s, t)]);
    let checked = b.check();
    let mut field = area(s, t, "tool-data", "Data", "Paste JSON, YAML, TOML or XML here, or open a file", &b.data, |s| &mut s.bench.data);
    if let Err(crate::formats::Wrong { at: Some(at), .. }) = &*checked && some {
        let line = b.data.line_range(b.data.line_of_byte(crate::formats::byte_of(&b.data.text, *at)));
        field = field.line_fills(vec![LineFill::new(line.start, line.end.max(line.start + 1).min(b.data.text.len().max(line.start))).bg(t.paper_danger.alpha(0.16)).radius(0.0)]);
    }
    let foot = if some { verdict(t, "tool-verdict", b.form, &checked, |s, tx| s.data_go(tx)) } else { text("Nothing to check yet.").font(t.body).color(t.ink_muted) };
    sheet(t, vec![bar(t, parts), place(s, t, "tool-data-scroll", field), line_under(t, foot).child(source(s, t))])
}

fn diff(s: &State, t: &Theme) -> El {
    let b = &s.bench;
    let side = |name: &str, key: &str, edit: &TextEdit, get: Edit, goes: Goes| part(t, name, vec![open_button(s, t, &format!("{key}-open"), goes)], place(s, t, &format!("{key}-scroll"), area(s, t, key, name, "Paste JSON, YAML, TOML or XML here", edit, get)));
    let texts = two(t, true, side("Before", "tool-left", &b.left, |s| &mut s.bench.left, Goes::Tool), side("After", "tool-right", &b.right, |s| &mut s.bench.right, Goes::Right));
    let both = !b.left.text.trim().is_empty() && !b.right.text.trim().is_empty();
    let compared = b.compare();
    let mut counted = Vec::new();
    let list = match &*compared {
        _ if !both => empty(t, "tool-diff-none", "Two texts to compare", "The order of keys and the spaces do not count. Things in lists are matched by their id or name when they have one. The two may be of different forms.", true),
        Err((right, e)) => col().padding(16.0).child(words(t, format!("{}: {e}", if *right { "After" } else { "Before" }), t.paper_danger).key("tool-diff-error").role("alert")),
        Ok(found) if found.is_empty() => empty(t, "tool-diff-same", "They say the same", "Only the order of keys, spaces or the writing of numbers may differ.", true),
        Ok(found) => {
            for (what, name, color) in [(Change::Changed, "changed", t.paper_warn), (Change::Added, "added", t.paper_good), (Change::Removed, "removed", t.paper_danger)] {
                let n = found.iter().filter(|d| d.what == what).count();
                if n > 0 { counted.push(tag(t, &format!("{n} {name}"), color)); }
            }
            let mut list = col().key("tool-differs").role("list").label("What differs").w_full();
            for (i, d) in found.iter().take(b.shown).enumerate() {
                let color = match d.what { Change::Added => t.paper_good, Change::Removed => t.paper_danger, Change::Changed => t.paper_warn };
                let value = |words: &str, color: Color| el().grow(1.0).w(0.0).min_w(0.0).child(text(words.chars().take(400).collect::<String>()).font(t.mono_small).color(color).w_full().wrap_anywhere());
                list = list.child(row().key(format!("tool-differs:{i}")).role("listitem").w_full().px(16.0).py(7.0).gap(14.0).items_start().fill(color.alpha(0.07)).border_sides([0.0, 0.0, 1.0, 3.0], color.alpha(0.5))
                    .child(value(&d.path, t.ink)).child(value(&d.before, t.ink_muted)).child(value(&d.after, t.ink)));
            }
            list.children(more(s, t, found.len()))
        }
    };
    sheet(t, vec![
        col().w_full().h(0.0).grow(1.0).min_h(0.0).child(texts),
        row().w_full().min_h(36.0).px(16.0).py(5.0).gap(8.0).items_center().fill(t.paper_inset).border_sides([1.0, 0.0, 1.0, 0.0], t.edge).child(caption(t, "What differs", t.ink_muted)).children(counted),
        col().w_full().h(0.0).grow(1.0).min_h(0.0).child(shown(t, "tool-differs-scroll", list)),
    ])
}

/// "N more" under a list that was cut.
pub(super) fn more(s: &State, t: &Theme, all: usize) -> Option<El> {
    let left = all.saturating_sub(s.bench.shown);
    (left > 0).then(|| row().padding(12.0).child(button(t, "tool-more", &format!("{left} more"), false, true).on_press(|s: &mut State| s.bench.shown += SHOWN)))
}

fn regex(s: &State, t: &Theme, room: f32) -> El {
    let b = &s.bench;
    let field = |edit: &TextEdit, key: &str, label: &str, hint: &str, get: Edit| in_box(t, text_input(edit, t.mono_small).key(key.to_string()).label(label.to_string()).color(t.ink).placeholder(hint.to_string(), t.ink_muted).single_line().w_full().caret(t.accent_hi, t.focus.alpha(0.45)).on_edit(get));
    let f = b.flags;
    let flag = |key: &str, label: &str, on: bool, set: fn(&mut State)| choice(t, format!("tool-flag:{key}"), label, on).role("switch").on_press(set);
    let head = bar(t, vec![
        field(&b.pattern, "tool-pattern", "Expression", r"(?<name>\w+)\s*=\s*(\d+)", |s| &mut s.bench.pattern).grow(1.0).min_w(220.0),
        flag("case", "Any case", f.ignore_case, |s| s.bench.flags.ignore_case ^= true).help("Capital and small letters are the same"),
        flag("lines", "By line", f.lines, |s| s.bench.flags.lines ^= true).help("^ and $ stand at every line"),
        flag("dot", "Dot takes lines", f.dot_all, |s| s.bench.flags.dot_all ^= true).help("The dot takes a line break too"),
        copy_button(s, t, "regex", "Copy as C#", !b.pattern.text.is_empty(), |s| crate::tools::as_csharp(&s.bench.pattern.text, s.bench.flags)),
    ]);
    let found = b.matches();
    let mut tried = area(s, t, "tool-tried", "Text to try it on", "Paste a text to try the expression on", &b.tried, |s| &mut s.bench.tried);
    let mut list = col().key("tool-matches").role("list").label("Matches").w_full();
    let count = match &*found {
        Ok(found) => {
            let mut spans = Vec::new();
            for (i, m) in found.iter().enumerate() {
                let (a, z) = m.range;
                if a < z { spans.push(Span::new(a, z).bg(if i % 2 == 0 { t.accent.alpha(0.35) } else { t.paper_violet.alpha(0.45) }, 0.0)); }
            }
            tried = tried.spans(spans);
            for (i, m) in found.iter().take(b.shown).enumerate() {
                let mut line = col().key(format!("tool-match:{i}")).role("listitem").w_full().px(16.0).py(7.0).gap(3.0).border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
                    .child(text(b.tried.text[m.range.0..m.range.1].chars().take(200).collect::<String>()).font(t.mono_small).color(t.ink).w_full().wrap_anywhere());
                for (name, held) in &m.groups {
                    line = line.child(row().w_full().gap(10.0).child(text(name.clone()).font(t.mono_small).color(t.paper_violet)).child(el().grow(1.0).min_w(0.0).child(text(held.clone().unwrap_or_else(|| "(not there)".into())).font(t.mono_small).color(t.ink_muted).truncate())));
                }
                list = list.child(line);
            }
            if found.is_empty() { list = list.child(el().padding(16.0).child(words(t, if b.pattern.text.is_empty() { "Type an expression above." } else { "Nothing matches." }, t.ink_muted).key("tool-no-match"))); }
            list = list.children(more(s, t, found.len()));
            if found.len() == crate::tools::MAX_MATCHES { format!("the first {} matches", found.len()) } else { format!("{} match{}", found.len(), if found.len() == 1 { "" } else { "es" }) }
        }
        Err(e) => {
            list = list.child(el().padding(16.0).child(words(t, e.clone(), t.paper_danger).key("tool-regex-error").role("alert")));
            String::new()
        }
    };
    let tried = part(t, "Text", vec![], place(s, t, "tool-tried-scroll", tried));
    let side = part(t, "Matches", vec![text(count).key("tool-match-count").font(t.small).color(t.ink_muted)], shown(t, "tool-matches-scroll", list));
    let with = field(&b.with, "tool-with", "Replacement", "$1 and ${name} are the groups", |s| &mut s.bench.with).grow(1.0).min_w(160.0);
    let replaced = b.replacement();
    let result = (!b.with.text.is_empty()).then(|| col().key("tool-replaced-scroll").w_full().max_h(170.0).border_sides([1.0, 0.0, 0.0, 0.0], t.edge).scroll(ScrollSpec { stick_bottom: false })
        .child(el().w_full().padding(16.0).child(match &*replaced { Ok(r) => text(r.chars().take(20_000).collect::<String>()).font(t.mono_small).color(t.ink), Err(e) => text(e.clone()).font(t.body).color(t.paper_danger) }.key("tool-replaced").w_full().wrap_anywhere())).scroll_bar_styled(bars(t, true)));
    let foot = row().w_full().px(12.0).py(7.0).gap(10.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], t.edge).child(caption(t, "Replace with", t.ink_muted)).child(with)
        .child(copy_button(s, t, "replaced", "Copy result", !b.with.text.is_empty() && replaced.is_ok(), |s| s.bench.replacement().as_ref().as_ref().cloned().unwrap_or_default()));
    sheet(t, [vec![head, two(t, room >= 700.0, tried, side), foot], result.into_iter().collect()].concat())
}

fn markdown(s: &State, t: &Theme, room: f32) -> El {
    let b = &s.bench;
    let field = unwrapped(s, text_input(&b.markdown, t.body).key("tool-markdown").label("Markdown").color(t.ink).placeholder("Write Markdown here; it is drawn beside as you type", t.ink_muted)).w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(|s: &mut State| &mut s.bench.markdown).on_submit(|s: &mut State, _| s.bench.markdown.insert("\n"));
    let base = b.from[1].clone().unwrap_or_default();
    let field = if live_preview("note.md", &b.markdown) { decorated(field, &b.markdown, &base, t, s) } else { field };
    let tools = vec![source(s, t), spacer(), open_button(s, t, "tool-open", Goes::Tool), copy_button(s, t, "markdown", "Copy", !b.markdown.text.is_empty(), |s| s.bench.markdown.text.clone()), save_button(s, t)];
    let reading = shown(t, "tool-read-scroll", col().w_full().px(20.0).pt(14.0).pb(30.0).child(editor::preview(s, t, &b.markdown.text, &base)));
    sheet(t, vec![bar(t, tools), two(t, room >= 700.0, part(t, "Text", vec![], place(s, t, "tool-markdown-scroll", field)), part(t, "As it reads", vec![], reading))])
}

fn mermaid(s: &State, t: &Theme, room: f32) -> El {
    let b = &s.bench;
    let field = area(s, t, "tool-mermaid", "Diagram", "flowchart TD", &b.mermaid, |s| &mut s.bench.mermaid);
    let drawn = match rune_mermaid::try_render(&b.mermaid.text, &read::diagram_style(t)) {
        _ if b.mermaid.text.trim().is_empty() => words(t, "Nothing written yet.", t.ink_muted),
        Ok(drawn) => col().key("tool-drawn").role("img").label("The diagram").w_full().child(drawn),
        Err(e) => words(t, e.to_string(), t.paper_danger).key("tool-diagram-error").role("alert"),
    };
    let drawn = col().key("tool-drawn-scroll").w_full().grow(1.0).min_h(0.0).padding(14.0).scroll_xy().child(drawn).scroll_bars_xy_styled(bars(t, true), bars(t, true).horizontal());
    let tools = vec![source(s, t), spacer(), menu_button(s, t, "tool-diagrams", "Start from", "Samples of the kinds of diagrams", true), open_button(s, t, "tool-open", Goes::Tool),
        copy_button(s, t, "mermaid", "Copy for Markdown", !b.mermaid.text.trim().is_empty(), |s| format!("```mermaid\n{}\n```\n", s.bench.mermaid.text.trim_end())), save_button(s, t)];
    sheet(t, vec![bar(t, tools), two(t, room >= 700.0, part(t, "Text", vec![], place(s, t, "tool-mermaid-scroll", field)), part(t, "Diagram", vec![], drawn))])
}

// ── Look inside ─────────────────────────────────────────────────────────────────────────────

fn git(s: &State, t: &Theme, room: f32) -> El {
    let b = &s.bench;
    if s.repo.is_none() {
        return sheet(t, vec![empty(t, "tool-git-none", "No repository", "The project folder is not a git repository. The Log section can make it one.", true)]);
    }
    let commit = b.commit.as_ref().and_then(|h| s.commits.iter().find(|c| c.hash == *h));
    let label = commit.map_or("Not committed yet".to_string(), |c| format!("{} {}", c.hash, c.subject.chars().take(44).collect::<String>()));
    let (plus, minus) = (b.diff.iter().filter(|l| l.side == Side::Added).count(), b.diff.iter().filter(|l| l.side == Side::Removed).count());
    let head = bar(t, vec![
        menu_button(s, t, "tool-commit", &label, "Which changes: those not committed, or a commit", true), spacer(),
        text(format!("+{plus}")).font(t.mono_small).color(t.paper_good), text(format!("-{minus}")).font(t.mono_small).color(t.paper_danger),
        button(t, "tool-again", "Refresh", false, true).on_press(|s: &mut State| s.bench_git()),
    ]);
    let mut files = col().key("tool-changes").role("listbox").label("Changed files").w_full().padding(6.0).gap(1.0);
    for change in &b.changes {
        let on = b.change.as_ref() == Some(change);
        let color = match change.what { 'A' | '?' => t.paper_good, 'D' => t.paper_danger, _ => t.paper_warn };
        let to = change.clone();
        files = files.child(row().key(format!("tool-change:{}", change.path)).role("option").label(change.path.clone()).help(change.path.clone()).checked(on).focusable(true).w_full().min_h(30.0).px(8.0).gap(8.0).items_center()
            .fill(if on { t.paper_line } else { t.paper_line.alpha(0.0) }).hover_fill(t.paper_line).focus_ring(2.0, -2.0, t.focus)
            .child(text(change.what.to_string()).font(t.mono_small).color(color))
            .child(el().grow(1.0).min_w(0.0).child(text(change.path.clone()).font(t.body).color(t.ink).truncate_head()))
            .on_press(move |s: &mut State| s.open_change(to.clone())));
    }
    if b.changes.is_empty() {
        files = files.child(el().padding(10.0).child(words(t, if b.commit.is_none() { "Everything is committed." } else { "This commit names no files." }, t.ink_muted).key("tool-changes-none")));
    }
    let digits = b.diff.iter().filter_map(|l| l.new.or(l.old)).max().unwrap_or(0).to_string().len().max(2) as f32 * 8.0 + 8.0;
    let mut lines = col().key("tool-diff-lines").w_full().py(6.0);
    for l in b.diff.iter().take(b.shown) {
        let (fill, sign, ink) = match l.side {
            Side::Added => (t.paper_good.alpha(0.14), "+", t.ink),
            Side::Removed => (t.paper_danger.alpha(0.14), "-", t.ink),
            Side::Same => (t.paper.alpha(0.0), " ", t.ink),
            Side::Head => (t.paper_inset, "", t.ink_muted),
        };
        let number = |n: Option<usize>| el().w(digits).child(text(n.map(|n| n.to_string()).unwrap_or_default()).font(t.mono_small).color(t.ink_muted).w_full().align(Align::End));
        let mut line = row().w_full().min_h(19.0).px(8.0).gap(8.0).items_start().fill(fill);
        if l.side != Side::Head { line = line.child(number(l.old)).child(number(l.new)).child(el().w(10.0).child(text(sign).font(t.mono_small).color(ink))); }
        let shown: String = l.text.replace('\t', "    ").chars().take(1000).collect();
        lines = lines.child(line.child(el().grow(1.0).w(0.0).min_w(0.0).child(text(shown).font(t.mono_small).color(ink).w_full().wrap_anywhere())));
    }
    if b.diff.is_empty() && b.change.is_some() { lines = lines.child(el().padding(16.0).child(words(t, "No lines differ: only the mode or the name of the file changed.", t.ink_muted))); }
    let lines = shown(t, "tool-diff-scroll", lines.children(more(s, t, b.diff.len())));
    let files = shown(t, "tool-changes-scroll", files);
    let body = if room >= 620.0 {
        row().w_full().grow(1.0).min_h(0.0).child(col().w(260.0).h_full().border_sides([0.0, 1.0, 0.0, 0.0], t.edge).child(files)).child(col().grow(1.0).w(0.0).min_w(0.0).h_full().child(lines))
    } else {
        col().w_full().grow(1.0).min_h(0.0).child(col().w_full().h(150.0).border_sides([0.0, 0.0, 1.0, 0.0], t.edge).child(files)).child(lines)
    };
    sheet(t, vec![head, body])
}

fn log(s: &State, t: &Theme, room: f32) -> El {
    let b = &s.bench;
    let mut parts = vec![menu_button(s, t, "tool-logs", b.log.as_ref().map_or("Pick a log", |(n, _)| n), "Which log", true)];
    for (level, n) in counts(&b.entries) {
        parts.push(choice(t, format!("tool-level:{}", level.label()), &format!("{} {n}", level.label()), b.levels[level as usize]).role("switch").on_press(move |s: &mut State| { s.bench.levels[level as usize] ^= true; s.bench.shown = SHOWN; }));
    }
    if room >= 900.0 { parts.push(spacer()); }
    parts.extend([
        in_box(t, boxed_input(t, &b.log_find, "tool-log-find", "Find in the log", "Find").on_edit(|s: &mut State| &mut s.bench.log_find)).w(170.0),
        choice(t, "tool-newest".into(), "Newest first", b.newest).role("switch").on_press(|s: &mut State| s.bench.newest ^= true),
        when(b.log.is_some(), button(t, "tool-again", "Refresh", false, true)).on_press(|s: &mut State| s.log_again()),
    ]);
    let found = b.log_entries();
    let mut list = col().key("tool-entries").role("list").label("The log").w_full();
    for (i, e) in found.iter().take(b.shown) {
        let (i, open) = (*i, b.entry == Some(*i));
        let color = match e.level { Level::Error => t.paper_danger, Level::Warning => t.paper_warn, Level::Info => t.ink_muted };
        let head: String = e.head.chars().take(if open { 4000 } else { 300 }).collect();
        let head = text(head).font(t.mono_small).color(if e.level == Level::Info { t.ink } else { color });
        let mut line = row().key(format!("tool-entry:{i}")).role("button").label(e.head.chars().take(200).collect::<String>()).expanded(open).focusable(true).w_full().min_h(26.0).px(12.0).py(4.0).gap(10.0).items_start()
            .hover_fill(t.paper_line).focus_ring(2.0, -2.0, t.focus)
            .child(el().w(44.0).child(text(e.line.to_string()).font(t.mono_small).color(t.ink_muted).w_full().align(Align::End)))
            .child(el().grow(1.0).w(0.0).min_w(0.0).child(if open { head.w_full().wrap_anywhere() } else { head.truncate() }))
            .on_press(move |s: &mut State| s.bench.entry = if open { None } else { Some(i) });
        if e.times > 1 { line = line.child(tag(t, &format!("x{}", e.times), color)); }
        if !e.more.is_empty() && !open { line = line.child(text(format!("+{}", e.more.len())).font(t.mono_small).color(t.ink_muted)); }
        let mut entry = col().w_full().fill(if open { t.paper_inset } else { t.paper.alpha(0.0) }).border_sides([0.0, 0.0, 1.0, 3.0], if e.level == Level::Info { t.edge } else { color.alpha(0.5) }).child(line);
        if open {
            let file = s.log_file(e);
            entry = entry.child(col().w_full().pl(66.0).pr(12.0).pb(10.0).gap(6.0)
                .children((!e.more.is_empty()).then(|| text(e.more.join("\n")).key("tool-entry-more").font(t.mono_small).color(t.ink_muted).w_full().wrap_anywhere()))
                .child(row().gap(8.0)
                    .child(copy_button(s, t, "entry", "Copy", true, move |s| s.bench.entries.get(i).map(|e| format!("{}\n{}", e.head, e.more.join("\n"))).unwrap_or_default()))
                    .children(file.map(|rel| button(t, "tool-log-script", "Open the script", false, true).help(slashed(&rel)).on_press_tx(move |s: &mut State, tx| { s.set_tab(Tab::Files); s.request(crate::app::Intent::Open(rel.clone()), tx); })))));
        }
        list = list.child(entry);
    }
    if found.is_empty() {
        let (title, about) = match (&b.log, b.entries.is_empty()) {
            (None, _) => ("No log is open", "Logs of Unity are offered when they are on this computer. Any other is a file of the project or of the disk."),
            (_, true) => ("The log is empty", ""),
            _ => ("Nothing here", "No line fits the levels and the words above."),
        };
        list = list.child(empty(t, "tool-log-none", title, about, true));
    }
    let mut out = vec![bar(t, parts), shown(t, "tool-log-scroll", list.children(more(s, t, found.len())))];
    if b.log_cut { out.push(line_under(t, text("The log is long: only its last 4 MB are shown.").font(t.small).color(t.ink_muted))); }
    sheet(t, out)
}

fn sql(s: &State, t: &Theme) -> El {
    let b = &s.bench;
    let name = b.database.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
    let field = in_box(t, text_input(&b.sql, t.mono_small).key("tool-query").label("Query").color(t.ink).placeholder("SELECT ...", t.ink_muted).single_line().w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(|s: &mut State| &mut s.bench.sql).on_submit(|s: &mut State, _| s.run_sql())).grow(1.0).min_w(200.0);
    let head = bar(t, vec![
        text(name.clone().unwrap_or_else(|| "No database".into())).key("tool-database").font(t.strong).color(t.ink),
        open_button(s, t, "tool-open", Goes::Tool), field,
        when(name.is_some() && !b.sql.text.trim().is_empty(), button(t, "tool-run", "Run", true, true)).on_press(|s: &mut State| s.run_sql()),
    ]);
    if name.is_none() {
        return sheet(t, vec![head, empty(t, "tool-sql-none", "Look into a database", "Tables and queries of an SQLite file, such as a save of the game. It is only read: nothing in it can be changed here.", true)]);
    }
    let mut tables = col().key("tool-tables").role("listbox").label("Tables").w_full().padding(6.0).gap(1.0);
    for (name, count) in &b.tables {
        let (on, to) = (b.table.as_ref() == Some(name), name.clone());
        tables = tables.child(row().key(format!("tool-table:{name}")).role("option").label(name.clone()).checked(on).focusable(true).w_full().min_h(30.0).px(8.0).gap(8.0).items_center()
            .fill(if on { t.paper_line } else { t.paper_line.alpha(0.0) }).hover_fill(t.paper_line).focus_ring(2.0, -2.0, t.focus)
            .child(el().grow(1.0).min_w(0.0).child(text(name.clone()).font(t.body).color(t.ink).truncate()))
            .child(text(if *count < 0 { "?".into() } else { count.to_string() }).font(t.mono_small).color(t.ink_muted))
            .on_press(move |s: &mut State| s.open_table(&to)));
    }
    // A column is as wide as what is in it, within limits.
    let widths: Vec<f32> = b.rows.columns.iter().enumerate().map(|(i, name)| {
        let longest = b.rows.rows.iter().filter_map(|r| r.get(i)).map(|c| c.chars().take(60).count()).max().unwrap_or(0);
        (longest.max(name.chars().count()) as f32 * 8.0 + 20.0).clamp(60.0, 320.0)
    }).collect();
    let line = |cells: &[String], head: bool| {
        let mut line = row().h(27.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.edge).fill(if head { t.paper_inset } else { t.paper });
        for (cell, w) in cells.iter().zip(&widths) {
            let nothing = !head && cell == "NULL";
            line = line.child(el().w(*w).px(10.0).min_w(0.0).child(text(cell.replace(['\n', '\r', '\t'], " ")).font(t.mono_small).color(if head || nothing { t.ink_muted } else { t.ink }).truncate()));
        }
        line
    };
    let mut grid = col().key("tool-rows").role("table").label("Rows").child(line(&b.rows.columns, true).sticky_top(0.0));
    for r in &b.rows.rows { grid = grid.child(line(r, false)); }
    let grid = col().key("tool-rows-scroll").w_full().grow(1.0).min_h(0.0).scroll_xy().child(grid).scroll_bars_xy_styled(bars(t, true), bars(t, true).horizontal());
    let from = b.skip;
    let range = if b.rows.rows.is_empty() { if b.answer.is_pending() { "Reading...".to_string() } else { "No rows".to_string() } } else { format!("Rows {} to {}", from + 1, from + b.rows.rows.len()) };
    let foot = if b.sql_error.is_empty() {
        line_under(t, text(range).key("tool-range").font(t.body).color(t.ink_muted)).child(spacer())
            .child(when(from > 0, icon_button(t, "tool-back", "The rows before", icon(icons::CHEVRON_LEFT, (3.0, 5.0), 2.0, t.ink), true)).on_press(move |s: &mut State| s.sql_page(from.saturating_sub(PAGE))))
            .child(when(b.rows.more, icon_button(t, "tool-next", "The next rows", icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 2.0, t.ink), true)).on_press(move |s: &mut State| s.sql_page(from + PAGE)))
    } else {
        line_under(t, words(t, b.sql_error.clone(), t.paper_danger).key("tool-sql-error").role("alert"))
    };
    let body = row().w_full().grow(1.0).min_h(0.0).child(col().w(190.0).h_full().border_sides([0.0, 1.0, 0.0, 0.0], t.edge).child(shown(t, "tool-tables-scroll", tables)))
        .child(col().grow(1.0).w(0.0).min_w(0.0).h_full().child(grid).child(foot));
    sheet(t, vec![head, body])
}

// ── Made anew ───────────────────────────────────────────────────────────────────────────────

pub(super) fn labelled(t: &Theme, name: &str, inner: El) -> El {
    col().gap(5.0).child(caption(t, name, t.ink_muted)).child(inner)
}

fn script(s: &State, t: &Theme) -> El {
    let b = &s.bench;
    let template = &TEMPLATES[b.template];
    let made = b.script();
    let field = |edit: &TextEdit, key: &str, label: &str, hint: &str, get: Edit| labelled(t, label, in_box(t, boxed_input(t, edit, key, label, hint).on_edit(get)).w(190.0));
    let mut fields = row().w_full().px(16.0).py(12.0).gap(12.0).items_end().flex_wrap().border_sides([0.0, 0.0, 1.0, 0.0], t.edge)
        .child(labelled(t, "Template", menu_button(s, t, "tool-template", template.name, "Template", true)))
        .child(field(&b.name, "tool-class", "Name", "PlayerHealth", |s| &mut s.bench.name))
        .child(field(&b.space, "tool-space", "Namespace", "none", |s| &mut s.bench.space));
    if let Some((label, hint)) = template.second { fields = fields.child(field(&b.second, "tool-second", label, hint, |s| &mut s.bench.second)); }
    let (dir, unity) = s.export_dir("Scripts", "Scripts");
    let dir = slashed(&if template.editor { dir.join("Editor") } else { dir });
    let fine = made.is_ok();
    let head = bar(t, vec![
        el().grow(1.0).min_w(200.0).child(text(template.about).font(t.body).color(t.ink_muted).w_full().wrap_anywhere()),
        copy_button(s, t, "script", "Copy", fine, |s| s.bench.script().map(|(_, text)| text).unwrap_or_default()),
        when(fine && s.root.is_some(), button(t, "tool-write", if unity { "Write to Unity..." } else { "Write..." }, true, true)).help(format!("Into {dir}. Shows the file first.")).on_press(|s: &mut State| s.write_script()),
    ]);
    let body = match &made {
        Ok((_, text_)) => text(text_.clone()).key("tool-script").font(t.mono_small).color(t.ink).w_full().wrap_anywhere(),
        Err(_) if b.name.text.trim().is_empty() => words(t, "Type a name for the class to see the script.", t.ink_muted).key("tool-script-none"),
        Err(e) => words(t, e.clone(), t.paper_danger).key("tool-script-error").role("alert"),
    };
    let mut out = vec![head, fields, shown(t, "tool-script-scroll", el().w_full().padding(16.0).child(body))];
    if let Ok((file, _)) = &made { out.push(line_under(t, text(format!("{dir}/{file}")).font(t.small).color(t.ink_muted).truncate_head())); }
    sheet(t, out)
}

fn folders(s: &State, t: &Theme) -> El {
    let b = &s.bench;
    let planned = s.planned_folders();
    let fresh = planned.as_ref().map_or(0, |p| p.iter().filter(|(_, there)| !there).count());
    let head = bar(t, vec![
        caption(t, "Inside", t.ink_muted),
        in_box(t, boxed_input(t, &b.inside, "tool-inside", "Folder of the project they go into", "the project folder").on_edit(|s: &mut State| &mut s.bench.inside)).w(210.0),
        menu_button(s, t, "tool-outlines", "Start from", "Ready structures", true), spacer(),
        when(fresh > 0, button(t, "tool-make", &if fresh == 1 { "Make 1 folder".to_string() } else { format!("Make {fresh} folders") }, true, true)).on_press(|s: &mut State| s.make_folders()),
    ]);
    let outline = part(t, "Outline: what is set in lies inside", vec![], place(s, t, "tool-outline-scroll", area(s, t, "tool-outline", "Outline", "Art\n  Characters\n  Props", &b.outline, |s| &mut s.bench.outline)));
    let mut list = col().key("tool-folders").role("list").label("Folders").w_full().px(16.0).py(12.0).gap(2.0);
    match &planned {
        Ok(planned) => for (rel, there) in planned {
            list = list.child(row().key(format!("tool-folder:{}", slashed(rel))).w_full().min_h(24.0).pl((rel.components().count() - 1) as f32 * 18.0).gap(8.0).items_center().opacity(if *there { 0.6 } else { 1.0 })
                .child(icon(icons::FOLDER, (11.0, 9.0), 1.5, if *there { t.ink_muted } else { t.accent }))
                .child(text(rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).font(t.body).color(t.ink))
                .children(there.then(|| text("is there").font(t.small).color(t.ink_muted))));
        },
        Err(e) => list = list.child(words(t, e.clone(), t.paper_danger).key("tool-folders-error").role("alert")),
    }
    sheet(t, vec![head, two(t, true, outline, part(t, "What will be there", vec![], shown(t, "tool-folders-scroll", list)))])
}

fn guid(s: &State, t: &Theme) -> El {
    let b = &s.bench;
    let mut many = row().role("radiogroup").label("How many").gap(6.0);
    for n in [1, 5, 10, 50, 200] { many = many.child(choice(t, format!("tool-count:{n}"), &n.to_string(), b.count == n).on_press(move |s: &mut State| { s.bench.count = n; s.make_guids(); })); }
    let mut shapes = row().role("radiogroup").label("How they are written").gap(6.0).flex_wrap();
    for shape in Shape::ALL { shapes = shapes.child(choice(t, format!("tool-shape:{shape:?}"), shape.label(), b.shape == shape).on_press(move |s: &mut State| { s.bench.shape = shape; s.make_guids(); })); }
    let fields = row().w_full().px(16.0).py(12.0).gap(18.0).items_end().flex_wrap().border_sides([0.0, 0.0, 1.0, 0.0], t.edge).child(labelled(t, "How many", many)).child(labelled(t, "Written as", shapes))
        .child(toggle(t, "tool-by-time".into(), "In the order of time (version 7)", b.by_time).on_press(|s: &mut State| { s.bench.by_time ^= true; s.make_guids(); }));
    let head = bar(t, vec![
        el().grow(1.0).min_w(180.0).child(text("New identifiers that no one else has. A UUID is the same thing.").font(t.body).color(t.ink_muted).w_full().wrap_anywhere()),
        copy_button(s, t, "guid", "Copy", !b.guids.is_empty(), |s| s.bench.guids.clone()),
        button(t, "tool-guid-make", "Make", true, true).on_press(|s: &mut State| s.make_guids()),
    ]);
    let body = if b.guids.is_empty() { words(t, "Press Make.", t.ink_muted) } else { text(b.guids.clone()).key("tool-guids").font(t.mono).color(t.ink).w_full().wrap_anywhere() };
    sheet(t, vec![head, fields, shown(t, "tool-guids-scroll", el().w_full().padding(16.0).child(body))])
}

// ── Dialogs ─────────────────────────────────────────────────────────────────────────────────

pub fn file_dialog(s: &State, t: &Theme) -> El {
    let b = &s.bench;
    let (many, folder) = (crate::craft::list_of(b.tool), b.into == Goes::Folder);
    let found = b.choices();
    let mut list = col().key("tool-files").role("listbox").label(if folder { "Folders" } else { "Files" }).w_full().gap(1.0);
    let mut dir = None;
    for rel in &found {
        // Where several files are taken, a folder's can be taken together.
        if let (Some(_), Some(parent)) = (many, rel.parent()) && dir != Some(parent) {
            let to = parent.to_path_buf();
            let name = if parent.as_os_str().is_empty() { "The project folder".to_string() } else { slashed(parent) };
            list = list.child(row().w_full().px(8.0).pt(8.0).pb(3.0).gap(8.0).items_center().child(el().grow(1.0).min_w(0.0).child(text(name.clone()).font(t.small).color(t.muted).truncate_head()))
                .child(small_button(t, format!("tool-file-all:{}", slashed(parent)), "Take all", &format!("Take every file of {name}")).on_press(move |s: &mut State| s.craft_folder(&to))));
            dir = Some(parent);
        }
        let on = many.is_some_and(|i| b.craft.sources[i].iter().any(|f| f.rel.as_ref() == Some(*rel)));
        let (to, name) = ((*rel).clone(), if folder && rel.as_os_str().is_empty() { "The project folder".to_string() } else { slashed(rel) });
        list = list.child(pick(t, format!("tool-file:{}", slashed(rel)), name.clone(), on).child(text(name).font(t.body).color(t.text).truncate_head()).on_press(move |s: &mut State| s.tool_file(&to)));
    }
    if found.is_empty() { list = list.child(words(t, if b.files.is_empty() { "The project has nothing this tool can open." } else { "Nothing goes by these words." }, t.muted).key("tool-files-none")); }
    let field = in_box(t, boxed_input(t, &b.query, "tool-file-query", "Find", if folder { "Find a folder" } else { "Find a file" }).on_edit(|s: &mut State| &mut s.bench.query).autofocus()).w_full();
    let mut foot = vec![close(t, if many.is_some() { "Done" } else { "Cancel" }), gap()];
    if !folder { foot.push(button(t, "tool-disk", "From disk...", false, false).on_press_tx(|s: &mut State, tx| s.ask_tool_disk(tx))); }
    let (title, about) = match (folder, many) {
        (true, _) => ("Pick a folder", "Its files are shown with their new names before anything is renamed.".to_string()),
        (_, Some(i)) => ("Pick the files", format!("{} picked. A second press drops a file. They are only read.", b.craft.sources[i].len())),
        _ => ("Open a file", "The file is only read; the tool works on a copy of it.".to_string()),
    };
    Dialog::new(title, "tools", 640.0).about(about)
        .open(t, |s: &mut State| s.prompt_cancel(), col().w_full().gap(10.0).child(field).child(well(t, "tool-files-scroll", (t.window.1 - 320.0).clamp(140.0, 420.0), list)), foot)
}

pub fn save_dialog(s: &State, t: &Theme) -> El {
    let field = in_box(t, boxed_input(t, &s.bench.save_path, "tool-save-path", "Path in the project", "Docs/data.json").on_edit(|s: &mut State| &mut s.bench.save_path).on_submit(|s: &mut State, _| s.tool_save()).autofocus()).w_full();
    let body = col().w_full().gap(10.0).child(field).children((!s.bench.save_error.is_empty()).then(|| words(t, s.bench.save_error.clone(), t.danger).key("tool-save-error").role("alert")));
    Dialog::new("Save into the project", "tools", 540.0).about("A path from the project folder. Missing folders are made. A file that is there is replaced only after a question.").held()
        .open(t, |s: &mut State| s.prompt_cancel(), body, vec![close(t, "Cancel"), gap(), button(t, "tool-save-go", "Save", true, false).on_press(|s: &mut State| s.tool_save())])
}
