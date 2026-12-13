//! JSON, YAML, TOML and XML: reading with the place of a mistake, tidying, turning one into
//! another, and what differs between two of them. Texts only, nothing here touches a file.

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};

/// The deepest nesting that is read.
const DEEP: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Form {
    #[default]
    Json,
    Yaml,
    Toml,
    Xml,
}

impl Form {
    pub const ALL: [Form; 4] = [Form::Json, Form::Yaml, Form::Toml, Form::Xml];

    pub fn label(self) -> &'static str {
        match self {
            Form::Json => "JSON",
            Form::Yaml => "YAML",
            Form::Toml => "TOML",
            Form::Xml => "XML",
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Form::Json => "json",
            Form::Yaml => "yaml",
            Form::Toml => "toml",
            Form::Xml => "xml",
        }
    }

    /// The form of a file by its name. Files of Unity that are JSON or XML by another name count.
    pub fn of(name: &str) -> Option<Form> {
        match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "json" | "asmdef" | "asmref" | "inputactions" | "shadergraph" | "webmanifest" => Some(Form::Json),
            "yaml" | "yml" => Some(Form::Yaml),
            "toml" => Some(Form::Toml),
            "xml" | "uxml" | "csproj" | "svg" | "plist" | "xaml" => Some(Form::Xml),
            _ => None,
        }
    }

    /// A guess by the text itself.
    pub fn guess(text: &str) -> Option<Form> {
        let start = text.trim_start();
        match start.chars().next()? {
            '<' => Some(Form::Xml),
            '{' => Some(Form::Json),
            // `[` begins a list of JSON or a table of TOML.
            '[' if json(text).is_ok() => Some(Form::Json),
            _ if toml::from_str::<Node>(text).is_ok() => Some(Form::Toml),
            '[' => Some(Form::Json),
            _ => Some(Form::Yaml),
        }
    }
}

/// A value of any of the forms. The order of keys and the writing of numbers are kept.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Null,
    Bool(bool),
    Number(String),
    Text(String),
    List(Vec<Node>),
    Map(Vec<(String, Node)>),
}

/// What is wrong with a text, and where: line and column from 1, when they are known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrong {
    pub at: Option<(usize, usize)>,
    pub what: String,
}

impl std::fmt::Display for Wrong {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.at {
            Some((line, column)) => write!(f, "Line {line}, column {column}: {}", self.what),
            None => f.write_str(&self.what),
        }
    }
}

fn place(text: &str, at: usize) -> (usize, usize) {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) { at -= 1; }
    let before = &text[..at];
    (before.matches('\n').count() + 1, before.rsplit('\n').next().unwrap_or("").chars().count() + 1)
}

/// The byte a line and column stand at.
pub fn byte_of(text: &str, (line, column): (usize, usize)) -> usize {
    let start: usize = text.split_inclusive('\n').take(line.saturating_sub(1)).map(str::len).sum();
    let rest = text[start.min(text.len())..].split('\n').next().unwrap_or("");
    start + rest.char_indices().nth(column.saturating_sub(1)).map_or(rest.len(), |(i, _)| i)
}

/// Reads `text` as `form`.
pub fn read(text: &str, form: Form) -> Result<Node, Wrong> {
    match form {
        Form::Json => json(text),
        Form::Yaml => {
            // Only the first of several documents would be read silently.
            if text.trim().is_empty() { return Ok(Node::Null); }
            serde_norway::from_str::<Node>(text).map_err(|e| Wrong { at: e.location().map(|l| (l.line(), l.column())), what: bare(&e.to_string()) })
        }
        Form::Toml => toml::from_str::<Node>(text).map_err(|e| Wrong { at: e.span().map(|s| place(text, s.start)), what: e.message().to_string() }),
        Form::Xml => {
            let doc = xml(text)?;
            Ok(Node::Map(vec![(doc.root_element().tag_name().name().to_string(), xml_node(text, doc.root_element()))]))
        }
    }
}

/// An error without its own words about the place, which is said once.
fn bare(message: &str) -> String {
    message.rfind(" at line ").map_or(message, |i| &message[..i]).to_string()
}

fn xml(text: &str) -> Result<roxmltree::Document<'_>, Wrong> {
    let options = roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: 2_000_000, ..Default::default() };
    roxmltree::Document::parse_with_options(text.trim_start_matches('\u{feff}'), options).map_err(|e| {
        let (line, column) = (e.pos().row as usize, e.pos().col as usize);
        let what = e.to_string();
        Wrong { at: Some((line, column)), what: what.rfind(" at ").map_or(what.as_str(), |i| &what[..i]).to_string() }
    })
}

fn xml_name(text: &str, node: roxmltree::Node) -> String {
    // With its prefix, as it is written.
    let tag = &text[node.range()];
    tag[1..].split(|c: char| c.is_whitespace() || c == '>' || c == '/').next().unwrap_or("").to_string()
}

/// An element: attributes as `@name`, text as `#text`, elements of one name as a list.
fn xml_node(text: &str, node: roxmltree::Node) -> Node {
    let mut out: Vec<(String, Node)> = node.attributes().map(|a| (format!("@{}", a.name()), Node::Text(a.value().to_string()))).collect();
    let words: String = node.children().filter(|c| c.is_text()).filter_map(|c| c.text()).collect::<Vec<_>>().concat();
    let words = words.trim();
    if out.is_empty() && !node.children().any(|c| c.is_element()) {
        return if words.is_empty() { Node::Null } else { Node::Text(words.to_string()) };
    }
    let mut counts = std::collections::HashMap::new();
    for child in node.children().filter(|c| c.is_element()) { *counts.entry(xml_name(text, child)).or_insert(0usize) += 1; }
    let mut lists: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for child in node.children().filter(|c| c.is_element()) {
        let (name, value) = (xml_name(text, child), xml_node(text, child));
        if counts[&name] < 2 {
            out.push((name, value));
        } else if let Some((_, Node::List(list))) = lists.get(&name).and_then(|i| out.get_mut(*i)) {
            list.push(value);
        } else {
            lists.insert(name.clone(), out.len());
            out.push((name, Node::List(vec![value])));
        }
    }
    if !words.is_empty() { out.push(("#text".to_string(), Node::Text(words.to_string()))); }
    Node::Map(out)
}

// ── JSON ────────────────────────────────────────────────────────────────────────────────────

struct Json<'a> {
    text: &'a str,
    at: usize,
}

pub fn json(text: &str) -> Result<Node, Wrong> {
    let mut p = Json { text: text.trim_start_matches('\u{feff}'), at: 0 };
    let node = p.value(0)?;
    p.space()?;
    if p.at < p.text.len() { return p.wrong("there is more text after the end of the value"); }
    Ok(node)
}

impl Json<'_> {
    fn wrong<T>(&self, what: impl Into<String>) -> Result<T, Wrong> {
        Err(Wrong { at: Some(place(self.text, self.at)), what: what.into() })
    }

    fn peek(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }

    fn space(&mut self) -> Result<(), Wrong> {
        let rest = &self.text[self.at..];
        self.at += rest.len() - rest.trim_start_matches([' ', '\t', '\r', '\n']).len();
        if self.text[self.at..].starts_with("//") || self.text[self.at..].starts_with("/*") {
            return self.wrong("JSON has no comments");
        }
        Ok(())
    }

    fn value(&mut self, deep: usize) -> Result<Node, Wrong> {
        if deep > DEEP { return self.wrong("nested too deep"); }
        self.space()?;
        let rest = &self.text[self.at..];
        match self.peek() {
            None => self.wrong("a value is missing"),
            Some('{') => self.map(deep),
            Some('[') => {
                self.at += 1;
                let mut list = Vec::new();
                self.space()?;
                if self.peek() == Some(']') { self.at += 1; return Ok(Node::List(list)); }
                loop {
                    list.push(self.value(deep + 1)?);
                    self.space()?;
                    match self.peek() {
                        Some(',') => self.at += 1,
                        Some(']') => { self.at += 1; return Ok(Node::List(list)); }
                        _ => return self.wrong("expected `,` or `]`"),
                    }
                    self.space()?;
                    if self.peek() == Some(']') { return self.wrong("a comma before `]`"); }
                }
            }
            Some('"') => self.string().map(Node::Text),
            Some('-' | '0'..='9') => {
                let len = rest.find(|c: char| !matches!(c, '0'..='9' | '-' | '+' | '.' | 'e' | 'E')).unwrap_or(rest.len());
                let word = &rest[..len];
                // The rules of JSON for numbers are stricter than those of most readers.
                if serde_json::from_str::<serde_json::Number>(word).is_err() { return self.wrong(format!("`{word}` is not a number of JSON")); }
                self.at += len;
                Ok(Node::Number(word.to_string()))
            }
            Some(c) => {
                for (word, node) in [("true", Node::Bool(true)), ("false", Node::Bool(false)), ("null", Node::Null)] {
                    if rest.starts_with(word) { self.at += word.len(); return Ok(node); }
                }
                self.wrong(if c == '\'' { "strings stand in double quotes".to_string() } else { format!("`{c}` begins no value") })
            }
        }
    }

    fn map(&mut self, deep: usize) -> Result<Node, Wrong> {
        self.at += 1;
        let mut map: Vec<(String, Node)> = Vec::new();
        self.space()?;
        if self.peek() == Some('}') { self.at += 1; return Ok(Node::Map(map)); }
        let mut seen = std::collections::HashSet::new();
        loop {
            self.space()?;
            if self.peek() != Some('"') { return self.wrong(if self.peek() == Some('}') { "a comma before `}`" } else { "expected a key in double quotes" }); }
            let from = self.at;
            let key = self.string()?;
            if !seen.insert(key.clone()) { self.at = from; return self.wrong(format!("the key \"{key}\" stands here twice")); }
            self.space()?;
            if self.peek() != Some(':') { return self.wrong("expected `:`"); }
            self.at += 1;
            map.push((key, self.value(deep + 1)?));
            self.space()?;
            match self.peek() {
                Some(',') => self.at += 1,
                Some('}') => { self.at += 1; return Ok(Node::Map(map)); }
                _ => return self.wrong("expected `,` or `}`"),
            }
        }
    }

    fn string(&mut self) -> Result<String, Wrong> {
        let bytes = self.text.as_bytes();
        let from = self.at;
        let mut end = from + 1;
        loop {
            match bytes.get(end) {
                None | Some(b'\n') => return self.wrong("the string has no end"),
                Some(b'\\') => end += 2,
                Some(b'"') => break,
                Some(_) => end += 1,
            }
        }
        match serde_json::from_str::<String>(&self.text[from..=end]) {
            Ok(text) => { self.at = end + 1; Ok(text) }
            Err(_) => self.wrong("the string holds a character or an escape that JSON does not allow"),
        }
    }
}

// ── Reading and writing through serde ───────────────────────────────────────────────────────

impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Node, D::Error> {
        struct See;
        impl<'de> Visitor<'de> for See {
            type Value = Node;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("a value") }
            fn visit_bool<E>(self, v: bool) -> Result<Node, E> { Ok(Node::Bool(v)) }
            fn visit_i64<E>(self, v: i64) -> Result<Node, E> { Ok(Node::Number(v.to_string())) }
            fn visit_u64<E>(self, v: u64) -> Result<Node, E> { Ok(Node::Number(v.to_string())) }
            fn visit_i128<E>(self, v: i128) -> Result<Node, E> { Ok(Node::Number(v.to_string())) }
            fn visit_u128<E>(self, v: u128) -> Result<Node, E> { Ok(Node::Number(v.to_string())) }
            fn visit_f64<E>(self, v: f64) -> Result<Node, E> {
                // JSON has no word for what is no number.
                Ok(if v.is_finite() { Node::Number(format!("{v:?}")) } else { Node::Text(v.to_string()) })
            }
            fn visit_str<E>(self, v: &str) -> Result<Node, E> { Ok(Node::Text(v.to_string())) }
            fn visit_string<E>(self, v: String) -> Result<Node, E> { Ok(Node::Text(v)) }
            fn visit_unit<E>(self) -> Result<Node, E> { Ok(Node::Null) }
            fn visit_none<E>(self) -> Result<Node, E> { Ok(Node::Null) }
            fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Node, D::Error> { Node::deserialize(d) }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Node, A::Error> {
                let mut list = Vec::new();
                while let Some(v) = seq.next_element()? { list.push(v); }
                Ok(Node::List(list))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Node, A::Error> {
                let mut map: Vec<(String, Node)> = Vec::new();
                let mut seen = std::collections::HashSet::new();
                while let Some(key) = access.next_key::<Node>()? {
                    let key = match key { Node::Text(k) | Node::Number(k) => k, Node::Bool(b) => b.to_string(), Node::Null => "null".to_string(), _ => return Err(serde::de::Error::custom("a key is a list or a map")) };
                    let value = access.next_value()?;
                    // A date of TOML comes as a map of its own.
                    if key.starts_with("$__toml_private") { return Ok(value); }
                    if !seen.insert(key.clone()) { return Err(serde::de::Error::custom(format!("the key \"{key}\" stands here twice"))); }
                    map.push((key, value));
                }
                Ok(Node::Map(map))
            }
            // A tag of YAML (`!Type value`): the value is what counts.
            fn visit_enum<A: serde::de::EnumAccess<'de>>(self, data: A) -> Result<Node, A::Error> {
                use serde::de::VariantAccess;
                let (tag, rest) = data.variant::<String>()?;
                Ok(Node::Map(vec![(tag, rest.newtype_variant()?)]))
            }
        }
        d.deserialize_any(See)
    }
}

impl Serialize for Node {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Node::Null => s.serialize_unit(),
            Node::Bool(b) => s.serialize_bool(*b),
            Node::Number(n) => {
                if let Ok(n) = n.parse::<i64>() { s.serialize_i64(n) } else if let Ok(n) = n.parse::<u64>() { s.serialize_u64(n) } else { s.serialize_f64(n.parse().unwrap_or(0.0)) }
            }
            Node::Text(t) => s.serialize_str(t),
            Node::List(list) => {
                let mut seq = s.serialize_seq(Some(list.len()))?;
                for v in list { seq.serialize_element(v)?; }
                seq.end()
            }
            Node::Map(map) => {
                let mut out = s.serialize_map(Some(map.len()))?;
                for (k, v) in map { out.serialize_entry(k, v)?; }
                out.end()
            }
        }
    }
}

// ── Writing ─────────────────────────────────────────────────────────────────────────────────

fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

/// JSON with two spaces a level, or all on one line. Short lists of plain values stay on a line.
pub fn to_json(node: &Node, tight: bool) -> String {
    fn plain(node: &Node) -> bool { !matches!(node, Node::List(_) | Node::Map(_)) }
    fn write(node: &Node, deep: usize, tight: bool, out: &mut String) {
        let line = |deep: usize| if tight { String::new() } else { format!("\n{}", "  ".repeat(deep)) };
        match node {
            Node::Null => out.push_str("null"),
            Node::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Node::Number(n) => out.push_str(n),
            Node::Text(t) => out.push_str(&quoted(t)),
            Node::List(list) if list.is_empty() => out.push_str("[]"),
            Node::Map(map) if map.is_empty() => out.push_str("{}"),
            Node::List(list) => {
                if !tight && list.iter().all(plain) {
                    let mut short = String::new();
                    for (i, v) in list.iter().enumerate() { if i > 0 { short.push_str(", "); } write(v, 0, true, &mut short); }
                    if short.chars().count() <= 80 { out.push_str(&format!("[{short}]")); return; }
                }
                out.push('[');
                for (i, v) in list.iter().enumerate() { if i > 0 { out.push(','); } out.push_str(&line(deep + 1)); write(v, deep + 1, tight, out); }
                out.push_str(&line(deep));
                out.push(']');
            }
            Node::Map(map) => {
                out.push('{');
                for (i, (k, v)) in map.iter().enumerate() {
                    if i > 0 { out.push(','); }
                    out.push_str(&format!("{}{}:{}", line(deep + 1), quoted(k), if tight { "" } else { " " }));
                    write(v, deep + 1, tight, out);
                }
                out.push_str(&line(deep));
                out.push('}');
            }
        }
    }
    let mut out = String::new();
    write(node, 0, tight, &mut out);
    if !tight { out.push('\n'); }
    out
}

/// `node` written as `form`, or why it cannot be.
pub fn write(node: &Node, form: Form) -> Result<String, String> {
    match form {
        Form::Json => Ok(to_json(node, false)),
        Form::Yaml => serde_norway::to_string(node).map_err(|e| e.to_string()),
        Form::Toml => {
            if !matches!(node, Node::Map(_)) { return Err("TOML begins with keys, and this is a list or a single value.".to_string()); }
            toml::to_string_pretty(&for_toml(node, "")?).map_err(|e| e.to_string())
        }
        Form::Xml => {
            let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
            match node {
                // One key is the root; more need one around them.
                Node::Map(map) if map.len() == 1 && !matches!(map[0].1, Node::List(_)) && !map[0].0.starts_with(['@', '#']) => to_xml(&map[0].0, &map[0].1, 0, &mut out)?,
                _ => to_xml("root", node, 0, &mut out)?,
            }
            Ok(out)
        }
    }
}

/// Plain values before tables, as TOML wants them; it has no word for nothing.
fn for_toml(node: &Node, at: &str) -> Result<Node, String> {
    Ok(match node {
        Node::Null => return Err(format!("TOML has no null, and `{}` is one.", if at.is_empty() { "the value" } else { at })),
        Node::List(list) => Node::List(list.iter().enumerate().map(|(i, v)| for_toml(v, &format!("{at}[{i}]"))).collect::<Result<_, _>>()?),
        Node::Map(map) => {
            let table = |n: &Node| matches!(n, Node::Map(_)) || matches!(n, Node::List(l) if l.iter().any(|v| matches!(v, Node::Map(_))));
            let mut out = Vec::new();
            for tables in [false, true] {
                for (k, v) in map.iter().filter(|(_, v)| table(v) == tables) { out.push((k.clone(), for_toml(v, &join(at, k))?)); }
            }
            Node::Map(out)
        }
        other => other.clone(),
    })
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn to_xml(name: &str, node: &Node, deep: usize, out: &mut String) -> Result<(), String> {
    let good = name.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'));
    if !good { return Err(format!("\"{name}\" cannot be the name of an XML element.")); }
    if deep > DEEP { return Err("Nested too deep.".to_string()); }
    let pad = "  ".repeat(deep);
    let word = |n: &Node| match n { Node::Null => String::new(), Node::Bool(b) => b.to_string(), Node::Number(n) | Node::Text(n) => escaped(n), _ => String::new() };
    match node {
        Node::List(list) => {
            out.push_str(&format!("{pad}<{name}>\n"));
            for v in list { to_xml("item", v, deep + 1, out)?; }
            out.push_str(&format!("{pad}</{name}>\n"));
        }
        Node::Map(map) => {
            let mut tag = format!("{pad}<{name}");
            for (k, v) in map.iter().filter(|(k, _)| k.starts_with('@')) { tag.push_str(&format!(" {}=\"{}\"", &k[1..], word(v))); }
            let inner: Vec<_> = map.iter().filter(|(k, _)| !k.starts_with('@')).collect();
            match inner[..] {
                [] => out.push_str(&format!("{tag} />\n")),
                [(k, v)] if k == "#text" => out.push_str(&format!("{tag}>{}</{name}>\n", word(v))),
                _ => {
                    out.push_str(&format!("{tag}>\n"));
                    for (k, v) in &inner {
                        match v {
                            _ if k == "#text" => out.push_str(&format!("{pad}  {}\n", word(v))),
                            // A list is the element again and again, as it is read.
                            Node::List(list) => for v in list { to_xml(k, v, deep + 1, out)?; },
                            _ => to_xml(k, v, deep + 1, out)?,
                        }
                    }
                    out.push_str(&format!("{pad}</{name}>\n"));
                }
            }
        }
        Node::Null => out.push_str(&format!("{pad}<{name} />\n")),
        _ => out.push_str(&format!("{pad}<{name}>{}</{name}>\n", word(node))),
    }
    Ok(())
}

/// `text` tidied in its own form. YAML and TOML with a `#` in them keep their comments: only
/// spaces at line ends and runs of blank lines go, and the second value says so.
pub fn tidy(text: &str, form: Form) -> Result<(String, bool), Wrong> {
    let node = read(text, form)?;
    match form {
        Form::Json => Ok((to_json(&node, false), true)),
        Form::Xml => Ok((tidy_xml(text.trim_start_matches('\u{feff}'))?, true)),
        // Several things besides comments have no place in the value: anchors, tags, strings over lines.
        _ if text.contains(['#', '&', '*', '!', '|', '>', '\'']) || text.contains("\"\"\"") || form == Form::Toml => {
            let mut out = String::new();
            let mut blank = 0;
            let many = text.contains("\"\"\"") || text.contains("'''") || text.contains('|') || text.contains('>');
            for line in text.lines() {
                let line = if many { line } else { line.trim_end() };
                blank = if line.is_empty() { blank + 1 } else { 0 };
                if blank < 2 || many { out.push_str(line); out.push('\n'); }
            }
            Ok((out, false))
        }
        _ => Ok((write(&node, form).map_err(|what| Wrong { at: None, what })?, true)),
    }
}

/// Elements on lines of their own, two spaces a level. An element with text in it stays as it is
/// written, and so do the head of the file, comments and tags.
fn tidy_xml(text: &str) -> Result<String, Wrong> {
    fn go(text: &str, node: roxmltree::Node, deep: usize, out: &mut String) {
        let pad = "  ".repeat(deep);
        let mixed = node.children().any(|c| c.is_text() && c.text().is_some_and(|t| !t.trim().is_empty()));
        if !node.is_element() || mixed || node.children().all(|c| c.is_text()) {
            out.push_str(&format!("{pad}{}\n", text[node.range()].trim()));
            return;
        }
        let (first, last) = (node.first_child().map_or(0, |c| c.range().start), node.last_child().map_or(0, |c| c.range().end));
        out.push_str(&format!("{pad}{}\n", text[node.range().start..first].trim()));
        for child in node.children().filter(|c| !c.is_text()) { go(text, child, deep + 1, out); }
        out.push_str(&format!("{pad}{}\n", text[last..node.range().end].trim()));
    }
    let doc = xml(text)?;
    let root = doc.root_element().range();
    let mut out = String::new();
    for part in [&text[..root.start]] {
        for line in part.lines().filter(|l| !l.trim().is_empty()) { out.push_str(line.trim_end()); out.push('\n'); }
    }
    go(text, doc.root_element(), 0, &mut out);
    for line in text[root.end..].lines().filter(|l| !l.trim().is_empty()) { out.push_str(line.trim()); out.push('\n'); }
    Ok(out)
}

// ── What differs ────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Added,
    Removed,
    Changed,
}

/// One thing that differs: where, and how it reads on each side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Differs {
    pub path: String,
    pub what: Change,
    pub before: String,
    pub after: String,
}

fn join(at: &str, key: &str) -> String {
    let key = if !key.is_empty() && key.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '@' | '#' | ':')) { key.to_string() } else { quoted(key) };
    if at.is_empty() { key } else { format!("{at}.{key}") }
}

/// The key by which the things of two lists are told apart: one that every one of them has.
fn id_key(a: &[Node], b: &[Node]) -> Option<&'static str> {
    let value = |n: &Node, key: &str| match n { Node::Map(m) => m.iter().find(|(k, _)| k == key).and_then(|(_, v)| match v { Node::Text(t) | Node::Number(t) => Some(t.clone()), _ => None }), _ => None };
    ["id", "Id", "ID", "guid", "key", "name", "Name"].into_iter().find(|key| [a, b].into_iter().all(|list| {
        let ids: Vec<_> = list.iter().map(|n| value(n, key)).collect();
        !list.is_empty() && ids.iter().all(Option::is_some) && ids.iter().collect::<std::collections::HashSet<_>>().len() == ids.len()
    }))
}

/// What differs from `a` to `b`, in the order of the texts. The order of keys does not count;
/// the things of a list are matched by their id or name when they have one, else by their place.
pub fn differs(a: &Node, b: &Node) -> Vec<Differs> {
    let mut out = Vec::new();
    compare(a, b, "", &mut out);
    out
}

fn same(a: &Node, b: &Node) -> bool {
    match (a, b) {
        (Node::Number(a), Node::Number(b)) => a == b || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if x == y && x.abs() < 9e15),
        _ => a == b,
    }
}

fn compare(a: &Node, b: &Node, at: &str, out: &mut Vec<Differs>) {
    let short = |n: &Node| to_json(n, true);
    let mut say = |path: String, what, before: Option<&Node>, after: Option<&Node>| out.push(Differs { path, what, before: before.map(short).unwrap_or_default(), after: after.map(short).unwrap_or_default() });
    match (a, b) {
        (Node::Map(x), Node::Map(y)) => {
            let (left, right): (std::collections::HashSet<&str>, std::collections::HashMap<&str, &Node>) = (x.iter().map(|(k, _)| k.as_str()).collect(), y.iter().map(|(k, v)| (k.as_str(), v)).collect());
            for (k, v) in x {
                match right.get(k.as_str()) {
                    Some(w) => compare(v, w, &join(at, k), out),
                    None => out.push(Differs { path: join(at, k), what: Change::Removed, before: short(v), after: String::new() }),
                }
            }
            for (k, w) in y.iter().filter(|(k, _)| !left.contains(k.as_str())) {
                out.push(Differs { path: join(at, k), what: Change::Added, before: String::new(), after: short(w) });
            }
        }
        (Node::List(x), Node::List(y)) => {
            if let Some(key) = id_key(x, y) {
                let id = |n: &Node| match n { Node::Map(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| short(v)).unwrap_or_default(), _ => String::new() };
                let (left, right): (std::collections::HashSet<String>, std::collections::HashMap<String, &Node>) = (x.iter().map(id).collect(), y.iter().map(|w| (id(w), w)).collect());
                for v in x {
                    let path = format!("{at}[{key}={}]", id(v));
                    match right.get(&id(v)) {
                        Some(w) => compare(v, w, &path, out),
                        None => out.push(Differs { path, what: Change::Removed, before: short(v), after: String::new() }),
                    }
                }
                for w in y.iter().filter(|w| !left.contains(&id(w))) {
                    out.push(Differs { path: format!("{at}[{key}={}]", id(w)), what: Change::Added, before: String::new(), after: short(w) });
                }
                return;
            }
            for i in 0..x.len().max(y.len()) {
                let path = format!("{at}[{i}]");
                match (x.get(i), y.get(i)) {
                    (Some(v), Some(w)) => compare(v, w, &path, out),
                    (Some(v), None) => out.push(Differs { path, what: Change::Removed, before: short(v), after: String::new() }),
                    (None, Some(w)) => out.push(Differs { path, what: Change::Added, before: String::new(), after: short(w) }),
                    (None, None) => {}
                }
            }
        }
        _ if same(a, b) => {}
        _ => say(if at.is_empty() { "(all of it)".to_string() } else { at.to_string() }, Change::Changed, Some(a), Some(b)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_keeps_its_order_and_numbers_and_names_the_place_of_a_mistake() {
        let text = "{\"b\": 1.50, \"a\": [1, 2, 3], \"c\": {\"x\": \"\\u0416\", \"y\": null}}";
        let node = json(text).unwrap();
        assert_eq!(to_json(&node, false), "{\n  \"b\": 1.50,\n  \"a\": [1, 2, 3],\n  \"c\": {\n    \"x\": \"Ж\",\n    \"y\": null\n  }\n}\n");
        assert_eq!(to_json(&node, true), "{\"b\":1.50,\"a\":[1,2,3],\"c\":{\"x\":\"Ж\",\"y\":null}}");
        for (bad, at, says) in [
            ("{\n  \"a\": 1,\n}", (3, 1), "comma"),
            ("{\"a\": 1 \"b\": 2}", (1, 9), "expected `,`"),
            ("{'a': 1}", (1, 2), "double quotes"),
            ("[1, 2", (1, 6), "expected `,`"),
            ("{\"a\": 1, \"a\": 2}", (1, 10), "twice"),
            ("{\"a\": 01}", (1, 7), "not a number"),
            ("// no\n{}", (1, 1), "comments"),
            ("\"Ж", (1, 1), "no end"),
            ("{} x", (1, 4), "more text"),
            ("", (1, 1), "missing"),
        ] {
            let e = json(bad).unwrap_err();
            assert_eq!(e.at, Some(at), "{bad}: {e}");
            assert!(e.what.contains(says), "{bad}: {e}");
        }
        assert!(json(&"[".repeat(5000)).unwrap_err().what.contains("deep"));
        assert_eq!(byte_of("ab\nЖя\n", (2, 2)), 5);
        assert_eq!(byte_of("", (4, 4)), 0);
    }

    #[test]
    fn every_form_is_turned_into_every_other() {
        let toml = "title = \"Key\"\nweight = 0.5\nmade = 2026-12-12\n\n[door]\nopen = false\nids = [1, 2]\n\n[[drops]]\nname = \"coin\"\n\n[[drops]]\nname = \"gem\"\n";
        let node = read(toml, Form::Toml).unwrap();
        assert_eq!(to_json(&node, true), "{\"title\":\"Key\",\"weight\":0.5,\"made\":\"2026-12-12\",\"door\":{\"open\":false,\"ids\":[1,2]},\"drops\":[{\"name\":\"coin\"},{\"name\":\"gem\"}]}");
        for form in Form::ALL {
            let text = write(&node, form).unwrap();
            let back = read(&text, form).unwrap();
            let back = if form == Form::Xml { match back { Node::Map(mut m) => m.remove(0).1, other => other } } else { back };
            if form != Form::Xml { assert_eq!(back, node, "{text}"); } else { assert!(text.contains("<drops>\n    <name>gem</name>\n  </drops>"), "{text}"); }
        }
        let e = read("a: 1\nb: [1, 2\nc: 3\n", Form::Yaml).unwrap_err();
        assert!(e.at.is_some_and(|(line, _)| line >= 2), "{e}");
        assert_eq!(read("a = 1\nb = \n", Form::Toml).unwrap_err().at.unwrap().0, 2);
        assert!(write(&json("{\"a\": {\"b\": null}}").unwrap(), Form::Toml).unwrap_err().contains("`a.b`"));
        assert!(write(&json("[1]").unwrap(), Form::Toml).is_err());
        assert!(write(&json("{\"a b\": 1}").unwrap(), Form::Xml).is_err());
        assert_eq!((Form::guess("[a]\nb = 1"), Form::guess("[1, 2]"), Form::guess("<a/>"), Form::guess("a: 1")), (Some(Form::Toml), Some(Form::Json), Some(Form::Xml), Some(Form::Yaml)));
    }

    #[test]
    fn xml_is_tidied_around_its_texts_and_read_as_keys() {
        let text = "<?xml version=\"1.0\"?>\n<!-- head --><ui:UXML xmlns:ui=\"u\"><ui:Label text=\"A &amp; B\"/><p>one <b>two</b></p>\n\n<!-- in --><list><i>1</i><i>2</i></list></ui:UXML>";
        let tidied = tidy(text, Form::Xml).unwrap().0;
        assert_eq!(tidied, "<?xml version=\"1.0\"?>\n<!-- head -->\n<ui:UXML xmlns:ui=\"u\">\n  <ui:Label text=\"A &amp; B\"/>\n  <p>one <b>two</b></p>\n  <!-- in -->\n  <list>\n    <i>1</i>\n    <i>2</i>\n  </list>\n</ui:UXML>\n");
        assert_eq!(tidy(&tidied, Form::Xml).unwrap().0, tidied);
        assert!(to_json(&read(text, Form::Xml).unwrap(), true).contains("\"list\":{\"i\":[\"1\",\"2\"]}"));
        assert_eq!(read("<a>\n<b></a>", Form::Xml).unwrap_err().at.unwrap().0, 2);
    }

    #[test]
    fn tidying_never_loses_a_comment() {
        let (text, whole) = tidy("# why\na: 1   \n\n\n\nb: 2\n", Form::Yaml).unwrap();
        assert_eq!((text.as_str(), whole), ("# why\na: 1\n\nb: 2\n", false));
        assert_eq!(tidy("b:   2\na: [1,   2]\n", Form::Yaml).unwrap(), ("b: 2\na:\n- 1\n- 2\n".to_string(), true));
        assert_eq!(tidy("a = 1 # one\n\n\nb = 2", Form::Toml).unwrap().0, "a = 1 # one\n\nb = 2\n");
        let block = "a: |\n  x  \n\n\n  y\n";
        assert_eq!(tidy(block, Form::Yaml).unwrap().0, block, "a text over lines keeps its spaces");
    }

    #[test]
    fn two_texts_are_compared_by_key_and_by_id() {
        let a = json(r#"{"v": 1, "items": [{"id": "key", "price": 5}, {"id": "lamp", "price": 9}], "tags": ["a", "b"], "gone": true}"#).unwrap();
        let b = json(r#"{"items": [{"id": "lamp", "price": 9}, {"id": "key", "price": 7}, {"id": "rope", "price": 2}], "v": 1.0, "tags": ["a"], "new key": null}"#).unwrap();
        let said: Vec<_> = differs(&a, &b).into_iter().map(|d| (d.path, d.what, d.before, d.after)).collect();
        let row = |path: &str, what, before: &str, after: &str| (path.to_string(), what, before.to_string(), after.to_string());
        assert_eq!(said, [
            row("items[id=\"key\"].price", Change::Changed, "5", "7"),
            row("items[id=\"rope\"]", Change::Added, "", "{\"id\":\"rope\",\"price\":2}"),
            row("tags[1]", Change::Removed, "\"b\"", ""),
            row("gone", Change::Removed, "true", ""),
            row("\"new key\"", Change::Added, "", "null"),
        ]);
        assert!(differs(&a, &a).is_empty());
    }
}
