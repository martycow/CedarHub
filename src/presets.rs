//! Block presets: sets of prepared, empty design blocks for the parts of a game.
//!
//! The built-in ones are per genre. A preset the user saves is a small text file in the
//! CedarHub config folder (`presets/<name>.txt`), so it serves every project.

use std::fs;
use std::path::{Path, PathBuf};

/// One block of a preset: a title, a category and a body that is only headings to fill in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetBlock {
    pub title: String,
    pub category: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    pub name: String,
    pub about: String,
    pub blocks: Vec<PresetBlock>,
    /// Saved by the user (a file), not built in.
    pub user: bool,
}

/// The folder inside the config folder that holds the user's presets.
pub const DIR: &str = "presets";
/// A preset name: a file name without its extension.
pub const MAX_NAME_CHARS: usize = 48;
pub const MAX_BLOCKS: usize = 200;
const MAX_FILE_BYTES: u64 = 256 * 1024;

/// (category, title, the headings of the empty body)
type Built = (&'static str, &'static str, &'static [&'static str]);

const CORE: &[Built] = &[
    ("Vision", "Pitch", &["One sentence", "Why it is worth making", "Who it is for"]),
    ("Vision", "Design pillars", &["Pillar 1", "Pillar 2", "Pillar 3", "What the game is not"]),
    ("Vision", "References", &["Games", "Films, books, art", "What to take from each"]),
    ("Gameplay", "Core loop", &["Moment to moment", "Session", "Long term"]),
    ("Gameplay", "Controls", &["Inputs", "Camera", "Accessibility"]),
    ("Gameplay", "Progression", &["What the player gains", "Pacing", "Gates"]),
    ("Gameplay", "Difficulty and failure", &["What failing costs", "How the game teaches", "Options"]),
    ("World", "Setting", &["Place", "Time", "Tone"]),
    ("World", "Story", &["Premise", "Beginning, middle, end", "How it is told"]),
    ("World", "Characters", &["Player character", "Others", "Relations"]),
    ("Presentation", "Art direction", &["Style", "Palette", "Shapes and silhouettes"]),
    ("Presentation", "Audio direction", &["Music", "Sound effects", "Voice"]),
    ("Presentation", "UI and HUD", &["Screens", "HUD", "Feedback"]),
    ("Production", "Scope", &["Must have", "Nice to have", "Cut"]),
    ("Production", "Platforms and tech", &["Platforms", "Engine and tools", "Risks"]),
];

const PLATFORMER: &[Built] = &[
    ("Gameplay", "Movement", &["Run and jump", "Air control", "Advanced moves"]),
    ("Gameplay", "Abilities", &["List", "When each is unlocked", "How they combine"]),
    ("Levels", "Level structure", &["World map", "Level length", "Checkpoints"]),
    ("Levels", "Hazards and obstacles", &["Static", "Moving", "How each is introduced"]),
    ("Levels", "Collectibles and secrets", &["What is collected", "What it gives", "Hidden areas"]),
    ("Enemies", "Enemies", &["Types", "Behaviour", "How the player beats them"]),
    ("Enemies", "Bosses", &["Each boss", "Phases", "What it tests"]),
];

const RPG: &[Built] = &[
    ("Systems", "Character stats", &["Attributes", "Derived values", "Growth"]),
    ("Systems", "Classes and builds", &["Classes", "Skills", "Build variety"]),
    ("Systems", "Combat", &["Flow of a fight", "Actions", "Status effects"]),
    ("Systems", "Items and equipment", &["Slots", "Rarity", "Crafting and upgrades"]),
    ("Systems", "Economy", &["Currencies", "Sources and sinks", "Shops"]),
    ("World", "Quests", &["Main line", "Side quests", "Quest structure"]),
    ("World", "Factions and reputation", &["Factions", "What reputation changes"]),
    ("World", "Dialogue and choices", &["Dialogue system", "Choices", "Consequences"]),
    ("World", "Party and companions", &["Members", "Roles", "Their stories"]),
];

const ADVENTURE: &[Built] = &[
    ("Gameplay", "Exploration", &["How the player moves through the world", "What is found", "Backtracking"]),
    ("Gameplay", "Puzzles", &["Kinds", "Difficulty curve", "Hints"]),
    ("Gameplay", "Inventory and items", &["What is carried", "How items are used"]),
    ("Story", "Plot outline", &["Acts", "Key scenes", "Endings"]),
    ("Story", "Dialogue", &["Voice of each character", "Choices"]),
    ("World", "Locations", &["List", "What happens in each", "How they connect"]),
];

const SHOOTER: &[Built] = &[
    ("Gameplay", "Gunplay", &["Aiming", "Recoil and spread", "Hit feedback"]),
    ("Gameplay", "Weapons", &["List", "Role of each", "Ammo and reload"]),
    ("Gameplay", "Movement and cover", &["Speed", "Cover", "Mobility moves"]),
    ("Gameplay", "Health and damage", &["Player health", "Recovery", "Damage model"]),
    ("Enemies", "Enemy types", &["Types", "Roles in a fight"]),
    ("Enemies", "Enemy AI", &["Awareness", "Tactics", "Group behaviour"]),
    ("Levels", "Encounters and arenas", &["Layout rules", "Pacing", "Set pieces"]),
    ("Modes", "Game modes", &["Campaign", "Multiplayer", "Other"]),
];

const STRATEGY: &[Built] = &[
    ("Systems", "Resources", &["Kinds", "How they are gained", "What they are spent on"]),
    ("Systems", "Units", &["List", "Counters", "Upgrades"]),
    ("Systems", "Buildings and bases", &["Buildings", "Placement rules"]),
    ("Systems", "Tech tree", &["Branches", "Costs", "Key unlocks"]),
    ("Systems", "Combat rules", &["Damage", "Terrain", "Fog of war"]),
    ("World", "Maps", &["Sizes", "Features", "Generation or hand-made"]),
    ("World", "Factions", &["Each faction", "What makes it play differently"]),
    ("Opponents", "AI opponents", &["Behaviour", "Difficulty levels"]),
    ("Goals", "Victory conditions", &["Ways to win", "Match length"]),
];

const SURVIVAL: &[Built] = &[
    ("Systems", "Needs", &["Hunger, thirst and others", "What happens when they run out"]),
    ("Systems", "Gathering", &["Resources", "Tools", "Renewal"]),
    ("Systems", "Crafting", &["Recipes", "Stations", "Unlocking"]),
    ("Systems", "Building", &["Pieces", "Rules", "Purpose of a base"]),
    ("World", "Biomes", &["List", "Resources and dangers of each"]),
    ("World", "Day, night and weather", &["Cycle", "What changes"]),
    ("World", "Threats", &["Creatures", "Environment", "Escalation"]),
    ("Goals", "Long-term goals", &["What keeps the player going", "End state"]),
];

const HORROR: &[Built] = &[
    ("Feel", "Fear and tension", &["What the player should fear", "Build-up and release", "What is never shown"]),
    ("Feel", "Atmosphere", &["Light and dark", "Sound", "Silence"]),
    ("Gameplay", "Threats", &["The threat", "Its rules", "How the player learns them"]),
    ("Gameplay", "Hiding and escape", &["Stealth", "Chases", "Safe places"]),
    ("Gameplay", "Scarce resources", &["What is scarce", "Save system"]),
    ("Story", "Mystery", &["What happened here", "Clues", "The reveal"]),
];

const PUZZLE: &[Built] = &[
    ("Gameplay", "Core mechanic", &["The rule", "What the player does", "Why it stays interesting"]),
    ("Gameplay", "Elements", &["Pieces and tiles", "How they interact"]),
    ("Levels", "Level progression", &["Order of ideas", "Difficulty curve", "Optional levels"]),
    ("Levels", "Teaching without words", &["First levels", "How each element is introduced"]),
    ("Systems", "Hints and undo", &["Undo and reset", "Hints", "Skipping"]),
    ("Systems", "Scoring", &["Stars, moves or time", "What it unlocks"]),
];

const BUILT_IN: &[(&str, &str, &[Built])] = &[
    ("Core (any game)", "The parts every game design needs: vision, loop, world, presentation, scope.", CORE),
    ("Platformer", "Movement, abilities, levels, enemies and bosses.", PLATFORMER),
    ("RPG", "Stats, classes, combat, items, quests and choices.", RPG),
    ("Adventure", "Exploration, puzzles, plot and locations.", ADVENTURE),
    ("Shooter", "Gunplay, weapons, enemies, encounters and modes.", SHOOTER),
    ("Strategy", "Resources, units, tech, maps, factions and victory.", STRATEGY),
    ("Survival", "Needs, gathering, crafting, building and threats.", SURVIVAL),
    ("Horror", "Fear, atmosphere, threats, scarcity and mystery.", HORROR),
    ("Puzzle", "The core rule, elements, progression and hints.", PUZZLE),
];

/// The body of a prepared block: its headings with nothing under them.
pub fn skeleton<S: AsRef<str>>(headings: &[S]) -> String {
    headings.iter().map(|h| format!("## {}\n\n", h.as_ref().trim())).collect()
}

/// The headings of `body`, as an empty body to start from again. Fenced code is passed over.
pub fn headings_of(body: &str) -> String {
    let mut fenced = false;
    let mut out = String::new();
    for line in body.lines() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
        } else if !fenced && t.starts_with('#') && t.trim_start_matches('#').starts_with(' ') {
            out.push_str(t.trim_end());
            out.push_str("\n\n");
        }
    }
    out
}

/// The presets that come with CedarHub.
pub fn built_in() -> Vec<Preset> {
    BUILT_IN.iter().map(|(name, about, blocks)| Preset {
        name: name.to_string(),
        about: about.to_string(),
        blocks: blocks.iter().map(|(category, title, headings)| PresetBlock { title: title.to_string(), category: category.to_string(), body: skeleton(headings) }).collect(),
        user: false,
    }).collect()
}

/// A preset name the user typed, checked: it becomes a file name.
pub fn check_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the preset a name.".to_string());
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("A preset name is at most {MAX_NAME_CHARS} characters."));
    }
    if name.starts_with('.') || name.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c)) {
        return Err("A preset name cannot start with a dot or hold / \\ : * ? \" < > |.".to_string());
    }
    if BUILT_IN.iter().any(|(built, ..)| built.eq_ignore_ascii_case(name)) {
        return Err(format!("\"{name}\" is a built-in preset. Pick another name."));
    }
    Ok(name.to_string())
}

const BLOCK_MARK: &str = "=== block: ";

/// The text of a preset file.
pub fn write(preset: &Preset) -> String {
    let mut out = format!("about: {}\n", preset.about.replace('\n', " ").trim());
    for b in &preset.blocks {
        out.push_str(&format!("{BLOCK_MARK}{}\ncategory: {}\n{}", b.title.replace('\n', " ").trim(), b.category.replace('\n', " ").trim(), b.body.trim_end()));
        out.push('\n');
    }
    out
}

/// Reads a preset file's text. It is data: nothing in it is run, and a line it does not
/// understand is body text.
pub fn parse(name: &str, text: &str) -> Preset {
    let mut preset = Preset { name: name.to_string(), about: String::new(), blocks: Vec::new(), user: true };
    for line in text.lines() {
        if let Some(title) = line.strip_prefix(BLOCK_MARK) {
            if preset.blocks.len() == MAX_BLOCKS {
                break;
            }
            preset.blocks.push(PresetBlock { title: title.trim().to_string(), category: String::new(), body: String::new() });
        } else if let Some(block) = preset.blocks.last_mut() {
            match line.strip_prefix("category: ") {
                Some(category) if block.category.is_empty() && block.body.is_empty() => block.category = category.trim().to_string(),
                _ => {
                    block.body.push_str(line);
                    block.body.push('\n');
                }
            }
        } else if let Some(about) = line.strip_prefix("about: ") {
            preset.about = about.trim().to_string();
        }
    }
    preset.blocks.retain(|b| !b.title.is_empty());
    for b in &mut preset.blocks {
        b.body = match b.body.trim() {
            "" => String::new(),
            body => format!("{body}\n"),
        };
    }
    preset
}

fn file(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.txt"))
}

/// The user's presets in `dir`, by name. A folder that is missing gives none; a file that
/// cannot be read is passed over.
pub fn load_user(dir: &Path) -> Vec<Preset> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<Preset> = entries.flatten()
        .filter_map(|e| {
            let path = e.path();
            let meta = fs::symlink_metadata(&path).ok()?;
            if !meta.is_file() || meta.len() > MAX_FILE_BYTES || path.extension().is_none_or(|x| x != "txt") {
                return None;
            }
            let name = path.file_stem()?.to_str()?.to_string();
            Some(parse(&name, &fs::read_to_string(&path).ok()?))
        })
        .filter(|p| !p.blocks.is_empty())
        .collect();
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

/// Saves a user preset as a new file in `dir`. An existing preset of that name is not replaced.
pub fn save_user(dir: &Path, preset: &Preset) -> Result<(), String> {
    let name = check_name(&preset.name)?;
    if preset.blocks.is_empty() {
        return Err("There are no blocks to save as a preset.".to_string());
    }
    fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    let path = file(dir, &name);
    let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => format!("A preset named \"{name}\" exists already."),
        _ => format!("Cannot write {}: {e}", path.display()),
    })?;
    std::io::Write::write_all(&mut f, write(preset).as_bytes()).map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

/// Deletes the user preset `name` from `dir`.
pub fn delete_user(dir: &Path, name: &str) -> Result<(), String> {
    let name = check_name(name)?;
    fs::remove_file(file(dir, &name)).map_err(|e| format!("Cannot delete the preset \"{name}\": {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_presets_have_unique_titles_and_empty_prepared_bodies() {
        let all = built_in();
        assert!(all.len() >= 8 && all.iter().any(|p| p.name == "RPG"));
        for p in &all {
            assert!(!p.user && !p.about.is_empty() && p.blocks.len() >= 5, "{}", p.name);
            let mut titles: Vec<_> = p.blocks.iter().map(|b| b.title.to_lowercase()).collect();
            titles.sort();
            titles.dedup();
            assert_eq!(titles.len(), p.blocks.len(), "{} repeats a title", p.name);
            for b in &p.blocks {
                assert!(!b.category.is_empty() && b.body.starts_with("## "), "{}", b.title);
                assert!(b.body.lines().all(|l| l.is_empty() || l.starts_with("## ")), "only headings: {}", b.title);
            }
        }
    }

    #[test]
    fn a_user_preset_survives_the_file_and_is_never_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("presets");
        assert!(load_user(&dir).is_empty());
        let preset = Preset {
            name: "Station sim".to_string(),
            about: "Mine".to_string(),
            blocks: vec![
                PresetBlock { title: "Docking".to_string(), category: "Systems".to_string(), body: "## Rules\n\n## Edge cases\n".to_string() },
                PresetBlock { title: "Crew".to_string(), category: String::new(), body: String::new() },
            ],
            user: true,
        };
        save_user(&dir, &preset).unwrap();
        assert_eq!(load_user(&dir), std::slice::from_ref(&preset));
        assert!(save_user(&dir, &preset).unwrap_err().contains("exists already"));
        for bad in ["", "a/b", ".hidden", "rpg"] {
            assert!(save_user(&dir, &Preset { name: bad.to_string(), ..preset.clone() }).is_err(), "{bad}");
        }
        assert!(!tmp.path().join("b.txt").exists());
        delete_user(&dir, "Station sim").unwrap();
        assert!(load_user(&dir).is_empty());
    }

    #[test]
    fn headings_are_kept_and_the_rest_is_dropped() {
        let body = "# Rules\n\nThe dock opens at night.\n\n```\n# not a heading\n```\n\n## Edge cases\n- one\n#tag\n";
        assert_eq!(headings_of(body), "# Rules\n\n## Edge cases\n\n");
        assert_eq!(headings_of("plain"), "");
    }
}
