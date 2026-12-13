//! Cards: design blocks that describe one character, object, place or creature, so that a
//! prompt can name it and need not describe it again.
//!
//! A card is an ordinary design block whose category is one of [`CATEGORIES`]. Its title is
//! the name, a line `Aliases: a, b` in its text gives other names, the rest of the text is the
//! description, and the pictures attached to the block are its reference pictures. Nothing
//! here writes: cards are only read from the blocks.

use std::path::PathBuf;

use crate::store::Block;

/// The block categories that make a block a card, compared without case.
pub const CATEGORIES: [&str; 4] = ["Character", "Object", "Place", "Creature"];
/// How much of a card's text goes into a prompt, and how many of its pictures go as references.
pub const MAX_TEXT_CHARS: usize = 1200;
pub const MAX_REFS: usize = 3;
/// The text a new card starts with.
pub const TEMPLATE: &str = "Aliases: \n\n## Appearance\n\n\n## Outfit\n\n\n## Palette\n\n";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    /// The block's id.
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
    /// The description: the block's text without the aliases line and heading marks.
    pub text: String,
    /// The pictures attached to the block, relative to the project root.
    pub refs: Vec<PathBuf>,
}

/// Whether a block of this category is a card.
pub fn is_card(category: &str) -> bool {
    CATEGORIES.iter().any(|c| c.eq_ignore_ascii_case(category.trim()))
}

/// The other names a card's text gives: its first line that starts with `Aliases:`.
pub fn aliases(body: &str) -> Vec<String> {
    body.lines().find_map(alias_line).map(|rest| rest.split([',', ';']).map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect()).unwrap_or_default()
}

fn alias_line(line: &str) -> Option<&str> {
    let line = line.trim();
    let (head, rest) = line.split_once(':')?;
    matches!(head.trim().to_lowercase().as_str(), "aliases" | "alias").then_some(rest)
}

/// The description of a card as one paragraph: headings become `Heading:`, empty headings and
/// the aliases line are left out.
pub fn description(body: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut heading: Option<String> = None;
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() || alias_line(line).is_some() {
            continue;
        }
        if let Some(title) = line.strip_prefix('#') {
            heading = Some(title.trim_start_matches('#').trim().to_string());
            continue;
        }
        let line = line.trim_start_matches(['-', '*', '>']).trim();
        if line.is_empty() {
            continue;
        }
        match heading.take().filter(|h| !h.is_empty()) {
            Some(h) => parts.push(format!("{h}: {line}")),
            None => match parts.last_mut() {
                Some(last) => {
                    last.push(' ');
                    last.push_str(line);
                }
                None => parts.push(line.to_string()),
            },
        }
    }
    let text = parts.iter().map(|p| if p.ends_with(['.', '!', '?']) { p.clone() } else { format!("{p}.") }).collect::<Vec<_>>().join(" ");
    text.chars().take(MAX_TEXT_CHARS).collect()
}

impl Card {
    /// The card of a block, when its category makes it one. `files` are the files attached to
    /// the block; only pictures are kept, at most [`MAX_REFS`].
    pub fn from_block(block: &Block, files: &[PathBuf]) -> Option<Card> {
        if !is_card(&block.category) || block.title.trim().is_empty() {
            return None;
        }
        let refs = files.iter().filter(|f| crate::media::is_image(&f.to_string_lossy())).take(MAX_REFS).cloned().collect();
        Some(Card { id: block.id.clone(), name: block.title.trim().to_string(), aliases: aliases(&block.body_md), text: description(&block.body_md), refs })
    }

    /// Whether `text` names this card: its name or an alias stands there as a word. A word may
    /// carry a short ending (as "Russell's", or a Russian case ending), so "Расселла" is found
    /// by "Рассел".
    pub fn named_in(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        std::iter::once(&self.name).chain(&self.aliases).any(|name| {
            let name = name.to_lowercase();
            let parts: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
            !parts.is_empty() && words.windows(parts.len()).any(|window| window.iter().zip(&parts).all(|(word, part)| same_word(word, part)))
        })
    }

    /// The line of a prompt that describes the card.
    pub fn line(&self) -> String {
        if self.text.is_empty() { String::new() } else { format!("{}: {}", self.name, self.text) }
    }
}

/// Whether `word` is `name`, or `name` (of four letters or more) with an ending of up to three.
pub(crate) fn same_word(word: &str, name: &str) -> bool {
    if word == name {
        return true;
    }
    let (long, extra) = (name.chars().count() >= 4, word.chars().count().saturating_sub(name.chars().count()));
    long && (1..=3).contains(&extra) && word.starts_with(name)
}

/// The cards `text` names, in the order of `cards`.
pub fn named<'a>(cards: &'a [Card], text: &str) -> Vec<&'a Card> {
    cards.iter().filter(|card| card.named_in(text)).collect()
}

/// The part of a prompt-writing request that tells the writer who the named ones are.
pub fn writer_lines(cards: &[&Card]) -> String {
    let lines: Vec<String> = cards.iter().map(|c| c.line()).filter(|l| !l.is_empty()).collect();
    if lines.is_empty() {
        return String::new();
    }
    format!("Who and what the brief names (from the project's cards; describe them in the prompt exactly so, in the words the model reads best, and add nothing to how they look):\n{}\n", lines.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(title: &str, category: &str, body: &str) -> Block {
        Block { id: "b1".to_string(), title: title.to_string(), category: category.to_string(), status: "draft".to_string(), body_md: body.to_string(), version: 1 }
    }

    #[test]
    fn a_block_of_a_card_category_is_a_card_with_aliases_text_and_pictures() {
        let body = "Aliases: Рассел, Russ; the keeper\n\n## Appearance\nA tall man of sixty, grey beard\nand tired eyes.\n\n## Outfit\n\n## Palette\n- rust, navy\n";
        let files = [PathBuf::from("art/russell.png"), PathBuf::from("notes/russell.md"), PathBuf::from("art/a.jpg"), PathBuf::from("art/b.webp"), PathBuf::from("art/c.png")];
        let card = Card::from_block(&block("Russell", "character", body), &files).unwrap();
        assert_eq!(card.aliases, ["Рассел", "Russ", "the keeper"]);
        assert_eq!(card.text, "Appearance: A tall man of sixty, grey beard and tired eyes. Palette: rust, navy.");
        assert_eq!(card.refs, [PathBuf::from("art/russell.png"), PathBuf::from("art/a.jpg"), PathBuf::from("art/b.webp")]);
        assert_eq!(card.line(), format!("Russell: {}", card.text));
        assert!(Card::from_block(&block("Controls", "Systems", body), &files).is_none());
        assert!(Card::from_block(&block("Characters", "Characters", body), &files).is_none());
    }

    #[test]
    fn a_card_is_found_by_its_name_or_alias_as_a_word_with_a_short_ending() {
        let card = Card::from_block(&block("Russell", "Character", "Aliases: Рассел, the keeper, Rus\n\nOld."), &[]).unwrap();
        for text in ["draw Russell at the gate", "RUSSELL's lamp", "нарисуй Расселла на пляже", "Рассел у ворот", "the  keeper sleeps", "Rus waits"] {
            assert!(card.named_in(text), "{text}");
        }
        for text in ["a rustle in the leaves", "Russia", "the gatekeeper", "keeper of the lamp", "rusty lamp", "Russellville", ""] {
            assert!(!card.named_in(text), "{text}");
        }
        let cards = [card.clone(), Card { id: "b2".into(), name: "Relay tower".into(), aliases: vec![], text: String::new(), refs: vec![] }];
        assert_eq!(named(&cards, "Russell by the relay towers").len(), 2);
        assert!(writer_lines(&named(&cards, "the relay tower")).is_empty(), "a card with no text adds no line");
        assert!(writer_lines(&named(&cards, "Russell")).contains("- Russell: Old."));
    }
}
