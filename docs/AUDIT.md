# Audit and feature inventory

Made 2026-12-13 on version 0.26.0 (`2aed776`), for the product-evolution brief of the same day. How each part behaves is in [REFERENCE.md](REFERENCE.md); this file says how good it is. Statuses: Implemented, Partial, Needs improvement, Missing, Redundant, Not recommended, Deferred.

**How it was checked:** the code was read; the 348 tests, clippy and the release build were run; the app (headless) and the MCP server were run on a clone of a real Unity project with about 3,600 files and a database in daily use. The real project was only read. **Not checked:** a real window, paid providers, a hardware synth, Windows.

## Shape of the code

- 57,000 lines of Rust in one crate: core modules without UI (`src/*.rs`), state and actions (`src/app.rs`), views (`src/ui/`), 143 acceptance tests through a headless runtime.
- Rune is the UI framework (Rust, pinned to one revision) and, through `rune-psychoscript`, the sandbox of user scripts. It is not a scripting language beside Rust.
- Storage: SQLite in `<project>/.cedarhub/cedarhub.db`, schema version 18, migrations in one transaction. `entity` gives tasks, blocks, documents and files stable ids; `link` joins any two of them.
- No TODO, FIXME, stub or mock data in production code. Sample data exists only in the debug scenes.

## Strong

- Every write stays in the project root; nothing is replaced silently; AI and MCP change nothing without a review.
- The core is separate from the views, so MCP, AI and the UI share one implementation.
- The exports (Unity, FMOD) were tried in the real tools.

## Weak, by weight

1. **The database is a single copy.** It is git-ignored in the real project, a migration rewrites it in place, and nothing backs it up. One bad disk block, one wrong delete or one faulty migration loses every design block, task, board and dialogue.
2. **Unsaved text dies with a crash.** Only a normal close asks.
3. **Relations exist but are not used.** The real project has 36 blocks and 28 tasks and not one link, made by `[[ ]]` or by hand. Linking by hand costs more than it gives at that size, so CedarHub has to find relations itself.
4. **The same fact lives in several places and drifts.** A character is described in a block and in a Markdown file that differ; the pitch is in the overview, a block, the README and the agents' file. Nothing notices.
5. **Templates read as content.** About half of the real blocks hold only the headings of their preset, and count as Draft everywhere.
6. **Capture is slow.** A thought needs a section, a kind and a title first. The real project has a "brainstorm" file and an "unsorted" category instead.
7. **Newer sections are not used yet** (Dialogues, Data Tables, Localization, Music, Focus, Resources: no rows). The game is before its first playable level. More sections now would make this worse.
8. `src/app.rs` is 8,100 lines. It works and is tested; new features should come as modules of their own (as `studio.rs`, `craft.rs`, `workshop.rs` do), not as more of it.
9. The file tree draws every open row. With every folder of the real project open the first frame takes seconds in a debug build.
10. MCP: no tool shows backlinks or problems of the project; lists are not paged.

## Inventory

| Area | Status | Notes |
|---|---|---|
| Files, editor, live preview, pasted pictures | Implemented | end to end |
| Palette, search of the whole project | Implemented | by words; no search by meaning |
| Links, backlinks, graph | Partial | only made by hand; links have no type |
| Data safety: versions of blocks, Trash, undo | Partial | no backup, no crash recovery: P0 |
| Tasks: board, list, timeline, subtasks, milestones, blocked by | Implemented | no bugs as such, no recurring tasks |
| Focus, dev log, commits, AI dev log | Implemented | |
| Design blocks, categories, presets, GDD from blocks | Implemented | unfilled templates are not told apart |
| Game brief, Overview | Implemented | |
| Boards, World maps, Resources | Implemented | not tried in a real window |
| Dialogues, Data tables, Localization | Implemented | exports run in Unity; real project has none |
| Music, MIDI, FMOD export | Implemented | never with a real synth |
| Media: gallery, tags, stars, 3D, Blender previews | Implemented | no duplicates, no provenance of files not made here |
| AI Concepts (Leonardo, OpenAI, ElevenLabs, Blender MCP) | Partial | request shapes tested; not with paid keys here |
| AI text: format, revise, tasks, lore check, chat with sources | Implemented | local model tried live |
| Inbox (approval gate) | Implemented | applied and rejected proposals leave no trace |
| MCP server, 13 read and 4 propose tools | Implemented | see weak 10 |
| Unity overview, export, editor relay | Partial | nothing about references, GUIDs or unused assets |
| Tools section (26 tools) | Implemented | enough; add no more without a need |
| Ideas, decisions, bugs | Missing | only as blocks or tasks with a name |
| Playtests | Missing | no build to test yet: deferred |
| Publishing | Partial | dev log only |
| Plugins | Partial | scripts, macros, sandbox playground: enough now |
