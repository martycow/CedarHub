//! A Markdown text as it reads: the preview of the editors and the page of a design document.
//! It only draws; the source is never changed, and nothing is fetched.

use std::path::Path;

use rune::{El, ImageFilter, Span, col, el, rich, row, text};

use super::icons::{self, icon};
use super::kit::{keycap, on_accent};
use super::theme::{Cut, FAMILY, Theme};
use crate::app::State;
use crate::markdown::{self, Block, Line, Look};

/// A run of text in `font` with its strong, linked and coded parts.
fn run(t: &Theme, line: &Line, font: rune::TextStyle) -> El {
    let mut spans = Vec::new();
    let mut code = Vec::new();
    for (range, look) in &line.looks {
        let span = Span::new(range.start, range.end);
        spans.push(match look {
            Look::Strong => span.bold(),
            Look::Emphasis => span.italic(),
            Look::Link => span.color(t.accent).underline(t.accent.alpha(0.5)),
            Look::Code => {
                code.push((range.clone(), FAMILY));
                span.bg(t.paper_line, 2.0)
            }
        });
    }
    spans.sort_by_key(|s| s.start);
    rich(line.text.clone(), spans).font(font).color(t.ink).span_families(code).w_full().wrap_anywhere()
}

/// Whether a table column tells keys of the keyboard, by its name.
fn keys_column(name: &str) -> bool {
    let name = name.to_lowercase();
    ["keyboard", "клавиат", "hotkey", "shortcut"].iter().any(|w| name.contains(w))
}

/// `A / D` as two keys of the keyboard. Anything longer than a key's name stays text.
fn keys(t: &Theme, line: &Line) -> Option<El> {
    let parts: Vec<&str> = line.text.split('/').map(str::trim).collect();
    if parts.iter().any(|p| p.is_empty() || p.chars().count() > 12 || p.split_whitespace().count() > 2) {
        return None;
    }
    let mut out = row().gap(6.0).items_center().flex_wrap();
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            out = out.child(text("/").font(t.read).color(t.ink_muted));
        }
        out = out.child(keycap(t, part));
    }
    Some(out)
}

fn table(t: &Theme, head: &[Line], rows: &[Vec<Line>]) -> El {
    let line = if t.dark_paper { t.line_dim } else { t.edge };
    let cell = |i: usize, inner: El| el().grow(1.0).w(0.0).min_w(0.0).px(12.0).py(7.0).border_sides([0.0, 0.0, 0.0, if i > 0 { 1.0 } else { 0.0 }], line).child(inner);
    let mut out = col().w_full();
    let mut top = row().w_full().items_stretch().fill(t.paper_line);
    for (i, name) in head.iter().enumerate() {
        top = top.child(cell(i, run(t, name, t.read_strong)));
    }
    out = out.child(top);
    for cells in rows {
        let mut one = row().w_full().items_stretch().border_sides([1.0, 0.0, 0.0, 0.0], line);
        for (i, name) in head.iter().enumerate() {
            let empty = Line::default();
            let words = cells.get(i).unwrap_or(&empty);
            let inner = if i > 0 && keys_column(&name.text) { keys(t, words) } else { None };
            one = one.child(cell(i, inner.unwrap_or_else(|| run(t, words, if i == 0 { t.read_strong } else { t.read }))));
        }
        out = out.child(one);
    }
    // The corners of the frame are cut, so the rows stand a pixel inside it.
    el().w_full().padding(2.0).cut(t.paper, line).child(out)
}

/// The look of a diagram: the paper and ink of the page.
pub fn diagram_style(t: &Theme) -> rune_mermaid::DiagramStyle {
    let mut style = rune_mermaid::DiagramStyle::neutral(t.dark_paper).min_scale(0.5);
    let line = if t.dark_paper { t.line } else { t.ink };
    (style.text, style.muted, style.line) = (t.ink, t.ink_muted, line);
    (style.surface, style.surface_border) = (t.paper_inset, t.ink_muted);
    (style.node_fill, style.node_border, style.cluster_fill) = (t.paper, line, t.paper_line);
    (style.note_fill, style.note_border) = (t.paper_line, t.ink_muted);
    (style.font, style.max_width) = (t.body, 660.0);
    style
}

/// The whole of `source`; pictures are looked up from the folder of `base`.
pub fn page(s: &State, t: &Theme, source: &str, base: &Path) -> El {
    let mut out = col().w_full().gap(10.0);
    for (i, block) in markdown::read(source).into_iter().enumerate() {
        let part = match block {
            Block::Heading(level, line) => {
                let font = match level {
                    1 => t.display,
                    2 => t.heading,
                    3 => t.card,
                    _ => t.read_strong,
                };
                let head = run(t, &line, font).color(if t.dark_paper { t.title } else { t.ink }).role("heading").label(line.text.clone());
                col().w_full().pt(if i == 0 { 0.0 } else if level <= 2 { 14.0 } else { 6.0 }).child(head)
            }
            Block::Para(line) => run(t, &line, t.read),
            Block::Item { depth, number, done, line } => {
                let mark = match (done, number) {
                    (Some(done), _) => el().mt(3.0).size(16.0, 16.0).center().cut(if done { t.accent } else { t.paper_inset }, if done { t.accent } else { t.ink_muted })
                        .children(done.then(|| icon(icons::TICK, (7.0, 5.0), 1.5, on_accent(t)))),
                    (None, Some(n)) => text(n).font(t.read).color(t.accent),
                    (None, None) => el().mt(8.0).size(6.0, 6.0).fill(t.accent),
                };
                row().w_full().pl(4.0 + depth as f32 * 20.0).gap(10.0).items_start().child(mark)
                    .child(el().grow(1.0).w(0.0).min_w(0.0).child(run(t, &line, t.read).color(if done == Some(true) { t.ink_muted } else { t.ink })))
            }
            Block::Quote(line) => row().w_full().gap(14.0).items_stretch().child(el().w(5.0).fill(t.paper_violet))
                .child(el().grow(1.0).w(0.0).min_w(0.0).py(2.0).child(run(t, &line, t.read))),
            Block::Code(lang, code) if lang.eq_ignore_ascii_case("mermaid") => match rune_mermaid::try_render(&code, &diagram_style(t)) {
                Ok(drawn) => col().w_full().py(6.0).child(drawn),
                Err(e) => text(format!("Diagram: {e}")).font(t.read).color(t.paper_danger).w_full().wrap_anywhere(),
            },
            Block::Code(_, code) => el().w_full().px(12.0).py(10.0).cut(t.paper_inset, t.paper_line).child(text(code).font(t.mono_small).color(t.ink).w_full().wrap_anywhere()),
            Block::Table { head, rows } => table(t, &head, &rows),
            Block::Rule => el().w_full().py(6.0).child(el().w_full().h(1.0).fill(t.edge)),
            Block::Image { alt, src } => match s.inline_image(base, &src).and_then(|image| image.size().map(|size| (image, size))) {
                Some((image, [w, h])) if w > 0 && h > 0 => {
                    let small = w.max(h) <= 256;
                    let k = (660.0 / w as f32).min(440.0 / h as f32).min(if small { 4.0 } else { 1.0 });
                    el().role("img").label(alt).size((w as f32 * k).round(), (h as f32 * k).round()).pixels(image.pixels()).image_filter(if small { ImageFilter::Nearest } else { ImageFilter::Linear })
                }
                _ => el().w_full().h(88.0).center().cut(t.paper_inset, t.edge).child(text(format!("Picture not found: {}", if alt.is_empty() { src } else { alt })).font(t.read).color(t.ink_muted).truncate()),
            },
        };
        out = out.child(part);
    }
    out
}
