//! Markdown decorations for the live preview editor.
//!
//! The editor always holds the raw Markdown source. [`decorate`] only reports which byte
//! ranges are headings, syntax markers, emphasis and so on; the view styles them. Nothing here
//! changes the text, so a file is saved exactly as typed.
//!
//! The scanner is deliberately small and conservative (ATX headings, lists, quotes, fenced
//! code, inline code, `**strong**`, `*emphasis*`, links, block images). Anything it does not
//! recognise stays plain text.
//!
//! [`format`] is the other direction: it computes the source change for a toolbar command
//! (bold, heading, list and so on), which the app applies to the editor as one edit.

use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Heading text (without its `#` marker), level 1 to 6.
    Heading(u8),
    /// Syntax characters shown dimmed: `#`, `>`, `**`, backticks, fences, link targets.
    Marker,
    /// The `-`, `*` or `+` of a list item.
    Bullet,
    Strong,
    Emphasis,
    /// Inline code text.
    Code,
    /// A whole line of a fenced code block, fences included.
    CodeLine,
    /// A whole block quote line.
    Quote,
    /// Link text.
    Link,
    /// A line that is only an image, `![alt](src)`; `alt` is the alt text range.
    Image { alt: Range<usize> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoration {
    pub range: Range<usize>,
    pub kind: Kind,
}

/// Whether `name` is a Markdown file by its extension.
pub fn is_markdown(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

/// Decorations of `text`, as byte ranges into it, in source order by line.
pub fn decorate(text: &str) -> Vec<Decoration> {
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut start = 0;
    for line in text.split('\n') {
        let end = start + line.len();
        block(line.trim_end_matches('\r'), start, &mut fence, &mut out);
        start = end + 1;
    }
    out
}

fn push(out: &mut Vec<Decoration>, range: Range<usize>, kind: Kind) {
    if range.start < range.end {
        out.push(Decoration { range, kind });
    }
}

/// The fence character and length when `s` (indent removed) opens or closes a code fence.
fn fence_of(s: &str) -> Option<(u8, usize)> {
    let c = *s.as_bytes().first()?;
    if c != b'`' && c != b'~' {
        return None;
    }
    let n = s.bytes().take_while(|b| *b == c).count();
    (n >= 3).then_some((c, n))
}

fn block(line: &str, at: usize, fence: &mut Option<(u8, usize)>, out: &mut Vec<Decoration>) {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let body = &line[indent..];
    let whole = at..at + line.len();

    if let Some((c, n)) = *fence {
        push(out, whole.clone(), Kind::CodeLine);
        if fence_of(body).is_some_and(|(fc, fn_)| fc == c && fn_ >= n) && body.trim_matches(c as char).trim().is_empty() {
            push(out, whole, Kind::Marker);
            *fence = None;
        }
        return;
    }
    if indent <= 3
        && let Some(f) = fence_of(body)
    {
        push(out, whole.clone(), Kind::CodeLine);
        push(out, whole, Kind::Marker);
        *fence = Some(f);
        return;
    }

    let at = at + indent;
    // ATX heading: one to six `#`, then a space or the end of the line.
    let hashes = body.bytes().take_while(|b| *b == b'#').count();
    if (1..=6).contains(&hashes) && indent <= 3 && (body.len() == hashes || body.as_bytes()[hashes] == b' ') {
        let text_at = (hashes + 1).min(body.len());
        push(out, at..at + hashes, Kind::Marker);
        push(out, at + text_at..at + body.len(), Kind::Heading(hashes as u8));
        inline(&body[text_at..], at + text_at, out);
        return;
    }
    if let Some(rest) = body.strip_prefix('>') {
        push(out, whole, Kind::Quote);
        push(out, at..at + 1, Kind::Marker);
        inline(rest, at + 1, out);
        return;
    }
    // Bullet list item: `- `, `* ` or `+ `.
    if body.len() >= 2 && matches!(body.as_bytes()[0], b'-' | b'*' | b'+') && body.as_bytes()[1] == b' ' {
        push(out, at..at + 1, Kind::Bullet);
        inline(&body[2..], at + 2, out);
        return;
    }
    // Numbered list item: digits, `.` or `)`, a space.
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=9).contains(&digits) && body.len() > digits + 1 && matches!(body.as_bytes()[digits], b'.' | b')') && body.as_bytes()[digits + 1] == b' ' {
        push(out, at..at + digits + 1, Kind::Marker);
        inline(&body[digits + 2..], at + digits + 2, out);
        return;
    }
    // A line that is only an image.
    if let Some(rest) = body.strip_prefix("![")
        && let Some(alt_len) = rest.find("](")
        && body.trim_end().ends_with(')')
        && !rest[alt_len + 2..].trim_end().trim_end_matches(')').contains(')')
    {
        push(out, at..at + body.len(), Kind::Marker);
        out.push(Decoration { range: at..at + body.len(), kind: Kind::Image { alt: at + 2..at + 2 + alt_len } });
        return;
    }
    inline(body, at, out);
}

/// The byte offset of the closing `delim` in `s`, when it closes non-empty content that does
/// not end in a space.
fn closing(s: &str, delim: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = s[from..].find(delim) {
        let i = from + i;
        if i > 0 && !s[..i].ends_with(' ') {
            return Some(i);
        }
        from = i + delim.len();
    }
    None
}

fn is_word(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

fn inline(s: &str, at: usize, out: &mut Vec<Decoration>) {
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let c = rest.as_bytes()[0];
        let pos = at + i;
        match c {
            b'\\' => {
                // A backslash escapes the next character.
                i += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
                continue;
            }
            b'`' => {
                let n = rest.bytes().take_while(|b| *b == b'`').count();
                let ticks = &rest[..n];
                if let Some(len) = rest[n..].find(ticks) {
                    push(out, pos..pos + n, Kind::Marker);
                    push(out, pos + n..pos + n + len, Kind::Code);
                    push(out, pos + n + len..pos + 2 * n + len, Kind::Marker);
                    i += 2 * n + len;
                } else {
                    i += n;
                }
                continue;
            }
            b'*' | b'_' => {
                let run = rest.bytes().take_while(|b| *b == c).count();
                let n = run.min(2);
                let delim = &rest[..n];
                let inner = &rest[n..];
                let before = s[..i].chars().next_back();
                // `_` only opens at a word boundary, so snake_case names stay plain.
                let opens = !inner.starts_with(' ') && !inner.is_empty() && (c == b'*' || !is_word(before));
                if run <= 2
                    && opens
                    && let Some(len) = closing(inner, delim)
                    && (c == b'*' || !is_word(inner[len + n..].chars().next()))
                {
                    push(out, pos..pos + n, Kind::Marker);
                    push(out, pos + n..pos + n + len, if n == 2 { Kind::Strong } else { Kind::Emphasis });
                    push(out, pos + n + len..pos + 2 * n + len, Kind::Marker);
                    i += 2 * n + len;
                } else {
                    i += run;
                }
                continue;
            }
            b'[' => {
                if let Some(text_len) = rest[1..].find("](")
                    && !rest[1..1 + text_len].contains('[')
                    && let Some(url_len) = rest[text_len + 3..].find(')')
                {
                    let close = pos + 1 + text_len;
                    push(out, pos..pos + 1, Kind::Marker);
                    push(out, pos + 1..close, Kind::Link);
                    push(out, close..close + 3 + url_len, Kind::Marker);
                    i += text_len + 4 + url_len;
                    continue;
                }
            }
            _ => {}
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
}


/// A formatting command of the editor toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    H1,
    H2,
    Bold,
    Italic,
    Code,
    Bullet,
    Quote,
    Link,
}

impl Format {
    pub const ALL: [Format; 8] =
        [Format::H1, Format::H2, Format::Bold, Format::Italic, Format::Code, Format::Bullet, Format::Quote, Format::Link];

    pub fn id(self) -> &'static str {
        match self {
            Format::H1 => "h1",
            Format::H2 => "h2",
            Format::Bold => "bold",
            Format::Italic => "italic",
            Format::Code => "code",
            Format::Bullet => "bullet",
            Format::Quote => "quote",
            Format::Link => "link",
        }
    }

    /// The accessible name, also shown as the tooltip.
    pub fn name(self) -> &'static str {
        match self {
            Format::H1 => "Heading 1",
            Format::H2 => "Heading 2",
            Format::Bold => "Bold (Cmd+B)",
            Format::Italic => "Italic (Cmd+I)",
            Format::Code => "Inline code",
            Format::Bullet => "Bullet list",
            Format::Quote => "Quote",
            Format::Link => "Link",
        }
    }
}

/// One replacement of the source and the selection to leave after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub range: Range<usize>,
    pub text: String,
    pub select: Range<usize>,
}

/// The change that applies `format` to the selection `sel` of `text`, or takes it off when
/// it is already there. `sel` must lie on character boundaries.
pub fn format(text: &str, sel: Range<usize>, format: Format) -> Change {
    let end = sel.end.min(text.len());
    let sel = sel.start.min(end)..end;
    match format {
        Format::H1 => lines(text, sel, |all| heading(all, 1)),
        Format::H2 => lines(text, sel, |all| heading(all, 2)),
        Format::Bold => wrap(text, sel, b'*', 2),
        Format::Italic => wrap(text, sel, b'*', 1),
        Format::Code => wrap(text, sel, b'`', 1),
        Format::Bullet => lines(text, sel, |all| prefix(all, "- ")),
        Format::Quote => lines(text, sel, |all| prefix(all, "> ")),
        Format::Link => {
            let label = if sel.is_empty() { "text" } else { &text[sel.clone()] };
            let select = if sel.is_empty() { sel.start + 1..sel.start + 1 + label.len() } else { sel.start + label.len() + 3..sel.start + label.len() + 6 };
            Change { range: sel, text: format!("[{label}](url)"), select }
        }
    }
}

/// Whether a run of `run` delimiter characters carries an `n`-character mark: `*` alone is
/// emphasis, `**` strong and `***` both.
fn marked(c: u8, n: usize, run: usize) -> bool {
    if c == b'*' && n == 1 { run == 1 || run == 3 } else { run >= n }
}

fn wrap(text: &str, sel: Range<usize>, c: u8, n: usize) -> Change {
    let bytes = text.as_bytes();
    let before = bytes[..sel.start].iter().rev().take_while(|b| **b == c).count();
    let after = bytes[sel.end..].iter().take_while(|b| **b == c).count();
    let inner = &text[sel.clone()];
    if marked(c, n, before.min(after)) {
        // The delimiters sit just outside the selection.
        return Change { range: sel.start - n..sel.end + n, text: inner.to_string(), select: sel.start - n..sel.end - n };
    }
    let lead = inner.bytes().take_while(|b| *b == c).count();
    let trail = inner.bytes().rev().take_while(|b| *b == c).count();
    if inner.len() > 2 * n && lead + trail < inner.len() && marked(c, n, lead.min(trail)) {
        // The selection includes the delimiters.
        return Change { range: sel.clone(), text: inner[n..inner.len() - n].to_string(), select: sel.start..sel.end - 2 * n };
    }
    let delim = (c as char).to_string().repeat(n);
    Change { range: sel.clone(), text: format!("{delim}{inner}{delim}"), select: sel.start + n..sel.end + n }
}

/// Rewrites the whole lines `sel` touches with `edit`, keeping the caret at its place in the
/// line, or selecting the rewritten lines when there was a selection.
fn lines(text: &str, sel: Range<usize>, edit: impl Fn(&[&str]) -> Vec<String>) -> Change {
    let start = text[..sel.start].rfind('\n').map_or(0, |i| i + 1);
    // A selection that ends at the start of a line does not touch that line.
    let last = if sel.end > sel.start && text[..sel.end].ends_with('\n') { sel.end - 1 } else { sel.end };
    let end = text[last..].find('\n').map_or(text.len(), |i| last + i);
    let old: Vec<&str> = text[start..end].split('\n').collect();
    let new = edit(&old).join("\n");
    let select = if sel.is_empty() {
        let from_end = end - sel.start;
        let caret = start + new.len().saturating_sub(from_end);
        caret..caret
    } else {
        start..start + new.len()
    };
    Change { range: start..end, text: new, select }
}

/// The heading level of `line` and its text without the `#` marker.
fn heading_of(line: &str) -> (usize, &str) {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    match line.as_bytes().get(hashes) {
        _ if !(1..=6).contains(&hashes) => (0, line),
        None => (hashes, ""),
        Some(b' ') => (hashes, &line[hashes + 1..]),
        Some(_) => (0, line),
    }
}

/// The lines a block command applies to: the ones with text, or the only line.
fn applies(all: &[&str], line: &str) -> bool {
    all.len() == 1 || !line.trim().is_empty()
}

fn heading(all: &[&str], level: usize) -> Vec<String> {
    let on = all.iter().filter(|l| applies(all, l)).all(|l| heading_of(l).0 == level);
    all.iter()
        .map(|l| match (applies(all, l), on) {
            (false, _) => l.to_string(),
            (true, true) => heading_of(l).1.to_string(),
            (true, false) => format!("{} {}", "#".repeat(level), heading_of(l).1),
        })
        .collect()
}

fn prefix(all: &[&str], prefix: &str) -> Vec<String> {
    let on = all.iter().filter(|l| applies(all, l)).all(|l| l.starts_with(prefix));
    all.iter()
        .map(|l| match (applies(all, l), on) {
            (false, _) => l.to_string(),
            (true, true) => l[prefix.len()..].to_string(),
            (true, false) if l.starts_with(prefix) => l.to_string(),
            (true, false) => format!("{prefix}{l}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Applies `f` to `text`, where `{` and `}` mark the selection (or `|` the caret), and
    /// returns the result marked the same way.
    fn apply(text: &str, f: Format) -> String {
        let (plain, sel) = match text.find('|') {
            Some(i) => (text.replacen('|', "", 1), i..i),
            None => {
                let a = text.find('{').unwrap();
                let b = text.find('}').unwrap() - 1;
                (text.replacen('{', "", 1).replacen('}', "", 1), a..b)
            }
        };
        let c = format(&plain, sel, f);
        let mut out = plain.clone();
        out.replace_range(c.range.clone(), &c.text);
        assert!(out.is_char_boundary(c.select.start) && out.is_char_boundary(c.select.end) && c.select.end <= out.len());
        if c.select.is_empty() {
            out.insert(c.select.start, '|');
        } else {
            out.insert(c.select.end, '}');
            out.insert(c.select.start, '{');
        }
        out
    }

    #[test]
    fn inline_formats_toggle() {
        assert_eq!(apply("a {b c} d", Format::Bold), "a **{b c}** d");
        assert_eq!(apply("a **{b c}** d", Format::Bold), "a {b c} d");
        assert_eq!(apply("a {**b c**} d", Format::Bold), "a {b c} d");
        assert_eq!(apply("a| b", Format::Bold), "a**|** b");
        assert_eq!(apply("a**|** b", Format::Bold), "a| b");
        assert_eq!(apply("{ветер}", Format::Italic), "*{ветер}*");
        assert_eq!(apply("*{ветер}*", Format::Italic), "{ветер}");
        // Emphasis inside strong is added, not mistaken for it.
        assert_eq!(apply("**{a}**", Format::Italic), "***{a}***");
        assert_eq!(apply("***{a}***", Format::Bold), "*{a}*");
        assert_eq!(apply("***{a}***", Format::Italic), "**{a}**");
        assert_eq!(apply("run {cargo test}", Format::Code), "run `{cargo test}`");
        assert_eq!(apply("run `{cargo test}`", Format::Code), "run {cargo test}");
        assert_eq!(apply("see {docs}.", Format::Link), "see [docs]({url}).");
        assert_eq!(apply("see |", Format::Link), "see [{text}](url)");
    }

    #[test]
    fn block_formats_toggle_whole_lines() {
        assert_eq!(apply("a\nNor|th\nb", Format::H1), "a\n# Nor|th\nb");
        assert_eq!(apply("a\n# Nor|th\nb", Format::H1), "a\nNor|th\nb");
        assert_eq!(apply("# Nor|th", Format::H2), "## Nor|th");
        assert_eq!(apply("### |North", Format::H2), "## |North");
        assert_eq!(apply("|", Format::H1), "# |");
        assert_eq!(apply("#|", Format::H1), "|");
        assert_eq!(apply("x\n{a\n\nb\n}c", Format::Bullet), "x\n{- a\n\n- b}\nc");
        assert_eq!(apply("{- a\nb}", Format::Bullet), "{- a\n- b}");
        assert_eq!(apply("{- a\n- b}", Format::Bullet), "{a\nb}");
        assert_eq!(apply("wi|nd", Format::Quote), "> wi|nd");
        assert_eq!(apply(">| wind", Format::Quote), "|wind");
    }

    fn kinds(text: &str) -> Vec<(&str, Kind)> {
        decorate(text).into_iter().map(|d| (&text[d.range], d.kind)).collect()
    }

    #[test]
    fn headings_and_lists() {
        assert_eq!(kinds("# North relay"), [("#", Kind::Marker), ("North relay", Kind::Heading(1))]);
        assert_eq!(kinds("## Field"), [("##", Kind::Marker), ("Field", Kind::Heading(2))]);
        assert_eq!(kinds("#hashtag and ####### seven"), []);
        assert_eq!(kinds("- wind"), [("-", Kind::Bullet)]);
        assert_eq!(kinds("  * wind"), [("*", Kind::Bullet)]);
        assert_eq!(kinds("12. wind"), [("12.", Kind::Marker)]);
        assert_eq!(kinds("-not a list"), []);
    }

    #[test]
    fn inline_marks() {
        assert_eq!(kinds("a **b c** d"), [("**", Kind::Marker), ("b c", Kind::Strong), ("**", Kind::Marker)]);
        assert_eq!(kinds("*it* and _it_"), [
            ("*", Kind::Marker), ("it", Kind::Emphasis), ("*", Kind::Marker),
            ("_", Kind::Marker), ("it", Kind::Emphasis), ("_", Kind::Marker),
        ]);
        assert_eq!(kinds("snake_case_name, 2 * 3 * 4, \\*not\\*"), []);
        assert_eq!(kinds("run `cargo test` now"), [("`", Kind::Marker), ("cargo test", Kind::Code), ("`", Kind::Marker)]);
        assert_eq!(kinds("see [docs](a/b.md)."), [("[", Kind::Marker), ("docs", Kind::Link), ("](a/b.md)", Kind::Marker)]);
        assert_eq!(kinds("`*x*`"), [("`", Kind::Marker), ("*x*", Kind::Code), ("`", Kind::Marker)]);
    }

    #[test]
    fn fences_quotes_and_images() {
        let text = "```rust\n# not a heading\n```\n> quoted *x*";
        assert_eq!(kinds(text), [
            ("```rust", Kind::CodeLine), ("```rust", Kind::Marker),
            ("# not a heading", Kind::CodeLine),
            ("```", Kind::CodeLine), ("```", Kind::Marker),
            ("> quoted *x*", Kind::Quote), (">", Kind::Marker),
            ("*", Kind::Marker), ("x", Kind::Emphasis), ("*", Kind::Marker),
        ]);
        let image = "![tower](art/tower.png)";
        assert_eq!(decorate(image)[1], Decoration { range: 0..image.len(), kind: Kind::Image { alt: 2..7 } });
    }

    #[test]
    fn ranges_stay_on_char_boundaries_with_crlf_and_unicode() {
        let text = "# Башня ⌘\r\n- *ветер* и `код`\r\n**незакрыто\r\n";
        for d in decorate(text) {
            assert!(text.is_char_boundary(d.range.start) && text.is_char_boundary(d.range.end), "{d:?}");
            assert!(!text[d.range.clone()].contains(['\r', '\n']), "{d:?}");
        }
        assert!(is_markdown("North relay.MD") && !is_markdown("notes.txt"));
    }
}
