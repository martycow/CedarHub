//! What the project says about a message of the AI chat: things the message names, things they
//! link to, and passages found by the message's words. Counted on this computer, no AI; the
//! caller decides what is sent.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::find::Ref;

/// The most characters of project text that go with one message, of one thing asked for with
/// `@`, of one thing named, of one thing linked, and of the list of what the project has.
pub const TOTAL: usize = 24_000;
pub const ASKED: usize = 12_000;
pub const NAMED: usize = 6_000;
pub const LINKED: usize = 1_500;
pub const LISTED: usize = 5_000;
/// The length a text is cut into for the search, and how many pieces one message takes.
const PIECE: usize = 1_200;
const PIECES: usize = 6;
/// The most things that come along because another one links to them, or is named.
const MAX_LINKED: usize = 6;
const MAX_NAMED: usize = 6;

/// Something that can go along with a message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum At {
    /// The description of the game on the Overview tab.
    Game,
    Item(Ref),
    /// The names of what the project has: blocks, documents, open tasks, text files.
    List,
}

/// Why something goes along.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    Always,
    /// Asked for with `@`.
    Asked,
    /// The message, or one shortly before it, names it.
    Named,
    /// The thing of this title links to it.
    Linked(String),
    /// Words of the message stand in it.
    Found,
}

impl Why {
    pub fn words(&self) -> String {
        match self {
            Why::Always => "goes with every message".to_string(),
            Why::Asked => "asked for with @".to_string(),
            Why::Named => "named in the chat".to_string(),
            Why::Linked(from) => format!("linked with {from}"),
            Why::Found => "found by the words of the message".to_string(),
        }
    }
}

/// One source of a message: what it is, and the text of it that goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub at: At,
    pub title: String,
    pub kind: &'static str,
    pub why: Why,
    /// Empty when the source is switched off.
    pub text: String,
    /// Switched off by the user: it is shown, and does not go.
    pub off: bool,
}

/// A thing of the project as the search sees it.
#[derive(Clone, Debug)]
pub struct Thing {
    pub at: Ref,
    pub title: String,
    pub kind: &'static str,
    /// Every name it goes by: the title, aliases, a file's path.
    pub names: Vec<String>,
    pub text: String,
    /// What it links to.
    pub links: Vec<Ref>,
    /// How much a passage of it counts; 0 leaves it out of the search by words.
    pub weight: f32,
    /// The number of a task.
    pub number: Option<i64>,
}

struct Piece {
    thing: usize,
    range: Range<usize>,
    words: usize,
}

/// The things of a project, ready to be asked about.
#[derive(Default)]
pub struct Index {
    things: Vec<Thing>,
    /// The words of every name of a thing, for [`Index::named`].
    names: Vec<(usize, Vec<String>)>,
    pieces: Vec<Piece>,
    /// Where each stem stands: pieces, and how often.
    stems: HashMap<String, Vec<(usize, f32)>>,
    average: f32,
    game: String,
    list: String,
}

impl Index {
    pub fn new(things: Vec<Thing>, game: String, list: String) -> Index {
        let mut index = Index { game: game.trim().to_string(), list: cut(list.trim(), LISTED), ..Index::default() };
        for (n, thing) in things.iter().enumerate() {
            for name in &thing.names {
                let parts: Vec<String> = split(name).map(|(w, _)| w.to_lowercase()).collect();
                if !parts.is_empty() && parts.iter().map(|p| p.chars().count()).sum::<usize>() >= 2 {
                    index.names.push((n, parts));
                }
            }
            if thing.weight <= 0.0 {
                continue;
            }
            let title: Vec<String> = stems(&thing.names.join(" "));
            for range in pieces(&thing.text) {
                let words = stems(&thing.text[range.clone()]);
                let mut counts: HashMap<String, f32> = HashMap::new();
                for word in &words {
                    *counts.entry(word.clone()).or_default() += 1.0;
                }
                for word in title.iter().collect::<HashSet<_>>() {
                    *counts.entry(word.clone()).or_default() += 1.5;
                }
                let at = index.pieces.len();
                for (word, count) in counts {
                    index.stems.entry(word).or_default().push((at, count));
                }
                index.pieces.push(Piece { thing: n, range, words: words.len() });
            }
        }
        index.average = index.pieces.iter().map(|p| p.words).sum::<usize>() as f32 / index.pieces.len().max(1) as f32;
        index.things = things;
        index
    }

    /// The things whose name holds what is typed after an `@`, those that start with it first.
    pub fn suggest(&self, typed: &str, most: usize) -> Vec<&Thing> {
        let want = typed.to_lowercase();
        let rank = |thing: &Thing| thing.names.iter().filter_map(|name| {
            let name = name.to_lowercase();
            if name.starts_with(&want) { Some(0) } else { name.match_indices(want.as_str()).any(|(at, _)| !name[..at].ends_with(char::is_alphanumeric)).then_some(1) }
        }).min();
        let mut found: Vec<(i32, usize, &Thing)> = self.things.iter().enumerate().filter_map(|(n, thing)| rank(thing).map(|r| (r, n, thing))).collect();
        found.sort_by_key(|(rank, n, _)| (*rank, *n));
        found.into_iter().take(most).map(|(_, _, thing)| thing).collect()
    }

    /// The files `text` asks for whose text was not read yet, and the text of one.
    pub fn unread(&self, text: &str) -> Vec<std::path::PathBuf> {
        self.asked(text).into_iter().filter(|n| self.things[*n].text.is_empty()).filter_map(|n| match &self.things[n].at {
            Ref::File(rel) => Some(rel.clone()),
            _ => None,
        }).collect()
    }

    pub fn read(&mut self, rel: &std::path::Path, text: String) {
        if let Some(thing) = self.things.iter_mut().find(|t| matches!(&t.at, Ref::File(at) if at == rel)) {
            thing.text = text;
        }
    }

    /// Whether `text` is the whole name of something.
    pub fn is_name(&self, text: &str) -> bool {
        let want = text.trim().to_lowercase();
        self.things.iter().any(|t| t.names.iter().any(|n| n.to_lowercase() == want))
    }

    /// The things `text` asks for with `@`, each by the longest name that fits.
    fn asked(&self, text: &str) -> Vec<usize> {
        let mut out = Vec::new();
        for (at, _) in text.match_indices('@') {
            if text[..at].ends_with(char::is_alphanumeric) {
                continue;
            }
            let rest = &text[at + 1..];
            if !rest.starts_with(char::is_alphanumeric) {
                continue;
            }
            let words: Vec<String> = split(rest).take(16).map(|(w, _)| w.to_lowercase()).collect();
            let fits = |parts: &[String], exact: bool| parts.len() <= words.len() && words.iter().zip(parts).all(|(w, p)| if exact { w == p } else { same(w, p) });
            let longest = |exact: bool| self.names.iter().filter(|(_, parts)| fits(parts, exact)).rev().max_by_key(|(_, parts)| parts.len());
            if let Some((n, _)) = longest(true).or_else(|| longest(false)) && !out.contains(n) {
                out.push(*n);
            }
        }
        out
    }

    /// The things `text` names, the longer names first: a name inside a longer one that is
    /// there does not count. `#12` names a task.
    fn named(&self, text: &str) -> Vec<usize> {
        let words: Vec<String> = split(text).map(|(w, _)| w.to_lowercase()).collect();
        let mut hits: Vec<(Range<usize>, usize)> = Vec::new();
        for (n, parts) in &self.names {
            if let Some(at) = words.windows(parts.len()).position(|window| window.iter().zip(parts).all(|(w, p)| same(w, p)) || parts.len() == 1 && sounds_like(&window[0], &parts[0])) {
                hits.push((at..at + parts.len(), *n));
            }
        }
        hits.sort_by_key(|(range, n)| (std::cmp::Reverse(range.len()), range.start, *n));
        let mut out: Vec<usize> = Vec::new();
        let mut taken: Vec<Range<usize>> = Vec::new();
        for (range, n) in hits {
            if out.contains(&n) || taken.iter().any(|t| t.len() > range.len() && t.start <= range.start && range.end <= t.end) {
                continue;
            }
            taken.push(range);
            out.push(n);
        }
        for (at, _) in text.match_indices('#') {
            let number: String = text[at + 1..].chars().take_while(char::is_ascii_digit).collect();
            if let Some(n) = number.parse::<i64>().ok().and_then(|number| self.things.iter().position(|t| t.number == Some(number))) && !out.contains(&n) {
                out.push(n);
            }
        }
        out
    }

    /// The pieces that answer the words of `text` best (BM25), best first.
    fn search(&self, text: &str) -> Vec<(usize, f32)> {
        let mut words = stems(text);
        words.sort();
        words.dedup();
        let total = self.pieces.len() as f32;
        let mut scores: HashMap<usize, f32> = HashMap::new();
        for word in &words {
            let Some(places) = self.stems.get(word) else { continue };
            // A word half of the project uses tells nothing.
            if self.pieces.len() > 8 && places.len() * 2 > self.pieces.len() {
                continue;
            }
            let rare = (1.0 + (total - places.len() as f32 + 0.5) / (places.len() as f32 + 0.5)).ln();
            for (at, count) in places {
                let piece = &self.pieces[*at];
                let long = 0.25 + 0.75 * piece.words as f32 / self.average.max(1.0);
                *scores.entry(*at).or_default() += rare * count * 2.2 / (count + 1.2 * long) * self.things[piece.thing].weight;
            }
        }
        let mut found: Vec<(usize, f32)> = scores.into_iter().collect();
        found.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let best = found.first().map_or(0.0, |f| f.1);
        found.retain(|f| f.1 >= best * 0.35);
        found
    }

    /// What goes along with `message`. `before` are the designer's messages just before it,
    /// the newest first; `off` is what the user switched off. [`TOTAL`] characters at most,
    /// the list of what there is not counted.
    pub fn sources(&self, message: &str, before: &[&str], off: &[At]) -> Vec<Source> {
        let mut out: Vec<Source> = Vec::new();
        let mut room = TOTAL;
        let mut add = |out: &mut Vec<Source>, at: At, title: &str, kind: &'static str, why: Why, text: &str, most: usize| {
            // What is asked for by name goes even when it was switched off before.
            let off = why != Why::Asked && off.contains(&at);
            let text = if off { String::new() } else { cut(text.trim(), most.min(room)) };
            if off || !text.is_empty() {
                room = room.saturating_sub(text.chars().count());
                out.push(Source { at, title: title.to_string(), kind, why, text, off });
            }
        };
        add(&mut out, At::Game, "About the game", "overview", Why::Always, &self.game, NAMED);
        let asked = self.asked(message);
        let mut whole: Vec<usize> = Vec::new();
        for n in &asked {
            let thing = &self.things[*n];
            add(&mut out, At::Item(thing.at.clone()), &thing.title, thing.kind, Why::Asked, &thing.text, ASKED);
            whole.push(*n);
        }
        // A question such as "and how old is he?" is about who was named before it.
        let mut named = self.named(message);
        for earlier in before {
            for n in self.asked(earlier).into_iter().chain(self.named(earlier)) {
                if !named.contains(&n) {
                    named.push(n);
                }
            }
        }
        named.retain(|n| !whole.contains(n));
        named.truncate(MAX_NAMED);
        for n in named {
            let thing = &self.things[n];
            add(&mut out, At::Item(thing.at.clone()), &thing.title, thing.kind, Why::Named, &thing.text, NAMED);
            whole.push(n);
        }
        let mut linked: Vec<(usize, String)> = Vec::new();
        for n in &whole {
            let thing = &self.things[*n];
            if off.contains(&At::Item(thing.at.clone())) && !asked.contains(n) {
                continue;
            }
            for link in &thing.links {
                if let Some(to) = self.things.iter().position(|t| t.at == *link) && !whole.contains(&to) && !linked.iter().any(|(l, _)| *l == to) {
                    linked.push((to, thing.title.clone()));
                }
            }
        }
        linked.truncate(MAX_LINKED);
        for (n, from) in linked {
            let thing = &self.things[n];
            add(&mut out, At::Item(thing.at.clone()), &thing.title, thing.kind, Why::Linked(from), &thing.text, LINKED);
            whole.push(n);
        }
        // Passages of everything else; a short question is searched for with the one before it.
        let mut question = message.to_string();
        if stems(message).len() < 3 && let Some(earlier) = before.first() {
            question = format!("{message} {earlier}");
        }
        let mut found: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut count = 0;
        for (at, _) in self.search(&question) {
            let n = self.pieces[at].thing;
            if whole.contains(&n) || count >= PIECES {
                continue;
            }
            match found.iter_mut().find(|(thing, _)| *thing == n) {
                Some((_, places)) if places.len() < 2 => places.push(at),
                Some(_) => continue,
                None => found.push((n, vec![at])),
            }
            // What is switched off leaves its place to the next.
            if !off.contains(&At::Item(self.things[n].at.clone())) {
                count += 1;
            }
        }
        for (n, mut places) in found {
            places.sort();
            let thing = &self.things[n];
            let text = places.iter().map(|at| thing.text[self.pieces[*at].range.clone()].trim()).collect::<Vec<_>>().join("\n...\n");
            add(&mut out, At::Item(thing.at.clone()), &thing.title, thing.kind, Why::Found, &text, PIECE * 3);
        }
        if !self.list.is_empty() {
            let off = off.contains(&At::List);
            out.push(Source { at: At::List, title: "What the project has".to_string(), kind: "names only", why: Why::Always, text: if off { String::new() } else { self.list.clone() }, off });
        }
        out
    }
}

/// The part of a chat request that holds the sources; empty when nothing goes.
pub fn material(sources: &[Source]) -> String {
    let parts: Vec<String> = sources.iter().filter(|s| !s.off && !s.text.is_empty()).map(|s| format!("### {} ({})\n{}\n", s.title, s.kind, s.text.trim())).collect();
    if parts.is_empty() {
        return String::new();
    }
    format!("From the project, picked by CedarHub for this message:\n\n{}\n", parts.join("\n"))
}

/// At most `most` characters of `text`, with a mark when some are missing.
fn cut(text: &str, most: usize) -> String {
    const MARK: &str = "\n(cut short)";
    if text.chars().count() <= most {
        return text.to_string();
    }
    match most.checked_sub(MARK.len()).filter(|n| *n >= 80) {
        Some(n) => format!("{}{MARK}", text.chars().take(n).collect::<String>().trim_end()),
        None => String::new(),
    }
}

/// The words of a text with where each starts.
pub(crate) fn split(text: &str) -> impl Iterator<Item = (&str, usize)> {
    let mut from = 0;
    text.split(|c: char| !c.is_alphanumeric()).filter_map(move |word| {
        let at = from;
        from = at + word.len() + text[at + word.len()..].chars().next().map_or(0, char::len_utf8);
        (!word.is_empty()).then_some((word, at))
    })
}

/// A text in pieces of about [`PIECE`] characters that end where a line ends; a heading starts
/// a new piece once the one before it is long enough to say something.
fn pieces(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let (mut start, mut at, mut chars) = (0, 0, 0);
    for line in text.split_inclusive('\n') {
        let long = line.chars().count();
        if chars > 0 && (chars + long > PIECE || line.starts_with('#') && chars > PIECE / 3) {
            out.push(start..at);
            (start, chars) = (at, 0);
        }
        // A line longer than a piece (a text without line breaks) is cut between words.
        if long > PIECE {
            let mut n = 0;
            for (i, c) in line.char_indices() {
                n += 1;
                if n >= PIECE && c.is_whitespace() {
                    out.push(start..at + i);
                    (start, n) = (at + i, 0);
                }
            }
            chars = n;
        } else {
            chars += long;
        }
        at += line.len();
    }
    if start < text.len() {
        out.push(start..text.len());
    }
    out.retain(|r| !text[r.clone()].trim().is_empty());
    out
}

/// Words that say nothing about what is asked.
const STOP: &str = " a an the is are was were be been do does did can could would should will shall may might must have has had i me my we us our you your he him his she her it its they them their this that these those there here and or but not no yes if then than as at by for from in into of off on onto out over to up with about what which who whom whose when where why how all any some more most so just also tell say let make \
    и в во не что он на я с со как а то все она так его но да ты к у же вы за бы по только ее мне было вот от меня еще нет о из ему когда даже ну вдруг ли если или ни быть был него до вас нибудь уж вам ведь там потом себя ничего ей может они тут где есть надо ней для мы тебя их чем была сам чтоб без будто чего раз тоже себе под будет кто этот того потому этого какой какая какие какое каких про об обо расскажи скажи это эта эти при сколько почему зачем мой моя наш наша нам нас над можно нужно ";

/// The stems of the words that are worth looking for.
fn stems(text: &str) -> Vec<String> {
    split(text).map(|(w, _)| w.to_lowercase().replace('ё', "е")).filter(|w| w.chars().count() >= 2 && !STOP.contains(&format!(" {w} "))).map(|w| stem(&w)).collect()
}

/// A word without its ending, so that forms of one word meet: a rough cut, the same for the
/// texts and for the question.
fn stem(word: &str) -> String {
    const RU: [&str; 59] = ["иями", "ями", "ами", "ого", "его", "ому", "ему", "ыми", "ими", "ать", "ять", "ить", "еть", "ешь", "ишь", "ает", "яет", "ует", "ают", "яют", "уют", "ов", "ев", "ей", "ой", "ий", "ый", "ая", "яя", "ое", "ее", "ые", "ие", "ых", "их", "ом", "ем", "ам", "ям", "ах", "ях", "ую", "юю", "ью", "ия", "ию", "ии", "ет", "ит", "ут", "ют", "а", "я", "о", "е", "ы", "и", "у", "ю"];
    const EN: [&str; 6] = ["ing", "ies", "ed", "es", "ly", "s"];
    let word = word.replace('ё', "е");
    let keep = |end: &str| word.strip_suffix(end).filter(|rest| rest.chars().count() >= 3).map(str::to_string);
    let cyrillic = word.chars().next_back().is_some_and(|c| ('а'..='я').contains(&c));
    let ends: &[&str] = if cyrillic { &RU } else { &EN };
    let cut = ends.iter().find_map(|end| keep(end)).unwrap_or_else(|| word.clone());
    // What is left may end in a letter that only some forms have.
    let soft = cut.trim_end_matches(['ь', 'й', 'e', 'y']);
    if soft.chars().count() >= 3 { soft.to_string() } else { cut }
}

/// Whether a word of a message is the word of a name, in any of its forms.
pub(crate) fn same(word: &str, name: &str) -> bool {
    word == name || (name.chars().count() >= 3 && word.chars().count() >= 3 && (stem(word) == stem(name) || crate::cards::same_word(word, name)))
}

/// Whether a Cyrillic word says a Latin name, or the other way round: "Рассел" and "Russell".
/// The consonants have to be the same, three at least, and the vowels as many.
fn sounds_like(word: &str, name: &str) -> bool {
    let latin = |w: &str| w.chars().all(|c| c.is_ascii_alphabetic());
    let cyrillic = |w: &str| w.chars().all(|c| ('а'..='я').contains(&c) || c == 'ё');
    if !(latin(word) && cyrillic(name) || cyrillic(word) && latin(name)) {
        return false;
    }
    let sound = |w: &str| {
        let mut w = w.replace("дж", "j").replace("sh", "ш").replace("ch", "ч").replace("zh", "ж").replace("ph", "f").replace("th", "t").replace("ck", "k").replace("кс", "x").replace("kh", "h");
        if w.len() > 3 && w.is_ascii() && w.ends_with('e') {
            w.pop();
        }
        let (mut bones, mut vowels, mut in_vowel) = (String::new(), 0, false);
        for c in w.chars() {
            let c = match c {
                'б' => 'b', 'в' | 'w' => 'v', 'г' => 'g', 'д' => 'd', 'з' => 'z', 'к' | 'c' | 'q' => 'k', 'л' => 'l', 'м' => 'm', 'н' => 'n',
                'п' => 'p', 'р' => 'r', 'с' => 's', 'т' => 't', 'ф' => 'f', 'щ' => 'ш', 'ц' => 's', 'х' | 'h' | 'ь' | 'ъ' => continue,
                c => c,
            };
            let vowel = "aeiouyаеёиоуыэюяй".contains(c);
            if vowel {
                vowels += usize::from(!in_vowel);
            } else if !bones.ends_with(c) || in_vowel {
                bones.push(c);
            }
            in_vowel = vowel;
        }
        (bones, vowels)
    };
    // A Russian ending adds a letter or two: "Расселу", "Расселом".
    let short = |w: &str, n: usize| w.chars().take(w.chars().count().saturating_sub(n)).collect::<String>();
    let forms = |w: &str| if cyrillic(w) { vec![sound(w), sound(&short(w, 1)), sound(&short(w, 2))] } else { vec![sound(w)] };
    let (a, b) = (forms(word), forms(name));
    a.iter().any(|x| x.0.chars().count() >= 3 && b.contains(x))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Kind;
    use std::path::PathBuf;

    fn block(id: &str, names: &[&str], text: &str, links: &[&str]) -> Thing {
        Thing {
            at: Ref::Record(Kind::Block, id.to_string()), title: names[0].to_string(), kind: "design block", names: names.iter().map(|n| n.to_string()).collect(),
            text: text.to_string(), links: links.iter().map(|l| Ref::Record(Kind::Block, l.to_string())).collect(), weight: 1.0, number: None,
        }
    }

    fn sample() -> Index {
        let mut task = block("t", &["Mend the stairs"], "Two boards are loose.", &[]);
        (task.at, task.kind, task.number) = (Ref::Record(Kind::Task, "t".to_string()), "task", Some(12));
        let mut file = block("f", &["old-pier", "notes/old-pier.md"], "# Pier\n\nThe storm of 1931 broke the pier. Нефть хранится в бочках.", &[]);
        (file.at, file.kind) = (Ref::File(PathBuf::from("notes/old-pier.md")), "file");
        Index::new(vec![
            block("r", &["Russell"], "Aliases: none\n\nA keeper of sixty, grey beard. Lives in the [[Lighthouse]].", &["h"]),
            block("h", &["Lighthouse"], "White tower with a red door.", &["o"]),
            block("o", &["Lamp oil"], "Burns for three minutes.", &[]),
            block("n", &["Night"], "Dark.", &[]),
            block("w", &["Night watch", "Ночная смена"], "The player keeps the lamp burning until dawn.", &[]),
            task, file,
        ], "Pitch: a keeper and a storm".to_string(), "Blocks: Russell, Lighthouse".to_string())
    }

    fn got(sources: &[Source]) -> Vec<(&str, &str)> {
        sources.iter().filter(|s| s.why != Why::Always).map(|s| (s.title.as_str(), match s.why { Why::Asked => "asked", Why::Named => "named", Why::Linked(_) => "linked", _ => "found" })).collect()
    }

    #[test]
    fn a_named_thing_brings_its_text_and_what_it_links_to() {
        let index = sample();
        // Any form of the name, also in the other alphabet.
        for text in ["Сколько лет Расселу?", "расскажи про Рассела", "How old is Russell?", "What is Russell's age"] {
            let found = index.sources(text, &[], &[]);
            assert_eq!(&got(&found)[..2], [("Russell", "named"), ("Lighthouse", "linked")], "{text}");
            assert!(found[1].text.contains("sixty") && found[0].at == At::Game && found.last().unwrap().at == At::List, "{text}");
        }
        assert!(!got(&index.sources("The rustle of a city", &[], &[])).iter().any(|s| s.0 == "Russell"));
        // The longer name wins over a shorter one inside it; a number names a task.
        assert_eq!(got(&index.sources("В ночную смену темно?", &[], &[]))[0], ("Night watch", "named"));
        assert!(!got(&index.sources("The night watch", &[], &[])).contains(&("Night", "named")));
        assert_eq!(got(&index.sources("What of #12?", &[], &[]))[0], ("Mend the stairs", "named"));
        // A question without a name is about who was named before.
        assert_eq!(got(&index.sources("А борода?", &["Кто такой Рассел?"], &[]))[0], ("Russell", "named"));
    }

    #[test]
    fn passages_are_found_by_words_in_their_forms() {
        let index = sample();
        assert_eq!(got(&index.sources("Which year had storms?", &[], &[])), [("old-pier", "found")]);
        assert_eq!(got(&index.sources("где хранят нефть", &[], &[])), [("old-pier", "found")]);
        assert!(got(&index.sources("what is it about?", &[], &[])).is_empty());
    }

    #[test]
    fn an_at_sign_asks_for_a_thing_and_the_rest_is_switched_off_at_will() {
        let index = sample();
        let off = [At::Item(Ref::Record(Kind::Block, "r".to_string())), At::List];
        let found = index.sources("Russell and the lamp", &[], &off);
        let russell = found.iter().find(|s| s.title == "Russell").unwrap();
        assert!(russell.off && russell.text.is_empty() && !got(&found).contains(&("Lighthouse", "linked")));
        assert!(!material(&found).contains("sixty") && !material(&found).contains("Blocks: Russell"));
        let found = index.sources("What of @Russell, and @night watch or a@old-pier? @notes/old-pier.md", &[], &off);
        assert_eq!(&got(&found)[..3], [("Russell", "asked"), ("Night watch", "asked"), ("old-pier", "asked")]);
        assert!(material(&found).contains("### Russell (design block)\nAliases"));
        assert_eq!(index.suggest("ni", 9).iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Night", "Night watch"]);
        assert_eq!(index.suggest("oil", 9).iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Lamp oil"]);
        assert!(index.is_name("night watch ") && !index.is_name("night w"));
        assert!(material(&[]).is_empty());
    }

    #[test]
    fn long_texts_go_in_pieces_within_the_limit() {
        let long: String = (0..400).map(|i| format!("Line {i} of the harbour book, with words to fill it.\n")).collect();
        assert!(pieces(&long).iter().all(|r| long[r.clone()].chars().count() <= PIECE));
        assert_eq!(pieces(&long).iter().map(|r| &long[r.clone()]).collect::<String>(), long);
        let flat = "слово ".repeat(900);
        assert_eq!(pieces(&flat).iter().map(|r| &flat[r.clone()]).collect::<String>().trim(), flat.trim());
        let things: Vec<Thing> = (0..9).map(|i| block(&i.to_string(), &[&format!("Harbour{i}")], &long, &[])).collect();
        let index = Index::new(things, String::new(), String::new());
        let found = index.sources("@Harbour0 @Harbour1 @Harbour2 @Harbour3", &[], &[]);
        assert!(found.iter().map(|s| s.text.chars().count()).sum::<usize>() <= TOTAL && found.len() == 2);
        assert!(found[0].text.ends_with("(cut short)"));
        let found = index.sources("line 77 of the book", &[], &[]);
        assert!(!found.is_empty() && found.len() <= PIECES && found.iter().all(|s| s.text.chars().count() <= PIECE * 2 + 5));
    }

    /// Asks the local model about the sample project: a fact that is there, and one that is not.
    #[test]
    #[ignore = "needs Hermes Agent with a local model; loads the model"]
    fn real_hermes_knows_the_project() {
        use crate::ai;
        let (index, keys) = (sample(), crate::keys::Credentials::memory());
        for message in ["Сколько лет Расселу и где он живёт?", "Как зовут жену Рассела?", "В каком году шторм сломал пирс?"] {
            let found = index.sources(message, &[], &[]);
            let text = ai::chat_text(&[], &material(&found), None, message);
            let ask = ai::Ask { provider: ai::Provider::Hermes, model: String::new(), mode: ai::Mode::Chat, text, images: Vec::new() };
            let started = std::time::Instant::now();
            println!("{message} {:?}\n{}\n({:?})\n", got(&found), ai::run(&ask, &keys).unwrap_or_else(|e| panic!("{e}")), started.elapsed());
        }
    }
}
