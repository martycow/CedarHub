# Decisions

Newest first. Earlier ones are in [PLAN.md](PLAN.md) and, by feature, in [REFERENCE.md](REFERENCE.md).

| Date | Decision | Why |
|---|---|---|
| 2026-12-14 | Files of blocks go one way; an edit in the repository becomes a proposal in the Inbox | one source for each text, and the gate for changes from outside exists already |
| 2026-12-14 | What is written and left out is read from the files themselves, not from a new table | no schema change; the same answer after a clone or a branch switch |
| 2026-12-13 | The check only names problems and repairs nothing; a waved-off finding is kept by its content, so a changed one comes back | the user decides; AGENTS.md forbids silent changes |
| 2026-12-13 | Unity references come from files on disk, not from the editor | works with Unity closed, needs no package in the game |
| 2026-12-13 | A TODO scanner is left out of the check for now | IDEs list TODO comments already |
| 2026-12-13 | No new sections in the sidebar for the evolution program; features go into existing ones | 18 sections, six of them unused in the real project |
| 2026-12-13 | Ideas and decisions are blocks, bugs are tasks; no new tables | versions, links, search, chat and MCP come for free |
| 2026-12-13 | Backups are kept beside the settings, not in the project | they must outlive the project folder |
| 2026-12-13 | Links stay untyped, no universal entity system | nothing in the real project asks for it yet |
| 2026-12-13 | The audit, evaluation, status and decisions are four files; architecture, design system, integrations and tests stay in REFERENCE, the roadmap in EVALUATION | one place per fact |
