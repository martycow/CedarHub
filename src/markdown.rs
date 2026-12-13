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
    /// A whole line of a pipe table.
    TableLine,
    /// A cell of a table's first row.
    TableHead,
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
    let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let tables = table_lines(&lines);
    for (i, line) in lines.iter().enumerate() {
        match tables[i] {
            Some(part) => table_line(line, start, part, &mut out),
            None => block(line, start, &mut fence, &mut out),
        }
        // `split` cut one `\n`; a `\r` before it was trimmed off `line`.
        start += text[start..].find('\n').unwrap_or(line.len()) + 1;
    }
    out
}

/// A table line: the pipes are markers, the delimiter row is one marker and header cells have
/// a mark of their own.
fn table_line(line: &str, at: usize, part: TablePart, out: &mut Vec<Decoration>) {
    push(out, at..at + line.len(), Kind::TableLine);
    if part == TablePart::Delimiter {
        push(out, at..at + line.len(), Kind::Marker);
        return;
    }
    let pipes = pipes(line);
    let mut from = line.len() - line.trim_start().len();
    for p in pipes.iter().copied().chain([line.len()]) {
        let cell = &line[from.min(p)..p];
        let a = from.min(p) + (cell.len() - cell.trim_start().len());
        let b = a + cell.trim().len();
        if part == TablePart::Header {
            push(out, at + a..at + b, Kind::TableHead);
        } else {
            inline(&line[a..b], at + a, out);
        }
        if p < line.len() {
            push(out, at + p..at + p + 1, Kind::Marker);
        }
        from = p + 1;
    }
}

fn push(out: &mut Vec<Decoration>, range: Range<usize>, kind: Kind) {
    if range.start < range.end {
        out.push(Decoration { range, kind });
    }
}

/// Whether `name` is a Mermaid diagram file, by its extension.
pub fn is_diagram(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".mmd") || lower.ends_with(".mermaid")
}

/// The sources of the ```` ```mermaid ```` fenced blocks of a Markdown text, in order.
pub fn mermaid_blocks(text: &str) -> Vec<String> {
    // The open fence: its marker, whether it is a Mermaid block, and the block's text so far.
    type Open = ((u8, usize), bool, String);
    let (mut out, mut open): (Vec<String>, Option<Open>) = (Vec::new(), None);
    for line in text.lines() {
        let body = line.trim_start();
        match &mut open {
            Some((f, mermaid, src)) => {
                if fence_of(body).is_some_and(|(c, n)| c == f.0 && n >= f.1) && body.trim_matches(f.0 as char).trim().is_empty() {
                    if *mermaid {
                        out.push(std::mem::take(src));
                    }
                    open = None;
                } else if *mermaid {
                    src.push_str(line);
                    src.push('\n');
                }
            }
            None => {
                if let Some(f) = fence_of(body) {
                    let info = body.trim_start_matches(f.0 as char).trim().to_ascii_lowercase();
                    open = Some((f, info == "mermaid", String::new()));
                }
            }
        }
    }
    out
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

    // A one-line HTML comment, such as the block trace of an assembled design document.
    if body.starts_with("<!--") && body.trim_end().ends_with("-->") {
        push(out, whole, Kind::Marker);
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
    H3,
    Bold,
    Italic,
    Code,
    Link,
    Bullet,
    Number,
    Check,
    Quote,
    Table,
}

impl Format {
    pub const ALL: [Format; 12] = [
        Format::H1, Format::H2, Format::H3, Format::Bold, Format::Italic, Format::Code, Format::Link,
        Format::Bullet, Format::Number, Format::Check, Format::Quote, Format::Table,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Format::H1 => "h1",
            Format::H2 => "h2",
            Format::H3 => "h3",
            Format::Bold => "bold",
            Format::Italic => "italic",
            Format::Code => "code",
            Format::Bullet => "bullet",
            Format::Number => "number",
            Format::Check => "check",
            Format::Table => "table",
            Format::Quote => "quote",
            Format::Link => "link",
        }
    }

    /// The accessible name, also shown as the tooltip.
    pub fn name(self) -> &'static str {
        match self {
            Format::H1 => "Heading 1",
            Format::H2 => "Heading 2",
            Format::H3 => "Heading 3",
            Format::Bold => "Bold (Cmd+B)",
            Format::Italic => "Italic (Cmd+I)",
            Format::Code => "Inline code",
            Format::Bullet => "Bullet list",
            Format::Number => "Numbered list",
            Format::Check => "List of checkboxes",
            Format::Table => "Table",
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
        Format::H3 => lines(text, sel, |all| heading(all, 3)),
        Format::Bold => wrap(text, sel, b'*', 2),
        Format::Italic => wrap(text, sel, b'*', 1),
        Format::Code => wrap(text, sel, b'`', 1),
        Format::Bullet => lines(text, sel, |all| prefix(all, "- ")),
        Format::Check => lines(text, sel, |all| prefix(all, "- [ ] ")),
        Format::Number => lines(text, sel, number),
        Format::Table => {
            // A table stands on lines of its own, after the line of the caret.
            let at = text[sel.end..].find('\n').map_or(text.len(), |i| sel.end + i);
            let lead = if at == 0 || text[..at].ends_with('\n') { "" } else { "\n\n" };
            let table = format!("{lead}| Name | Value |\n| ---- | ----- |\n|      |       |\n");
            let name = at + lead.len() + 2;
            Change { range: at..at, text: table, select: name..name + 4 }
        }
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

/// The text of `line` after its number (`12. `), when it has one.
fn numbered(line: &str) -> Option<&str> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    (1..=4).contains(&digits).then(|| line[digits..].strip_prefix(". ")).flatten()
}

fn number(all: &[&str]) -> Vec<String> {
    let on = all.iter().filter(|l| applies(all, l)).all(|l| numbered(l).is_some());
    let mut n = 0;
    all.iter()
        .map(|l| {
            if !applies(all, l) {
                return l.to_string();
            }
            n += 1;
            let body = numbered(l).unwrap_or(l);
            if on { body.to_string() } else { format!("{n}. {body}") }
        })
        .collect()
}

// ── The text as it reads ───────────────────────────────────────────────────────────────────

/// How a range of a [`Line`] looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Strong,
    Emphasis,
    Code,
    Link,
}

/// A run of text without its Markdown marks, and how its parts look.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub looks: Vec<(Range<usize>, Look)>,
}

/// A part of a text as a reader sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading(u8, Line),
    Para(Line),
    /// A list item: how deep it stands, what stands before it, and a checkbox's state.
    Item { depth: usize, number: Option<String>, done: Option<bool>, line: Line },
    Quote(Line),
    /// A fenced block: its language and its text.
    Code(String, String),
    Table { head: Vec<Line>, rows: Vec<Vec<Line>> },
    Image { alt: String, src: String },
    Rule,
}

/// `src` without its inline marks.
pub fn plain(src: &str) -> Line {
    let mut marks = Vec::new();
    inline(src, 0, &mut marks);
    // `[[name]]` and `[[name|words]]` read as their words.
    let mut at = 0;
    while let Some(a) = src[at..].find("[[").map(|i| at + i) {
        let Some(b) = src[a..].find("]]").map(|i| a + i) else { break };
        if !src[a..b].contains('\n') && b > a + 2 {
            let from = src[a..b].find('|').map_or(a + 2, |i| a + i + 1);
            marks.retain(|m| m.range.end <= a || m.range.start >= b + 2);
            push(&mut marks, a..from, Kind::Marker);
            push(&mut marks, from..b, Kind::Link);
            push(&mut marks, b..b + 2, Kind::Marker);
        }
        at = b + 2;
    }
    let mut cut: Vec<Range<usize>> = marks.iter().filter(|m| m.kind == Kind::Marker).map(|m| m.range.clone()).collect();
    cut.sort_by_key(|r| r.start);
    let mut text = String::new();
    let mut from = 0;
    for c in &cut {
        if c.start >= from {
            text.push_str(&src[from..c.start]);
            from = c.end;
        }
    }
    text.push_str(&src[from..]);
    // Where a byte of the source stands in the text.
    let moved = |at: usize| at - cut.iter().map(|c| c.end.min(at).saturating_sub(c.start)).sum::<usize>();
    let mut looks: Vec<_> = marks.iter().filter_map(|m| {
        let look = match m.kind {
            Kind::Strong => Look::Strong,
            Kind::Emphasis => Look::Emphasis,
            Kind::Code => Look::Code,
            Kind::Link => Look::Link,
            _ => return None,
        };
        let range = moved(m.range.start)..moved(m.range.end);
        (range.start < range.end).then_some((range, look))
    }).collect();
    looks.sort_by_key(|(r, _)| r.start);
    Line { text, looks }
}

/// The parts of `text`, top to bottom.
pub fn read(text: &str) -> Vec<Block> {
    let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let tables = table_lines(&lines);
    let mut out: Vec<Block> = Vec::new();
    let mut para: Vec<&str> = Vec::new();
    let mut quote: Vec<&str> = Vec::new();
    let mut i = 0;
    let flush = |out: &mut Vec<Block>, para: &mut Vec<&str>, quote: &mut Vec<&str>| {
        if !para.is_empty() {
            out.push(Block::Para(plain(&para.join("\n"))));
            para.clear();
        }
        if !quote.is_empty() {
            out.push(Block::Quote(plain(&quote.join("\n"))));
            quote.clear();
        }
    };
    while i < lines.len() {
        let line = lines[i];
        let body = line.trim_start();
        if tables[i] == Some(TablePart::Header) {
            flush(&mut out, &mut para, &mut quote);
            let row = |l: &str| cells(l).unwrap_or_default().into_iter().map(plain).collect::<Vec<_>>();
            let head = row(line);
            let mut rows = Vec::new();
            i += 2;
            while i < lines.len() && tables[i] == Some(TablePart::Row) {
                rows.push(row(lines[i]));
                i += 1;
            }
            out.push(Block::Table { head, rows });
            continue;
        }
        i += 1;
        if let Some((c, n)) = fence_of(body) {
            flush(&mut out, &mut para, &mut quote);
            let lang = body.trim_start_matches(c as char).trim().to_string();
            let mut code = Vec::new();
            while i < lines.len() {
                let l = lines[i].trim_start();
                i += 1;
                if fence_of(l).is_some_and(|(fc, fn_)| fc == c && fn_ >= n) && l.trim_matches(c as char).trim().is_empty() {
                    break;
                }
                code.push(lines[i - 1]);
            }
            out.push(Block::Code(lang, code.join("\n")));
            continue;
        }
        if body.starts_with("<!--") && body.trim_end().ends_with("-->") {
            continue;
        }
        if body.is_empty() {
            flush(&mut out, &mut para, &mut quote);
            continue;
        }
        if let Some(q) = body.strip_prefix('>') {
            if !para.is_empty() {
                flush(&mut out, &mut para, &mut quote);
            }
            quote.push(q.trim_start());
            continue;
        }
        let (level, title) = heading_of(body);
        if level > 0 {
            flush(&mut out, &mut para, &mut quote);
            out.push(Block::Heading(level as u8, plain(title.trim_end_matches(['#', ' ']))));
            continue;
        }
        let bare: String = body.chars().filter(|c| !c.is_whitespace()).collect();
        if bare.len() >= 3 && (bare.chars().all(|c| c == '-') || bare.chars().all(|c| c == '*') || bare.chars().all(|c| c == '_')) {
            flush(&mut out, &mut para, &mut quote);
            out.push(Block::Rule);
            continue;
        }
        if let Some(rest) = body.strip_prefix("![") && let Some((alt, target)) = rest.split_once("](") && let Some(src) = target.trim_end().strip_suffix(')') {
            flush(&mut out, &mut para, &mut quote);
            let src = src.split_once(" \"").map_or(src, |(path, _)| path);
            out.push(Block::Image { alt: alt.to_string(), src: src.to_string() });
            continue;
        }
        let bullet = ["- ", "* ", "+ "].iter().find_map(|m| body.strip_prefix(m));
        if let Some(rest) = bullet.or_else(|| numbered(body)) {
            flush(&mut out, &mut para, &mut quote);
            let done = if rest.starts_with("[ ] ") { Some(false) } else if rest.starts_with("[x] ") || rest.starts_with("[X] ") { Some(true) } else { None };
            let words = if done.is_some() { &rest[4..] } else { rest };
            let number = bullet.is_none().then(|| body[..body.find('.').unwrap_or(0) + 1].to_string());
            out.push(Block::Item { depth: ((line.len() - body.len()) / 2).min(6), number, done, line: plain(words) });
            continue;
        }
        if !quote.is_empty() {
            flush(&mut out, &mut para, &mut quote);
        }
        para.push(line.trim());
    }
    flush(&mut out, &mut para, &mut quote);
    out
}

// ── Tables and Beautify ────────────────────────────────────────────────────────────────────

/// What a line of a pipe table is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TablePart {
    Header,
    Delimiter,
    Row,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Align {
    None,
    Left,
    Center,
    Right,
}

/// Byte offsets of the `|` in `line` that separate cells (not escaped as `\|`).
fn pipes(line: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut escaped = false;
    for (i, b) in line.bytes().enumerate() {
        match b {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'|' => out.push(i),
            _ => {}
        }
    }
    out
}

/// The trimmed cells of a table line, or `None` when it has no cell separator. Outer pipes
/// are optional, as in GitHub Flavored Markdown.
fn cells(line: &str) -> Option<Vec<&str>> {
    let line = line.trim();
    let pipes = pipes(line);
    if pipes.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    let mut from = 0;
    for p in pipes.iter().copied().chain([line.len()]) {
        out.push(line[from..p].trim());
        from = p + 1;
    }
    if pipes[0] == 0 {
        out.remove(0);
    }
    if pipes.last() == Some(&(line.len() - 1)) {
        out.pop();
    }
    Some(out)
}

/// Column alignments when `line` is a delimiter row such as `| --- | :-: |`.
fn delimiter(line: &str) -> Option<Vec<Align>> {
    let cells = cells(line)?;
    if cells.is_empty() {
        return None;
    }
    cells
        .iter()
        .map(|c| {
            let dashes = c.trim_matches(':');
            if dashes.is_empty() || dashes.bytes().any(|b| b != b'-') || c.len() - dashes.len() > 2 {
                return None;
            }
            Some(match (c.starts_with(':'), c.len() > 1 && c.ends_with(':')) {
                (true, true) => Align::Center,
                (true, false) => Align::Left,
                (false, true) => Align::Right,
                (false, false) => Align::None,
            })
        })
        .collect()
}

/// Which lines are inside a fenced code block, fences included.
fn fenced(lines: &[&str]) -> Vec<bool> {
    let mut fence: Option<(u8, usize)> = None;
    lines
        .iter()
        .map(|line| {
            let indent = line.len() - line.trim_start_matches(' ').len();
            let body = &line[indent..];
            match fence {
                Some((c, n)) => {
                    if fence_of(body).is_some_and(|(fc, fn_)| fc == c && fn_ >= n) && body.trim_matches(c as char).trim().is_empty() {
                        fence = None;
                    }
                    true
                }
                None => {
                    fence = fence_of(body).filter(|_| indent <= 3);
                    fence.is_some()
                }
            }
        })
        .collect()
}

/// For each line, its part in a pipe table: a header row, the delimiter row right under it
/// with as many columns, then the rows down to the first line without a cell separator.
fn table_lines(lines: &[&str]) -> Vec<Option<TablePart>> {
    let fenced = fenced(lines);
    let mut out = vec![None; lines.len()];
    let mut i = 0;
    while i + 1 < lines.len() {
        let header = cells(lines[i]).filter(|_| !fenced[i] && !fenced[i + 1] && delimiter(lines[i]).is_none());
        let columns = delimiter(lines[i + 1]).map(|d| d.len());
        if header.is_none() || columns.is_none() || header.map(|h| h.len()) != columns {
            i += 1;
            continue;
        }
        out[i] = Some(TablePart::Header);
        out[i + 1] = Some(TablePart::Delimiter);
        i += 2;
        while i < lines.len() && !fenced[i] && cells(lines[i]).is_some() {
            out[i] = Some(TablePart::Row);
            i += 1;
        }
    }
    out
}

/// How many columns of a monospace font `s` takes: wide East Asian characters and emoji take
/// two, combining marks none.
fn width(s: &str) -> usize {
    s.chars()
        .map(|c| match c as u32 {
            0x0300..=0x036F | 0x200B..=0x200D | 0xFE00..=0xFE0F => 0,
            0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1FAFF | 0x20000..=0x3FFFD => 2,
            _ => 1,
        })
        .sum()
}

/// The table in `lines` (header, delimiter, rows) with every column padded to one width, so
/// the pipes line up in a monospace font. No cell text is changed or dropped.
fn align_table(lines: &[&str]) -> Vec<String> {
    let indent = &lines[0][..lines[0].len() - lines[0].trim_start().len()];
    let mut aligns = delimiter(lines[1]).unwrap_or_default();
    let rows: Vec<Vec<&str>> = lines.iter().enumerate().filter(|(i, _)| *i != 1).map(|(_, l)| cells(l).unwrap_or_default()).collect();
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0).max(aligns.len());
    aligns.resize(columns, Align::None);
    let widths: Vec<usize> = (0..columns).map(|c| rows.iter().map(|r| r.get(c).map_or(0, |cell| width(cell))).max().unwrap_or(0).max(3)).collect();
    let line = |cells: Vec<String>| format!("{indent}| {} |", cells.join(" | "));
    let mut out = Vec::new();
    for (n, row) in rows.iter().enumerate() {
        out.push(line(
            (0..columns)
                .map(|c| {
                    let cell = row.get(c).copied().unwrap_or("");
                    let pad = widths[c] - width(cell);
                    let left = match aligns[c] {
                        Align::Right => pad,
                        Align::Center => pad / 2,
                        _ => 0,
                    };
                    format!("{}{cell}{}", " ".repeat(left), " ".repeat(pad - left))
                })
                .collect(),
        ));
        if n == 0 {
            out.push(line(
                (0..columns)
                    .map(|c| {
                        let (l, r) = match aligns[c] {
                            Align::None => ("", ""),
                            Align::Left => (":", ""),
                            Align::Center => (":", ":"),
                            Align::Right => ("", ":"),
                        };
                        format!("{l}{}{r}", "-".repeat(widths[c] - l.len() - r.len()))
                    })
                    .collect(),
            ));
        }
    }
    out
}

/// The change that tidies the whole Markdown `text`, or `None` when it is tidy already:
/// table columns are aligned, spaces at line ends are dropped (a two-space hard break stays),
/// runs of blank lines become one, blank lines at the start and the end go, and a heading
/// has one space after its `#`. Fenced code is left as it is. `caret` stays on its line.
pub fn beautify(text: &str, caret: usize) -> Option<Change> {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let caret = caret.min(text.len());
    let caret_line = text.as_bytes()[..caret].iter().filter(|b| **b == b'\n').count();
    let caret_col = caret - text[..caret].rfind('\n').map_or(0, |n| n + 1);
    let fenced = fenced(&lines);
    let tables = table_lines(&lines);

    let mut out: Vec<String> = Vec::new();
    // The output line the caret's line became.
    let mut caret_out = 0;
    let mut i = 0;
    while i < lines.len() {
        let first = out.len();
        let mut n = 1;
        if fenced[i] {
            out.push(lines[i].to_string());
        } else if tables[i] == Some(TablePart::Header) {
            n = 2 + tables[i + 2..].iter().take_while(|p| **p == Some(TablePart::Row)).count();
            out.extend(align_table(&lines[i..i + n]));
        } else {
            let line = lines[i];
            let body = line.trim_end();
            if body.is_empty() {
                // One blank line between blocks, none at the start.
                if out.last().is_some_and(|l| !l.is_empty()) {
                    out.push(String::new());
                }
            } else {
                let hashes = body.bytes().take_while(|b| *b == b'#').count();
                let rest = &body[hashes..];
                let heading = (1..=6).contains(&hashes) && rest.starts_with([' ', '\t']);
                let hard_break = !heading && line.ends_with("  ");
                let mut tidy = if heading { format!("{} {}", &body[..hashes], rest.trim_start()) } else { body.to_string() };
                if hard_break {
                    tidy.push_str("  ");
                }
                out.push(tidy);
            }
        }
        if (i..i + n).contains(&caret_line) {
            caret_out = (first + caret_line - i).min(out.len().saturating_sub(1));
        }
        i += n;
    }
    let ends_with_newline = lines.last().is_some_and(|l| l.is_empty()) && lines.len() > 1;
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    caret_out = caret_out.min(out.len().saturating_sub(1));
    let start: usize = out[..caret_out.min(out.len())].iter().map(|l| l.len() + eol.len()).sum();
    let line = out.get(caret_out).map_or("", String::as_str);
    let mut col = caret_col.min(line.len());
    while !line.is_char_boundary(col) {
        col -= 1;
    }
    let mut tidy = out.join(eol);
    if ends_with_newline && !tidy.is_empty() {
        tidy.push_str(eol);
    }
    let at = (start + col).min(tidy.len());
    (tidy != text).then_some(Change { range: 0..text.len(), text: tidy, select: at..at })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mermaid_blocks_are_found_and_other_fences_passed_over() {
        let text = "# Doc\n\n```mermaid\nflowchart TD\n  A --> B\n```\n\n```rust\nfn a() {}\n```\n\n~~~ Mermaid\npie\n~~~\n```mermaid\nopen";
        assert_eq!(mermaid_blocks(text), ["flowchart TD\n  A --> B\n", "pie\n"]);
        assert!(is_diagram("Map.MMD") && is_diagram("a.mermaid") && !is_diagram("a.md"));
    }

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

    fn tidy(text: &str) -> String {
        beautify(text, 0).map_or_else(|| text.to_string(), |c| c.text)
    }

    #[test]
    fn beautify_aligns_tables() {
        let src = "|Name|HP|Role|\n|---|--:|:-:|\n|Ada|7|scout|\n|Борис|120|tank|\n";
        let out = "\
| Name  |  HP | Role  |
| ----- | --: | :---: |
| Ada   |   7 | scout |
| Борис | 120 | tank  |
";
        assert_eq!(tidy(src), out);
        assert_eq!(beautify(out, 0), None, "a tidy text gives no change");
        // No outer pipes, a short row, a long row and an escaped pipe: nothing is lost.
        assert_eq!(tidy("a|b\n-|-\n1\\|x|2|3\n4"), "| a    | b   |     |\n| ---- | --- | --- |\n| 1\\|x | 2   | 3   |\n4", "a line without a separator ends the table");
        assert_eq!(tidy("a|b\n-|-\n1\\|x|2|3\n|4"), "| a    | b   |     |\n| ---- | --- | --- |\n| 1\\|x | 2   | 3   |\n| 4    |     |     |");
        // Wide characters take two columns.
        assert_eq!(tidy("|a|\n|-|\n|日本|"), "| a    |\n| ---- |\n| 日本 |");
        // Not tables: no delimiter row, a column count that differs, fenced code.
        for plain in ["a | b\nc | d", "| a | b |\n| --- |\n| 1 | 2 |", "```\n|a|b|\n|-|-|\n```"] {
            assert_eq!(beautify(plain, 0), None, "{plain}");
        }
        // The indent of the header is kept, and CRLF stays CRLF.
        assert_eq!(tidy("  |a|b|\r\n|-|-|\r\n"), "  | a   | b   |\r\n  | --- | --- |\r\n");
    }

    #[test]
    fn beautify_tidies_whitespace_and_keeps_the_caret_line() {
        assert_eq!(tidy("\n\n#   Title  \n\n\n\ntext \t\nbreak  \nend\n\n\n"), "# Title\n\ntext\nbreak  \nend\n");
        assert_eq!(tidy("#tag\n```\n\n\n  x  \n```"), "#tag\n```\n\n\n  x  \n```", "fenced code is not touched");
        assert_eq!(tidy("no newline"), "no newline");
        assert_eq!(tidy("\n\n"), "");
        // The caret stays on its line: here the last table row, after two dropped blank lines.
        let src = "\n\nx\n\n|a|b|\n|-|-|\n|1|2|";
        let c = beautify(src, src.len()).unwrap();
        assert_eq!(c.text, "x\n\n| a   | b   |\n| --- | --- |\n| 1   | 2   |");
        assert_eq!(&c.text[..c.select.start], "x\n\n| a   | b   |\n| --- | --- |\n| 1  ");
    }

    #[test]
    fn tables_are_decorated() {
        let d = decorate("| a | b |\n|---|---|\n| *x* | y |");
        let has = |range: Range<usize>, kind: Kind| d.contains(&Decoration { range, kind });
        assert!(has(0..1, Kind::Marker) && has(2..3, Kind::TableHead) && has(6..7, Kind::TableHead));
        assert!(has(10..19, Kind::Marker), "the delimiter row is one marker");
        assert!(has(23..24, Kind::Emphasis), "cells keep inline styles: {d:?}");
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
    fn a_text_reads_as_blocks_without_its_marks() {
        let blocks = read("# Night **watch**\n\nHold `E` to [climb](x.md), see [[Ladder|the ladder]].\nStill one.\n\n- [x] done\n2. two\n> said\n\n| Key | Act |\n| --- | --- |\n| A / D | Move |\n\n```mermaid\nflowchart LR\n```\n---\n![map](art/map.png)\n<!-- trace -->\n");
        assert_eq!(blocks[0], Block::Heading(1, Line { text: "Night watch".into(), looks: vec![(6..11, Look::Strong)] }));
        let Block::Para(line) = &blocks[1] else { panic!("{blocks:?}") };
        assert_eq!(line.text, "Hold E to climb, see the ladder.\nStill one.");
        assert_eq!(line.looks, [(5..6, Look::Code), (10..15, Look::Link), (21..31, Look::Link)]);
        assert!(matches!(&blocks[2], Block::Item { done: Some(true), line, .. } if line.text == "done"));
        assert!(matches!(&blocks[3], Block::Item { number: Some(n), .. } if n == "2."));
        assert!(matches!(&blocks[4], Block::Quote(l) if l.text == "said"));
        assert!(matches!(&blocks[5], Block::Table { head, rows } if head.len() == 2 && rows[0][0].text == "A / D"));
        assert_eq!(blocks[6], Block::Code("mermaid".into(), "flowchart LR".into()));
        assert_eq!(blocks[7], Block::Rule);
        assert_eq!(blocks[8], Block::Image { alt: "map".into(), src: "art/map.png".into() });
        assert_eq!(blocks.len(), 9);
    }

    #[test]
    fn the_new_commands_number_tick_and_start_a_table() {
        let apply = |text: &str, sel: Range<usize>, f: Format| {
            let c = format(text, sel, f);
            format!("{}{}{}", &text[..c.range.start], c.text, &text[c.range.end..])
        };
        assert_eq!(apply("a\nb", 0..3, Format::Number), "1. a\n2. b");
        assert_eq!(apply("1. a\n2. b", 0..9, Format::Number), "a\nb");
        assert_eq!(apply("a", 0..0, Format::Check), "- [ ] a");
        assert_eq!(apply("### a", 0..0, Format::H3), "a");
        let table = apply("a\nb", 0..0, Format::Table);
        assert!(table.starts_with("a\n\n| Name | Value |\n") && table.ends_with("\nb"), "{table}");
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
