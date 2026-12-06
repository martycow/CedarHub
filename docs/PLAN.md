# Implementation plan (proposal)

> This is a **proposal**, not a user-approved final scope. Technologies mentioned as options are not requirements.

## Stage 0 — decisions before code (done)

1. Rune's role: it is the Rust UI framework (https://github.com/anomalyco/rune), used directly from Rust. Validated by a spike.
2. 16-bit style is feasible in Rune with Departure Mono, given two rules: font sizes on the 11 px grid and an integer window scale.
3. Target platform: macOS (arm64). The Cedar Station root is chosen by the user at run time, never hardcoded.

## Stage 1 — first local vertical slice (implemented)

Launch the app, choose a project root, browse files, open and edit a text document with explicit saving.

Acceptance criteria (each covered by `tests/acceptance.rs` or `src/workspace.rs` tests against a temporary fixture directory):

- The app launches and lets the user choose a root folder.
- The file tree shows the contents of the chosen root.
- A text file opens, can be edited, and is saved only on an explicit Save action.
- No writes outside the chosen root, including escapes via symlinks and `..`.
- Unsaved changes are never lost silently: there is a warning on close/switch.
- Read/write errors are visible to the user.

Not verified by tests: the native folder dialog and the look of each font smoothing mode in a real window (check by hand).

Also implemented: Bear-like live preview for Markdown files (source stays raw; decorations only). Settings dialog (font smoothing, H1/H2 sizes), resizable project tree, floating Markdown formatting toolbar.

Left for later: Markdown markers in a left gutter, custom title bar, the pixel-art header image.

## Later stages

- **Stage 2 (mostly implemented):** creating/renaming/deleting files and folders; image viewing and inline images in Markdown; tasks and design blocks (manual create/edit, stable ids) in SQLite with links between tasks, blocks and files. Remaining: other asset kinds (audio, models), finding files moved outside CedarHub.
- **Stage 3 (implemented):** done: design-document builder with source-only assembly, block version traces, stale marks and Markdown export; AI providers (OpenAI API, Claude API, Claude Code CLI, LM Studio; user decision 2026-12-03) with keys in the Keychain, a confirmation before every request and a review of every reply; AI formatting of documents (source-only), labelled AI suggestions. Also done: an MCP server on stdio (`cedarhub --mcp <folder>`), read-only by default. AI revision proposals for a block go through the editor and Save. MCP writes exist only as proposals (`--allow-proposals`) that the user applies or rejects in the Inbox tab.
- **Stage 4 (implemented; scope from the user, 2026-12-03):** lenses and lens reviews removed; a larger first window (1440x900); Tasks as a tracker (board by status, coloured tags); a Statistics screen (tracker, design texts, files and assets); Settings with context file management (removed again in the feedback round); AI task suggestions that wait in the Inbox; an AI chat panel that can be hidden; out-of-date detection for exported documents. Not done: chat history kept between runs, replies shown as formatted Markdown, statistics over time (only the current numbers and the 7 / 30 day counts).
- **Feedback round (implemented; user, 2026-12-03):** media opens inside the Media tab with Back, and the viewer in Files has Close; gallery folders fold; gallery files are renamed, renamed by rule, deleted and moved several at a time; the Unity project folder is marked and read-only; an open task has Back at the left; block presets per genre plus presets the user saves; the provider's model list in Settings; Settings as four section cards in a larger dialog; the context files setting removed (with sending context files along AI requests).
- **Stage 5 (partly implemented; scope from the user, 2026-12-03):** done: drag and drop on the task board; a player for sounds and videos; a 3D model viewer (OBJ, STL, glTF, GLB); the Media gallery (thumbnails, order, filter, moving files into folders); Mermaid diagrams drawn beside their text; a read-only Unity project overview (Statistics and MCP); previews of `.blend`, `.fbx` and USD through a headless Blender, on an explicit press; AI text generation (ideas, hypotheses, names, gameplay) as block proposals in the Inbox. Also done (user decision 2026-12-03): pictures through the OpenAI Images API, sounds through ElevenLabs, 3D models through the Blender MCP server (CedarHub as an MCP client), and confirmed writes: copying a file into `Assets/CedarHub` of the Unity project and importing a model into the running Blender. Also done: running the Unity editor's own tools through its MCP relay, each run confirmed (not yet tried against a running editor). Also done (user request 2026-12-04): concept art through the Leonardo API (17 models with their settings, several pictures per request) Figma was added and removed again the same day (Figma has no public API that generates a picture). Also done (user batch 2026-12-04): a Generate tab that holds all media generation, with AI-marked launchers; a prompt writer (brief, reference pictures, target model; the AI provider writes the prompt, the user reviews it); a context menu and moving files in the project tree; Claude Code model names in Settings; the window opens maximized; dialogs stay inside the window; Blender previews export only visible objects. Also done (user request 2026-12-04): a macOS app bundle installed and updated by a script; the window opens on the left half of the screen; a Telegram bot inside CedarHub (long polling, one tied chat, messages become Inbox proposals, notices about generations and new proposals). Also done: nine more MCP tools (`whats_next`, `daily_summary`, `search_project`, `unity_status` read; `add_note` proposes; `move_task`, `export_to_unity`, `generate_concept`, `generate_sound`, `generate_variations` store a request the running app asks about in Telegram and does only after "Do it"), results in Telegram with Save / Retry / Discard, an optional evening summary. Also done (user requests 2026-12-04): a busy indicator with the time passed and the provider's real steps for every piece of background work; generation errors carry the provider's own words; Leonardo references by kind, seed, tiling, transparency, a size of one's own and up to 8 pictures, each only where the model takes it (Elements not done). Also done (user choice 2026-12-05): game style presets for concept art, a spending log shown in Statistics (only what providers report, no money estimates), and an update of the installed app from Settings (check for commits, confirmed install through `scripts/install-app.sh --pull`). Also done (user request 2026-12-05): the game's page on a press of the game's folder (eight description fields kept in `.cedarhub/game.json`, three screenshot panels that take turns with an animation, a dashboard). Also done (user request 2026-12-05): cards, which are design blocks of the category Character, Object, Place or Creature; a picture prompt that names one gets its description and its attached pictures as Leonardo references, in the form and through MCP. Also done (user request 2026-12-05): six skins picked in Settings (colours only; the pixel grid, font and frames stay). Also done (user request 2026-12-05): the Leonardo tables checked against the API definition again: 36 models (Nano Banana and FLUX 3 with their own size lists), and every style id a model takes (those without a published name under their id); the list of blocks ordered by category, name, status, or the time made or edited. Also done (user batch 2026-12-06): previous / next picture in the viewer; Collapse hierarchy in the project tree; a ghost that follows the pointer while a file or a card is dragged; a pick of the folder generated files are saved into; the list in Generate with thumbnails and names shown by both ends; Back from a file opened in Generate returns to Generate; tags on media files and a search by tags and words in Media; all keys in one Keychain entry and an optional local signing identity, so macOS asks for them once and not after every update; one skin of the user's own with a field per colour. Also done (user batch 2026-12-06, second): fold all folders in Media, Delete in the viewer, 0 to 3 stars with a filter, three tile sizes, a description, the creation time and comments per media file, the prompt and settings kept with a generated file; no fade-in of screens (pixel text was soft for a few frames); existing tags offered when tagging a file; an MCP server card in Settings (on / off, proposals without the flag, each tool on or off, the command for a client) and four more read-only MCP tools (`search_media`, `media_info`, `list_tags`, `list_proposals`). Not tried against the real Telegram, Leonardo or ElevenLabs. Open: a draw.io-style canvas, music generation. Two-person collaboration: postponed by the user (2026-12-03); he plans a server on a Raspberry Pi when a second person joins. Nothing built.

## Proposed design: blocks and design documents

Proposed, not implemented and not final architecture.

- **Design block:** a reusable unit describing one part of Cedar Station (control scheme, character, mechanic, etc.). Has a stable reference (survives renames), editable content, a status, and links to tasks, assets and other entities.
- **Design-document builder:** the user picks a template (optional) and an ordered selection of blocks; CedarHub assembles them into a human-readable document.
- **Two distinct AI modes:**
  - *Source-only assembly/formatting* — AI restructures and formats only what the selected blocks say; no new design content.
  - *Creative suggestions* — optional, clearly labeled; any change to source blocks is proposed and applied only after user review.
- **Traceability:** each document section records which block and block version it came from; a document is flagged stale when a source block changes.

## Open questions

- Storage: decided for tasks, blocks and links (SQLite in `.cedarhub/cedarhub.db` inside the project, Markdown text). Design documents are stored the same way and exported to `documents/` as Markdown.
- Entity IDs and reference semantics; behavior when files are moved/renamed.
- Block versioning granularity and how stale documents are surfaced/updated.
- Document templates: format and who defines them.
- Concurrency and sharing for two people.
- Adapter boundaries: decided for AI (HTTP APIs for OpenAI, Claude and LM Studio, the CLI for Claude Code; keys in the OS credential store). MCP is a stdio server over the same core, read-only except for proposals gated by the Inbox. Unity is read from its project files, and written only by copying a file into `Assets/CedarHub`; Blender is run headless as a converter and reached through its MCP server for generation and imports. The Unity editor is driven only through its own MCP relay, one confirmed tool call at a time.
- Generation providers: decided for pictures (OpenAI Images; Leonardo for concept art), sounds (ElevenLabs, picked by Claude after "any AI" from the user) and 3D (Blender MCP server). Open for music, textures and level maps.
- Metric definitions for the statistics screen: a first set is implemented (see README "Statistics"); history over time is open.
