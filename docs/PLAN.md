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
- **Stage 3 (implemented):** done: design-document builder with source-only assembly, block version traces, stale marks and Markdown export; lens reviews with user-entered lenses, links to what is reviewed and follow-up tasks; AI providers (OpenAI API, Claude API, Claude Code CLI, LM Studio; user decision 2026-12-03) with keys in the Keychain, a confirmation before every request and a review of every reply; AI formatting of documents (source-only), labelled AI suggestions, AI questions in lens reviews. Also done: an MCP server on stdio (`cedarhub --mcp <folder>`), read-only by default. AI revision proposals for a block go through the editor and Save. MCP writes exist only as proposals (`--allow-proposals`) that the user applies or rejects in the Inbox tab.
- **Stage 4:** statistics; settings and context file management; optional creative AI suggestions for documents and lens reviews (review-gated); stale-document detection.
- **Stage 5:** Unity/Blender, diagrams, multimodal generation, optional two-person collaboration — after the data and collaboration model is chosen.

## Proposed design: blocks and design documents

Proposed, not implemented and not final architecture.

- **Design block:** a reusable unit describing one part of Cedar Station (control scheme, character, mechanic, etc.). Has a stable reference (survives renames), editable content, a status, and links to tasks, assets and other entities.
- **Design-document builder:** the user picks a template (optional) and an ordered selection of blocks; CedarHub assembles them into a human-readable document.
- **Two distinct AI modes:**
  - *Source-only assembly/formatting* — AI restructures and formats only what the selected blocks say; no new design content.
  - *Creative suggestions* — optional, clearly labeled; any change to source blocks is proposed and applied only after user review.
- **Traceability:** each document section records which block and block version it came from; a document is flagged stale when a source block changes.

## Proposed design: lens reviews

Proposed, not implemented. Based on the user's own copy of *The Art of Game Design* lens cards (user-described as Tenth Anniversary Edition / 3rd edition); card counts, IDs and exact text are not assumed.

- A lens review applies one or more user-selected lenses to blocks, a mechanic, or a chosen document.
- It records: the lenses used, user answers, AI questions, findings, decisions, and optional linked follow-up tasks.
- Findings are suggestions to the designer, not objective scores or authoritative design decisions.
- First version: lens references/notes are entered by the user. No bundled deck, no silent import, no assumed integration with an official external app/API.

## Open questions

- Storage: decided for tasks, blocks and links (SQLite in `.cedarhub/cedarhub.db` inside the project, Markdown text). Design documents are stored the same way and exported to `documents/` as Markdown.
- Entity IDs and reference semantics; behavior when files are moved/renamed.
- Block versioning granularity and how stale documents are surfaced/updated.
- Document templates: format and who defines them.
- Lens metadata, import format, licensing constraints, and how much of the review can be automated.
- Concurrency and sharing for two people.
- Adapter boundaries: decided for AI (HTTP APIs for OpenAI, Claude and LM Studio, the CLI for Claude Code; keys in the OS credential store). MCP is a stdio server over the same core, read-only except for proposals gated by the Inbox. Open for Unity and Blender.
- Which generation providers to use for each content type.
- Metric definitions for the statistics screen.
