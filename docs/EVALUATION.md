# Product direction and feature evaluation

Made 2026-12-13 from the [audit](AUDIT.md) and the user's brief. The brief is a catalogue, not a list of orders. Current state of the work: [STATUS.md](STATUS.md).

## Direction

Unity knows how the game works, Blender how it looks, Git what changed. CedarHub knows **why a thing exists, what it belongs to and what to do next**, for one or two people. It already has enough places to put things. What it lacks is trust (nothing may be lost) and attention (it should notice what a person forgets). So:

1. Never lose anything.
2. Notice by itself: loose ends, copies that drift, names that could be links, broken references.
3. Make putting a thought in as cheap as a sticky note.
4. No new section while an existing one can hold the feature.

## How things were rated

Value: how much time or loss it saves on the real project now. Cost: S under a day's slice, M one slice, L several. P0 first, P3 experiments. "State" is before this program.

| Feature | State | Decision | Why | Priority | Needs | Cost | How |
|---|---|---|---|---|---|---|---|
| Backups, restore, integrity check | Missing | Build | the database is one git-ignored file | P0 | - | M | copies by SQLite itself, outside the project folder, before every migration and daily |
| Recovery of unsaved text | Missing | Build | a crash loses typed text | P0 | - | M | drafts beside the settings, offered at the next opening |
| Project check (Project Detective, Forgotten Corners, Knowledge Gaps, Context Health, Project Health) | Missing | Build, as one | five names for one list of real findings | P1 | - | M | rules without AI, a view in Stats, an MCP tool |
| Quick capture (Inspiration Inbox, Dream Journal, Someday List) | Missing | Build, as one | thoughts go to a loose file today | P1 | - | M | one dialog on one key: idea, task, bug, decision |
| Ideas, decision records (ADR, anti-features, Director's commentary) | Missing | Build as blocks | blocks have versions, links, search, MCP | P1 | capture | S | categories with a short form |
| Bug tracker | Missing | Build as tasks | a bug is a task with a tag | P1 | capture | S | tag `bug`, steps in the notes |
| Unlinked mentions, related content, backlinks in MCP | Partial | Build | nobody links by hand | P1 | - | M | names found by `context.rs`, a press makes the link |
| Unity references: GUIDs, missing, unused, who uses what (Asset Dependency Graph, Scene Dependencies) | Missing | Build, read only | Unity does not answer it without a search package | P1 | - | L | `.meta` and YAML read from disk, cached |
| TODO scanner of the game's code | Missing | Later, into the check | IDEs list them already | P2 | Unity references | S | a rule of the project check |
| Duplicate files | Missing | Build into the check | several source versions pile up | P2 | check | S | size, then content |
| Blocks kept as Markdown in the repository | Done in 0.28.0 | Build | cloud agents and git do not see the database | P2 | check | M | one-way export of chosen blocks, marked as made from CedarHub |
| Time Machine, Change history | Partial | Later | versions of blocks and backups cover most | P2 | backups | M | compare with a backup |
| Semantic search | Missing | Later | waits for a local embedding model; words work at this size | P2 | Hermes | M | local only |
| Playtest sessions, feedback, heatmaps, build comparison | Missing | Defer | there is no build to play | P2 | a playable level | L | a session as a block with tasks from it |
| Unity companion package | Missing | Defer | reading files covers the need; a package changes the user's project | P2 | approval | L | only with the user's yes |
| drawio diagrams | Missing | Later | the real project keeps one | P2 | - | L | a reader first |
| Inbox history, AI operation history | Partial | Later | useful with more agents | P2 | - | S | keep decided proposals |
| Story graph, clue tracker, player knowledge | Partial | Later | Dialogues, boards and maps hold it; needs a written story | P2 | content | M | clue as a block on a board |
| Press kit, Steam page, content calendar | Missing | Defer | no public page yet | P3 | content | M | documents from blocks |
| Recurring tasks, forecasting, critical path | Missing | Defer | 28 tasks, one person | P3 | - | M | - |
| Agent roles, multi-agent workflows, model router | Missing | Defer | the prompts exist as buttons; Claude Code already runs agents and reaches CedarHub by MCP | P3 | - | L | - |
| Museum, Campfire, Weather, Replay, Radio, skill tree, achievements | Partial | Not now | "Finish the day" and the dev log are the useful core | P3 | - | M | - |
| Universal entity system, custom types and fields, event bus | Partial | Reject for now | `entity` and `link` give ids and relations; Data Tables give typed fields; nothing asks for more | Rejected | - | L | - |
| Typed links | Missing | Reject for now | no link exists yet; a type is one more question per link | Rejected | used links | M | - |
| Plugin platform, workflow builder, scheduled jobs | Partial | Reject for now | scripts, macros and MCP do it | Rejected | - | L | - |
| Task types like Jira, budget, outsourcing, subscriptions, OBS | Missing | Reject | not the job of this tool | Rejected | - | - | - |
| Economy simulator, level blueprint, DAW features, scene editing | Missing | Reject | Unity, Blender, FMOD and Data Tables do it better | Rejected | - | - | - |
| More utilities in Tools | Implemented | Reject | all 26 of the brief exist | Rejected | - | - | - |
| Fifteen workspaces in the navigation | - | Reject | three groups with 18 sections are at the limit; new things go into existing ones | Rejected | - | - | - |

## Order

1. Done in 0.27.0: data safety, project check, quick capture, mentions and backlinks, Unity references.
2. Done in 0.28.0: blocks kept as Markdown in the repository.
3. Comparing the project with a copy (Time Machine).
4. Then look again at what the real project uses.
