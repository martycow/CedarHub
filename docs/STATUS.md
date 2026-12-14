# Status of the evolution program

The hand-off page: read this first when you go on. Why each thing was chosen: [EVALUATION.md](EVALUATION.md); how it behaves: [REFERENCE.md](REFERENCE.md); decisions: [DECISIONS.md](DECISIONS.md).

## Done (version 0.27.0, 2026-12-13)

| Slice | Code | Tests |
|---|---|---|
| Copies of the data, restore, copy before an upgrade | `backup.rs`, `safety.rs` | 3 unit, 2 acceptance |
| Unsaved text after a crash | `drafts.rs`, `safety.rs` | 1 acceptance |
| Project check, in Stats, on the Overview and in MCP | `check.rs`, `ui/check.rs` | 2 unit, 1 MCP, 1 acceptance |
| Quick note | `capture.rs`, `ui/capture.rs` | 1 unit, 1 acceptance |
| Names offered as links, `find_links` in MCP | `mentions.rs` | 2 unit, 1 MCP, 1 acceptance |
| Unity references, `unity_references` in MCP | `refs.rs` | 2 unit, 1 MCP, 1 acceptance |

## Done (version 0.28.0, 2026-12-14)

| Slice | Code | Tests |
|---|---|---|
| Blocks as Markdown files in `Docs/Blocks`, edits there through the Inbox | `mirror.rs`, `ui/mirror.rs` | 2 unit, 1 acceptance |

## Done (version 0.29.0, 2026-12-14)

| Slice | Code | Tests |
|---|---|---|
| Heights of a map to a Unity terrain and back | `terrain.rs`, `ui/terrain.rs`, `assets/unity/CedarHubTerrainImporter.cs` | 2 unit, 1 acceptance, 1 with the real Unity |
| A world map in 3D, heights of things (schema version 20) | `tilt.rs`, `ui/tilt.rs` | 4 unit, 1 acceptance |

Fixed on the way to 0.28.0: the test of notes played on a MIDI keyboard failed now and then on a busy computer, because drawing the window counted as time.

## Not verified

- A real window: every picture looked at was headless. A real crash, a full disk, Windows.
- The new MCP tools with a real client (asked over stdio only).

## Problems and risks

- `State` is 86 KB and is moved by value; debug builds copy it on the stack. A test that holds several needs them boxed.
- `app.rs` has over 8,000 lines. New features go into modules of their own with `impl State`.
- The upgrade to schema version 20 cannot be undone in place: an older CedarHub does not open the database. The copy made before it is the way back.
- A one-word title that is a common word ("Characters") is offered as a link wherever it is written with a capital letter.

## Next

1. Compare the project with a copy.
2. Look at what the real project uses before building more.

## Needs the user

- Writing the blocks of the real project into its repository: nothing was written there. Its `AGENTS.md` should then name `Docs/Blocks`.
- The project check finds overdue tasks, unfilled blocks and lost Unity references in the real project: these are the user's to settle.
- Music with a real synth, paid generators with real keys.
