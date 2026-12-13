//! The resources of the game: what the player finds, carries and spends. A resource is a design
//! block of the category [`CATEGORY`], so it has versions, links and a place in the GDD like any
//! other; world maps name it wherever it can be found. Here is the list of them and where each
//! is used, and the marks of a world map that name a resource or a character.

use std::path::{Path, PathBuf};

use rune::TextEdit;

use crate::app::{PictureUse, Prompt, State};
use crate::find::Ref;
use crate::store::{Block, BoardItem, Kind};

/// The category of the blocks that are resources.
pub const CATEGORY: &str = "Resource";
/// The text of a new resource.
const TEMPLATE: &str = "Type: \n\n## What it is\n\n## Where it is found\n\n## What it is for\n";

/// Where a block stands on a board: the board, its kind and name, how many times, and one of
/// the things that show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    pub block: String,
    pub board: String,
    pub kind: String,
    pub title: String,
    pub count: i64,
    pub item: i64,
}

/// What the Resources page holds.
#[derive(Default)]
pub struct Stock {
    pub name: TextEdit,
    pub query: TextEdit,
    /// The type whose resources are shown.
    pub kind: Option<String>,
    pub uses: Vec<Use>,
    /// The resource a picture is being picked for.
    pub picture: Option<String>,
}

/// What a line `Type: ...` of the text says.
pub fn type_of(body: &str) -> Option<String> {
    body.lines().take_while(|l| !l.trim_start().starts_with('#')).find_map(|l| {
        let (head, rest) = l.trim().split_once(':')?;
        (head.trim().to_lowercase() == "type" && !rest.trim().is_empty()).then(|| rest.trim().to_string())
    })
}

/// The first line of the text that says something about the thing.
pub fn about(body: &str) -> String {
    let named = |l: &str| ["aliases:", "type:"].iter().any(|head| l.to_lowercase().starts_with(head));
    body.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#') && !named(l)).unwrap_or("").to_string()
}

impl State {
    fn blocks_of(&self, category: &str) -> impl Iterator<Item = &Block> {
        self.blocks.iter().filter(move |b| b.category.trim().eq_ignore_ascii_case(category))
    }

    pub fn resources(&self) -> Vec<&Block> {
        let mut all: Vec<&Block> = self.blocks_of(CATEGORY).collect();
        all.sort_by_key(|b| b.title.to_lowercase());
        all
    }

    /// The resources the page shows: of the picked type, with every typed word in their name or
    /// text.
    pub fn shown_resources(&self) -> Vec<&Block> {
        let words: Vec<String> = self.stock.query.text.split_whitespace().map(str::to_lowercase).collect();
        self.resources().into_iter()
            .filter(|b| self.stock.kind.as_ref().is_none_or(|k| type_of(&b.body_md).is_some_and(|t| t.to_lowercase() == k.to_lowercase())))
            .filter(|b| { let text = format!("{} {}", b.title, b.body_md).to_lowercase(); words.iter().all(|w| text.contains(w.as_str())) })
            .collect()
    }

    /// The types in use, by name.
    pub fn resource_types(&self) -> Vec<String> {
        let mut types: Vec<String> = Vec::new();
        for kind in self.resources().iter().filter_map(|b| type_of(&b.body_md)) {
            if !types.iter().any(|t| t.to_lowercase() == kind.to_lowercase()) {
                types.push(kind);
            }
        }
        types.sort_by_key(|t| t.to_lowercase());
        types
    }

    /// Reads where the blocks stand on boards and maps.
    pub fn refresh_resources(&mut self) {
        self.stock.uses = self.store.as_ref().and_then(|store| store.block_uses().ok()).unwrap_or_default();
        if self.stock.kind.as_ref().is_some_and(|k| !self.resource_types().contains(k)) {
            self.stock.kind = None;
        }
    }

    /// The texts that name the resource with `[[...]]`.
    pub fn resource_named(&self, id: &str) -> Vec<Ref> {
        let own = Ref::Record(Kind::Block, id.to_string());
        self.wiki.iter().filter(|(_, to)| *to == own).map(|(from, _)| from.clone()).collect()
    }

    /// The resource of that name, made when there is none.
    fn resource_called(&mut self, name: &str) -> Option<String> {
        let known = self.resources().iter().find(|b| b.title.to_lowercase() == name.to_lowercase()).map(|b| b.id.clone());
        if known.is_some() {
            return known;
        }
        let id = self.db(|store| store.add_block_with(name, CATEGORY, TEMPLATE))?;
        self.reload_records();
        Some(id)
    }

    /// Makes a resource of the name typed on the page.
    pub fn add_resource(&mut self) {
        let name = self.stock.name.text.trim().to_string();
        if name.is_empty() {
            return;
        }
        if self.resources().iter().any(|b| b.title.to_lowercase() == name.to_lowercase()) {
            return self.error(format!("There is a resource {name} already."));
        }
        if self.resource_called(&name).is_some() {
            self.stock.name = TextEdit::new("");
            // The new one is in sight, whatever was looked for.
            (self.stock.query, self.stock.kind) = (TextEdit::new(""), None);
        }
    }

    /// The picture of a block: the first one attached to it.
    pub fn block_picture(&self, id: &str) -> Option<&PathBuf> {
        self.block_pictures.get(id)
    }

    /// Opens the picture picker for a resource.
    pub fn ask_resource_picture(&mut self, id: &str) {
        if self.prompt.is_some() {
            return;
        }
        self.stock.picture = Some(id.to_string());
        self.ask_picture_for(PictureUse::Resource);
        if self.prompt != Some(Prompt::Picture) {
            self.stock.picture = None;
        }
    }

    /// Gives the resource the picked picture in place of the one it shows. The file itself
    /// stays.
    pub(crate) fn resource_set_picture(&mut self, rel: &Path) {
        let Some(id) = self.stock.picture.take() else { return };
        let old = self.block_picture(&id).cloned();
        self.db(|store| {
            if let Some(old) = &old {
                store.unlink(&id, &store.file_ref(old)?)?;
            }
            store.link(&id, &store.file_ref(rel)?)
        });
        self.reload_records();
    }

    /// Puts a resource on the world map opened last, and shows it there.
    pub fn resource_to_map(&mut self, id: &str) {
        self.set_tab(crate::app::Tab::Maps);
        if self.board.is_none() {
            return self.error("There is no world map yet. Make one here first.");
        }
        self.board_add_mark("resource");
        self.board_stand_for(id);
    }

    /// Opens the board or map a block stands on, with that thing picked.
    pub fn open_use(&mut self, at: &Use) {
        self.set_tab(if at.kind == "map" { crate::app::Tab::Maps } else { crate::app::Tab::Boards });
        self.open_board(&at.board);
        self.board_pick_only(Some(at.item));
    }

    // ── Marks of a world map ────────────────────────────────────────────────────────────────

    /// Puts a mark (`save`, `resource`, `npc`) on the open map and opens its name for typing.
    pub fn board_add_mark(&mut self, kind: &str) {
        if self.board.is_none() {
            return;
        }
        self.set_board_tool(crate::board::Tool::Move);
        let (x, y) = self.board_free_place();
        self.board_put(kind, "", [x as f32, y as f32, crate::board::MARK_WIDTH, 0.0], 0, 1);
    }

    /// What a thing of a board is called, when it has a name.
    pub fn board_name(&self, item: &BoardItem) -> String {
        let block = || self.blocks.iter().find(|b| b.id == item.target).map(|b| b.title.clone());
        match item.kind.as_str() {
            "block" => block().unwrap_or_default(),
            "resource" | "npc" if !item.target.is_empty() => block().unwrap_or_else(|| item.body.clone()),
            "image" => item.target.rsplit('/').next().unwrap_or_default().to_string(),
            _ => item.body.clone(),
        }
    }

    /// The resources, or the characters, the one picked mark can stand for: those whose name
    /// holds what is typed.
    pub fn board_offers(&self) -> Vec<(String, String)> {
        let [id] = self.board_picks()[..] else { return Vec::new() };
        let Some(item) = self.board_item(id).filter(|i| !i.locked) else { return Vec::new() };
        let category = match item.kind.as_str() {
            "resource" => CATEGORY,
            "npc" => "Character",
            _ => return Vec::new(),
        };
        let typed = self.desk.text.as_ref().filter(|(open, _)| *open == id).map(|(_, e)| e.text.trim().to_lowercase()).unwrap_or_default();
        let mut found: Vec<(String, String)> = self.blocks_of(category).filter(|b| b.id != item.target && b.title.to_lowercase().contains(&typed)).map(|b| (b.id.clone(), b.title.clone())).collect();
        found.sort_by_key(|f| f.1.to_lowercase());
        found
    }

    /// Lets the picked mark stand for the block `target`.
    pub fn board_stand_for(&mut self, target: &str) {
        let [id] = self.board_picks()[..] else { return };
        self.desk.text = None;
        let title = self.blocks.iter().find(|b| b.id == target).map(|b| b.title.clone()).unwrap_or_default();
        self.db(|store| store.set_board_target(id, target, &title));
        self.refresh_boards();
    }

    /// The name of a mark was typed: a resource is found by it or made, an NPC is joined to the
    /// character of that name when there is one. A resource without a name is taken off.
    pub(crate) fn board_mark_named(&mut self, id: i64, name: &str) {
        let Some(item) = self.board_item(id).cloned() else { return };
        let name = name.trim();
        let same = !item.target.is_empty() && name.to_lowercase() == self.board_name(&BoardItem { body: String::new(), ..item.clone() }).to_lowercase();
        if same {
            return;
        }
        let target = match item.kind.as_str() {
            "resource" if name.is_empty() => {
                if item.target.is_empty() {
                    self.db(|store| store.delete_board_item(id));
                }
                return;
            }
            "resource" => match self.resource_called(name) {
                Some(target) => target,
                None => return,
            },
            "npc" => self.blocks_of("Character").find(|b| b.title.to_lowercase() == name.to_lowercase()).map(|b| b.id.clone()).unwrap_or_default(),
            _ => String::new(),
        };
        self.db(|store| store.set_board_target(id, &target, name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_type_and_the_first_words_are_read_from_the_text() {
        assert_eq!(type_of("Type: Ore\n\n## What it is\nGrey stone"), Some("Ore".to_string()));
        assert_eq!(type_of(TEMPLATE), None);
        assert_eq!(type_of("## A\nType: no"), None, "only over the first heading");
        assert_eq!(about("Type: Ore\n\n## What it is\n\nGrey stone\n"), "Grey stone");
        assert_eq!(about(TEMPLATE), "");
    }
}
