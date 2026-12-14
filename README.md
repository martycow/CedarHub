# CedarHub

## AI Usage Disclaimer

```PlainText
CedarHub was created using Claude Code. Even though it was made by AI and 
has AI art generators, the author urges you NOT to use AI-generated art in final
version of the game. The purpose of AI art generators are only for CONCEPTING and PROTOTYPING!
```

## What it is

A desktop tool for people who make video games. It keeps the project's files, design texts, tasks and generated media in one window, drawn in the manner of a 16-bit console game.

![The overview of a project: what to do next, the brief, the progress (skin Twilight)](docs/screenshots/overview.png)

## What it does

- **Projects.** An overview of the game as the first tab, a wizard for a new empty project, and the folders every project has: Art, Docs, Game, PreProduction (Concept and References), Screenshots.
- **Files.** Browse the project folder, create, rename, move and delete files. Text is edited in place; Markdown gets a live preview (headings, tables, pictures, Mermaid diagrams) while the source stays as typed; a pasted screenshot is saved into the project and shown in the text. Nothing is written before Save.
- **Search and links.** `Cmd+K` finds any file, task, block, tag or command, and searches the texts. `[[name]]` links one text to another; each text shows what links to it, and a graph draws all links.
- **Nothing is lost.** Copies of the project's data are made by themselves and before every upgrade, and can be restored; text that was not saved when CedarHub stopped is offered again.
- **Quick note.** `Cmd+J` keeps an idea, a task, a bug or a decision from any screen.
- **Project check.** Finds loose ends by itself: broken links and pictures, overdue and forgotten tasks, copies that say different things, duplicates, lost references and unused assets of the Unity project. Names in a text that could be links are offered as links.
- **Media.** A gallery of pictures, sounds, videos and 3D models with tags, stars, descriptions and a search. 3D models are shown turning, as views that Blender renders once, and open in a viewer with their textures. The main colours of a picture can be kept as a block or made into your own skin.
- **Tasks.** A board by status with tags, priorities, due dates and subtasks, and a timeline of due dates with milestones. A commit of the game that names `#12` shows in task 12.
- **Dev log.** What happened on each day, week or month: tasks done and made, commits, generated files, and a note of your own. The commits of the project stand in a list of their own, and the ones you tick become a dev log, as a plain list or written by AI. A project without git can be made a repository.
- **Design Library and GDD.** A design block describes one part of the game and keeps every version; blocks stand in categories that fold, in an order you drag, the important ones marked, and each category has a page of its own. Blocks can be written as Markdown files into the repository, and an edit made there comes back as a proposal. A design document is an ordered list of blocks; it shows which version each section came from and marks sections that are out of date.
- **Milestones and focus.** A milestone shows what it is for, how far it has come and what is in its way. The focus screen shows one task and a timer, and the day's result goes into the dev log.
- **Dialogues.** Trees of lines and answers with conditions, drawn as a graph, played inside CedarHub and exported as JSON with a C# script that walks through them in Unity.
- **Data tables.** Items, enemies, quests and balance in typed columns, exported as ScriptableObject classes and one asset per row.
- **Localization.** Every text of the game in Russian and English: what is missing, what went out of date, marks that differ, AI translation after your review, CSV in and out.
- **Music.** A sequencer for the music of the game: parts (drums, bass, chords, lead) across the states of the game (explore, danger, combat). Ready patterns or your own notes, played by CedarHub or by your synth over MIDI and recorded back, with transitions and intensity to try, what plays where on the map, and an export that builds the event in FMOD Studio.
- **Tools.** Small tools for what otherwise takes another application: JSON, YAML, TOML and XML checked, formatted and turned into each other, two of them compared, a regex playground, Markdown and Mermaid beside their preview, git changes, Unity logs, SQLite files, C# scripts from templates, folder structures and GUIDs; colours, gradients, noise textures, atlases, sprite sheets and other sizes of pictures; units and vectors; sounds into WAV or OGG, and files renamed by a rule; a terminal, an HTTP client, a script playground, and scripts and macros of your own.
- **Boards.** A free canvas where pictures of the project, texts, notes and simple shapes are laid out by hand, resized, docked to each other, locked, grouped in containers and drawn over with a brush, lines and arrows, with undo and redo.
- **World Maps.** Places of the game (each one a design block) joined by paths on the same canvas, with roads, sidewalks, forest trails, bridges, rivers, streams and cliffs drawn by hand or from point to point, woodland, hills, mountains, lakes, waterfalls, save points, resources and NPCs: start, shop, danger and other marks, paths with names that lead one way, are locked or secret, a picture as the ground, heights shaped by a brush and shown as on a physical map (colours, contour lines, shade) or aslant in 3D, and exchanged with a Unity terrain, and a line that names the places no way leads to.
- **Resources.** What the player finds and spends, each made once and put on any map, with a list of where it is used.
- **AI Concepts.** AI pictures (OpenAI Images, Leonardo), sounds and music (ElevenLabs) and 3D models (Blender MCP), for concepts and prototypes, not for the final game. A result is shown first and becomes a file only when you save it. A picture can be made from what the project says: tick blocks, design documents or the game's description, add reference pictures, and AI writes the prompt. A saved picture can be varied ("like this one, but..."), and the variation names its source.
- **AI.** OpenAI, Claude, Claude Code or a local model that Hermes Agent runs (Qwen4 35B-A3B, for one). Every request is shown and confirmed before it is sent, and every reply is reviewed before it changes anything. The chat knows the project: it is told what the texts say about the things a message names or asks about, and shows those sources. AI can check a design document for contradictions, and turn an idea you dictate or type into task proposals.
- **MCP server.** An AI client can read the project and, when you allow it, leave proposals that wait in the Inbox for Apply or Reject.
- **Unity and Blender.** A read-only overview of the Unity project, export of files, tables, texts and dialogues into it, import of a model into the running Blender, each on a confirmed press.

## Screenshots

Drag the right edge of the sidebar to adjust its width or reduce it to icons. Cedar Pixel is the default menu typeface. Choose Cedar Pixel, Inter, Departure Mono, Verdana or Georgia independently for the window and documents. The [icon and type specimen](docs/ui-redesign/cedar-pixel.png) shows the current art. The full-window captures below predate this update.

CedarHub has seven skins; these show the default, Twilight, and five others. The project and its pixel art are a demo made by a script. Every screen: [docs/ui-redesign](docs/ui-redesign).

| | |
|---|---|
| ![The task board with tags and priorities (skin Cedar)](docs/screenshots/tasks.png) | ![A design document assembled from blocks (skin Sunset)](docs/screenshots/gdd.png) |
| ![A saved concept picture with stars, tags and comments (skin Reef)](docs/screenshots/generate.png) | ![A world map: places joined by paths (skin Lava)](docs/screenshots/map.png) |
| ![A moodboard of pictures and notes (skin Candy)](docs/screenshots/moodboard.png) | ![A Markdown file with its picture and diagram drawn live (skin Twilight)](docs/screenshots/editor.png) |
| ![A dialogue as a tree of lines and answers with conditions (skin Twilight)](docs/screenshots/dialogue.png) | ![A milestone with its progress and what is in its way (skin Twilight)](docs/screenshots/milestones.png) |
| ![A piece of music: parts across the states of the game and its notes (skin Twilight)](docs/screenshots/music.png) | |

## Safety rules it keeps

- Every read and write stays inside the chosen project folder.
- Nothing is replaced silently, and Delete moves to the Trash after a question.
- API keys live only in the system's credential store.
- Nothing is sent to an AI or generation provider without a confirmation that shows what goes and where.
- The game's Unity folder is read-only inside CedarHub, except `Assets/CedarHub`, where a confirmed export writes.

## Build and run

Needs Rust through rustup; `rust-toolchain.toml` pins the version. Developed on macOS (Apple silicon); a Windows build is made by a GitHub workflow and is not yet tried on a real machine.

| Command | What it does |
|---|---|
| `cargo run` | Opens CedarHub with the last project folder |
| `cargo run -- <folder>` | Opens `<folder>` as the project |
| `cargo test` | Unit and acceptance tests (379 pass, 9 need real tools and are skipped) |
| `cargo clippy --all-targets` | Lints (no warnings) |
| `scripts/install-app.sh` | Builds `CedarHub.app` and installs it into `/Applications` |
| `scripts/install-app.sh --pull` | Takes the newest commits first, then the same |
| `cargo run -- --mcp <folder>` | Runs the MCP server for `<folder>` on stdin / stdout |

The installed app can also check for new commits and update itself from Settings. The version in Settings goes up with every commit.

## Main keys

`Cmd+K` search and commands, `Cmd+J` quick note, `Cmd+O` choose folder, `Cmd+S` save, `Cmd+N` new file, `Cmd+Z` / `Cmd+Shift+Z` undo and redo, `Cmd+B` / `Cmd+I` bold and italic, `Cmd+Shift+F` tidy the Markdown. On Windows, Ctrl stands in for Cmd.

## Not done yet

- A draw.io-style canvas for diagrams drawn by hand.
- Textures, level maps.
- Work by two people on one project at the same time.

## More

- [docs/REFERENCE.md](docs/REFERENCE.md): how each part behaves in detail, every command, and what has been verified.
- [docs/PLAN.md](docs/PLAN.md): the plan by stages and the open questions.
- [AGENTS.md](AGENTS.md): rules for AI agents that work on this repository.

Built with Rust and [Rune](https://github.com/anomalyco/rune); the fonts are Departure Mono, its Cedar Display and Cedar Pixel derivatives (MIT), and Inter (SIL OFL).
