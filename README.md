---
category: product
owner: marty
created_at: 2026-12-02
last_verified: 2026-12-09
source_of_truth: what CedarHub is, what it can do today, and how to build, run and install it
guard: none
---

# CedarHub

A desktop tool for one or two people who are making the game **Cedar Station**. It keeps the project's files, design texts, tasks and generated media in one window, drawn in the manner of a 16-bit console game.

CedarHub is not the game. Cedar Station is a separate Unity project; CedarHub opens its folder and, apart from a few confirmed actions, only reads it.

![A Markdown file in the editor, with the AI buttons above the text](docs/screenshots/editor.png)

## What it does

- **Files.** Browse the project folder, create, rename, move and delete files. Text is edited in place; Markdown gets a live preview (headings, tables, pictures, Mermaid diagrams) while the source stays as typed. Nothing is written before Save.
- **Media.** A gallery of pictures, sounds, videos and 3D models with tags, stars, descriptions and a search. Models that Blender can read are previewed through Blender.
- **Tasks.** A board by status with tags, priorities, due dates and subtasks.
- **Blocks and GDD.** A design block describes one part of the game and keeps every version. A design document is an ordered list of blocks; it shows which version each section came from and marks sections that are out of date.
- **Generate.** Pictures (OpenAI Images, Leonardo), sounds (ElevenLabs) and 3D models (Blender MCP). A result is shown first and becomes a file only when you save it.
- **AI.** OpenAI, Claude, Claude Code or a local model in LM Studio. Every request is shown and confirmed before it is sent, and every reply is reviewed before it changes anything.
- **MCP server.** An AI client can read the project and, when you allow it, leave proposals that wait in the Inbox for Apply or Reject.
- **Unity and Blender.** A read-only overview of the Unity project, export of a file into it, import of a model into the running Blender, each on a confirmed press.

![The task board](docs/screenshots/tasks.png)

![A design document assembled from blocks](docs/screenshots/gdd.png)

## Safety rules it keeps

- Every read and write stays inside the chosen project folder.
- Nothing is replaced silently, and Delete moves to the Trash after a question.
- API keys live only in the system's credential store.
- Nothing is sent to an AI or generation provider without a confirmation that shows what goes and where.
- The game's Unity folder is read-only inside CedarHub.

## Build and run

Needs Rust through rustup; `rust-toolchain.toml` pins the version. Developed on macOS (Apple silicon); a Windows build is made by a GitHub workflow and is not yet tried on a real machine.

| Command | What it does |
|---|---|
| `cargo run` | Opens CedarHub with the last project folder |
| `cargo run -- <folder>` | Opens `<folder>` as the project |
| `cargo test` | Unit and acceptance tests (189 pass, 3 need real tools and are skipped) |
| `cargo clippy --all-targets` | Lints (no warnings) |
| `scripts/install-app.sh` | Builds `CedarHub.app` and installs it into `/Applications` |
| `scripts/install-app.sh --pull` | Takes the newest commits first, then the same |
| `cargo run -- --mcp <folder>` | Runs the MCP server for `<folder>` on stdin / stdout |

The installed app can also check for new commits and update itself from Settings. The version in Settings goes up with every commit.

## Main keys

`Cmd+O` choose folder, `Cmd+S` save, `Cmd+N` new file, `Cmd+Z` / `Cmd+Shift+Z` undo and redo, `Cmd+B` / `Cmd+I` bold and italic, `Cmd+Shift+F` tidy the Markdown. On Windows, Ctrl stands in for Cmd.

## Not done yet

- A draw.io-style canvas for diagrams drawn by hand.
- Music longer than a sound effect, textures, level maps.
- Work by two people on one project at the same time.

## More

- [docs/REFERENCE.md](docs/REFERENCE.md): how each part behaves in detail, every command, and what has been verified.
- [docs/PLAN.md](docs/PLAN.md): the plan by stages and the open questions.
- [AGENTS.md](AGENTS.md): rules for AI agents that work on this repository.

Built with Rust and [Rune](https://github.com/anomalyco/rune); the font is Departure Mono (MIT).
