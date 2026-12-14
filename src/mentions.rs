//! Names of things of the project that stand in a text without being a link, and what links to
//! what. Plain matching of words in their forms; nothing is changed but by a press.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use crate::context::{same, split};
use crate::find::{self, Files, Ref};
use crate::store::{Block, Document, Kind, Task};

/// The longest text that is looked through while it is typed.
const TYPED: usize = 64 * 1024;

/// A name things go by: its words in lower case, how it is linked, and what it means.
struct Name {
    words: Vec<String>,
    /// What stands inside `[[...]]`.
    link: String,
    to: Ref,
}

/// The names of the project, found by how their first word starts.
#[derive(Default)]
pub struct Names {
    names: Vec<Name>,
    starts: HashMap<String, Vec<usize>>,
}

/// A name that stands in a text and is not a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    pub at: Range<usize>,
    pub link: String,
    pub to: Ref,
}

impl Mention {
    /// The text with the mention made a link: `[[Name]]`, or `[[Name|as written]]`.
    pub fn linked(&self, text: &str) -> String {
        let written = &text[self.at.clone()];
        if written == self.link { format!("[[{written}]]") } else { format!("[[{}|{written}]]", self.link) }
    }
}

fn start(word: &str) -> String {
    word.chars().take(2).collect()
}

impl Names {
    /// Titles and aliases of blocks, then titles of tasks and design documents, then names of
    /// Markdown files; the first thing of a name has it. A task of one word is left out: "Story"
    /// would be found in every text. `quiet` files give no names.
    pub fn new(files: &Files, blocks: &[Block], tasks: &[Task], documents: &[Document], quiet: impl Fn(&Path) -> bool) -> Names {
        let mut out = Names::default();
        for b in blocks {
            let to = Ref::Record(Kind::Block, b.id.clone());
            out.add(&b.title, &b.title, &to);
            for alias in crate::cards::aliases(&b.body_md) {
                out.add(&alias, &b.title, &to);
            }
        }
        for t in tasks.iter().filter(|t| split(&t.title).count() > 1) {
            out.add(&t.title, &t.title, &Ref::Record(Kind::Task, t.id.clone()));
        }
        for d in documents {
            out.add(&d.title, &d.title, &Ref::Document(d.id.clone()));
        }
        for (rel, text) in files.texts.iter().filter(|(rel, _)| !quiet(rel) && rel.extension().is_some_and(|x| x == "md")) {
            let title = find::file_title(rel);
            // README and the like are not names anybody writes about.
            if title.chars().any(char::is_lowercase) {
                for name in std::iter::once(title.clone()).chain(crate::cards::aliases(text)) {
                    out.add(&name, &title, &Ref::File(rel.clone()));
                }
            }
        }
        out
    }

    fn add(&mut self, name: &str, link: &str, to: &Ref) {
        let words: Vec<String> = split(name).map(|(w, _)| w.to_lowercase()).collect();
        let long: usize = words.iter().map(|w| w.chars().count()).sum();
        if long < 3 || link.contains(['[', ']', '|', '\n']) || self.names.iter().any(|n| n.words == words) {
            return;
        }
        self.starts.entry(start(&words[0])).or_default().push(self.names.len());
        self.names.push(Name { words, link: link.trim().to_string(), to: to.clone() });
    }

    /// The first place of every thing `text` names without linking to it anywhere, in order.
    /// A name of one word counts only with a capital letter, and the longer of two names at one
    /// place wins. Headings, code, links and addresses are passed over.
    pub fn mentions(&self, text: &str, here: &Ref, linked: &[Ref]) -> Vec<Mention> {
        let mut out: Vec<Mention> = Vec::new();
        for line in prose(text) {
            let words: Vec<(&str, usize)> = split(&text[line.clone()]).map(|(w, at)| (w, at + line.start)).collect();
            let low: Vec<String> = words.iter().map(|(w, _)| w.to_lowercase()).collect();
            let mut i = 0;
            while i < words.len() {
                let best = self.starts.get(&start(&low[i])).into_iter().flatten().map(|n| &self.names[*n])
                    .filter(|n| low.len() - i >= n.words.len() && n.words.iter().zip(&low[i..]).all(|(name, word)| same(word, name)))
                    .filter(|n| n.words.len() > 1 || words[i].0.chars().next().is_some_and(char::is_uppercase))
                    .max_by_key(|n| n.words.len());
                let Some(name) = best else {
                    i += 1;
                    continue;
                };
                let (last, from) = words[i + name.words.len() - 1];
                if name.to != *here && !linked.contains(&name.to) && !out.iter().any(|m| m.to == name.to) {
                    out.push(Mention { at: words[i].1..from + last.len(), link: name.link.clone(), to: name.to.clone() });
                }
                i += name.words.len();
            }
        }
        out
    }
}

/// The parts of a Markdown text where a name may become a link.
fn prose(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let (mut at, mut fenced) = (0, false);
    for line in text.split_inclusive('\n') {
        let (from, trimmed) = (at, line.trim_start());
        at += line.len();
        if trimmed.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        let alias = trimmed.split_once(':').is_some_and(|(head, _)| matches!(head.trim().to_lowercase().as_str(), "alias" | "aliases"));
        if fenced || alias || trimmed.starts_with('#') {
            continue;
        }
        let mut free = 0;
        let mut i = 0;
        while i < line.len() {
            let rest = &line[i..];
            let close = |open: &str, end: &str| rest.strip_prefix(open).and_then(|r| r.find(end)).map(|n| open.len() + n + end.len());
            let taken = close("[[", "]]")
                .or_else(|| close("`", "`"))
                .or_else(|| close("<", ">"))
                .or_else(|| rest.starts_with('[').then(|| rest.find("](").and_then(|n| rest[n..].find(')').map(|m| n + m + 1))).flatten())
                .or_else(|| (rest.starts_with("http://") || rest.starts_with("https://")).then(|| rest.find(char::is_whitespace).unwrap_or(rest.len())));
            match taken {
                Some(n) => {
                    out.push(from + free..from + i);
                    i += n;
                    free = i;
                }
                None => i += rest.chars().next().map_or(1, char::len_utf8),
            }
        }
        out.push(from + free..from + line.len());
    }
    out.retain(|r| !text[r.clone()].trim().is_empty());
    out
}

/// What links to what in the texts of the project, and what is only named.
#[derive(Default)]
pub struct Web {
    /// `[[...]]` links: from, to.
    pub links: Vec<(Ref, Ref)>,
    /// Names without a link: the text, and what it names.
    pub named: Vec<(Ref, Ref)>,
    pub names: Names,
}

/// Reads the links and mentions of every text: files, notes of tasks, texts of blocks. The
/// files of the game (`game`) are read for links only.
pub fn web(files: &Files, blocks: &[Block], tasks: &[Task], documents: &[Document], game: &[std::path::PathBuf]) -> Web {
    let quiet = |rel: &Path| game.iter().any(|dir| rel.starts_with(dir));
    let mut out = Web { names: Names::new(files, blocks, tasks, documents, quiet), ..Web::default() };
    // An exported design document repeats the texts of its blocks.
    let exports: Vec<&str> = documents.iter().filter_map(|d| Some(d.exported.as_ref()?.0.as_str())).collect();
    let texts = files.texts.iter().map(|(rel, text)| (Ref::File(rel.clone()), text.as_str()))
        .chain(tasks.iter().map(|t| (Ref::Record(Kind::Task, t.id.clone()), t.notes_md.as_str())))
        .chain(blocks.iter().map(|b| (Ref::Record(Kind::Block, b.id.clone()), b.body_md.as_str())));
    for (from, text) in texts {
        let mut linked: Vec<Ref> = find::wiki_links(text).iter().filter_map(|name| find::resolve(name, blocks, tasks, documents, &files.paths)).filter(|to| *to != from).collect();
        linked.dedup();
        let passed = matches!(&from, Ref::File(rel) if quiet(rel) || exports.contains(&crate::workspace::slashed(rel).as_str()));
        if !passed {
            out.named.extend(out.names.mentions(text, &from, &linked).into_iter().map(|m| (from.clone(), m.to)));
        }
        out.links.extend(linked.into_iter().map(|to| (from.clone(), to)));
    }
    out
}

/// What the text on screen names, kept until the text or the names change.
#[derive(Default)]
pub struct Named {
    pub names: Names,
    /// Who names whom without a link, in all texts as saved last.
    pub web: Vec<(Ref, Ref)>,
    pub here: Vec<Mention>,
    seen: Option<(Ref, String)>,
}

impl Named {
    pub fn set(&mut self, web: Vec<(Ref, Ref)>, names: Names) {
        (self.web, self.names, self.seen) = (web, names, None);
    }
}

impl crate::app::State {
    /// Looks again at what the text on screen names, when it has changed; true when it did.
    pub(crate) fn mentions_poll(&mut self) -> bool {
        let here = self.here().filter(|_| self.can_format());
        let text = match self.tab.kind() {
            None => self.doc.as_ref().map(|d| d.edit.text.as_str()),
            Some(kind) => self.draft(kind).map(|d| d.body.text.as_str()),
        };
        let now = here.zip(text.filter(|t| t.len() <= TYPED));
        match (&self.named.seen, now) {
            (None, None) => false,
            (Some((at, seen)), Some((here, text))) if *at == here && seen == text => false,
            (_, None) => {
                (self.named.seen, self.named.here) = (None, Vec::new());
                true
            }
            (_, Some((here, text))) => {
                let text = text.to_string();
                let linked: Vec<Ref> = find::wiki_links(&text).iter().filter_map(|name| self.resolve_link(name)).collect();
                let found = self.named.names.mentions(&text, &here, &linked);
                let changed = self.named.here != found;
                (self.named.here, self.named.seen) = (found, Some((here, text)));
                changed
            }
        }
    }

    /// The texts that name the one on screen without a link, as saved last.
    pub fn named_in(&self) -> Vec<Ref> {
        let Some(here) = self.here() else { return Vec::new() };
        self.named.web.iter().filter(|(_, to)| *to == here).map(|(from, _)| from.clone()).collect()
    }

    /// Makes the first mention of `to` in the text on screen a link, as one edit. Like typing,
    /// nothing is written before Save.
    pub fn link_mention(&mut self, to: &Ref) {
        self.mentions_poll();
        let Some(mention) = self.named.here.iter().find(|m| m.to == *to).cloned() else { return };
        let Some(edit) = self.active_edit() else { return };
        let link = mention.linked(&edit.text);
        edit.undo_group(|e| {
            e.set_selection(mention.at.start, mention.at.end);
            e.insert(&link);
        });
        self.mentions_poll();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn block(id: &str, title: &str, body: &str) -> Block {
        Block { id: id.into(), title: title.into(), body_md: body.into(), category: String::new(), status: "none".into(), version: 1 }
    }

    #[test]
    fn names_are_found_in_prose_and_in_their_forms() {
        let blocks = [block("r", "Рассел", "Aliases: Russell"), block("l", "Lamp oil", ""), block("o", "Oil", ""), block("s", "Story", "")];
        let files = Files { paths: vec![], texts: vec![(PathBuf::from("Docs/Night_watch.md"), String::new()), (PathBuf::from("README.md"), String::new())] };
        let names = Names::new(&files, &blocks, &[], &[], |_| false);
        let here = Ref::Record(Kind::Block, "s".into());
        let text = "# Рассел\nAliases: Oil\nОтдай Расселу lamp oil. `Oil` in code, [Oil](x) and https://a.b/Oil, a story.\n```\nOil\n```\nRussell keeps the night watch. Read README.";
        let found = names.mentions(text, &here, &[]);
        assert_eq!(found.iter().map(|m| m.linked(text)).collect::<Vec<_>>(), ["[[Рассел|Расселу]]", "[[Lamp oil|lamp oil]]", "[[Night_watch|night watch]]"]);
        // What is linked somewhere in the text is not offered again.
        assert_eq!(names.mentions(text, &here, &[Ref::Record(Kind::Block, "r".into())]).len(), 2);
        assert_eq!(names.mentions("A Story of Oil", &here, &[]).iter().map(|m| m.link.as_str()).collect::<Vec<_>>(), ["Oil"], "not itself");
    }

    #[test]
    fn the_web_tells_links_from_names() {
        let blocks = [block("a", "Lamp", "The Gate is near."), block("b", "Gate", "See [[Lamp]].")];
        let files = Files { paths: vec!["Game/x.md".into()], texts: vec![(PathBuf::from("Game/x.md"), "The Gate. [[Gate]] [[Lamp]]".into()), (PathBuf::from("Game/y.md"), "The Gate.".into())] };
        let web = web(&files, &blocks, &[], &[], &["Game".into()]);
        let r = |id: &str| Ref::Record(Kind::Block, id.into());
        assert_eq!(web.links, [(Ref::File("Game/x.md".into()), r("b")), (Ref::File("Game/x.md".into()), r("a")), (r("b"), r("a"))]);
        assert_eq!(web.named, [(r("a"), r("b"))]);
    }
}
