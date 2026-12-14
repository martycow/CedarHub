//! Finding things in the project: the words of a query looked for in titles and texts, and
//! the `[[...]]` links one text makes to another. Plain matching; nothing leaves the computer.

use std::path::{Path, PathBuf};

use crate::store::Kind;
use crate::workspace::Root;

/// Text files read for the search and the links: at most this many, each up to this size.
pub const TEXT_FILES: usize = 600;
pub const TEXT_FILE_BYTES: u64 = 256 * 1024;
/// The most files of a project that are listed by name.
pub const LISTED_FILES: usize = 6000;

/// Something of the project a link or a search hit can name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ref {
    /// A file, by its path inside the project.
    File(PathBuf),
    /// A task or a design block, by its id.
    Record(Kind, String),
    /// A design document, by its id.
    Document(String),
}

/// The files of a project, read once: every path, and the text of the text files.
#[derive(Clone, Debug, Default)]
pub struct Files {
    pub paths: Vec<PathBuf>,
    pub texts: Vec<(PathBuf, String)>,
}

/// Walks the project. Unity's generated folders are passed over; hidden entries are not
/// listed by the root at all.
pub fn scan(root: &Root) -> Files {
    let mut out = Files::default();
    let mut folders = vec![PathBuf::new()];
    while let Some(dir) = folders.pop() {
        for entry in root.list(&dir).unwrap_or_default() {
            if entry.is_dir {
                if !crate::unity::GENERATED.contains(&entry.name.as_str()) {
                    folders.push(entry.rel);
                }
                continue;
            }
            if out.paths.len() >= LISTED_FILES {
                continue;
            }
            let text_file = entry.rel.extension().and_then(|x| x.to_str()).is_some_and(|x| ["md", "txt", "mmd"].contains(&x.to_lowercase().as_str()));
            if text_file && out.texts.len() < TEXT_FILES && root.size(&entry.rel).is_some_and(|n| n <= TEXT_FILE_BYTES)
                && let Ok(text) = root.read_text(&entry.rel)
                // The text of a block, written out: the block itself is read.
                && !crate::mirror::is_mirror(&text)
            {
                out.texts.push((entry.rel.clone(), text));
            }
            out.paths.push(entry.rel);
        }
    }
    out.paths.sort();
    out.texts.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// The words of a query, lower case.
pub fn words(query: &str) -> Vec<String> {
    let mut words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
    words.dedup();
    words
}

/// Whether `title` holds every word.
pub fn in_title(words: &[String], title: &str) -> bool {
    let low = title.to_lowercase();
    !words.is_empty() && words.iter().all(|w| low.contains(w.as_str()))
}

/// How well `text` answers the words, and its best line: `None` unless every word is in the
/// title or the text. Words under three letters are looked for in the title only.
pub fn in_text(words: &[String], title: &str, text: &str) -> Option<(usize, String)> {
    let long: Vec<&String> = words.iter().filter(|w| w.chars().count() >= 3).collect();
    if long.is_empty() {
        return None;
    }
    let low_title = title.to_lowercase();
    let mut found: Vec<bool> = words.iter().map(|w| low_title.contains(w.as_str())).collect();
    let (mut score, mut best) = (0, (0, ""));
    for line in text.lines() {
        let low = line.to_lowercase();
        let mut n = 0;
        for (i, w) in words.iter().enumerate() {
            if w.chars().count() >= 3 && low.contains(w.as_str()) {
                found[i] = true;
                n += 1;
            }
        }
        score += n;
        if n > best.0 {
            best = (n, line);
        }
    }
    (best.0 > 0 && found.iter().all(|f| *f)).then(|| (score, best.1.trim().trim_start_matches(['#', '-', '>', '*', ' ']).chars().take(160).collect()))
}

/// The names inside the `[[...]]` links of a text, in order, each once. `[[Name|shown]]`
/// names `Name`. A link does not span lines.
pub fn wiki_links(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let mut rest = line;
        while let Some(at) = rest.find("[[") {
            rest = &rest[at + 2..];
            let Some(end) = rest.find("]]") else { break };
            let name = rest[..end].split('|').next().unwrap_or_default().trim();
            if !name.is_empty() && !name.contains('[') && !out.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                out.push(name.to_string());
            }
            rest = &rest[end + 2..];
        }
    }
    out
}

/// The name a file goes by in a link: its name without `.md`.
pub fn file_title(rel: &Path) -> String {
    let name = rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    name.strip_suffix(".md").map(str::to_string).unwrap_or(name)
}

/// The file a link name means: its path, with or without the extension, else its name, with
/// or without the extension. The first in path order wins.
pub fn file_named<'a>(paths: &'a [PathBuf], name: &str) -> Option<&'a PathBuf> {
    let want = name.trim().trim_start_matches("./").to_lowercase();
    let is = |text: String| text.to_lowercase() == want;
    paths.iter().find(|p| is(crate::workspace::slashed(p)) || is(crate::workspace::slashed(&p.with_extension(""))))
        .or_else(|| paths.iter().find(|p| p.file_name().is_some_and(|n| is(n.to_string_lossy().into_owned())) || p.file_stem().is_some_and(|n| is(n.to_string_lossy().into_owned()))))
}

/// What a `[[name]]` link means: a block, a task or a design document by its title, else a
/// file by its path or name. Not case-sensitive.
pub fn resolve(name: &str, blocks: &[crate::store::Block], tasks: &[crate::store::Task], documents: &[crate::store::Document], paths: &[PathBuf]) -> Option<Ref> {
    let want = name.trim().to_lowercase();
    let is = |title: &str| title.trim().to_lowercase() == want;
    blocks.iter().find(|b| is(&b.title)).map(|b| Ref::Record(Kind::Block, b.id.clone()))
        .or_else(|| tasks.iter().find(|t| is(&t.title)).map(|t| Ref::Record(Kind::Task, t.id.clone())))
        .or_else(|| documents.iter().find(|d| is(&d.title)).map(|d| Ref::Document(d.id.clone())))
        .or_else(|| file_named(paths, name).map(|rel| Ref::File(rel.clone())))
}

/// A Mermaid flowchart of the links: one node per thing, one line per pair. Titles lose the
/// characters Mermaid reads as syntax.
pub fn graph(edges: &[(String, String)]) -> String {
    let mut nodes: Vec<&String> = Vec::new();
    for (a, b) in edges {
        for n in [a, b] {
            if !nodes.contains(&n) {
                nodes.push(n);
            }
        }
    }
    let clean = |title: &str| {
        let text: String = title.chars().map(|c| if c.is_alphanumeric() || " .,-_/!?:'".contains(c) { c } else { ' ' }).collect();
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.chars().count() > 28 { format!("{}...", text.chars().take(26).collect::<String>()) } else { text }
    };
    let mut out = String::from("flowchart LR\n");
    for (i, n) in nodes.iter().enumerate() {
        out.push_str(&format!("    n{i}[\"{}\"]\n", clean(n)));
    }
    for (a, b) in edges {
        let at = |n: &String| nodes.iter().position(|x| *x == n).unwrap_or(0);
        out.push_str(&format!("    n{} --> n{}\n", at(a), at(b)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_read_from_double_brackets() {
        assert_eq!(wiki_links("See [[Night watch]] and [[notes/relay|the relay]].\n[[night watch]] again, [[ ]] and [[open"), ["Night watch", "notes/relay"]);
        assert!(wiki_links("a [link](url) and [x]").is_empty());
    }

    #[test]
    fn a_file_is_named_by_its_path_or_its_name() {
        let paths = vec![PathBuf::from("a/relay.md"), PathBuf::from("notes/relay.md"), PathBuf::from("notes/map.png")];
        assert_eq!(file_named(&paths, "notes/relay"), Some(&paths[1]));
        assert_eq!(file_named(&paths, "Relay"), Some(&paths[0]));
        assert_eq!(file_named(&paths, "map.png"), Some(&paths[2]));
        assert_eq!(file_named(&paths, "gate"), None);
        assert_eq!(file_title(&paths[1]), "relay");
        assert_eq!(file_title(&paths[2]), "map.png");
    }

    #[test]
    fn a_text_answers_when_every_word_is_in_it_or_its_title() {
        let w = words("Lamp  oil");
        assert_eq!(in_text(&w, "Night watch", "# Night\n- The lamp burns oil.\nNo lamp here."), Some((3, "The lamp burns oil.".to_string())));
        assert_eq!(in_text(&w, "Lamp", "It burns oil."), Some((1, "It burns oil.".to_string())));
        assert_eq!(in_text(&w, "Night", "The lamp is out."), None);
        assert!(in_title(&w, "Oil for the LAMP") && !in_title(&w, "Oil") && !in_title(&[], "Oil"));
    }

    #[test]
    fn the_graph_names_each_thing_once() {
        let g = graph(&[("A [x]".to_string(), "B".to_string()), ("B".to_string(), "C".to_string())]);
        assert_eq!(g, "flowchart LR\n    n0[\"A x\"]\n    n1[\"B\"]\n    n2[\"C\"]\n    n0 --> n1\n    n1 --> n2\n");
    }
}
