# CedarHub

CedarHub is a personal desktop project manager built exclusively for making the game **Cedar Station**. Designed for one or two people.

## Current state

- **Stage 1 (first local slice) is implemented:** choose a project folder, browse its file tree, open and edit a UTF-8 text file, save only on an explicit Save.
- **Stage 3 is implemented:** design documents are assembled from selected design blocks, with a trace to each block version and a stale mark. Four AI providers can format a document, suggest ideas and ask review questions, each request confirmed first. An MCP server lets an AI client read the project and, when allowed, leave proposals that wait in the Inbox for Apply or Reject.
- **Stage 2 is mostly implemented:** files and folders can be created, renamed and deleted from the project tree; images open in a viewer and show inside Markdown documents; tasks and design blocks live in a project database and can be linked to each other and to files.
- **Stage 4 is implemented:** Tasks is a tracker (a board by status, coloured tags); Statistics shows the tracker, the design texts and the project's files in numbers; an exported document shows when its file is out of date; AI can suggest tasks (they wait in the Inbox) and there is an AI chat panel that can be hidden.
- **Stage 5 is mostly implemented:** media viewing and sorting, Mermaid diagrams, a Unity overview, model previews through Blender, AI text generation, generation of pictures, sounds and 3D models, confirmed writes into the Unity project and the running Blender, and running the Unity editor's own tools on confirmation (see the sections below). Not done: a draw.io-style canvas, music longer than a sound effect.
- Everything else under "Desired capabilities" is still a wish, not existing behavior.
- Markdown files open in a Bear-like live preview: you edit the raw source in place, and headings (33 / 22 pt), dimmed markers, pixel bullets, emphasis, code, quotes and images are drawn over it. Other text files stay plain.

## Build, run, test

Needs Rust via rustup; `rust-toolchain.toml` pins 1.99.1. Verified on macOS arm64, 2026-12-03.

**Windows 11 (x64):** the workflow `.github/workflows/windows.yml` builds `CedarHub.exe` on a GitHub `windows-latest` runner and keeps it as the artifact `CedarHub-windows-x64`. It is started by hand (`gh workflow run windows.yml`, then `gh run download <run id> -n CedarHub-windows-x64`). The .exe is one file: the font is inside it. On Windows keys live in Credential Manager, Delete uses the Recycle Bin, the shortcuts use Ctrl where macOS uses Cmd, and settings are in `%APPDATA%\CedarHub`. Project paths are stored with `/` so a project database reads the same on both systems. Verified: the build and the tests on the runner. Not verified: the window on a real Windows machine (the pixel font needs a whole display scale, 100% or 200%; at 125% or 150% text may blur), sound and video playback there, Blender and the Unity relay there.

| Command | What it does | Last result |
|---|---|---|
| `cargo run` | Opens the window (1440x900) with the last project folder | starts, window stays up |
| `cargo run -- <folder>` | Opens `<folder>` as the project root | works |
| `cargo test` | Unit tests + headless acceptance tests on a temp fixture | 131 passed, 2 ignored |
| `cargo test real_blender_mcp -- --ignored --nocapture` | Starts the Blender MCP server and asks for the add-on status (read-only) | not run yet |
| `CEDARHUB_BLENDER_SAMPLE=<model> cargo test real_blender -- --ignored --nocapture` | Converts one `.blend` / `.fbx` with the installed Blender and reads the result | passed with Blender 5.3.0 on a `.blend` and an `.fbx` |
| `cargo clippy --all-targets` | Lints | no warnings |
| `cargo run -- --mcp <folder>` | Read-only MCP server for `<folder>` on stdin / stdout, no window | answers `initialize`, `server/discover`, `tools/list`, `tools/call` |
| `cargo run -- --mcp <folder> --allow-proposals` | The same server plus the three `propose_*` tools | a proposal from Claude Code reached the Inbox |
| `cargo run -- --snap out.png --scale 2 --scene dirty <folder>` | Headless PNG (scenes: `doc`, `dirty`, `prompt`, `settings`, `rename`, `image`, `table`; `model` opens the first 3D model of `<folder>` and `media` its gallery; `tasks`, `board`, `stats`, `chat`, `blocks`, `presets`, `history`, `document`, `ai` and `inbox` write sample records into `<folder>` when it has none) | works |

Keys: `Cmd+O` choose folder, `Cmd+S` save, `Cmd+N` new file, `Cmd+Backspace` delete the focused tree row, `Cmd+Z` / `Cmd+Shift+Z` undo / redo, `Cmd+B` / `Cmd+I` bold / italic and `Cmd+Shift+F` Beautify (Markdown), arrows / Return in the tree, Left / Right on the focused tree grip, `Tab` between controls.

## How Stage 1 behaves

- **Root boundary:** every read and write goes through `workspace::Root`, which refuses `..`, absolute paths and symlinks that resolve outside the chosen root. Save never creates files.
- **Tree commands:** New file, New folder, Rename and Delete act on the selected row (new entries go into the selected folder, or next to the selected file). Names are checked (`Root::check_name`), nothing existing is ever replaced, and a symlink is renamed or deleted itself, never its target. Delete always asks first and moves the entry to the macOS Trash (`trash` crate, `NSFileManager`); tests delete for good inside their temp folder. Renaming keeps the open document and its unsaved edits.
- **Images:** PNG, JPEG, GIF, WebP and BMP files up to 32 MB open in a viewer (fitted to the panel; pictures up to 256 px are scaled without blur). A Markdown line that is only an image shows the picture when its target is an image file inside the project root, relative to the document; web addresses are never fetched, and anything else shows the placeholder.
- **Diagrams (Stage 5):** a `.mmd` / `.mermaid` file, and every ```` ```mermaid ```` block of a Markdown file, is drawn beside the text as it is typed (`rune-mermaid`, same Rune revision: flowcharts, sequence, state, class and ER diagrams, gantt, mindmaps and more, drawn natively with the page's ink and font; no web view, nothing fetched). A block that is not a diagram shows why. The Diagram switch in the editor header hides the pane (`diagrams = "off"` in the settings). The text is never changed by drawing. A new `.mmd` file starts with a small flowchart. Not done: a draw.io-style canvas where shapes are moved by hand, and reading `.drawio` files.
- **Sounds and videos (Stage 5):** MP3, WAV, OGG, FLAC, AIFF and M4A files open in a player (Play / Pause, time, a bar to seek on, Loop); MP4, MOV and M4V show the picture above the same controls. Playback is Rune's `Player` (AVFoundation on macOS). Nothing plays before Play, and opening another file stops the clip.
- **3D models (Stage 5):** OBJ, STL, glTF and GLB files up to 128 MB and 1.5 million triangles open in a viewer (`src/model.rs`): the model is drawn in software into a 480 x 360 picture with flat shading in six bands and scaled up without blur. Drag (or the arrow keys) turns it, `-` / `+` zoom, Reset returns. glTF node transforms and material base colours are used; textures, OBJ materials and animation are not. A buffer file a glTF names is read through the root boundary; web addresses are never fetched. FBX, .blend, DAE, 3DS and USD are named but not read: "Open outside" hands the file to the application macOS has for it. A skinned glTF mesh stands in its skeleton's rest pose.
- **Preview with Blender (Stage 5):** for `.blend`, `.fbx` and USD files, when Blender is found (`CEDARHUB_BLENDER`, `/Applications/Blender.app`, or `blender` on `PATH`), the button runs it without a window (`--background --factory-startup --disable-autoexec`, `src/blender.rs`) to export a GLB, and the viewer shows that. Nothing runs before the button. The source file is only read, scripts inside a `.blend` are not run, the GLB lives in the temp folder until it is loaded, and a run over 120 seconds is stopped. Collada and 3DS are not offered (Blender 5 reads neither without an add-on).
- **Unsaved changes:** switching file, changing folder, closing or quitting with unsaved edits asks Save / Discard / Cancel.
- **External changes:** Save asks Overwrite / Reload / Cancel when the file changed on disk since it was opened.
- **Errors:** read, write and settings errors show in the status bar.
- **Live preview:** `src/markdown.rs` only reports byte ranges to style; it never rewrites the text, so Save writes exactly what was typed. Off for files over 256 KB. Differences from the design: markers are dimmed inline (not in a left gutter); with no bold face, `**strong**` is the accent colour and `*emphasis*` is underlined.
- **Formatting toolbar:** while the focus is in a Markdown text (or on the bar itself), a floating bar shows at the bottom of the editor (H1, H2, bold, italic, code, bullet, quote, link); it hides when the focus leaves the text. Each button toggles the Markdown markers around the selection or on its lines as one edit and keeps the editor focused; `markdown::format` computes the change.
- **Beautify:** the Beautify button in the editor header (`Cmd+Shift+F`) tidies the whole Markdown text as one undoable edit (`markdown::beautify`): pipe-table columns are padded to one width so the table reads well as plain text (alignment colons are kept, wide characters count as two columns, no cell is dropped), spaces at line ends go (a two-space hard break stays), runs of blank lines become one, and a heading gets one space after its `#`. Fenced code is not touched. Like typing, it writes nothing before Save. In the live preview table pipes and the delimiter row are dimmed and header cells use the accent colour.
- **Undo / Redo:** per open document, from the keyboard (with the focus anywhere in the window) or the Undo / Redo buttons in the editor header. A toolbar command is one step. The history starts empty when a file is opened or reloaded and survives Save; undoing back to the saved text makes the document clean.
- **Text wrap:** the Wrap switch in the editor header (filled when on) (also in Settings) is one setting for the file editor and the notes / body editors of records. On, long lines wrap at the editor width. Off, lines break only at newlines and the editor scrolls sideways (trackpad, Shift + wheel, and the caret stays in view); wide tables read best this way. It only changes how the text is drawn, never the text.
- **Scroll bars:** every scrolling area (editors, lists, previews, dialogs) shows a thin thumb at its edge whenever its content does not fit, and a second one along the bottom when an editor scrolls sideways. The thumb can be dragged, and a press on the track pages. They come from `rune-kit` (same Rune revision, default features off).
- **Top bar:** starts after the macOS window buttons (`cx.titlebar_inset()`) and drags the window.
- **Project tree width:** drag the grip between the tree and the editor, 220 to 560 pt.
- **Limits:** UTF-8 text up to 2 MB; dot-entries are hidden; CRLF files keep CRLF.
- **Settings:** `settings.toml` in the OS config directory (macOS: `~/Library/Application Support/CedarHub/`), holding `font_smoothing` (`off` by default, `default`, `hinted`), `h1_size` / `h2_size` (Markdown heading sizes in pt, steps of 5.5; 22 to 55 and 16.5 to 44; the `#` / `##` markers scale with them), `tree_width`, `text_wrap` (written as `off` only when wrapping is off), `diagrams`, `blender_mcp`, `unity_mcp`, `last_root` and the AI choices (`ai_provider`, `ai_model_<provider>`, `lm_studio_url`, `ai_chat`; written only when they differ from the defaults). The Settings button in the top bar opens a dialog of four sections (Appearance, Editor, AI provider, Generation). API keys are never in this file. `CEDARHUB_CONFIG_DIR` overrides the directory.
- **Context files (removed, user decision 2026-12-03):** Settings no longer lists `AGENTS.md` and the like, and no project file goes with an AI request on its own. An `ai_context` line of an older `settings.toml` is dropped on the next save.
- **Pixel text:** Departure Mono (MIT, `assets/fonts/`) at 11 / 16.5 / 22 / 33 pt. Sizes are snapped so that size x window scale is a multiple of 11 px; the window scale must be an integer (macOS: 1 or 2).

## Unity project (Stage 5)

- **Read only** (`src/unity.rs`): when the project folder, or a folder directly inside it, holds `ProjectSettings/ProjectVersion.txt`, Statistics shows the editor version, the scenes, prefabs, scripts, materials, shaders and animations in `Assets` (`.meta` files are not counted), the build scenes and the packages of `Packages/manifest.json` (built-in modules left out). The MCP `project_overview` tool gives the same as text.
- Unity's generated folders (`Library`, `Temp`, `Logs`, `obj`, `UserSettings`, `Build`) are left out of the file counts and the Media gallery.
- **Export to Unity (the only write):** the "Export to Unity" button on an open picture, sound, video or model outside `Assets` asks first, then copies the file into `Assets/CedarHub/` of the Unity project (`Root::import`: nothing is replaced, a taken name becomes `name 2.ext`, the source stays). Unity imports the copy and writes its `.meta` when its window is next active.
- **Marked and locked:** the Unity project folder carries a "GAME · READ ONLY" mark in the project tree and the Media folder list. Inside it CedarHub refuses Save, new files and folders, rename, delete and moves in or out (`State::locked`); a text file opens with "Read only" in its header, and the gallery shows its media without file commands. When the chosen project folder is the Unity project itself, `Assets`, `Packages` and `ProjectSettings` are the locked folders.
- **Unity editor (Stage 5):** with a Unity project in the folder the top bar shows "Unity". The dialog starts nothing until Connect; then CedarHub (as an MCP client) starts Unity's own relay (`~/.unity/relay/.../relay_mac_arm64 --mcp --project-path <Unity folder>`, or `unity_mcp` from the settings) and lists the tools the running editor offers. A picked tool gets its arguments as JSON (the required ones are filled in from its schema). "Run..." only shows the tool and the arguments; "Run in Unity" runs it, and the answer is shown as text. A tool the editor does not mark as read-only carries a warning: what it changes is changed by Unity, and is undone there. Unity must be open on the project with its MCP server on (the AI Assistant package) and has to approve CedarHub the first time.
- CedarHub never starts Unity, and its own code writes nothing else into the Unity project. Verified against the real Cedar Station project through the MCP overview (editor 6000.6.4f1, 6 scenes, 133 scripts).

## Media generation and Blender MCP (Stage 5)

- **User decision (2026-12-03):** pictures through the OpenAI Images API, sounds through an AI provider of CedarHub's choice (ElevenLabs sound effects was picked), 3D models through the Blender MCP server, and writes to Unity and Blender are wanted.
- **The dialog** ("AI image", "AI sound", "AI 3D" in the Media tab, `src/generate.rs`): it names the provider, the model and where the prompt goes; the user writes the prompt there, and only that text is sent, only by Send. The result is shown first (a picture is drawn; a sound or model is named with its size) and becomes a file only by "Save to project": a new file in `generated/` named from the prompt, never replacing one, opened in its viewer or player. Discard keeps nothing.
- **Pictures:** `POST https://api.openai.com/v1/images/generations` with `gpt-image-2`, sizes 1024x1024, 1536x1024 or 1024x1536, PNG; the OpenAI key of Settings.
- **Sounds:** `POST https://api.elevenlabs.io/v1/sound-generation` (`eleven_text_to_sound_v2`, MP3, length auto or 2 to 22 seconds); its own key in the Keychain (`app.cedarhub.elevenlabs.api-key`), set in Settings.
- **3D models:** CedarHub is an MCP client here (`src/mcp_client.rs`, stdio). It starts the Blender MCP server (`blender_mcp` in the settings, `uvx mcp-for-blender` by default), calls `generate_3d` with the prompt and waits for the job (up to 10 minutes), then has the running Blender export that object as GLB. The generator and its sign-in are the add-on's; a call can use one of the user's generations there. The model also stays in the open Blender scene. Blender must be open with the add-on started.
- **To Blender:** the "To Blender" button on an open GLB, glTF, FBX, OBJ, STL or USD model asks first, then runs one import in the running Blender through the same server. The `.blend` changes only when the user saves in Blender.
- **Verified:** request and reply shapes and the MCP client by unit tests (a stand-in server); the dialog, saving, Export to Unity and To Blender by acceptance tests with stand-ins. Not verified live: the Unity editor dialog against a running editor (the relay answered the handshake with no tools while Unity was closed; listing and running are tested with stand-ins), a real OpenAI or ElevenLabs call (no keys here, and a call costs money), the real Blender MCP server (`generate_3d`, the export and the import are written from its source and README, not run).

## Media gallery (Stage 5)

- **The Media tab** lists every folder of the project (dot-entries and links are skipped, up to 2,000 folders) with the count of media files directly inside, and shows the media of one folder as tiles: pictures as thumbnails (decoded small, off the UI thread), sounds, videos and models as labelled tiles. It opens on the folder with the most media. 60 tiles show at first; More adds 60.
- **Order and filter:** Name, Size, Date or Kind (a second press turns the order around), and one kind at a time (Images, Sounds, Videos, Models).
- **Sorting into folders:** drag a tile onto a folder in the list to move the file there (`Root::move_to`). Nothing is replaced: a name taken in the target folder is an error and the file stays. Links from tasks and blocks follow the move. `+` makes a new folder inside the shown one.
- **Opening:** a press on a tile opens the file inside the Media tab, in its viewer or player; Back returns to the tiles. In Files the same panel has Close.
- **Folders fold:** a folder with folders inside has a chevron that hides or shows them.
- **File commands:** tick tiles (or Select all), then Rename (one file, the usual name dialog), Rename by rule or Delete (asks first, moves to the Trash). A rule is a new name with `{name}` (the old name), `{n}` (a number from 1) or `{n:03}` (padded); each file keeps its extension, the dialog shows every new name before anything is renamed, and a rule that gives two files one name is refused. Dragging a ticked tile moves all ticked files. Nothing is ever replaced, and links from tasks and blocks follow.

## Tasks, design blocks and links (Stage 2)

- **Storage (user decision, 2026-12-03):** one SQLite file, `.cedarhub/cedarhub.db`, inside the project folder (`rusqlite`, bundled SQLite). It is created by the first task or block, never by just opening a folder, and refused when `.cedarhub` is a link out of the project. The schema (`src/store.rs`) is portable SQL: `entity` (stable UUID, kind), `task`, `block`, `block_version`, `file_ref`, `link`; `PRAGMA user_version` is the schema version.
- **Removed (user decision, 2026-12-03):** lenses and lens reviews. Their tabs, AI questions and MCP records are gone. The `lens` and `review` tables of an older project database are left as they are and are not read.
- **Tasks:** title, status (backlog / to do / doing / done), priority (none to high), due date (`YYYY-MM-DD`), tags, Markdown notes. The box in the list marks a task done; the day it was done is kept (`done_at`).
- **Tracker:** with no task open, Tasks shows a board with one column per status. A card shows the priority, the due date (marked when overdue) and the tags, opens the task on a press and moves to another column by drag and drop (the column under the pointer is outlined; a drop outside changes nothing) or, from the keyboard, with its arrow buttons. Cards have no order of their own inside a column. "< Back" at the left of an open task returns to it.
- **Tags:** free names up to 24 characters, not case-sensitive, each with one of eight colours (press the tag in an open task to change its colour). The chips above the board filter it by one tag. A tag no task uses is forgotten. Stored in `tag` and `task_tag` (schema version 5).
- **Design blocks:** title, category, status (draft / review / final), Markdown body. Every save that changes the title or body stores a new version in `block_version`. The History button lists the versions (newest first, UTC time) with their text; Restore puts the picked version into the editor as an undoable edit, and saving it stores a new version, so no version is ever rewritten.
- **Block presets:** "Presets" in Blocks lists sets of prepared, empty blocks: nine built in (`src/presets.rs`: Core, Platformer, RPG, Adventure, Shooter, Strategy, Survival, Horror, Puzzle), each block with a category and headings to fill in. "Add N blocks" creates only the blocks whose title the project does not have yet; an existing block is never changed. "Save preset" keeps the project's own blocks (titles, categories and the headings of their texts, not the texts) as a preset of the user's in `presets/<name>.txt` next to `settings.toml`, never replacing one; "Delete preset" takes two presses and only removes that file.
- **Editing:** the notes / body use the same live preview, formatting toolbar and Undo / Redo as Markdown files. Title, text and due date / category are saved by Save (`Cmd+S`); leaving a record with unsaved text asks Save / Discard / Cancel. Status and priority are written when picked. Deleting a record asks first and cannot be undone.
- **Attaching files:** "+ File" on a task or block opens the file dialog. A file inside the project is linked where it is; a file from anywhere else is first copied into `attachments/` in the project root (`Root::import`: the folder is created when missing, nothing is replaced, a taken name becomes `name 2.ext`, the source is not touched) and the copy is linked. The link opens the file in Files.
- **Links:** "+ Link" joins the open task or block to another task or block, or to the file open (or selected) in Files. A link shows on both sides and leads to the other side. File references follow renames done in the project tree; a file renamed outside CedarHub keeps a stale path (`content_hash` is reserved for finding it again).

## Design documents (Stage 3)

- **What it is:** an ordered list of design blocks, each taken at one block version. Documents live in the project database (`document`, `document_section`; schema version 2, older databases are upgraded in place when opened for writing or reading). Since schema version 3 a document is an `entity`, so tasks, blocks and reviews can link to it.
- **Assembly is source-only** (`src/document.rs`): the title, then for each section a trace comment `<!-- cedarhub:block <id> v<version> -->`, the block title as `##` and the block text with its headings moved two levels down. Nothing is reworded and no AI is involved. The assembled text is shown read-only.
- **Stale:** when a block gets a newer version, the section keeps the old text and is marked STALE until "Update to vN" (or "Update all") takes the new version. Deleting a block removes its sections.
- **Editing:** "+ Block", move up / down, remove, Rename and Delete are written at once; there is nothing to Save.
- **Export:** writes `documents/<title>.md` in the project (characters a file name cannot hold become `-`). An existing file is replaced only after a confirmation.
- **Out-of-date exports:** an export stores the file's path and a fingerprint of the written text with the document. From then on the document shows "export old" when it assembles to another text (a section updated, moved, added or removed, or the title changed), "file edited" when the file was changed outside Export, and "file gone" when it is missing. The check runs when Documents or Statistics opens; it only reads.

## Statistics (Stage 4)

- **Read-only screen** (the Stats tab), counted when it opens and on Refresh.
- **Tracker:** open tasks, tasks per status, overdue, due in 7 days, high priority, open without a due date; done in 7 and 30 days, created in 7 days, the oldest open task; open / all tasks per tag.
- **Design texts:** blocks per status, words, stored versions, empty blocks, the most revised block; documents, documents with stale sections, exports by state; proposals waiting in the Inbox.
- **Files and assets** (`src/stats.rs`): files, folders and total size; count and size per kind (images, audio, 3D models, video, text and data, code, Unity, other); the five heaviest files (a press opens one in Files), the largest top-level folder, empty files. Dot-entries and links are skipped; the scan stops at 50,000 entries and says so.

## AI providers (Stage 3)

- **Providers** (Settings, one is chosen at a time): OpenAI (API key, `/v1/chat/completions`, default model `gpt-6.1-terra`), Claude (API key, Messages API version `2026-10-21`, default model `claude-opus-5-5`), Claude Code (the local `claude` command with its own sign-in, run with `-p --tools "" --no-session-persistence` in the temp folder, the text on stdin) and LM Studio (local server, `http://localhost:1234/v1` by default, the first listed model unless one is set; this is the default provider, so nothing leaves the Mac until another one is picked). The model field overrides the default.
- **Model list:** for OpenAI, Claude and LM Studio, Settings can ask the provider which models it offers (`GET /v1/models`; OpenAI's list is narrowed to chat models) and a press on one takes it. It is asked once per run when a key is stored (after Save key, or when Settings opens), and again by Refresh; only the key goes with the request, never project text. The claude command has no list.
- **Keys:** stored with `rune::credentials` in the macOS Keychain (services `app.cedarhub.openai.api-key`, `app.cedarhub.anthropic.api-key`), read for one request, off the UI thread. They are never written to `settings.toml`, the project database or the project folder. The key field is masked and cleared on Save key. Headless runs and tests use an in-memory store.
- **What can be asked:** in Documents, "AI format" (source-only: restructure and format, add nothing, keep the trace comments) and "AI ideas" (suggestions, labelled as such); in Blocks, "AI revise" (a proposed new text for the open block, with every line that adds something marked `(AI)`); in both, "AI tasks" (Stage 4: the tasks the text calls for) and "AI generate" (Stage 5).
- **AI tasks:** the reply is read as lines `- Title :: note` (at most 20; anything else in it is passed over). "Send to Inbox" stores each line as a task proposal from "CedarHub AI (provider, model)". Nothing is a task until it is applied in the Inbox, the same gate MCP proposals go through. A reply with no task lines adds nothing.
- **AI generate (Stage 5):** "AI generate" on a block or a document asks for one of four kinds, picked in the confirmation dialog before Send: Ideas, Hypotheses, Names, Gameplay. "Send to Inbox" stores the reply as a proposal for a new block titled `<Kind>: <title>` and marked as generated; it is a block only once applied in the Inbox, and the source block is not changed. Text only; pictures, sounds and 3D models have their own dialog (see "Media generation").
- **AI chat (Stage 4):** the "AI chat" button in the top bar shows or hides a panel beside any screen (`ai_chat` in the settings). The panel names the provider and where Send goes. A message is sent only by Send (`Cmd+Return`); this is the one request without a separate confirmation dialog, because the user types the text and presses Send. With it go the last 12 turns and, only when "Attach" is ticked for that one message, the text open on the screen (file, task, block or document, up to 64 KB). The reply is shown as text. The chat is kept in memory until CedarHub closes or Clear, and it cannot change the project.
- **Always confirmed (all but the chat):** the first press only opens a dialog with the provider, the model, where the text goes and the exact text. Nothing is sent before Send. Cancel while waiting drops the reply.
- **Always reviewed:** the reply is shown read-only. "Save as file" writes `documents/<title> (AI format).md` or `(AI ideas).md` (a taken name gets a number, nothing is replaced); "Put into editor" replaces the text of the open block in the editor as one undoable edit. AI never writes a block: a revision is stored only when the user presses Save, as a new version, and the earlier one stays in the history. A reply is treated as text only: nothing in it is run.
- **Verified:** request and reply shapes by unit tests; the whole flow, AI tasks and the chat by acceptance tests with a fake provider; the `claude` command live with a one-word prompt (2026-12-03). Not verified live: OpenAI and Claude API calls (no keys here), LM Studio (no server running), typing into the masked key field in a real window.

## MCP server (Stage 3)

- **What it is:** `cedarhub --mcp <project folder>` speaks MCP on stdin / stdout, so an MCP client starts it itself; there is no network port. The folder is always given, never guessed.
- **Read-only:** five tools, all declared `readOnlyHint`: `project_overview`, `list_records` (task, block, document), `get_record` (full text and links; a block at any stored version; a document assembled with its traces and stale sections), `list_files`, `read_file`. The database is opened read-only and is neither created nor upgraded; files go through the same root boundary as the app, and hidden entries (`.cedarhub`, `.git`, `.env`) are not served.
- **Protocol:** revision `2026-07-28` (no handshake, version in each request's `_meta`, `server/discover`) and the `initialize` revisions `2025-11-25`, `2025-06-18`, `2025-03-26`.
- **Connecting a client:** an entry such as `{"mcpServers": {"cedarhub": {"command": "<repo>/target/debug/cedarhub", "args": ["--mcp", "<project folder>"]}}}`. Verified on 2026-12-03 with Claude Code (`claude -p --mcp-config <file> --strict-mcp-config`) against a sample project; other clients are not tried yet.
- **Proposals (the only write, off by default):** started with `--allow-proposals`, the server adds `propose_task`, `propose_block` and `propose_block_edit`. Each one only stores a row in the `proposal` table (schema version 4) through `Store::open_existing`, which never creates or upgrades the database. No task or block changes. At most 50 proposals wait at once, each up to 256 KB.
- **The gate is the Inbox tab:** it lists the waiting proposals (the tab shows their count; Refresh reads them again) with the client's self-reported name, its reason, the proposed text and, for a block edit, the block's text now next to it, with a warning when the block changed after the proposal was made. Apply does what the proposal asks (a block edit becomes a new version, so the earlier text stays in the history) and is refused while that block has unsaved edits in Blocks. Reject drops the proposal. Proposal text is shown as text only.
- Verified on 2026-12-03: Claude Code left a proposal through the server on a sample project. There are no other MCP writes: no files, no deletes, no direct edits.

## Code layout

- `src/workspace.rs`, `src/settings.rs`, `src/markdown.rs`, `src/store.rs`, `src/document.rs`, `src/stats.rs`, `src/media.rs`, `src/model.rs`, `src/presets.rs`, `src/unity.rs`, `src/blender.rs`, `src/generate.rs`, `src/mcp_client.rs`, `src/ai.rs`, `src/mcp.rs`: core logic, no UI.
- `src/app.rs`: state and actions. `src/ui/`: Rune views (theme tokens, pixel icons, the Files, Media, Tasks, Blocks, Documents, Inbox and Statistics screens).
- `tests/acceptance.rs`: acceptance tests driven through a headless Rune runtime.

## CedarHub ≠ Cedar Station

- **CedarHub** — this repository, the tool application.
- **Cedar Station** — a separate game project that CedarHub will manage. Its path is **not yet known** and must not be guessed.

## Confirmed direction

- Stack: **Rust + Rune**. Rune is the Rust UI framework https://github.com/anomalyco/rune (`dev` branch), pinned in `Cargo.toml` to rev `db60aab` with its `[patch.crates-io]` list. `rune-kit` from the same revision supplies the scroll bars only.
- UI: a beautiful **16-bit video game** style interface, drawn with Rune and the Departure Mono pixel font.

## Desired capabilities (scope)

- **Files and documents:** browse and manage project files and assets; view and edit text documents.
- **Design blocks and design documents:** reusable design/content blocks describing specific parts of Cedar Station (e.g. controls, characters, mechanics); a design-document builder where the user selects and arranges blocks and AI formats/processes them into a human-readable design document.
- **Tasks and statistics:** tasks linked to other project entities; a statistics screen.
- **AI and integrations:** AI assistant via ChatGPT/Codex, Claude/Claude Code and local Qwen via LM Studio; built-in MCP server; Unity and Blender integration.
- **Settings:** extended settings with checkboxes, input fields and buttons. (Managing `AGENTS.md` and other context files was built in Stage 4 and removed on the user's request.)
- **Generation:** ideas, hypotheses, names, gameplay; music snippets, sounds; concept art, level maps, 3D models, textures.
- **Diagrams:** drawing and viewing draw.io-style diagrams.

## Documentation

All project documentation is written in English (see [AGENTS.md](AGENTS.md)).

- [AGENTS.md](AGENTS.md) — development rules for all AI agents.
- [CLAUDE.md](CLAUDE.md) — Claude Code entry point.
- [docs/PLAN.md](docs/PLAN.md) — proposed implementation plan, proposed designs and open questions.
