//! CedarHub: a desktop project manager for making Cedar Station.
//!
//! `workspace` and `settings` are the core (no UI); `app` holds the state and actions;
//! `ui` draws it with Rune.

#![forbid(unsafe_code)]

pub mod ai;
pub mod app;
pub mod audio;
pub mod backup;
pub mod bench;
pub mod blender;
pub mod board;
pub mod capture;
pub mod chat;
pub mod check;
pub mod refs;
pub mod relief;
pub mod context;
pub mod craft;
pub mod dialogue;
pub mod document;
pub mod drafts;
pub mod exports;
pub mod focus;
pub mod goals;
pub mod safety;
pub mod scripts;
pub mod sheets;
pub mod term;
pub mod terrain;
pub mod texts;
pub mod tilt;
pub mod cards;
pub mod formats;
pub mod game;
pub mod keys;
pub mod generate;
pub mod leonardo;
pub mod markdown;
pub mod http;
pub mod macros;
pub mod mcp;
pub mod mentions;
pub mod mirror;
pub mod mcp_client;
pub mod settings;
pub mod sounds;
pub mod spend;
pub mod styles;
pub mod swatch;
pub mod tools;
pub mod update;
pub mod find;
pub mod fonts;
pub mod gitlog;
pub mod media;
pub mod model;
pub mod music;
pub mod newtask;
pub mod resources;
pub mod paths;
pub mod numbers;
pub mod pixels;
pub mod play;
pub mod presets;
pub mod previews;
pub mod project;
mod samples;
pub mod stats;
pub mod unity;
pub mod store;
pub mod studio;
pub mod ui;
pub mod workshop;
pub mod workspace;

use rune::{App, AppSpec, CloseResponse, QuitResponse};

use app::{Intent, State};

/// Logical window size; the OS window scale (1 or 2 on macOS) maps it to device pixels.
pub const WINDOW_SIZE: (f32, f32) = (1440.0, 900.0);

/// The window, the corner it moves to and the width it is growing to.
type Placing = (rune::WindowHandle, (f64, f64), u32);

thread_local! {
    /// Set from the first frame until the system reports the new width.
    static HALF_SCREEN: std::cell::RefCell<Option<Placing>> = const { std::cell::RefCell::new(None) };
}

/// Sizes the window to the left half of the work area of its display (the screen without the
/// menu bar and the Dock). Where the system does not say where the display is, the window
/// keeps [`WINDOW_SIZE`]. The move to the corner follows in [`half_screen_placed`]: a move
/// asked for together with the resize is undone by it.
fn half_screen(window: &rune::WindowHandle) {
    let Some(display) = window.display() else { return };
    let ((x, y), (w, h)) = display.work_area();
    let scale = display.scale.max(1.0);
    if w == 0 || h == 0 {
        return;
    }
    let width = (f64::from(w) / scale / 2.0).floor();
    HALF_SCREEN.with(|slot| *slot.borrow_mut() = Some((window.clone(), (f64::from(x) / scale, f64::from(y) / scale), (width * scale) as u32)));
    window.resize_instant((width as f32, (f64::from(h) / scale).floor() as f32));
}

/// Moves the window into the corner once it has its half-screen width. Runs once.
fn half_screen_placed(placement: &rune::WindowPlacement) {
    HALF_SCREEN.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.as_ref().is_some_and(|(_, _, width)| placement.content_size.0.abs_diff(*width) <= 2)
            && let Some((window, corner, _)) = slot.take()
        {
            window.set_logical_position(corner);
        }
    });
}

/// The version and the commit this build was made from, such as `0.1.0 (54b7f44 2026-12-04)`.
/// A `+` after the commit marks a build with uncommitted changes.
pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), " (", env!("CEDARHUB_BUILD"), ")");

fn init() -> State {
    let path = settings::default_path();
    let settings = path.as_deref().map(settings::Settings::load).unwrap_or_default();
    // `cedarhub [FOLDER]` opens that folder instead of the last one.
    let root = rune::extra_args().first().map(std::path::PathBuf::from);
    let mut state = State::new(settings, path, root);
    // Only an installed app can be replaced by the update; it looks for new commits at start.
    state.update_dest = update::destination();
    state.update_at_start = state.update_dest.is_some();
    // Delete moves entries to the Trash, where they can be put back.
    state.delete = workspace::Delete::Trash;
    // The project's overview is the first thing seen.
    state.set_tab(app::Tab::Overview);
    // A headless picture draws one frame: the small pictures every screen shows are ready for it.
    #[cfg(debug_assertions)]
    if std::env::args().any(|a| a == "--snap") {
        let shown: Vec<_> = state.cover().cloned().into_iter().chain(state.game_page.iter().flat_map(|p| p.shots.iter().take(6).cloned())).collect();
        for image in shown.iter().filter_map(|rel| state.thumb(rel, 2.0)) {
            let _ = image.wait();
        }
    }
    state
}

/// Headless snapshot scenes (`--snap out.png --scene dirty`): the first text file of the open root,
/// optionally edited, with the unsaved-changes prompt or with the settings dialog.
fn scene(s: &mut State, edit: bool, prompt: bool, settings: bool) {
    s.set_tab(app::Tab::Files);
    if settings {
        s.open_settings();
    }
    while let Some(dir) = s.rows.iter().find(|r| r.is_dir && !r.open).map(|r| r.rel.clone()) {
        s.set_dir_open(&dir, true);
    }
    let files = || s.rows.iter().filter(|r| !r.is_dir && !app::is_image(&r.name));
    let Some(file) = files().find(|r| markdown::is_markdown(&r.name)).or_else(|| files().next()).map(|r| r.rel.clone()) else { return };
    s.open(&file);
    if let (true, Some(doc)) = (edit, s.doc.as_mut()) {
        doc.edit.insert("Also the gate. ");
    }
    if prompt {
        s.prompt = Some(app::Prompt::Unsaved(Intent::Close));
    }
}

/// Blocks in categories of different importance, with the page of one open.
fn categories_scene(s: &mut State) {
    s.set_tab(app::Tab::Blocks);
    if s.blocks.is_empty() {
        for (title, category, status) in [("Gate", "Places", "finished"), ("Yard", "Places", "review"), ("Watch tower", "Places", "in_progress"), ("Lamp", "Items", "finished"), ("Oil can", "Items", "none"), ("Russell", "Characters", "review"), ("Night watch", "Mechanics", "draft"), ("Fog", "Mechanics", "review")] {
            let id = s.create_record(store::Kind::Block, title).unwrap_or_default();
            s.open_record(store::Kind::Block, &id);
            if let Some(d) = s.block_draft.as_mut() {
                d.extra = rune::TextEdit::new(category);
            }
            s.save_record(store::Kind::Block);
            s.set_status(store::Kind::Block, &id, status);
        }
        if s.block_sort().0 != store::BlockSort::Custom { s.set_block_sort(store::BlockSort::Custom); }
        s.move_category("mechanics", "characters", false);
        s.set_category_look("mechanics", 1, 2);
        s.set_category_look("places", 1, 0);
        s.set_category_look("characters", 0, 5);
        s.set_category_look("items", -1, 0);
        s.toggle_block_group("characters");
        s.open_record(store::Kind::Block, &format!("{}places", app::CATEGORY_PAGE));
        if let Some(d) = s.block_draft.as_mut() {
            d.body = rune::TextEdit::new("# The station grounds\n\nEverything the player walks through between the gate and the tower.\n\n## Route\n\nGate, then the yard, then the watch tower. The yard is lit; the tower is not.\n");
        }
        s.save_record(store::Kind::Block);
    }
}

/// Waits for Blender, which a snapshot of one frame does not.
fn previews_scene(s: &mut State) {
    let models: Vec<_> = s.shown_media().map(|i| i.rel.clone()).collect();
    for rel in &models {
        let _ = s.thumb(rel, 2.0);
    }
    let started = std::time::Instant::now();
    s.poll();
    while started.elapsed().as_secs() < 120 && (s.blender_busy.is_some() || models.iter().any(|rel| s.preview_waits(rel))) {
        std::thread::sleep(std::time::Duration::from_millis(50));
        s.poll();
    }
    for image in models.iter().filter_map(|rel| s.thumb(rel, 2.0)) {
        let _ = image.wait();
    }
}

/// Waits for the turntables of the models on the tiles, and turns them by a few frames.
fn turning_scene(s: &mut State) {
    previews_scene(s);
    let models: Vec<_> = s.shown_media().map(|i| i.rel.clone()).filter(|rel| media::kind(&rel.to_string_lossy()) == Some(media::Kind::Model)).collect();
    let started = std::time::Instant::now();
    for rel in &models {
        s.turn_visible(rel, true);
    }
    loop {
        let missing = models.iter().filter(|rel| s.turntable(rel, s.tile(), 2.0).is_none()).count();
        if missing == 0 || started.elapsed().as_secs() > 120 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        s.poll();
    }
    for _ in 0..14 {
        s.turn_tick();
        std::thread::sleep(std::time::Duration::from_millis(previews::TURN_MS + 5));
    }
}

/// Snapshot scenes of Tasks and Blocks. They write sample records to the project database of
/// the folder given on the command line when it has none, so point them at a scratch folder.
fn records_scene(s: &mut State, tab: app::Tab) {
    use store::Kind;
    if s.tasks.is_empty() && s.blocks.is_empty() {
        let block = s.create_record(Kind::Block, "Relay tower controls");
        let _ = s.create_record(Kind::Block, "Night watch mechanic");
        let task = s.create_record(Kind::Task, "Record wind in the guy wires");
        let _ = s.create_record(Kind::Task, "Sketch the gate");
        if let (Some(block), Some(task)) = (block, task) {
            s.set_tab(app::Tab::Tasks);
            s.open_record(Kind::Task, &task);
            s.set_priority(&task, 3);
            s.ask_link();
            s.link_to(Some(block), None);
        }
    }
    s.set_tab(tab);
    let first = match tab {
        app::Tab::Tasks => s.tasks.first().map(|t| (Kind::Task, t.id.clone())),
        _ => s.blocks.first().map(|b| (Kind::Block, b.id.clone())),
    };
    if let Some((kind, id)) = first {
        s.open_record(kind, &id);
    }
}

/// A whole map seen aslant: heights, land, ways, places and bodies of several heights.
fn tilt_scene(s: &mut State, ready: Option<relief::Ready>) {
    s.set_tab(app::Tab::Maps);
    s.board_new = rune::TextEdit::new("Harbour island");
    s.add_board();
    if let Some(ready) = ready {
        s.relief_start(ready);
    }
    let put = |s: &mut State, kind: &str, target: &str, rect: [f32; 4], color: i64, body: &str, tall: f64| {
        s.board_put(kind, target, rect, 0, 1);
        s.desk.text = None;
        if let Some(item) = s.board_items.last_mut() {
            (item.body, item.tall, item.color) = (body.to_string(), tall, color);
            let item = item.clone();
            s.db(|store| store.save_board_items(&[item]));
            s.refresh_boards();
        }
    };
    put(s, "forest", "", [1250.0, 1900.0, 900.0, 620.0], 0, "Old cedars", 0.0);
    put(s, "forest", "", [3000.0, 800.0, 620.0, 420.0], 0, "", 5.0);
    put(s, "mountains", "", [2000.0, 900.0, 900.0, 700.0], 0, "The Teeth", 0.0);
    put(s, "hills", "", [3300.0, 1400.0, 700.0, 460.0], 0, "Low hills", 0.0);
    put(s, "lake", "", [2500.0, 1950.0, 560.0, 400.0], 0, "Mirror lake", 0.0);
    put(s, "shape", "rectangle", [3250.0, 2150.0, 220.0, 130.0], 1, "Cannery", 0.0);
    put(s, "shape", "rectangle", [3520.0, 2200.0, 110.0, 110.0], 3, "Radio house", 8.0);
    put(s, "shape", "ellipse", [3330.0, 2370.0, 130.0, 130.0], 4, "Tank", 4.0);
    put(s, "npc", "", [2350.0, 2500.0, 110.0, 0.0], 0, "Ferryman", 0.0);
    put(s, "save", "", [3050.0, 2300.0, 110.0, 0.0], 0, "Lamp", 0.0);
    for (kind, width, points) in [
        ("road", 44.0, vec![[2200.0, 2640.0], [2500.0, 2560.0], [2900.0, 2480.0], [3230.0, 2330.0], [3600.0, 2360.0]]),
        ("river", 40.0, vec![[2600.0, 1560.0], [2660.0, 1700.0], [2740.0, 1980.0]]),
        ("river", 66.0, vec![[2780.0, 2320.0], [2800.0, 2500.0], [2760.0, 2760.0], [2800.0, 3300.0]]),
        ("bridge", 58.0, vec![[2690.0, 2530.0], [2900.0, 2480.0]]),
        ("trail", 12.0, vec![[2200.0, 2640.0], [1900.0, 2560.0], [1700.0, 2300.0], [1500.0, 1800.0]]),
        ("cliff", 22.0, vec![[1500.0, 1500.0], [1300.0, 1300.0], [1400.0, 1000.0]]),
    ] {
        if let Some(board) = s.board.clone() {
            let line = store::BoardLine { id: 0, kind: kind.to_string(), points, color: 0, width, a: None, b: None };
            s.db(|store| store.add_board_line(&board, &line));
        }
    }
    s.refresh_boards();
    s.board_place = rune::TextEdit::new("Lighthouse");
    s.board_add_place();
    if let Some(item) = s.board_items.last_mut() {
        (item.x, item.y, item.tall) = (3800.0, 1900.0, 12.0);
        let item = item.clone();
        s.db(|store| store.save_board_items(&[item]));
        s.refresh_boards();
    }
    s.tilt_toggle();
    // The room of the picture is known only after a frame; a smaller window says its own.
    let room = std::env::var("CEDARHUB_ROOM").ok().and_then(|r| r.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))));
    let (w, h) = room.unwrap_or((1194.0, 757.0));
    s.tilt_size(w, h);
    while s.desk.tilt.working() {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    s.tilt_sync();
}

/// A world map of water and relief, with a road half drawn from point to point.
fn relief_scene(s: &mut State) {
    use board::Tool;
    s.set_tab(app::Tab::Maps);
    s.board_new = rune::TextEdit::new("Valley");
    s.add_board();
    let mut draw = |tool: Tool, line: bool, points: &[[f32; 2]]| {
        s.set_board_tool(tool);
        s.settings.board_line = line;
        s.board_hand_down(points[0], false);
        for p in &points[1..] {
            s.board_hand_move(*p);
            if line {
                s.board_drop(false);
                s.board_hand_down(*p, false);
            }
        }
        s.board_drop(false);
    };
    draw(Tool::Mountains, false, &[[22.0, 44.0], [462.0, 264.0]]);
    draw(Tool::Hills, false, &[[484.0, 88.0], [792.0, 264.0]]);
    draw(Tool::Forest, false, &[[858.0, 44.0], [1166.0, 242.0]]);
    draw(Tool::Lake, false, &[[792.0, 352.0], [1166.0, 594.0]]);
    draw(Tool::River, false, &[[330.0, 250.0], [360.0, 330.0], [480.0, 380.0], [600.0, 370.0], [720.0, 440.0], [880.0, 470.0]]);
    draw(Tool::Stream, true, &[[700.0, 250.0], [740.0, 330.0], [870.0, 400.0]]);
    draw(Tool::Cliff, true, &[[30.0, 330.0], [200.0, 330.0], [290.0, 420.0], [290.0, 560.0]]);
    draw(Tool::Trail, true, &[[520.0, 270.0], [520.0, 320.0], [640.0, 320.0]]);
    draw(Tool::Bridge, true, &[[560.0, 310.0], [560.0, 440.0], [640.0, 500.0]]);
    s.set_board_tool(Tool::Road);
    s.settings.board_line = true;
    for p in [[360.0, 580.0], [460.0, 480.0], [560.0, 480.0]] {
        s.board_hand_down(p, false);
        s.board_drop(false);
    }
    s.board_run_aim([700.0, 560.0], false);
}

/// A world map with heights, a few places and a trail. `CEDARHUB_ZOOM` sets its scale.
fn heights_scene(s: &mut State, ready: relief::Ready) {
    s.set_tab(app::Tab::Maps);
    s.board_new = rune::TextEdit::new("Heights");
    s.add_board();
    s.relief_start(ready);
    s.set_board_tool(board::Tool::Trail);
    s.board_hand_down([300.0, 420.0], false);
    for p in [[420.0, 380.0], [560.0, 420.0], [700.0, 360.0]] {
        s.board_hand_move(p);
    }
    s.board_drop(false);
    s.set_board_tool(board::Tool::Move);
    if let Some(zoom) = std::env::var("CEDARHUB_ZOOM").ok().and_then(|z| z.parse().ok()) {
        s.desk.zoom = board::Zoom(zoom);
    }
}

/// The chat after an answer about a character, with the next message typed. Nothing is sent.
fn chat_scene(s: &mut State, typed: &str) {
    records_scene(s, app::Tab::Blocks);
    if !s.blocks.iter().any(|b| b.title == "Russell")
        && let Some(id) = s.create_record(store::Kind::Block, "Russell")
    {
        s.open_record(store::Kind::Block, &id);
        if let Some(draft) = s.block_draft.as_mut() {
            draft.extra = rune::TextEdit::new("Character");
            draft.body = rune::TextEdit::new("Aliases: the keeper\n\nSixty, grey beard. Keeps the lamp of the tower and never runs out of [[Lamp oil]].\n");
        }
        s.save_record(store::Kind::Block);
    }
    s.settings.chat_open = true;
    s.chat_edit = rune::TextEdit::new("How old is Russell?");
    s.chat_look();
    let sources = s.chat_context.found.clone();
    s.chat = vec![
        app::ChatTurn { user: true, text: s.chat_edit.text.clone(), ..Default::default() },
        app::ChatTurn { user: false, text: "**Sixty**, by the block *Russell*. He has a grey beard and keeps the lamp of the tower.".to_string(), note: "Hermes".to_string(), sources, ..Default::default() },
    ];
    s.chat_edit = rune::TextEdit::new(typed);
    s.chat_edit.set_caret(typed.len());
    s.chat_look();
}

/// A world map of ways, land and marks with the resources they name.
fn elements_scene(s: &mut State) {
    use board::Tool;
    s.set_tab(app::Tab::Maps);
    if s.resources().is_empty() {
        s.board_new = rune::TextEdit::new("Harbour");
        s.add_board();
        let draw = |s: &mut State, tool: Tool, points: &[[f32; 2]]| {
            s.set_board_tool(tool);
            s.board_hand_down(points[0], false);
            for p in &points[1..] {
                s.board_hand_move(*p);
            }
            s.board_drop(false);
        };
        draw(s, Tool::Forest, &[[660.0, 22.0], [1254.0, 396.0]]);
        draw(s, Tool::Waterfall, &[[396.0, 22.0], [550.0, 242.0]]);
        draw(s, Tool::Road, &[[0.0, 440.0], [200.0, 430.0], [360.0, 330.0], [620.0, 330.0], [720.0, 480.0], [1100.0, 500.0], [1290.0, 470.0]]);
        draw(s, Tool::Sidewalk, &[[0.0, 490.0], [220.0, 482.0], [380.0, 382.0], [600.0, 382.0], [690.0, 530.0], [1290.0, 530.0]]);
        draw(s, Tool::Trail, &[[860.0, 480.0], [840.0, 400.0], [930.0, 300.0], [900.0, 200.0], [1040.0, 130.0], [1180.0, 110.0]]);
        draw(s, Tool::Bridge, &[[380.0, 288.0], [590.0, 288.0]]);
        s.set_board_tool(Tool::Move);
        for (kind, name, x, y) in [("save", "Old pier", 60.0, 310.0), ("npc", "Harbour master", 190.0, 286.0), ("resource", "Lamp oil", 1100.0, 60.0), ("resource", "Driftwood", 600.0, 190.0), ("resource", "Lamp oil", 1000.0, 380.0), ("resource", "Copper wire", 240.0, 150.0)] {
            s.board_add_mark(kind);
            if let Some((_, text)) = &mut s.desk.text {
                *text = rune::TextEdit::new(name);
            }
            s.board_text_done();
            if let Some(id) = s.board_pick {
                s.board_move(id, x, y);
                // A picture has only its first frame: the height is told, not measured.
                s.desk.heights.insert(id, 71.0);
            }
        }
        for (name, kind, about) in [("Lamp oil", "Fuel", "Burns in the lamp for three minutes."), ("Driftwood", "Material", "Washed up after every storm. Mends stairs and doors."), ("Copper wire", "Material", "Mends the relay tower.")] {
            if let Some(id) = s.resources().iter().find(|b| b.title == name).map(|b| b.id.clone()) {
                s.open_record(store::Kind::Block, &id);
                if let Some(draft) = s.block_draft.as_mut() {
                    draft.body = rune::TextEdit::new(format!("Type: {kind}\n\n## What it is\n\n{about}\n"));
                }
                s.save_record(store::Kind::Block);
            }
        }
    }
    s.set_tab(app::Tab::Maps);
}

/// Commits for the pictures of the dev log. Compiled in every build, like the scenes that
/// use it: a debug-only gate here broke the release build.
fn sources_scene(s: &mut State) {
    if s.blocks.is_empty() {
        for (title, category, text) in [("Russell", "Character", "Aliases: the keeper\n\n## Appearance\nA tall man of sixty with a grey beard.\n"), ("Relay tower", "Place", "## Appearance\nA rusty radio tower above the pines.\n"), ("Night watch", "Mechanic", "The player walks from lamp to lamp before the oil runs out.\n")] {
            s.set_tab(app::Tab::Blocks);
            s.new_title = rune::TextEdit::new(title);
            s.add_record(&mut Default::default());
            if let Some(draft) = s.block_draft.as_mut() {
                draft.body = rune::TextEdit::new(text);
                draft.extra = rune::TextEdit::new(category);
            }
            s.save_record(store::Kind::Block);
        }
    }
    s.set_tab(app::Tab::Generate);
    s.ask_generate(generate::What::Image);
    s.gen_via(generate::Via::Leonardo);
    s.gen_sources = s.source_choices().into_iter().take(3).collect();
    s.gen_pick_refs();
    let pictures: Vec<_> = s.pictures.iter().take(3).map(|i| i.rel.clone()).collect();
    for rel in &pictures {
        s.insert_picture(rel);
    }
    s.prompt_cancel();
    for r in s.gen_job.iter().flat_map(|j| &j.refs) {
        let _ = r.thumb.wait();
    }
}

/// A headless picture is drawn once: the thumbnails in view are decoded before it.
fn pictures_ready(s: &mut app::State) {
    let shown: Vec<_> = s.pictures.iter().take(24).chain(s.shown_media()).chain(&s.generated).filter(|i| app::is_image(&i.name)).map(|i| i.rel.clone()).chain(s.cover().cloned()).collect();
    for image in shown.iter().filter_map(|rel| s.thumb(rel, 2.0)) {
        let _ = image.wait();
    }
}

fn sample_commits() -> Vec<gitlog::Commit> {
    gitlog::parse("a41c9e2\u{1f}2026-12-09 18:40\u{1f}Dana\u{1f}Gate collider follows the hinge #1\u{1f}\u{1e}7be0d15\u{1f}2026-12-09 15:12\u{1f}Dana\u{1f}Relay tower: first blockout #2\u{1f}\u{1e}c03f7aa\u{1f}2026-12-09 11:05\u{1f}Dana\u{1f}Lamp oil drains while the keeper walks\u{1f}\u{1e}")
}

/// The app without its state: tests give it a state with [`App::init`].
pub fn build() -> App<State> {
    build_in(ui::theme::READ_FAMILY)
}

/// The same with the typeface of what names none (tooltips).
pub fn build_in(family: &'static str) -> App<State> {
    let spec = AppSpec::<State> {
        fonts: &[ui::theme::FONT, ui::theme::READ_FONTS[0], ui::theme::READ_FONTS[1], ui::theme::READ_FONTS[2], ui::theme::DISPLAY_FONT],
        // A text field takes only these two: its titles are the bold face of the second one.
        families: (family, ui::theme::FAMILY),
        min_size: Some((960.0, 600.0)),
        scenes: &[
            ("doc", |s| scene(s, false, false, false)),
            // The same text as it reads, and with nothing beside it.
            // The same text with most of the tree folded, so every standard folder is in sight.
            ("tree", |s| {
                scene(s, false, false, false);
                let open: Vec<_> = s.rows.iter().filter(|r| r.is_dir && r.open && !r.rel.starts_with("Docs") && r.rel != std::path::Path::new("PreProduction")).map(|r| r.rel.clone()).collect();
                for dir in open.iter().rev() { s.set_dir_open(dir, false); }
            }),
            ("preview", |s| { scene(s, false, false, false); s.settings.diagrams = false; s.preview = true }),
            ("wide", |s| { scene(s, false, false, false); s.settings.diagrams = false; s.wide_text = true }),
            ("ai-tools", |s| { scene(s, false, false, false); s.toggle_menu("ai-text") }),
            ("dirty", |s| scene(s, true, false, false)),
            ("prompt", |s| scene(s, true, true, false)),
            ("settings", |s| scene(s, false, false, true)),
            // The other sections of the settings.
            ("settings-editor", |s| { s.settings_page = app::SettingsPage::Editor; scene(s, false, false, true) }),
            // The list of typefaces, for the window and for the editor.
            ("settings-font", |s| { scene(s, false, false, true); s.faces = Some(fonts::installed()); s.pick_font(app::FontUse::Window) }),
            ("settings-font-text", |s| {
                s.settings.font_text = "PT Serif".into();
                s.settings_page = app::SettingsPage::Editor;
                scene(s, false, false, true);
                s.faces = Some(fonts::installed());
                s.pick_font(app::FontUse::Text);
            }),
            // The same screens in other typefaces.
            ("fonts", |s| { (s.settings.font_ui, s.settings.font_text) = ("Avenir Next".into(), "PT Serif".into()); scene(s, false, false, false) }),
            ("fonts-pixel", |s| { (s.settings.font_ui, s.settings.font_text) = (ui::theme::FAMILY.into(), ui::theme::FAMILY.into()); scene(s, false, false, false) }),
            ("settings-ai", |s| { s.settings_page = app::SettingsPage::Ai; scene(s, false, false, true) }),
            ("settings-generation", |s| { s.settings_page = app::SettingsPage::Generation; scene(s, false, false, true) }),
            ("settings-mcp", |s| { s.settings_page = app::SettingsPage::Mcp; scene(s, false, false, true) }),
            ("settings-data", |s| {
                s.settings_page = app::SettingsPage::Data;
                categories_scene(s);
                scene(s, false, false, true);
                s.back_up_here();
            }),
            ("check", |s| {
                categories_scene(s);
                if let Some(root) = s.root.clone() {
                    let _ = std::fs::write(root.path().join("Docs/Night watch.md"), "# Night watch\n\nThe keeper sleeps. See [[The keeper]].\n\n![Map](../Art/old map.png)\n");
                    s.set_tab(app::Tab::Stats);
                    s.check.answer.cancel();
                    s.check.shown = true;
                    s.check.report = store::Store::open_read_only(&root).ok().and_then(|store| check::run(&root, store.as_ref()).ok());
                }
            }),
            ("overview-check", |s| {
                s.check.forget();
                s.check.report = s.root.as_ref().and_then(|root| check::run(root, None).ok());
                s.set_tab(app::Tab::Overview);
                s.check.answer.cancel();
            }),
            ("mirror-ask", |s| {
                s.set_tab(app::Tab::Blocks);
                s.ask_mirror();
            }),
            ("mirror-written", |s| {
                s.set_tab(app::Tab::Blocks);
                s.ask_mirror();
                s.mirror_write();
                s.ask_mirror();
            }),
            ("mirror", |s| {
                categories_scene(s);
                let Some(store) = s.root.as_ref().and_then(|root| store::Store::open(root).ok().flatten()) else { return };
                let keeper = store.add_block_with("Keeper", "Characters", "The keeper fills the lamp before the night watch.");
                let _ = store.add_block_with("Tide", "Mechanics", "The tide opens the lower path twice a night.");
                s.reload_records();
                s.ask_mirror();
                s.mirror_write();
                // As if one file was edited in the repository, and one block here.
                if let (Some(root), Ok(id)) = (&s.root, keeper) {
                    let rel = s.mirror.plan.rows.iter().find(|r| r.id == id).map(|r| r.path.clone()).unwrap_or_default();
                    if let Ok(text) = root.read_text(&rel) {
                        let _ = root.write_text(&rel, &text.replace("fills the lamp", "cleans and fills the lamp"));
                    }
                }
                let _ = store.add_block_with("Foghorn", "Items", "Heard from every place of the island.");
                if let Some(mut b) = s.blocks.iter().find(|b| b.title == "Tide").cloned() {
                    b.body_md.push_str(" It is never early.");
                    let _ = store.save_block(&b);
                }
                s.reload_records();
                s.notice = None;
                s.ask_mirror();
            }),
            ("mentions", |s| {
                categories_scene(s);
                let Some(store) = s.root.as_ref().and_then(|root| store::Store::open(root).ok().flatten()) else { return };
                let _ = store.add_block_with("Keeper", "Characters", "The keeper fills the lamp before the night watch. Fog comes from the sea, and Russell hides from it.");
                s.reload_records();
                s.refresh_links();
                if let Some(id) = s.blocks.iter().find(|b| b.title == "Keeper").map(|b| b.id.clone()) {
                    s.open_record(store::Kind::Block, &id);
                }
            }),
            ("unity-ties", |s| {
                let Some(root) = s.root.clone() else { return };
                s.check.forget();
                s.check.report = check::run(&root, None).ok();
                let script = s.check.report.as_ref().and_then(|r| r.unity.as_ref()).and_then(|r| r.assets.iter().filter(|a| a.path.extension().is_some_and(|x| x == "cs")).map(|a| (r.used_by(&a.path).len(), a.path.clone())).max_by_key(|(n, _)| *n));
                if let Some((_, rel)) = script {
                    s.set_tab(app::Tab::Files);
                    s.open(&rel);
                }
            }),
            ("capture", |s| {
                scene(s, false, false, false);
                s.ask_capture();
                s.capture.text = rune::TextEdit::new("A fog that hides the gate\nIt lifts when the lamp is lit. Maybe it comes back when the oil runs out.");
            }),
            ("recover", |s| {
                scene(s, true, false, false);
                s.keep_unsaved();
                // As after a crash: the text was kept and the window never closed.
                s.safety = Default::default();
                s.doc = None;
                s.find_unsaved();
            }),
            ("settings-updates", |s| { s.settings_page = app::SettingsPage::Updates; scene(s, false, false, true) }),
            // The wizard of a new project: its first step, and the one with the presets.
            ("wizard", |s| s.open_wizard()),
            ("wizard-blocks", |s| {
                s.open_wizard();
                if let Some(w) = s.wizard.as_mut() {
                    (w.name, w.step, w.preset) = (rune::TextEdit::new("Night Line"), 2, Some(0));
                }
            }),
            ("music", |s| {
                s.set_tab(app::Tab::Generate);
                s.ask_generate(generate::What::Music);
            }),
            ("rename", |s| {
                scene(s, false, false, false);
                s.selected = s.doc.as_ref().map(|d| d.rel.clone());
                s.ask_rename();
            }),
            ("table", |s| {
                scene(s, false, false, false);
                if let Some(doc) = s.doc.as_mut() {
                    doc.edit.set_selection(0, doc.edit.text.len());
                    doc.edit.insert("# Crew\n\nWho is on the station, before and after Beautify.\n\n```\n|Name|Role|HP|\n|---|:-:|--:|\n|Ada|scout|7|\n|Boris the Elder|tank|120|\n```\n\n|Name|Role|HP|\n|---|:-:|--:|\n|Ada|*scout*|7|\n|Boris the Elder|tank|120|\n");
                    s.beautify();
                }
            }),
            ("presets", |s| {
                records_scene(s, app::Tab::Blocks);
                s.open_presets();
                s.pick_preset(2);
            }),
            ("history", |s| {
                records_scene(s, app::Tab::Blocks);
                if s.blocks.first().is_some_and(|b| b.version == 1) {
                    for text in ["# Night watch\n\nThe lamp burns oil.\n", "\n| Hour | Oil |\n| ---- | --: |\n| 1    |  10 |\n"] {
                        if let Some(draft) = s.block_draft.as_mut() {
                            let end = draft.body.text.len();
                            draft.body.set_selection(end, end);
                            draft.body.insert(text);
                        }
                        s.save_record(store::Kind::Block);
                    }
                }
                s.ask_history();
                s.pick_version(1);
            }),
            ("document", |s| {
                records_scene(s, app::Tab::Blocks);
                s.set_tab(app::Tab::Documents);
                if s.documents.is_empty() {
                    s.new_title = rune::TextEdit::new("Cedar Station design");
                    s.add_document();
                    for id in s.blocks.iter().map(|b| b.id.clone()).collect::<Vec<_>>() {
                        s.ask_add_section();
                        s.add_section(&id);
                    }
                }
                if let Some(id) = s.documents.first().map(|d| d.id.clone()) {
                    s.select_document(&id);
                }
            }),
            ("ai", |s| {
                // The confirmation only: a snapshot sends nothing.
                records_scene(s, app::Tab::Blocks);
                s.set_tab(app::Tab::Documents);
                if s.documents.is_empty() {
                    s.new_title = rune::TextEdit::new("Cedar Station design");
                    s.add_document();
                    for id in s.blocks.iter().map(|b| b.id.clone()).collect::<Vec<_>>() {
                        s.ask_add_section();
                        s.add_section(&id);
                    }
                }
                if let Some(id) = s.documents.first().map(|d| d.id.clone()) {
                    s.select_document(&id);
                }
                s.ask_ai(ai::Mode::Format);
            }),
            ("inbox", |s| {
                // Sample proposals, as an MCP client would leave them.
                records_scene(s, app::Tab::Blocks);
                if let (true, Some(root), Some(block)) = (s.proposals.is_empty(), s.root.clone(), s.blocks.first().cloned())
                    && let Ok(Some(store)) = store::Store::open_existing(&root)
                {
                    let _ = store.add_proposal("sample client", store::Action::EditBlock, Some(&block.id), &block.title, "# Night watch\n\nThe lamp burns oil for **eight** hours.\n\n- Refill at the relay tower.\n", "Six hours ended before dawn in the playtest notes.");
                    let _ = store.add_proposal("sample client", store::Action::NewTask, None, "Playtest the longer night", "Check that eight hours of oil reach dawn.", "");
                }
                s.set_tab(app::Tab::Inbox);
            }),
            ("relief", relief_scene),
            ("heights", |s| heights_scene(s, relief::Ready::Island)),
            ("heights-valley", |s| heights_scene(s, relief::Ready::Valley)),
            ("heights-mountains", |s| heights_scene(s, relief::Ready::Mountains)),
            ("heights-lines", |s| {
                heights_scene(s, relief::Ready::Mountains);
                s.relief_show(relief::COLOURS);
            }),
            ("heights-brush", |s| {
                heights_scene(s, relief::Ready::Plain);
                s.set_board_tool(board::Tool::Raise);
                s.desk.strong = true;
                for (from, to) in [([260.0, 180.0], [620.0, 260.0]), ([300.0, 240.0], [560.0, 260.0]), ([420.0, 220.0], [440.0, 240.0]), ([400.0, 220.0], [430.0, 210.0])] {
                    for _ in 0..4 {
                        s.board_hand_down(from, false);
                        s.board_hand_move(to);
                        s.board_drop(false);
                    }
                }
            }),
            ("heights-menu", |s| {
                heights_scene(s, relief::Ready::Island);
                s.toggle_menu("board-relief");
            }),
            ("heights-unity", |s| {
                heights_scene(s, relief::Ready::Island);
                s.ask_terrain();
            }),
            ("heights-unity-files", |s| {
                heights_scene(s, relief::Ready::Island);
                s.ask_terrain();
                s.terrain_files();
            }),
            ("heights-file", |s| {
                heights_scene(s, relief::Ready::Valley);
                let file = std::env::temp_dir().join("cedarhub-sample-heights.png");
                let hill = |x: u32, y: u32, cx: f32, cy: f32, r: f32| (1.0 - (x as f32 - cx).hypot(y as f32 - cy) / r).max(0.0).powi(2);
                let picture = image::GrayImage::from_fn(512, 512, |x, y| image::Luma([((hill(x, y, 180.0, 220.0, 260.0) + hill(x, y, 360.0, 300.0, 200.0) * 0.7).min(1.0) * 255.0) as u8]));
                if picture.save(&file).is_ok() {
                    s.heightmap_path(&file);
                }
            }),
            ("relief-menu", |s| {
                relief_scene(s);
                s.board_run_drop();
                s.toggle_menu("board-elements");
            }),
            ("chat", |s| chat_scene(s, "And what does he do with @Night watch in winter?")),
            ("chat-at", |s| chat_scene(s, "Where does he keep the @re")),
            ("model", |s| {
                scene(s, false, false, false);
                if let Some(file) = s.rows.iter().find(|r| !r.is_dir && model::is_model(&r.name)).map(|r| r.rel.clone()) {
                    s.open(&file);
                }
            }),
            ("media", |s| { s.set_tab(app::Tab::Media); pictures_ready(s); }),
            ("media-model", |s| {
                s.set_tab(app::Tab::Media);
                let mut dirs = vec![s.media_dir.clone()];
                dirs.extend(s.media_folders.iter().map(|f| f.rel.clone()));
                let mut found = None;
                for dir in dirs {
                    s.open_media_dir(&dir);
                    found = found.or_else(|| s.shown_media().find(|i| model::is_model(&i.name)).map(|i| i.rel.clone()));
                }
                if let Some(rel) = found {
                    s.open(&rel);
                    (s.media_view, s.tab) = (true, app::Tab::Media);
                }
            }),
            ("media-picked", |s| { s.set_tab(app::Tab::Media); s.pick_all() }),
            // The gallery once Blender has drawn its models, and the first model Blender converts.
            // The same with the models in the middle of their turn.
            ("turning", |s| {
                s.set_tab(app::Tab::Media);
                let dir = s.media_folders.iter().map(|f| f.rel.clone()).find(|d| d.ends_with("Models"));
                if let Some(dir) = dir {
                    s.open_media_dir(&dir);
                }
                turning_scene(s);
            }),
            ("models", |s| {
                s.set_tab(app::Tab::Media);
                let dir = s.media_folders.iter().map(|f| f.rel.clone()).find(|d| d.ends_with("Models"));
                if let Some(dir) = dir {
                    s.open_media_dir(&dir);
                }
                previews_scene(s);
            }),
            ("foreign", |s| {
                scene(s, false, false, false);
                if let Some(file) = s.rows.iter().find(|r| !r.is_dir && blender::converts(&r.name)).map(|r| r.rel.clone()) {
                    s.open(&file);
                    previews_scene(s);
                }
            }),
            // A confirmation with a long text and a long path, to check that it stays in its frame.
            ("confirm", |s| s.prompt = Some(app::Prompt::ToBlender(std::path::PathBuf::from("art/characters/russell/exports/a_very_long_folder_name_without_any_spaces/Russell_v0004_final_final_for_review_really.glb")))),
            ("generate", |s| {
                s.set_tab(app::Tab::Generate);
                pictures_ready(s);
                s.ask_generate(generate::What::Image);
                s.gen_via(generate::Via::Leonardo);
                s.gen_set(|job| {
                    job.leonardo.model = 0;
                    job.leonardo.complexity = Some(1);
                    job.prompt = rune::TextEdit::new("The gate of the station at night, wide shot, fog");
                });
            }),
            // A saved picture looked at inside Generate, next to the list (needs pictures in the save folder).
            ("generated", |s| {
                s.set_tab(app::Tab::Generate);
                pictures_ready(s);
                if let Some(file) = s.generated.iter().find(|i| i.kind == media::Kind::Image).map(|i| i.rel.clone()) {
                    s.media_view = true;
                    s.open(&file);
                }
            }),
            // The picture form with a card its brief names (the card is written into `<folder>`).
            ("cards", |s| {
                if s.cards.is_empty() {
                    s.set_tab(app::Tab::Blocks);
                    s.new_card();
                    if let Some(draft) = s.block_draft.as_mut() {
                        draft.title = rune::TextEdit::new("Russell");
                        draft.body = rune::TextEdit::new("Aliases: Рассел, the keeper\n\n## Appearance\nA tall man of sixty with a grey beard.\n\n## Outfit\nA navy coat, a brass lamp.\n");
                        s.save_record(store::Kind::Block);
                    }
                }
                s.set_tab(app::Tab::Generate);
                s.ask_generate(generate::What::Image);
                s.gen_via(generate::Via::Leonardo);
                s.gen_set(|job| job.brief = rune::TextEdit::new("нарисуй Расселла на пляже"));
            }),
            // The picture form with parts of the project and reference pictures, and the two pickers.
            ("sources", |s| sources_scene(s)),
            ("sources-pick", |s| { sources_scene(s); s.ask_sources(); }),
            ("refs-pick", |s| { sources_scene(s); s.gen_pick_refs(); pictures_ready(s); }),
            // A generation in work, with the indicator and what the provider last reported.
            ("waiting", |s| {
                s.set_tab(app::Tab::Generate);
                s.ask_generate(generate::What::Image);
                s.gen_via(generate::Via::Leonardo);
                s.gen_set(|job| {
                    job.prompt = rune::TextEdit::new("The gate of the station at night, wide shot, fog");
                });
                if let Some(job) = s.gen_job.as_mut() {
                    job.stage = app::GenStage::Waiting;
                }
                s.busy_frame = 5;
                generate::note("Step 2 of 3: Leonardo is drawing (asked 4 time(s), every 3 seconds).");
            }),
            ("stats", |s| {
                records_scene(s, app::Tab::Tasks);
                s.set_tab(app::Tab::Stats);
            }),
            // The project's overview.
            ("game", |s| {
                records_scene(s, app::Tab::Tasks);
                s.set_tab(app::Tab::Overview);
            }),
            ("tasks", |s| records_scene(s, app::Tab::Tasks)),
            // An open task with two subtasks and the calendar of its due date; `tags` the tag editor.
            ("calendar", |s| {
                records_scene(s, app::Tab::Tasks);
                if s.task_draft.as_ref().is_some_and(|d| s.subtasks(&d.id).next().is_none()) {
                    for title in ["Find a windy day", "Cut the takes"] {
                        s.subtask_edit = rune::TextEdit::new(title);
                        s.add_subtask();
                    }
                }
                s.open_calendar();
            }),
            // The picker of a picture for the text of the open Markdown file.
            ("picture", |s| {
                scene(s, false, false, false);
                s.ask_picture();
                pictures_ready(s);
            }),
            // The palette with a few words typed, and the link graph.
            ("palette", |s| {
                scene(s, false, false, false);
                s.ask_palette(false);
                s.palette_query = rune::TextEdit::new("lamp");
            }),
            // The dev log and the timeline, with stand-in commits and due dates.
            ("months", |s| {
                s.set_tab(app::Tab::Log);
                s.set_log_view(app::LogView::Months);
            }),
            ("commits", |s| {
                s.set_tab(app::Tab::Log);
                s.set_log_view(app::LogView::Commits);
                s.set_commit_days(None);
                let hashes: Vec<String> = s.period_commits().iter().take(3).map(|c| c.hash.clone()).collect();
                for hash in &hashes {
                    s.pick_commit(hash, false);
                }
                if let Some(hash) = hashes.get(1) {
                    s.open_commit(hash);
                }
                let started = std::time::Instant::now();
                while s.repo.is_some() && s.commit_desk.status.is_none() && started.elapsed().as_secs() < 10 {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    s.poll();
                }
            }),
            ("log", |s| {
                records_scene(s, app::Tab::Tasks);
                s.set_tab(app::Tab::Log);
                let today = s.today.clone();
                let commits: Vec<gitlog::Commit> = sample_commits().into_iter().map(|mut c| { c.day = today.clone(); c }).collect();
                (s.repo, s.commits) = (Some(std::path::PathBuf::from("Game")), commits.clone());
                if !s.log.iter().any(|d| d.date == today) {
                    s.log.insert(0, app::Day { date: today.clone(), ..Default::default() });
                }
                s.log.iter_mut().filter(|d| d.date == today).for_each(|d| d.commits = commits.clone());
            }),
            ("timeline", |s| {
                records_scene(s, app::Tab::Tasks);
                let ids: Vec<String> = s.tasks.iter().map(|t| t.id.clone()).collect();
                for (i, id) in ids.iter().enumerate() {
                    s.open_record(store::Kind::Task, id);
                    let due = s.day_of(&s.today.clone(), [9, 4, 16, 23, -3, 30][i % 6]).0;
                    if let Some(d) = s.task_draft.as_mut() {
                        d.extra = rune::TextEdit::new(due);
                    }
                    s.save_record(store::Kind::Task);
                    if i == 2 {
                        s.toggle_milestone();
                    }
                }
                s.task_draft = None;
                s.set_task_view(app::TaskView::Timeline);
            }),
            ("milestones", samples::milestones),
            ("focus", samples::focus),
            ("day", |s| { samples::focus(s); s.ask_day(); }),
            ("data", samples::data),
            ("data-cell", |s| { samples::data(s); if let (Some(r), Some(c)) = (s.sheets.rows.get(2).map(|r| r.id), s.sheets.columns.iter().find(|c| c.kind == sheets::Type::Choice).map(|c| c.id)) { s.sheets.cell = Some((r, c)); s.menu = Some("cell".into()); } }),
            ("data-column", |s| { samples::data(s); let id = s.sheets.columns.iter().find(|c| c.kind == sheets::Type::Choice).map(|c| c.id); s.ask_column(id); }),
            ("data-export", |s| { samples::data(s); s.export_sheets(); }),
            ("texts", samples::texts),
            // Writes every export of the samples, to try them in Unity.
            ("exports", |s| { samples::texts(s); for ask in [State::export_texts, State::export_sheets, State::export_talk] { ask(s); s.export_write(); } }),
            ("tool-data", |s| samples::tools(s, bench::Tool::Data)),
            ("tool-diff", |s| samples::tools(s, bench::Tool::Diff)),
            ("tool-regex", |s| samples::tools(s, bench::Tool::Regex)),
            ("tool-markdown", |s| samples::tools(s, bench::Tool::Markdown)),
            ("tool-mermaid", |s| samples::tools(s, bench::Tool::Mermaid)),
            ("tool-git", |s| samples::tools(s, bench::Tool::Git)),
            ("tool-log", |s| samples::tools(s, bench::Tool::Log)),
            ("tool-sql", |s| samples::tools(s, bench::Tool::Sql)),
            ("tool-script", |s| samples::tools(s, bench::Tool::Script)),
            ("tool-folders", |s| samples::tools(s, bench::Tool::Folders)),
            ("tool-guid", |s| samples::tools(s, bench::Tool::Guid)),
            ("tool-colour", |s| samples::tools(s, bench::Tool::Colour)),
            ("tool-gradient", |s| samples::tools(s, bench::Tool::Gradient)),
            ("tool-noise", |s| samples::tools(s, bench::Tool::Noise)),
            ("tool-atlas", |s| samples::tools(s, bench::Tool::Atlas)),
            ("tool-sheet", |s| samples::tools(s, bench::Tool::Sheet)),
            ("tool-resize", |s| samples::tools(s, bench::Tool::Resize)),
            ("tool-units", |s| samples::tools(s, bench::Tool::Units)),
            ("tool-vectors", |s| samples::tools(s, bench::Tool::Vectors)),
            ("tool-sounds", |s| samples::tools(s, bench::Tool::Sounds)),
            ("tool-rename", |s| samples::tools(s, bench::Tool::Rename)),
            ("tool-terminal", |s| samples::tools(s, bench::Tool::Terminal)),
            ("tool-http", |s| samples::tools(s, bench::Tool::Http)),
            ("tool-play", |s| samples::tools(s, bench::Tool::Play)),
            ("tool-play-wishes", |s| { samples::tools(s, bench::Tool::Play); s.play.source = rune::TextEdit::new(play::SAMPLES.last().expect("there are samples").1); s.play_run(); }),
            ("tool-shelf", |s| samples::tools(s, bench::Tool::Shelf)),
            ("tool-shelf-script", |s| { samples::tools(s, bench::Tool::Shelf); let text = macros::Lang::Shell.first(); (s.shelf.text, s.shelf.saved) = (rune::TextEdit::new(text), text.to_string()); s.shelf.pick = Some(workshop::Pick::Script("backup.sh".into())); }),
            ("tool-many", |s| { samples::tools(s, bench::Tool::Atlas); s.ask_tool_file(bench::Goes::Tool); }),
            ("tool-save", |s| { samples::tools(s, bench::Tool::Mermaid); s.ask_tool_save(); }),
            ("tool-open", |s| { samples::tools(s, bench::Tool::Data); s.ask_tool_file(bench::Goes::Tool); }),
            ("piece-files", |s| { samples::music(s, studio::View::Arrange); s.export_music(); s.export_write(); }),
            ("piece", |s| samples::music(s, studio::View::Arrange)),
            ("piece-drums", |s| { samples::music(s, studio::View::Arrange); let (p, st) = (s.music.song.parts[2].id, s.music.song.states[2].id); s.pick_cell(p, st); }),
            ("piece-mix", |s| { samples::music(s, studio::View::Mix); s.set_intensity(0.7); }),
            ("piece-cues", |s| samples::music(s, studio::View::Cues)),
            ("piece-devices", |s| { samples::music(s, studio::View::Arrange); s.ask_devices(); s.music.ports = audio::Ports { midi_out: vec!["Minilogue XD".into()], midi_in: vec!["Minilogue XD".into()], audio_in: vec![("Scarlett Solo USB".into(), 2)] }; }),
            ("piece-export", |s| { samples::music(s, studio::View::Arrange); s.export_music(); }),
            ("dialogue", |s| samples::talk(s, dialogue::View::Tree)),
            ("dialogue-graph", |s| samples::talk(s, dialogue::View::Graph)),
            ("dialogue-play", |s| samples::talk(s, dialogue::View::Play)),
            ("graph", |s| {
                scene(s, false, false, false);
                s.ask_graph();
            }),
            // An open task with the tag picker shown, as after a press on the tag field.
            ("picker", |s| {
                records_scene(s, app::Tab::Tasks);
                s.tag_picking = true;
            }),
            ("tags", |s| {
                records_scene(s, app::Tab::Tasks);
                s.open_tag_editor();
            }),
            ("board", |s| {
                records_scene(s, app::Tab::Tasks);
                if s.tags.is_empty() {
                    let samples = [("Mix the night ambience", 2, "audio"), ("Model the relay tower", 1, "art"), ("Write the first watch", 0, "design"), ("Fix the gate collider", 3, "bug")];
                    for (i, (title, moves, tag)) in samples.into_iter().enumerate() {
                        if let Some(id) = s.create_record(store::Kind::Task, title) {
                            s.open_record(store::Kind::Task, &id);
                            s.tag_edit = rune::TextEdit::new(tag);
                            s.add_tag();
                            if i == 0 {
                                s.tag_edit = rune::TextEdit::new("art");
                                s.add_tag();
                            }
                            for _ in 0..moves.min(2) {
                                s.move_task(&id, 1);
                            }
                            if moves == 3 {
                                s.move_task(&id, -1);
                                s.set_priority(&id, 3);
                            }
                        }
                    }
                }
                s.task_draft = None;
            }),
            ("blocks", |s| records_scene(s, app::Tab::Blocks)),
            // The main colours of the first picture of `<folder>`.
            ("colours", |s| {
                scene(s, false, false, false);
                if let Some(image) = s.rows.iter().find(|r| !r.is_dir && app::is_image(&r.name)).map(|r| r.rel.clone()) {
                    s.open(&image);
                    s.ask_swatches();
                }
            }),
            // A moodboard of the folder's pictures and two notes (written into `<folder>` when it has no board).
            ("boards", |s| {
                s.set_tab(app::Tab::Boards);
                if s.boards.is_empty() {
                    s.board_new = rune::TextEdit::new("Station at night");
                    s.add_board();
                    s.ask_board_picture();
                    s.prompt = None;
                    let pictures: Vec<std::path::PathBuf> = s.pictures.iter().take(5).map(|i| i.rel.clone()).collect();
                    for (i, rel) in pictures.iter().enumerate() {
                        s.board_add_picture(rel);
                        if i == 1 {
                            s.board_add_note();
                            s.desk.text = s.board_pick.map(|id| (id, rune::TextEdit::new("Cold light outside, one warm lamp inside")));
                            s.board_typed();
                            s.board_text_done();
                        }
                    }
                    s.board_add_note();
                    s.desk.text = s.board_pick.map(|id| (id, rune::TextEdit::new("Fog hides the far end of the platform")));
                    s.board_typed();
                    s.board_text_done();
                    if let Some(id) = s.board_pick {
                        s.board_move(id, 660.0, 242.0);
                    }
                    // The first two pictures docked and made larger, a text, an arrow and a ring drawn by hand.
                    let of = |s: &app::State, kind: &str| s.board_items.iter().filter(|i| i.kind == kind).map(|i| i.id).collect::<Vec<_>>();
                    if let (&[a, b, ..], &[.., note]) = (of(s, "image").as_slice(), of(s, "note").as_slice()) {
                        s.board_pick_only(Some(a));
                        s.board_press(b, true);
                        s.board_grow(5.0);
                        s.board_line_up(true);
                        s.board_move(of(s, "note")[0], 22.0, 286.0);
                        s.board_pick_only(Some(note));
                        s.board_press(a, true);
                        s.board_join();
                        s.board_add_text();
                        s.desk.text = s.board_pick.map(|id| (id, rune::TextEdit::new("The way in: the lamp leads the eye")));
                        s.board_typed();
                        s.board_text_done();
                        if let Some(id) = s.board_pick {
                            s.board_move(id, 308.0, 330.0);
                        }
                        s.set_board_color(3);
                        s.set_board_tool(board::Tool::Brush);
                        s.board_hand_down([250.0, 90.0], false);
                        for n in 1..=40 {
                            let turn = n as f32 / 40.0 * std::f32::consts::TAU;
                            s.board_hand_move([190.0 + 60.0 * turn.cos(), 90.0 + 44.0 * turn.sin()]);
                        }
                        s.board_drop(false);
                        // A container around the two pictures, with a subtitle, and two shapes.
                        s.set_board_tool(board::Tool::Move);
                        s.set_board_color(0);
                        s.board_pick_only(Some(a));
                        s.board_press(b, true);
                        let moved = s.board_moving();
                        for _ in 0..2 {
                            s.board_nudge(0.0, 1.0);
                        }
                        debug_assert_eq!(moved.len(), 2);
                        s.board_add_container();
                        s.set_board_color(2);
                        s.desk.text = s.board_pick.map(|id| (id, rune::TextEdit::new("The way to the station")));
                        s.board_typed();
                        s.board_text_done();
                        for (tool, from, to, color, words) in [(board::Tool::Ellipse, [550.0, 396.0], [726.0, 484.0], 5, "Gate"), (board::Tool::Diamond, [770.0, 385.0], [946.0, 495.0], 1, "Open?")] {
                            s.board_pick_only(None);
                            s.set_board_color(color);
                            s.set_board_tool(tool);
                            s.board_hand_down(from, false);
                            s.board_hand_move(to);
                            s.board_drop(false);
                            s.desk.text = s.board_pick.map(|id| (id, rune::TextEdit::new(words)));
                            s.board_typed();
                            s.board_text_done();
                        }
                        s.board_set_text(|i| i.look = 0);
                    }
                }
                for item in s.board_items.clone().iter().filter(|i| i.kind == "image") {
                    let [_, _, w, h] = s.board_rect(item);
                    if let Some(image) = s.board_image(std::path::Path::new(&item.target), w.max(h), 2.0) {
                        let _ = image.wait();
                    }
                }
                pictures_ready(s);
            }),
            // A world map of five places joined by paths (written into `<folder>` when it has no map).
            ("map", |s| {
                s.set_tab(app::Tab::Maps);
                if s.boards.is_empty() {
                    s.board_new = rune::TextEdit::new("Cedar Station");
                    s.add_board();
                    let places = [("Gate", 44.0, 198.0), ("Yard", 330.0, 198.0), ("Watch tower", 330.0, 22.0), ("Lamp room", 616.0, 22.0), ("Cedar trail", 616.0, 330.0)];
                    let mut ids = Vec::new();
                    for (name, x, y) in places {
                        s.board_place = rune::TextEdit::new(name);
                        s.board_add_place();
                        if let Some(id) = s.board_pick {
                            s.board_move(id, x, y);
                            ids.push(id);
                        }
                    }
                    for (a, b) in [(0, 1), (1, 2), (2, 3), (1, 4)] {
                        if let (Some(a), Some(b)) = (ids.get(a), ids.get(b)) {
                            s.board_pick = Some(*a);
                            s.board_path();
                            s.board_pick(*b);
                        }
                    }
                    s.board_add_note();
                    s.desk.text = s.board_pick.map(|id| (id, rune::TextEdit::new("The trail floods in spring")));
                    s.board_typed();
                    s.board_text_done();
                    if let Some(id) = s.board_pick {
                        s.board_move(id, 902.0, 330.0);
                    }
                    // The heights a window measures in its first frame; a picture has only that one.
                    for (n, id) in ids.iter().enumerate() {
                        s.desk.heights.insert(*id, if n == 3 { 98.0 } else { 63.0 });
                    }
                    // What the places are, what the paths are, and one path open.
                    for (n, mark) in [(0, 1), (1, 2), (2, 5), (3, 4)] {
                        s.board_pick_only(ids.get(n).copied());
                        s.board_mark(mark);
                        s.set_board_color(n as i64 + 1);
                    }
                    for (ends, name, way, look) in [((0, 1), "Main road", 0, 0), ((1, 2), "Ladder", 1, 1), ((2, 3), "", 0, 0)] {
                        if let (Some(a), Some(b)) = (ids.get(ends.0), ids.get(ends.1)) {
                            s.board_pick_path((*a.min(b), *a.max(b)));
                            if let Some((_, text)) = &mut s.desk.path {
                                *text = rune::TextEdit::new(name);
                            }
                            s.board_set_path(|e| (e.way, e.look) = (way, look));
                        }
                    }
                    s.board_place = rune::TextEdit::new("Old pier");
                    s.board_add_place();
                    if let Some(id) = s.board_pick {
                        s.board_move(id, 44.0, 484.0);
                    }
                    if let (Some(a), Some(b)) = (ids.get(1), ids.get(2)) {
                        s.board_pick_path((*a.min(b), *a.max(b)));
                    }
                }
            }),
            // A world map of ways, land and marks, and the resources they name (written into
            // `<folder>` when it has no resources).
            ("tilt", |s| tilt_scene(s, Some(relief::Ready::Island))),
            ("tilt-valley", |s| tilt_scene(s, Some(relief::Ready::Valley))),
            ("tilt-plain", |s| tilt_scene(s, None)),
            ("tilt-near", |s| {
                tilt_scene(s, Some(relief::Ready::Island));
                s.tilt_view(|v| tilt::View { at: [3200.0, 2150.0], zoom: 4.0, yaw: 0.5, ..v });
            }),
            ("tilt-height", |s| {
                tilt_scene(s, Some(relief::Ready::Island));
                s.tilt_toggle();
                let id = s.board_items.iter().find(|i| i.body == "Radio house").map(|i| i.id);
                s.board_pick_only(id);
            }),
            ("tilt-place", |s| {
                tilt_scene(s, Some(relief::Ready::Island));
                s.tilt_toggle();
                let id = s.board_items.iter().find(|i| i.kind == "block").map(|i| i.id);
                s.board_pick_only(id);
            }),
            ("elements", |s| elements_scene(s)),
            ("resources", |s| {
                elements_scene(s);
                s.set_tab(app::Tab::Resources);
            }),
            ("new-task", |s| {
                s.set_tab(app::Tab::Tasks);
                s.ask_new_task(Some("doing"), None);
                s.new_task.title = rune::TextEdit::new("Lamp goes out when the oil is gone");
                s.new_task.notes = rune::TextEdit::new("The flame gets smaller over the last **ten** seconds.");
                s.new_task.due = rune::TextEdit::new("2026-12-18");
                s.new_task.priority = 2;
                s.new_task_tag("gameplay");
            }),
            ("new-task-calendar", |s| {
                s.set_tab(app::Tab::Tasks);
                s.ask_new_task(None, None);
                s.open_calendar();
            }),
            ("duck", |s| {
                s.set_tab(app::Tab::Tasks);
                s.duck = rune::TextEdit::new("I want a fog that hides the gate until the lamp is lit, and the lamp should burn oil the player has to find");
                s.ask_duck();
            }),
            // Blocks in categories, one folded, with Review and Final marked, and the page of a
            // category open (written into `<folder>` when it has no blocks).
            ("categories", categories_scene),
            ("category-menu", |s| {
                categories_scene(s);
                s.toggle_group_menu("mechanics");
            }),
            ("image", |s| {
                scene(s, false, false, false);
                if let Some(image) = s.rows.iter().find(|r| !r.is_dir && app::is_image(&r.name)).map(|r| r.rel.clone()) {
                    s.open(&image);
                }
            }),
        ],
        setup: Some(|s, waker| {
            s.set_waker(waker);
            s.rig = Box::new(audio::Devices::default());
        }),
        // Background answers (an AI reply, a Keychain lookup) land here.
        poll: Some(|s, now, tx| {
            let changed = s.poll();
            // A timer moved the screenshots on: nothing in the window asked for it, so the
            // commit is told to play the change.
            if std::mem::take(&mut s.game_moved) {
                tx.animated();
            }
            // A thing held at the edge of the window goes on over the board.
            let pulled = s.desk.pulling;
            if pulled {
                s.board_held(tx);
            }
            if let Some(next) = s.turn_tick() {
                tx.wake_after(next);
            }
            if s.tab == app::Tab::Music && std::mem::take(&mut s.music.home) {
                ui::show_notes(s, tx);
            }
            let (beat, next) = s.music_tick();
            if let Some(next) = next {
                tx.wake_after(next);
            }
            let (second, next) = s.focus_tick();
            if let Some(next) = next {
                tx.wake_after(next);
            }
            let (kept, next) = s.safety_tick();
            if let Some(next) = next {
                tx.wake_after(next);
            }
            let (step, next) = s.macro_tick(tx);
            if let Some(next) = next {
                tx.wake_after(next);
            }
            let played = s.play.run.as_ref().is_some_and(|r| r.script.poll(now, tx));
            changed | pulled | beat | second | kept | step | played
        }),
        ..AppSpec::new("CedarHub", WINDOW_SIZE, init, ui::view::view)
    };
    // The window opens on the left half of its screen (user request 2026-12-04).
    App::new(spec)
        .on_ready(half_screen)
        .on_placement(|_, placement, _| {
            half_screen_placed(&placement);
            false
        })
        .on_key_capture(ui::view::on_key_capture)
        .on_close_request(|s, tx| {
            if s.dirty() {
                s.request(Intent::Close, tx);
                CloseResponse::Defer
            } else {
                s.settle();
                s.let_go();
                CloseResponse::Close
            }
        })
        .on_quit_request(|s, tx| {
            if s.dirty() {
                s.request(Intent::Quit, tx);
                QuitResponse::Defer
            } else {
                s.settle();
                s.let_go();
                QuitResponse::Quit
            }
        })
}
