//! CedarHub: a desktop project manager for making Cedar Station.
//!
//! `workspace` and `settings` are the core (no UI); `app` holds the state and actions;
//! `ui` draws it with Rune.

#![forbid(unsafe_code)]

pub mod app;
pub mod markdown;
pub mod settings;
pub mod ui;
pub mod workspace;

use rune::{App, AppSpec, CloseResponse, QuitResponse};

use app::{Intent, State};

/// Logical window size; the OS window scale (1 or 2 on macOS) maps it to device pixels.
pub const WINDOW_SIZE: (f32, f32) = (1280.0, 800.0);

fn init() -> State {
    let path = settings::default_path();
    let settings = path.as_deref().map(settings::Settings::load).unwrap_or_default();
    // `cedarhub [FOLDER]` opens that folder instead of the last one.
    let root = rune::extra_args().first().map(std::path::PathBuf::from);
    let mut state = State::new(settings, path, root);
    // Delete moves entries to the Trash, where they can be put back.
    state.delete = workspace::Delete::Trash;
    state
}

/// Headless snapshot scenes (`--snap out.png --scene dirty`): the first text file of the open root,
/// optionally edited, with the unsaved-changes prompt or with the settings dialog.
fn scene(s: &mut State, edit: bool, prompt: bool, settings: bool) {
    s.settings_open = settings;
    while let Some(dir) = s.rows.iter().find(|r| r.is_dir && !r.open).map(|r| r.rel.clone()) {
        s.set_dir_open(&dir, true);
    }
    let Some(file) = s.rows.iter().find(|r| !r.is_dir && !app::is_image(&r.name)).map(|r| r.rel.clone()) else { return };
    s.open(&file);
    if let (true, Some(doc)) = (edit, s.doc.as_mut()) {
        doc.edit.insert("Also the gate. ");
    }
    if prompt {
        s.prompt = Some(app::Prompt::Unsaved(Intent::Close));
    }
}

/// The app without its state: tests give it a state with [`App::init`].
pub fn build() -> App<State> {
    let spec = AppSpec::<State> {
        fonts: &[ui::theme::FONT],
        families: (ui::theme::FAMILY, ui::theme::FAMILY),
        min_size: Some((960.0, 600.0)),
        scenes: &[
            ("doc", |s| scene(s, false, false, false)),
            ("dirty", |s| scene(s, true, false, false)),
            ("prompt", |s| scene(s, true, true, false)),
            ("settings", |s| scene(s, false, false, true)),
            ("rename", |s| {
                scene(s, false, false, false);
                s.selected = s.doc.as_ref().map(|d| d.rel.clone());
                s.ask_rename();
            }),
            ("image", |s| {
                scene(s, false, false, false);
                if let Some(image) = s.rows.iter().find(|r| !r.is_dir && app::is_image(&r.name)).map(|r| r.rel.clone()) {
                    s.open(&image);
                }
            }),
        ],
        ..AppSpec::new("CedarHub", WINDOW_SIZE, init, ui::view::view)
    };
    App::new(spec)
        .on_key_capture(ui::view::on_key_capture)
        .on_close_request(|s, tx| {
            if s.dirty() {
                s.request(Intent::Close, tx);
                CloseResponse::Defer
            } else {
                CloseResponse::Close
            }
        })
        .on_quit_request(|s, tx| {
            if s.dirty() {
                s.request(Intent::Quit, tx);
                QuitResponse::Defer
            } else {
                QuitResponse::Quit
            }
        })
}
