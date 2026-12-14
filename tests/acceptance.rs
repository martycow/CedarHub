//! Acceptance tests (docs/PLAN.md, Stage 1 and Stage 2), driven headlessly against a temp fixture.

use std::fs;
use std::path::{Path, PathBuf};

use cedarhub::app::{Intent, NameOp, Notice, Prompt, State, Tab};
use cedarhub::store::{Kind, Store};
use cedarhub::settings::{Settings, Smoothing};
use cedarhub::ui::view::path_key;
use rune::{Env, FontSmoothing, Ime, Key, KeyEvent, Mods, Runtime};

struct Fixture {
    tmp: tempfile::TempDir,
    rt: Runtime<State>,
}

impl Fixture {
    fn root(&self) -> PathBuf {
        self.tmp.path().join("project")
    }
    fn settings(&self) -> PathBuf {
        self.tmp.path().join("config/settings.toml")
    }
    fn disk(&self, rel: &str) -> String {
        fs::read_to_string(self.root().join(rel)).unwrap()
    }
    /// A press on `key`; a command that stands in a menu has its menu opened first.
    fn click(&mut self, key: &str) {
        if self.rt.find(key).is_none() {
            self.open_menu_of(key);
        }
        self.press(key);
    }
    fn open_menu_of(&mut self, key: &str) {
        let starts = |heads: &[&str]| heads.iter().any(|h| key.starts_with(h));
        let menu = if starts(&["text-ai:", "block-ai", "block-picture"]) {
            "ai-text"
        } else if starts(&["wrap", "beautify", "diagrams", "doc-", "record-delete"]) {
            "text-more"
        } else if starts(&["tree-"]) {
            "tree-more"
        } else if starts(&["block-sort:", "block-presets", "block-card"]) {
            "block-sort"
        } else if starts(&["asset-"]) {
            "asset-more"
        } else if starts(&["media-sort:"]) {
            "media-sort"
        } else if starts(&["media-stars:"]) {
            "media-stars"
        } else if starts(&["board-size:", "board-move:", "board-row", "board-column", "board-join", "board-front", "board-back"]) {
            "board-arrange"
        } else if starts(&["board-names", "board-grid", "board-rename", "board-delete"]) {
            "board-more"
        } else if starts(&["board-relief:"]) {
            "board-relief"
        } else if starts(&["board-element:"]) {
            "board-elements"
        } else if starts(&["board-tool:"]) {
            "board-shapes"
        } else if starts(&["document-ai-", "document-picture"]) {
            "document-ai"
        } else if starts(&["document-rename", "document-delete"]) {
            "document-more"
        } else if starts(&["project-new", "project-open"]) {
            "project"
        } else if starts(&["goal-pick:"]) {
            "task-goal"
        } else if starts(&["sheet-preset:", "sheet-add"]) {
            "sheet-new"
        } else if starts(&["sheet-rename", "sheet-delete"]) {
            "sheet-more"
        } else if starts(&["talk-rename", "talk-delete"]) {
            "talk-more"
        } else if starts(&["speaker:"]) {
            "talk-speaker"
        } else if starts(&["texts-ai:"]) {
            "texts-ai"
        } else if starts(&["tool-turn:"]) {
            "tool-turn"
        } else if starts(&["web-method:"]) {
            "web-method"
        } else if starts(&["web-as:"]) {
            "web-as"
        } else if starts(&["play-sample:", "play-own:"]) {
            "play-open"
        } else if starts(&["shelf-new:"]) {
            "shelf-new"
        } else if starts(&["tool-gradient:"]) {
            "tool-gradients"
        } else if starts(&["tool-log-file", "tool-log:"]) {
            "tool-logs"
        } else if starts(&["tool-template:"]) {
            "tool-template"
        } else if starts(&["tool-commit:"]) {
            "tool-commit"
        } else if starts(&["status:"]) {
            "block-status"
        } else {
            return;
        };
        self.press(&format!("menu:{menu}"));
        assert!(self.rt.find(key).is_some(), "{key} is in the menu {menu}");
    }
    fn press(&mut self, key: &str) {
        let (x, y) = self.rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        // Advance the virtual clock so the next click is a new click and layout has settled.
        self.rt.frame(0.5);
        self.rt.frame(0.5);
    }
    /// A press on something of the generation form that may have to be scrolled to first.
    fn form_click(&mut self, key: &str) {
        let ((cx, cy), (_, y)) = (self.rt.find("gen-options-scroll").unwrap(), self.rt.find(key).unwrap_or_else(|| panic!("{key} is on the form")));
        self.rt.wheel_xy(cx, cy, 0.0, cy - y);
        self.rt.frame(0.5);
        self.click(key);
    }
    fn click_path(&mut self, rel: &str) {
        self.click(&path_key("tree", Path::new(rel)));
    }
    fn type_text(&mut self, text: &str) {
        self.click("editor");
        self.rt.ime(Ime::Commit(text.to_string()));
        self.rt.frame(0.0);
    }
    /// Replaces the selected text of the focused field.
    fn enter(&mut self, text: &str) {
        self.rt.ime(Ime::Commit(text.to_string()));
        self.rt.frame(0.0);
    }
    fn cmd(&mut self, c: char) {
        self.rt.key(KeyEvent { key: Key::Command(c), mods: Mods { cmd: true, ..Mods::default() } });
        self.rt.frame(0.0);
    }
    fn open_relay(&mut self) {
        self.click_path("notes");
        self.click_path("notes/relay.md");
    }
    fn doc_text(&self) -> String {
        self.rt.state.doc.as_ref().expect("a document is open").edit.text.clone()
    }
    /// Opens a tool; the lower ones stand below the fold of their list.
    fn tool(&mut self, tool: cedarhub::bench::Tool) {
        self.rt.update(|s, _| s.open_tool(tool));
        self.rt.frame(0.1);
    }
    fn press_return(&mut self) {
        self.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        self.rt.frame(0.1);
    }
    /// Runs frames until background work has landed its answer.
    fn settle(&mut self, what: &str, done: impl Fn(&State) -> bool) {
        for _ in 0..400 {
            self.rt.frame(0.05);
            if done(&self.rt.state) {
                self.rt.frame(0.05);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("timed out waiting for {what}");
    }
    /// Nothing generated was saved: the usual folder is empty.
    fn saved_none(&self) -> bool {
        fs::read_dir(self.root().join("PreProduction/Concept")).unwrap().next().is_none()
    }
    fn error(&self) -> Option<String> {
        match &self.rt.state.notice {
            Some(Notice::Error(e)) => Some(e.clone()),
            _ => None,
        }
    }
}

fn fixture() -> Fixture {
    fixture_at(cedarhub::WINDOW_SIZE, 2.0)
}

fn fixture_at(size: (f32, f32), scale: f32) -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("project");
    fs::create_dir_all(root.join("notes")).unwrap();
    // The project spells one of the folders every project has in its own way.
    fs::create_dir_all(root.join("art")).unwrap();
    fs::write(root.join("notes/relay.md"), "# Relay\n").unwrap();
    fs::write(root.join("other.txt"), "other").unwrap();
    fs::write(root.join("win.txt"), "a\r\nb\r\n").unwrap();
    fs::write(root.join("blob.bin"), [0xff, 0xfe, 0x00]).unwrap();
    fs::write(tmp.path().join("secret.txt"), "secret").unwrap();
    let (settings, project) = (tmp.path().join("config/settings.toml"), root.clone());
    let mut rt = cedarhub::build()
        .init(move || State::new(Settings::default(), Some(settings), Some(project)))
        .headless_runtime(size, Env::new(true, scale));
    // No test reaches a real provider: a model list comes from a stand-in or not at all.
    rt.state.models_runner = |_, _| Err("no network in tests".to_string());
    // Nor the Blender of this computer.
    rt.state.blender = None;
    // Nor its synth and its sound card.
    rt.state.rig = Box::new(cedarhub::audio::Silent);
    // Nor the web.
    rt.state.web_send = |_| Err("no network in tests".to_string());
    // Nor the user's own shell, which would write into its history.
    rt.state.terms.shell = ["/usr/bin/env", "-i", "PS1=ready> ", "HISTFILE=/dev/null", "/bin/sh"].map(String::from).to_vec();
    // Nor the real Unity relay.
    rt.state.unity_lister = |_, _| Err("no Unity in tests".to_string());
    rt.state.unity_caller = |_, _, _, _| Err("no Unity in tests".to_string());
    rt.frame(0.0);
    Fixture { tmp, rt }
}

#[test]
fn tree_shows_the_chosen_root_and_expands_folders() {
    let mut f = fixture();
    let names: Vec<_> = f.rt.state.rows.iter().map(|r| r.name.clone()).collect();
    assert_eq!(names, ["art", "Docs", "Game", "notes", "PreProduction", "Screenshots", "blob.bin", "other.txt", "win.txt"]);
    assert!(f.rt.find(&path_key("tree", Path::new("notes/relay.md"))).is_none());
    f.click_path("notes");
    assert!(f.rt.find(&path_key("tree", Path::new("notes/relay.md"))).is_some());
    f.click_path("notes");
    assert!(f.rt.find(&path_key("tree", Path::new("notes/relay.md"))).is_none());
    // The chosen root is remembered for the next launch.
    assert_eq!(Settings::load(&f.settings()).last_root, Some(fs::canonicalize(f.root()).unwrap()));
}

#[test]
fn edits_reach_disk_only_on_explicit_save() {
    let mut f = fixture();
    f.open_relay();
    assert_eq!(f.doc_text(), "# Relay\n");
    f.type_text("X");
    assert!(f.rt.state.dirty());
    assert!(f.doc_text().contains('X'));
    assert_eq!(f.disk("notes/relay.md"), "# Relay\n", "typing must not write");

    f.cmd('s');
    assert!(!f.rt.state.dirty());
    assert_eq!(f.disk("notes/relay.md"), f.doc_text());

    f.type_text("Y");
    f.click("save");
    assert!(!f.rt.state.dirty());
    assert_eq!(f.disk("notes/relay.md"), f.doc_text());
}

#[test]
fn switching_files_with_unsaved_changes_asks_first() {
    let mut f = fixture();
    f.open_relay();
    f.type_text("X");
    let edited = f.doc_text();

    f.click_path("other.txt");
    assert_eq!(f.rt.state.prompt, Some(Prompt::Unsaved(Intent::Open("other.txt".into()))));
    assert!(f.rt.find("prompt").is_some(), "the prompt is on screen");
    f.click("prompt-cancel");
    assert_eq!(f.rt.state.prompt, None);
    assert_eq!(f.doc_text(), edited, "Cancel keeps the edits");

    f.click_path("other.txt");
    f.click("prompt-save");
    assert_eq!(f.disk("notes/relay.md"), edited);
    assert_eq!(f.doc_text(), "other");

    f.type_text("Z");
    f.click_path("notes/relay.md");
    f.click("prompt-discard");
    assert_eq!(f.doc_text(), edited);
    assert_eq!(f.disk("other.txt"), "other", "Discard must not write");
}

#[test]
fn closing_or_changing_root_with_unsaved_changes_asks_first() {
    let mut f = fixture();
    f.open_relay();
    f.type_text("X");
    for intent in [Intent::Close, Intent::Quit, Intent::ChooseRoot] {
        let asked = intent.clone();
        f.rt.update(move |s, tx| s.request(asked, tx));
        f.rt.frame(0.0);
        assert_eq!(f.rt.state.prompt, Some(Prompt::Unsaved(intent)));
        f.click("prompt-cancel");
        assert!(f.rt.state.dirty());
    }
    f.cmd('o');
    assert_eq!(f.rt.state.prompt, Some(Prompt::Unsaved(Intent::ChooseRoot)));
}

#[test]
fn read_errors_are_visible_and_keep_the_document() {
    let mut f = fixture();
    f.open_relay();
    f.click_path("blob.bin");
    assert!(f.error().unwrap().contains("not UTF-8"));
    assert!(f.rt.find("notice-error").is_some(), "the error is on screen");
    assert_eq!(f.doc_text(), "# Relay\n");
}

#[cfg(unix)]
#[test]
fn write_errors_are_visible_and_keep_the_edits() {
    use std::os::unix::fs::PermissionsExt;
    let mut f = fixture();
    f.open_relay();
    f.type_text("X");
    let file = f.root().join("notes/relay.md");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
    f.cmd('s');
    assert!(f.error().unwrap().contains("Cannot save"));
    assert!(f.rt.find("notice-error").is_some());
    assert!(f.rt.state.dirty(), "a failed save keeps the edits");
    assert_eq!(f.disk("notes/relay.md"), "# Relay\n");
}

#[cfg(unix)]
#[test]
fn symlinks_out_of_the_root_cannot_be_opened_or_written() {
    let mut f = fixture();
    let secret = f.tmp.path().join("secret.txt");
    std::os::unix::fs::symlink(&secret, f.root().join("link.txt")).unwrap();
    f.rt.update(|s, _| s.rebuild_rows());
    f.rt.frame(0.0);
    f.click_path("link.txt");
    assert!(f.error().unwrap().contains("outside the project root"));
    assert!(f.rt.state.doc.is_none());

    // A file that turns into an escaping link after it was opened is not written either.
    f.click_path("other.txt");
    f.type_text("X");
    fs::remove_file(f.root().join("other.txt")).unwrap();
    std::os::unix::fs::symlink(&secret, f.root().join("other.txt")).unwrap();
    f.cmd('s');
    assert!(f.error().unwrap().contains("outside the project root"));
    assert_eq!(fs::read_to_string(&secret).unwrap(), "secret");
}

#[test]
fn a_file_changed_on_disk_is_not_overwritten_silently() {
    let mut f = fixture();
    f.open_relay();
    f.type_text("X");
    let edited = f.doc_text();
    fs::write(f.root().join("notes/relay.md"), "theirs").unwrap();

    f.cmd('s');
    assert_eq!(f.rt.state.prompt, Some(Prompt::Conflict));
    assert_eq!(f.disk("notes/relay.md"), "theirs");
    f.click("prompt-cancel");
    assert_eq!(f.doc_text(), edited);

    f.cmd('s');
    f.click("prompt-overwrite");
    assert_eq!(f.disk("notes/relay.md"), edited);
    assert!(!f.rt.state.dirty());

    f.type_text("Y");
    fs::write(f.root().join("notes/relay.md"), "theirs again").unwrap();
    f.cmd('s');
    f.click("prompt-reload");
    assert_eq!(f.doc_text(), "theirs again");
}

#[test]
fn crlf_line_ends_survive_a_save() {
    let mut f = fixture();
    f.click_path("win.txt");
    assert_eq!(f.doc_text(), "a\nb\n");
    assert!(!f.rt.state.dirty());
    f.type_text("X");
    f.cmd('s');
    let disk = f.disk("win.txt");
    assert!(disk.contains('X') && disk.matches("\r\n").count() == 2 && !disk.replace("\r\n", "").contains('\n'), "{disk:?}");
}

#[test]
fn font_smoothing_is_off_by_default_applies_and_persists() {
    let mut f = fixture();
    assert_eq!(f.rt.state.settings.font_smoothing, Smoothing::Off);
    assert!(f.rt.find("smoothing:hinted").is_none(), "the modes live in the settings dialog");
    f.click("settings");
    f.click("smoothing:hinted");
    assert_eq!(f.rt.font_smoothing(), FontSmoothing::Hinted);
    assert_eq!(Settings::load(&f.settings()).font_smoothing, Smoothing::Hinted);
    f.click("smoothing:default");
    assert_eq!(f.rt.font_smoothing(), FontSmoothing::default());
    assert_eq!(Settings::load(&f.settings()).font_smoothing, Smoothing::Default);
    f.click("smoothing:off");
    assert_eq!(f.rt.font_smoothing(), FontSmoothing::Off);
    assert_eq!(Settings::load(&f.settings()).font_smoothing, Smoothing::Off);
    f.click("settings-close");
    assert!(f.rt.find("settings-dialog").is_none());
}

#[test]
fn top_bar_starts_after_the_window_buttons() {
    let mut f = fixture();
    let free = f.rt.find("logo-icon").unwrap().0;
    f.rt.set_titlebar_inset(78.0);
    f.rt.frame(0.0);
    // `find` gives the centre of the 28 pt logo.
    let (x, _) = f.rt.find("logo-icon").unwrap();
    assert!(x > free && x - 14.0 > 78.0, "the logo starts right of the macOS window buttons: {x}");
}

#[test]
fn heading_sizes_change_within_limits_and_persist() {
    use cedarhub::settings::{H1_STEPS, H2_STEPS};
    let mut f = fixture();
    f.open_relay();
    f.click("settings");
    f.click("settings-page:editor");
    f.click("h1-inc");
    f.click("h2-dec");
    assert_eq!((f.rt.state.settings.h1_steps, f.rt.state.settings.h2_steps), (H1_STEPS.default + 1, H2_STEPS.default - 1));
    let saved = Settings::load(&f.settings());
    assert_eq!((saved.h1_steps, saved.h2_steps), (H1_STEPS.default + 1, H2_STEPS.default - 1));
    for _ in 0..12 {
        f.click("h1-inc");
        f.click("h2-dec");
    }
    assert_eq!((f.rt.state.settings.h1_steps, f.rt.state.settings.h2_steps), (H1_STEPS.max, H2_STEPS.min));
    assert_eq!(f.doc_text(), "# Relay\n", "heading sizes are display only");
    assert!(!f.rt.state.dirty());
}

#[test]
fn project_tree_resizes_within_limits() {
    use cedarhub::settings::TREE_WIDTH;
    let mut f = fixture();
    let drag = |f: &mut Fixture, dx: f32| {
        let (x, y) = f.rt.find("tree-resize").unwrap();
        f.rt.pointer_down(x, y);
        f.rt.pointer_move(x + dx / 2.0, y);
        f.rt.pointer_move(x + dx, y);
        f.rt.pointer_up(x + dx, y);
        f.rt.frame(0.5);
        f.rt.frame(0.5);
    };
    drag(&mut f, 80.0);
    assert_eq!(f.rt.state.settings.tree_width, TREE_WIDTH.default + 80);
    assert_eq!(Settings::load(&f.settings()).tree_width, TREE_WIDTH.default + 80);
    drag(&mut f, 2000.0);
    assert_eq!(f.rt.state.settings.tree_width, TREE_WIDTH.max);
    drag(&mut f, -2000.0);
    assert_eq!(f.rt.state.settings.tree_width, TREE_WIDTH.min);
    assert_eq!(Settings::load(&f.settings()).tree_width, TREE_WIDTH.min);

    // The grip also works from the keyboard.
    f.rt.update(|_, tx| tx.focus("tree-resize", true));
    f.rt.frame(0.0);
    f.rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
    f.rt.frame(0.0);
    assert_eq!(f.rt.state.settings.tree_width, TREE_WIDTH.min + 22);
}

#[test]
fn formatting_toolbar_edits_the_selection_and_only_for_markdown() {
    let mut f = fixture();
    fs::write(f.root().join("notes/relay.md"), "wind\n").unwrap();
    f.open_relay();
    assert!(f.rt.find("format-bar").is_some() && f.rt.find("format:bold").is_some(), "the toolbar stands over a Markdown text");
    f.click("editor");
    f.rt.update(|s, _| s.doc.as_mut().unwrap().edit.set_selection(0, 4));
    f.rt.frame(0.0);
    f.click("format:bold");
    assert_eq!(f.doc_text(), "**wind**\n");
    // The editor keeps the focus, so typing replaces the still selected word.
    f.rt.ime(Ime::Commit("gale".to_string()));
    f.rt.frame(0.0);
    assert_eq!(f.doc_text(), "**gale**\n");
    f.click("format:h2");
    assert_eq!(f.doc_text(), "## **gale**\n");
    f.click("format:h1");
    assert_eq!(f.doc_text(), "# **gale**\n");
    f.click("format:bullet");
    assert_eq!(f.doc_text(), "- # **gale**\n");
    f.click("format:bullet");
    f.click("format:h1");
    f.rt.update(|s, _| s.doc.as_mut().unwrap().edit.set_selection(2, 6));
    f.cmd('b');
    f.cmd('i');
    assert_eq!(f.doc_text(), "*gale*\n");
    assert!(f.rt.state.dirty());
    assert_eq!(f.disk("notes/relay.md"), "wind\n", "formatting writes nothing before Save");

    f.rt.update(|s, _| s.open(Path::new("other.txt")));
    f.rt.frame(0.0);
    assert!(f.rt.find("format:bold").is_none(), "plain text has no formatting buttons");
    f.cmd('b');
    assert_eq!(f.doc_text(), "other");
}

#[test]
fn beautify_aligns_tables_as_one_undoable_edit() {
    let mut f = fixture();
    let shift_f = KeyEvent { key: Key::Command('f'), mods: Mods { cmd: true, shift: true, ..Mods::default() } };
    let src = "# Crew\n\n\n|Name|HP|\n|---|--:|\n|Ada|7|\n";
    let tidy = "# Crew\n\n| Name |  HP |\n| ---- | --: |\n| Ada  |   7 |\n";
    fs::write(f.root().join("notes/relay.md"), src).unwrap();
    f.open_relay();
    f.click("editor");
    f.click("beautify");
    assert_eq!(f.doc_text(), tidy);
    assert_eq!(f.disk("notes/relay.md"), src, "Beautify writes nothing before Save");
    assert_eq!(f.rt.state.history().0, 1);
    f.click("beautify");
    assert_eq!(f.rt.state.history().0, 1, "a tidy text is left alone");
    f.cmd('z');
    assert_eq!(f.doc_text(), src);
    f.rt.key(shift_f.clone());
    f.rt.frame(0.0);
    assert_eq!(f.doc_text(), tidy);

    f.rt.update(|s, _| s.open(Path::new("other.txt")));
    f.rt.frame(0.0);
    assert!(f.rt.find("beautify").is_none());
    f.rt.key(shift_f);
    f.rt.frame(0.0);
    assert_eq!(f.doc_text(), "other");
}

#[test]
fn tree_is_reachable_from_the_keyboard() {
    let mut f = fixture();
    let key = |k: Key| KeyEvent { key: k, mods: Mods::default() };
    f.rt.update(|_, tx| tx.focus(path_key("tree", Path::new("notes")), true));
    f.rt.frame(0.0);
    f.rt.key(key(Key::Right));
    f.rt.frame(0.0);
    assert!(f.rt.state.rows.iter().any(|r| r.rel == Path::new("notes/relay.md")), "Right opens a folder");
    f.rt.key(key(Key::Down));
    f.rt.frame(0.0);
    f.rt.key(key(Key::Enter));
    f.rt.frame(0.0);
    assert_eq!(f.doc_text(), "# Relay\n", "Down then Return opens the file");
}

#[test]
fn live_preview_styles_markdown_without_changing_the_source() {
    let mut f = fixture();
    let source = "# Relay\n\n- wind in the **guy wires**\n- run `cargo test`\n\n![tower](art/tower.png)\n\n> quote\n";
    fs::write(f.root().join("notes/relay.md"), source).unwrap();
    f.open_relay();
    assert!(f.rt.find("live-preview").is_some(), "Markdown files show the live preview indicator");
    assert_eq!(f.doc_text(), source, "the editor holds the raw source");
    assert!(!f.rt.state.dirty(), "decorations do not make the document dirty");

    f.type_text("X");
    f.rt.key(KeyEvent { key: Key::Backspace, mods: Mods::default() });
    f.rt.frame(0.0);
    assert_eq!(f.doc_text(), source, "typing and deleting leaves the source intact");
    f.type_text("X");
    f.cmd('s');
    let disk = f.disk("notes/relay.md");
    assert_eq!(disk, f.doc_text());
    assert_eq!(disk.replacen('X', "", 1), source, "Save writes the source plus the typed character only");

    f.click_path("other.txt");
    assert!(f.rt.find("live-preview").is_none(), "plain text files have no live preview");
    assert!(f.rt.find("caret-pos").is_some());
}

#[test]
fn undo_and_redo_cover_typing_and_formatting() {
    let mut f = fixture();
    let shift_z = KeyEvent { key: Key::Command('z'), mods: Mods { cmd: true, shift: true, ..Mods::default() } };
    fs::write(f.root().join("notes/relay.md"), "wind\n").unwrap();
    f.open_relay();
    assert_eq!(f.rt.state.history(), (0, 0), "a freshly opened file has nothing to undo");
    f.click("editor");
    f.rt.update(|s, _| s.doc.as_mut().unwrap().edit.set_selection(0, 4));
    f.rt.frame(0.0);
    f.click("format:bold");
    f.click("format:h1");
    assert_eq!(f.doc_text(), "# **wind**\n");

    f.cmd('z');
    assert_eq!(f.doc_text(), "**wind**\n", "one Undo takes back one whole command");
    f.click("undo");
    assert_eq!(f.doc_text(), "wind\n");
    assert!(!f.rt.state.dirty(), "undoing back to the saved text is clean");
    f.rt.key(shift_z.clone());
    f.rt.frame(0.0);
    assert_eq!(f.doc_text(), "**wind**\n");
    f.click("redo");
    assert_eq!(f.doc_text(), "# **wind**\n");
    assert_eq!(f.disk("notes/relay.md"), "wind\n", "undo and redo write nothing");

    // Typing is undone too, also with the focus outside the editor, and Save keeps the history.
    f.type_text("X");
    f.cmd('s');
    f.rt.update(|_, tx| tx.focus(path_key("tree", Path::new("notes")), true));
    f.rt.frame(0.0);
    f.cmd('z');
    assert_eq!(f.doc_text(), "# **wind**\n");
    assert!(f.rt.state.dirty());

    // Another file starts with its own empty history.
    f.rt.update(|s, _| s.open(Path::new("other.txt")));
    f.rt.frame(0.0);
    f.cmd('z');
    assert_eq!(f.doc_text(), "other");
}

/// A 2 x 1 px PNG: one red and one blue pixel.
const TINY_PNG: [u8; 70] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01,
    0x08, 0x02, 0x00, 0x00, 0x00, 0x7b, 0x40, 0xe8, 0xdd, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0x00, 0x04,
    0xff, 0x01, 0x07, 0x00, 0x01, 0xff, 0xe2, 0x23, 0x9e, 0x59, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

#[test]
fn files_and_folders_are_created_in_the_selected_folder() {
    let mut f = fixture();
    f.click("tree-new-file");
    assert_eq!(f.rt.state.prompt, Some(Prompt::Name(NameOp::NewFile("".into()))));
    // The dialog starts as "untitled.md" with the name before the extension selected.
    f.enter("plan");
    f.click("name-ok");
    assert_eq!(f.disk("plan.md"), "");
    assert_eq!(f.rt.state.doc.as_ref().unwrap().rel, Path::new("plan.md"), "the new file opens");

    // With a folder selected, new entries go into it; Return in the field confirms.
    f.click_path("notes");
    f.click("tree-new-dir");
    f.enter("drafts");
    f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    f.rt.frame(0.0);
    assert!(f.root().join("notes/drafts").is_dir());
    assert!(f.rt.find(&path_key("tree", Path::new("notes/drafts"))).is_some());

    // A taken or unusable name keeps the dialog open, says why and creates nothing.
    f.click_path("notes/relay.md");
    f.cmd('n');
    assert_eq!(f.rt.state.prompt, Some(Prompt::Name(NameOp::NewFile("notes".into()))));
    for bad in ["relay.md", "../escape.md", ".hidden"] {
        f.rt.update(move |s, _| s.name_edit = rune::TextEdit::new(bad));
        f.rt.frame(0.0);
        f.click("name-ok");
        assert!(f.rt.find("name-error").is_some(), "{bad}");
        assert!(matches!(f.rt.state.prompt, Some(Prompt::Name(_))), "{bad}");
    }
    assert_eq!(f.disk("notes/relay.md"), "# Relay\n", "an existing file is never replaced");
    assert!(!f.tmp.path().join("escape.md").exists() && !f.root().join("notes/.hidden").exists());
    f.click("prompt-cancel");
    assert_eq!(f.rt.state.prompt, None);
}

#[test]
fn rename_keeps_the_open_document_and_its_unsaved_edits() {
    let mut f = fixture();
    f.open_relay();
    f.type_text("X");
    let edited = f.doc_text();
    f.click("tree-rename");
    assert_eq!(f.rt.state.prompt, Some(Prompt::Name(NameOp::Rename("notes/relay.md".into()))));
    f.rt.update(|s, _| s.name_edit = rune::TextEdit::new("tower.md"));
    f.rt.frame(0.0);
    f.click("name-ok");
    assert!(!f.root().join("notes/relay.md").exists());
    assert_eq!(f.disk("notes/tower.md"), "# Relay\n", "rename moves the file as it is on disk");
    assert_eq!(f.doc_text(), edited);
    f.cmd('s');
    assert_eq!(f.disk("notes/tower.md"), edited, "Save goes to the renamed file");

    // Renaming a folder carries the open document inside it along.
    f.type_text("Y");
    f.click_path("notes");
    f.click("tree-rename");
    f.rt.update(|s, _| s.name_edit = rune::TextEdit::new("field"));
    f.rt.frame(0.0);
    f.click("name-ok");
    assert_eq!(f.rt.state.doc.as_ref().unwrap().rel, Path::new("field/tower.md"));
    f.cmd('s');
    assert_eq!(f.disk("field/tower.md"), f.doc_text());

    // Renaming onto an existing entry is refused.
    f.click_path("other.txt");
    f.click("tree-rename");
    f.rt.update(|s, _| s.name_edit = rune::TextEdit::new("win.txt"));
    f.rt.frame(0.0);
    f.click("name-ok");
    assert!(f.rt.find("name-error").is_some());
    assert_eq!((f.disk("other.txt"), f.disk("win.txt")), ("other".to_string(), "a\r\nb\r\n".to_string()));
}

#[test]
fn delete_asks_first_and_closes_what_was_inside() {
    let mut f = fixture();
    f.open_relay();
    f.type_text("X");
    f.click_path("notes");
    f.click("tree-delete");
    assert_eq!(f.rt.state.prompt, Some(Prompt::Delete("notes".into())));
    assert!(f.root().join("notes/relay.md").exists(), "nothing is deleted before the answer");
    f.click("prompt-cancel");
    assert!(f.root().join("notes/relay.md").exists() && f.rt.state.dirty());

    f.click("tree-delete");
    f.click("prompt-delete");
    assert!(!f.root().join("notes").exists());
    assert!(f.rt.state.doc.is_none(), "the document inside the deleted folder closes");
    assert!(f.rt.find(&path_key("tree", Path::new("notes"))).is_none());
    assert!(f.root().is_dir() && f.tmp.path().join("secret.txt").exists());

    // Cmd+Backspace on a focused row asks too.
    f.rt.update(|_, tx| tx.focus(path_key("tree", Path::new("other.txt")), true));
    f.rt.frame(0.0);
    f.rt.key(KeyEvent { key: Key::Backspace, mods: Mods { cmd: true, ..Mods::default() } });
    f.rt.frame(0.0);
    assert_eq!(f.rt.state.prompt, Some(Prompt::Delete("other.txt".into())));
    f.click("prompt-delete");
    assert!(!f.root().join("other.txt").exists());
}

#[test]
fn images_open_in_the_viewer_and_show_in_the_live_preview() {
    let mut f = fixture();
    fs::create_dir_all(f.root().join("art")).unwrap();
    fs::write(f.root().join("art/tower.png"), TINY_PNG).unwrap();
    fs::write(f.root().join("broken.png"), b"not a png").unwrap();
    fs::write(f.tmp.path().join("outside.png"), TINY_PNG).unwrap();
    fs::write(f.root().join("notes/relay.md"), "![tower](../art/tower.png)\n\n![out](../../outside.png)\n\n![web](https://example.com/a.png)\n").unwrap();
    f.rt.update(|s, _| s.rebuild_rows());
    f.rt.frame(0.0);

    f.click_path("art");
    f.click_path("art/tower.png");
    let asset = f.rt.state.asset.as_ref().expect("the image opens in the viewer");
    assert_eq!(asset.size, [2, 1]);
    assert!(matches!(asset.kind, cedarhub::app::AssetKind::Image(_)));
    assert!(f.rt.state.doc.is_none() && f.rt.find("asset-image").is_some() && f.rt.find("save").is_none());

    f.click_path("broken.png");
    assert!(f.error().unwrap().contains("Cannot show"));
    assert!(f.rt.state.asset.is_some(), "a failed open keeps what was shown");

    f.open_relay();
    assert!(f.rt.state.asset.is_none());
    let s = &f.rt.state;
    let doc = Path::new("notes/relay.md");
    assert_eq!(s.inline_image(doc, "../art/tower.png").and_then(|i| i.size()), Some([2, 1]));
    assert!(s.inline_image(doc, "../../outside.png").is_none(), "nothing is read outside the root");
    assert!(s.inline_image(doc, "https://example.com/a.png").is_none(), "nothing is fetched from the web");
    assert!(s.inline_image(doc, "../other.txt").is_none());
    assert!(!f.rt.state.dirty());
}

impl Fixture {
    /// Makes a task in its dialog, or a block from the field of its section, and opens it.
    fn add(&mut self, title: &str) -> String {
        if self.rt.state.tab == Tab::Tasks {
            if self.rt.state.task_draft.is_some() && self.rt.find("task-new").is_none() {
                self.cmd('n');
            } else {
                self.click("task-new");
            }
            self.click("new-task-title");
            self.enter(title);
            self.click("new-task-open");
        } else {
            self.click("record-new");
            self.enter(title);
            self.click("record-add");
        }
        let s = &self.rt.state;
        let kind = s.tab.kind().unwrap();
        s.draft(kind).map(|d| d.id.clone()).expect("the new record opens")
    }
    fn set_field(&mut self, key: &str, text: &str) {
        self.click(key);
        self.cmd('a');
        self.enter(text);
    }
    fn db(&self) -> Store {
        let root = cedarhub::workspace::Root::open(&self.root()).unwrap();
        Store::open(&root).unwrap().expect("the project database exists")
    }
}

#[test]
fn the_project_database_appears_with_the_first_record_only() {
    let mut f = fixture();
    f.click("tab:Tasks");
    assert_eq!(f.rt.state.tab, Tab::Tasks);
    f.click("tab:Blocks");
    f.click("tab:Files");
    assert!(!f.root().join(".cedarhub").exists(), "browsing creates no database");

    f.click("tab:Tasks");
    f.click("task-new");
    f.click("new-task-create");
    assert!(f.rt.state.tasks.is_empty() && f.rt.find("new-task-error").is_some(), "a task needs a title");
    assert!(!f.root().join(".cedarhub").exists(), "the dialog writes nothing before Create");
    f.key(Key::Escape);
    assert!(f.rt.state.prompt.is_none());
    f.add("Record wind");
    assert!(f.root().join(".cedarhub/cedarhub.db").is_file());
    assert_eq!(f.db().tasks().unwrap()[0].title, "Record wind");
    f.click("tab:Files");
    assert!(f.rt.find(&path_key("tree", Path::new(".cedarhub"))).is_none(), "the database folder is hidden in the tree");
}

#[test]
fn tasks_are_edited_saved_explicitly_and_checked_off() {
    let mut f = fixture();
    f.click("tab:Tasks");
    let wind = f.add("Record wind");
    let gate = f.add("Sketch the gate");
    assert_eq!(f.rt.state.tasks.len(), 2);

    // Text fields wait for Save; status and priority are written when picked.
    f.set_field("record-title", "Sketch the north gate");
    // A press on the date field opens the calendar; closed, the date is typed.
    f.click("record-extra");
    f.click("calendar-close");
    f.cmd('a');
    f.enter("2027-02-30");
    f.click("record-body");
    f.enter("ink");
    f.click("format:bold");
    assert!(f.rt.state.dirty());
    assert_eq!(f.db().tasks().unwrap().iter().find(|t| t.id == gate).unwrap().title, "Sketch the gate", "typing writes nothing");
    f.click("record-save");
    assert!(f.error().unwrap().contains("YYYY-MM-DD"), "a wrong date is refused");
    assert!(f.rt.state.dirty());
    // A press on the date field opens the calendar; closed, the date is typed.
    f.click("record-extra");
    f.click("calendar-close");
    f.cmd('a');
    f.enter("2027-02-28");
    f.cmd('s');
    assert!(!f.rt.state.dirty());
    f.click("priority:3");
    f.click("status:doing");
    let saved = f.db().tasks().unwrap().into_iter().find(|t| t.id == gate).unwrap();
    assert_eq!((saved.title.as_str(), saved.due_date.as_deref(), saved.priority, saved.status.as_str()), ("Sketch the north gate", Some("2027-02-28"), 3, "doing"));
    assert!(saved.notes_md.contains("ink") && saved.notes_md.contains("****"), "{:?}", saved.notes_md);

    // The box in the list marks a task done and back.
    f.click(&format!("task-check:{wind}"));
    assert_eq!(f.db().tasks().unwrap().iter().find(|t| t.id == wind).unwrap().status, "done");
    assert_eq!(f.rt.state.tasks.last().unwrap().id, wind, "done tasks sink to the end");
    f.click(&format!("task-check:{wind}"));
    assert_eq!(f.db().tasks().unwrap().iter().find(|t| t.id == wind).unwrap().status, "todo");

    // Leaving a task with unsaved text asks first.
    f.set_field("record-title", "Draft title");
    f.click(&format!("record:{wind}"));
    assert_eq!(f.rt.state.prompt, Some(Prompt::Unsaved(Intent::Record(Kind::Task, wind.clone()))));
    f.click("prompt-discard");
    assert_eq!(f.rt.state.draft(Kind::Task).unwrap().id, wind);
    assert_eq!(f.db().tasks().unwrap().iter().find(|t| t.id == gate).unwrap().title, "Sketch the north gate");

    f.click("record-delete");
    assert_eq!(f.rt.state.prompt, Some(Prompt::DeleteRecord(Kind::Task, wind.clone())));
    f.click("prompt-cancel");
    assert_eq!(f.db().tasks().unwrap().len(), 2);
    f.click("record-delete");
    f.click("prompt-delete");
    assert_eq!(f.db().tasks().unwrap().len(), 1);
    assert!(f.rt.state.draft(Kind::Task).is_none());
}

#[test]
fn blocks_keep_versions_and_closing_asks_about_unsaved_records() {
    let mut f = fixture();
    f.click("tab:Blocks");
    let id = f.add("Controls");
    f.set_field("record-extra", "controls");
    f.click("record-body");
    f.enter("# Controls\n\nWASD");
    f.cmd('s');
    let block = f.db().blocks().unwrap().remove(0);
    assert_eq!((block.category.as_str(), block.body_md.as_str(), block.version), ("controls", "# Controls\n\nWASD", 2));
    f.click("status:finished");
    assert_eq!(f.db().blocks().unwrap()[0].status, "finished");
    assert_eq!(f.db().block_versions(&id).unwrap(), 2, "a status change is not a new version");

    f.set_field("record-title", "Movement");
    f.rt.update(|s, tx| s.request(Intent::Close, tx));
    f.rt.frame(0.0);
    assert_eq!(f.rt.state.prompt, Some(Prompt::Unsaved(Intent::Close)));
    f.click("prompt-cancel");
    // A dirty block does not stand in the way of opening a file.
    f.click("tab:Files");
    f.click_path("other.txt");
    assert_eq!((f.rt.state.prompt.clone(), f.doc_text()), (None, "other".to_string()));
    f.click("tab:Blocks");
    f.cmd('s');
    let block = f.db().blocks().unwrap().remove(0);
    assert_eq!((block.title.as_str(), block.version), ("Movement", 3));
}

#[test]
fn attaching_links_a_project_file_and_copies_an_outside_one() {
    let mut f = fixture();
    f.click("tab:Tasks");
    f.add("Record wind");
    assert!(f.rt.find("link-file").is_some());
    let titles = |f: &Fixture| f.rt.state.draft(Kind::Task).unwrap().links.iter().map(|l| l.title.clone()).collect::<Vec<_>>();

    // A file of the project is linked where it is.
    let inside = f.root().join("notes/relay.md");
    f.rt.update(|s, _| s.attach_path(&inside));
    assert_eq!(titles(&f), ["notes/relay.md"]);
    assert!(!f.root().join("attachments").exists());

    // A file from elsewhere is copied into attachments/, and a second one never replaces it.
    let outside = f.tmp.path().join("wind.wav");
    fs::write(&outside, b"RIFF").unwrap();
    f.rt.update(|s, _| s.attach_path(&outside));
    fs::write(&outside, b"RIFF2").unwrap();
    f.rt.update(|s, _| s.attach_path(&outside));
    f.rt.frame(0.0);
    assert_eq!(titles(&f), ["attachments/wind 2.wav", "attachments/wind.wav", "notes/relay.md"]);
    assert_eq!((f.disk("attachments/wind.wav"), f.disk("attachments/wind 2.wav")), ("RIFF".to_string(), "RIFF2".to_string()));
    assert_eq!(fs::read(&outside).unwrap(), b"RIFF2", "the source file is left alone");
    assert!(f.rt.state.rows.iter().any(|r| r.rel == Path::new("attachments")), "the tree shows the new folder");

    // A folder or a missing file is an error, not a link.
    let dir = f.tmp.path().to_path_buf();
    f.rt.update(|s, _| s.attach_path(&dir));
    assert!(f.error().is_some());
    assert_eq!(titles(&f).len(), 3);
}

#[test]
fn a_design_document_is_assembled_from_blocks_goes_stale_and_exports() {
    let mut f = fixture();
    f.click("tab:Blocks");
    let controls = f.add("Controls");
    f.click("record-body");
    f.enter("# Movement\n\nWASD");
    f.cmd('s');
    let enemies = f.add("Enemies");

    f.click("tab:GDD");
    assert_eq!(f.rt.state.tab, Tab::Documents);
    f.click("document-new");
    f.enter("Game: design");
    f.click("document-add");
    for block in [&controls, &enemies] {
        f.click("section-add");
        assert_eq!(f.rt.state.prompt, Some(Prompt::AddSection));
        f.click(&format!("pick:{block}"));
    }
    f.click("section-down:0");
    let text = |f: &Fixture| f.rt.state.assembled.text.clone();
    let assembled = format!("# Game: design\n\n<!-- cedarhub:block {enemies} v1 -->\n## Enemies\n\n<!-- cedarhub:block {controls} v2 -->\n## Controls\n\n### Movement\n\nWASD\n");
    assert_eq!(text(&f), assembled);

    // Read first; the assembled source, traces included, is one press away and cannot be typed into.
    f.click("document-mode:source");
    f.click("document-preview");
    f.enter("typed");
    assert_eq!(text(&f), assembled);

    // Export writes documents/<title>.md, and asks before replacing it.
    f.click("document-export");
    assert_eq!(f.disk("documents/Game- design.md"), assembled);
    assert!(f.rt.state.rows.iter().any(|r| r.rel == Path::new("documents")));

    // A block edited later leaves the document on the old text, marked stale, until updated.
    f.click("tab:Blocks");
    f.click(&format!("record:{controls}"));
    f.click("record-body");
    f.cmd('a');
    f.enter("Arrows");
    f.cmd('s');
    f.click("tab:GDD");
    assert_eq!(text(&f), assembled);
    assert!(f.rt.state.documents[0].stale && f.rt.find("document-stale").is_some());
    f.click("section-update:1");
    assert!(!f.rt.state.documents[0].stale && text(&f).ends_with(&format!("{controls} v3 -->\n## Controls\n\nArrows\n")));

    f.click("document-export");
    assert_eq!(f.rt.state.prompt, Some(Prompt::ExportOver(PathBuf::from("documents/Game- design.md"))));
    f.click("prompt-cancel");
    assert_eq!(f.disk("documents/Game- design.md"), assembled, "Cancel keeps the file");
    f.click("document-export");
    f.click("prompt-replace");
    assert_eq!(f.disk("documents/Game- design.md"), text(&f));

    f.click("document-rename");
    f.rt.update(|s, _| s.name_edit = rune::TextEdit::new("GDD"));
    f.rt.frame(0.0);
    f.click("name-ok");
    assert!(text(&f).starts_with("# GDD\n"));
    f.click("section-remove:0");
    assert_eq!(f.rt.state.sections.len(), 1);
    f.click("document-delete");
    f.click("prompt-delete");
    assert!(f.rt.state.documents.is_empty() && f.db().blocks().unwrap().len() == 2);
}

#[test]
fn block_history_shows_versions_and_restores_one_into_the_editor() {
    let mut f = fixture();
    f.click("tab:Blocks");
    let id = f.add("Controls");
    f.click("record-body");
    f.enter("WASD");
    f.cmd('s');
    f.rt.update(|s, _| {
        let body = &mut s.block_draft.as_mut().unwrap().body;
        body.set_selection(0, 4);
        body.insert("Arrows");
    });
    f.rt.frame(0.0);
    f.cmd('s');
    assert_eq!(f.db().blocks().unwrap()[0].version, 3);

    f.click("record-history");
    assert_eq!(f.rt.state.prompt, Some(Prompt::History));
    assert_eq!(f.rt.state.versions.iter().map(|v| v.body_md.as_str()).collect::<Vec<_>>(), ["Arrows", "WASD", ""]);
    f.click("version:2");
    f.click("version-restore");
    assert_eq!(f.rt.state.prompt, None);
    let body = |f: &Fixture| f.rt.state.draft(Kind::Block).unwrap().body.text.clone();
    assert_eq!(body(&f), "WASD");
    assert_eq!(f.db().blocks().unwrap()[0].body_md, "Arrows", "Restore writes nothing before Save");
    f.cmd('s');
    let block = f.db().blocks().unwrap().remove(0);
    assert_eq!((block.body_md.as_str(), block.version, f.db().block_versions(&id).unwrap()), ("WASD", 4, 4), "a restored version is saved as a new one");
}

#[test]
fn links_join_tasks_blocks_and_files_and_follow_a_rename() {
    let mut f = fixture();
    f.click("tab:Blocks");
    let block = f.add("Audio");
    f.click("tab:Tasks");
    let task = f.add("Record wind");
    f.click("tab:Files");
    f.open_relay();
    f.click("tab:Tasks");

    f.click("link-add");
    assert_eq!(f.rt.state.prompt, Some(Prompt::Link));
    f.click(&format!("pick:{block}"));
    f.click("link-add");
    assert!(f.rt.find(&format!("pick:{block}")).is_none(), "what is linked already is not offered again");
    f.click("pick-file");
    let titles = |f: &Fixture| f.rt.state.draft(Kind::Task).unwrap().links.iter().map(|l| l.title.clone()).collect::<Vec<_>>();
    assert_eq!(titles(&f), ["Audio", "notes/relay.md"]);

    // A file renamed in the tree keeps its link.
    f.click("tab:Files");
    f.click("tree-rename");
    f.rt.update(|s, _| s.name_edit = rune::TextEdit::new("tower.md"));
    f.rt.frame(0.0);
    f.click("name-ok");
    f.click("tab:Tasks");
    assert_eq!(titles(&f), ["Audio", "notes/tower.md"]);

    // A link leads to the other side, where the same link shows back.
    f.click(&format!("link:{block}"));
    assert_eq!(f.rt.state.tab, Tab::Blocks);
    let back = &f.rt.state.draft(Kind::Block).unwrap().links;
    assert_eq!((back.len(), back[0].id.as_str()), (1, task.as_str()));
    f.click(&format!("unlink:{task}"));
    assert!(f.rt.state.draft(Kind::Block).unwrap().links.is_empty());
    f.click("tab:Tasks");
    let file = f.rt.state.draft(Kind::Task).unwrap().links[0].id.clone();
    f.click(&format!("link:{file}"));
    assert_eq!(f.rt.state.tab, Tab::Files);
    assert_eq!(f.rt.state.doc.as_ref().unwrap().rel, Path::new("notes/tower.md"));
}

// ── AI (Stage 3). A fake runner stands in for the provider: no test reaches a network. ──────

use std::sync::atomic::{AtomicUsize, Ordering};

use cedarhub::ai::{Ask, KeyState, Mode, Provider};
use cedarhub::app::AiStage;
use cedarhub::keys::Credentials;

fn stage(s: &State) -> Option<AiStage> {
    s.ai_job.as_ref().map(|j| j.stage.clone())
}

#[test]
fn ai_formats_a_document_only_after_confirmation_and_never_touches_blocks() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn fake(ask: &Ask, _: &Credentials) -> Result<String, String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        assert_eq!((ask.provider, ask.model.as_str()), (Provider::Hermes, ""));
        Ok(format!("{} reply to {} bytes\n", if ask.mode == Mode::Format { "FORMAT" } else { "IDEAS" }, ask.text.len()))
    }
    let mut f = fixture();
    f.rt.state.ai_runner = fake;
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Blocks");
    let controls = f.add("Controls");
    f.click("record-body");
    f.enter("WASD");
    f.cmd('s');
    f.click("tab:GDD");
    f.click("document-new");
    f.enter("Game");
    f.click("document-add");
    f.click("section-add");
    f.click(&format!("pick:{controls}"));
    let assembled = f.rt.state.assembled.text.clone();

    // The first press only shows what would be sent and where.
    f.click("document-ai-format");
    assert_eq!(f.rt.state.prompt, Some(Prompt::Ai));
    assert_eq!(stage(&f.rt.state), Some(AiStage::Confirm));
    let job = f.rt.state.ai_job.as_ref().unwrap();
    assert_eq!((job.ask.text.as_str(), job.preview.text.as_str()), (assembled.as_str(), assembled.as_str()));
    assert!(job.ask.destination().contains("on this computer"));
    assert!(f.rt.find("ai-preview").is_some() && f.rt.find("ai-keep").is_none());
    // Cancel sends nothing.
    f.click("prompt-cancel");
    assert!(f.rt.state.prompt.is_none() && f.rt.state.ai_job.is_none());
    f.rt.frame(0.5);
    assert_eq!(CALLS.load(Ordering::SeqCst), 0);

    f.click("document-ai-format");
    f.click("ai-send");
    f.settle("the reply", |s| stage(s) == Some(AiStage::Done));
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
    let reply = format!("FORMAT reply to {} bytes", assembled.len());
    assert_eq!(f.rt.state.ai_job.as_ref().unwrap().result.text, reply);
    // The reply is only shown: nothing is written before the user keeps it.
    assert!(!f.root().join("documents").exists());
    f.click("ai-keep");
    assert!(f.rt.state.prompt.is_none() && f.error().is_none());
    let saved = f.disk("documents/Game (AI format).md");
    assert_eq!(saved, format!("<!-- cedarhub:ai format, source-only; Hermes, the first model the server lists -->\n\n{reply}\n"));

    // Suggestions are labelled as such, go to their own file, and a taken name is not replaced.
    for name in ["Game (AI ideas).md", "Game (AI ideas 2).md"] {
        f.click("document-ai-ideas");
        f.click("ai-send");
        f.settle("the reply", |s| stage(s) == Some(AiStage::Done));
        f.click("ai-keep");
        assert!(f.disk(&format!("documents/{name}")).starts_with("> AI suggestions (Hermes"), "{name}");
    }
    // A discarded reply leaves nothing behind.
    f.click("document-ai-ideas");
    f.click("ai-send");
    f.settle("the reply", |s| stage(s) == Some(AiStage::Done));
    f.click("prompt-cancel");
    assert!(!f.root().join("documents/Game (AI ideas 3).md").exists());

    // The source block and the document are as they were.
    let block = f.db().blocks().unwrap().into_iter().find(|b| b.id == controls).unwrap();
    assert_eq!((block.body_md.as_str(), block.version), ("WASD", 2));
    assert_eq!(f.rt.state.assembled.text, assembled);
}

#[test]
fn an_ai_error_is_shown_and_try_again_repeats_the_request() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn fake(ask: &Ask, _: &Credentials) -> Result<String, String> {
        assert_eq!(ask.mode, Mode::Revise);
        if CALLS.fetch_add(1, Ordering::SeqCst) == 0 { Err("Cannot reach Hermes: refused".to_string()) } else { Ok("The lamp burns oil all night. (AI)".to_string()) }
    }
    let mut f = fixture();
    f.rt.state.ai_runner = fake;
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Blocks");
    f.add("Night watch");
    f.click("record-body");
    f.enter("The lamp burns oil.");
    f.cmd('s');
    let body = |f: &Fixture| f.rt.state.draft(Kind::Block).unwrap().body.text.clone();

    f.click("block-ai");
    f.click("ai-send");
    f.settle("the error", |s| matches!(stage(s), Some(AiStage::Failed(_))));
    assert_eq!(stage(&f.rt.state), Some(AiStage::Failed("Cannot reach Hermes: refused".to_string())));
    assert!(f.rt.find("ai-error").is_some());
    assert_eq!(body(&f), "The lamp burns oil.");
    // "Try again" sends the same request once more.
    f.click("ai-send");
    f.settle("the reply", |s| stage(s) == Some(AiStage::Done));
    assert_eq!(body(&f), "The lamp burns oil.", "a reply changes nothing until it is kept");
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
}

#[test]
fn api_keys_go_to_the_credential_store_and_never_to_a_file() {
    let mut f = fixture();
    let keys = Credentials::memory();
    f.rt.state.keys = keys.clone();
    f.click("settings");
    f.click("settings-page:ai");
    assert_eq!(f.rt.state.settings.ai_provider, Provider::Hermes);
    assert!(f.rt.find("ai-key").is_none() && f.rt.find("ai-models-load").is_some());
    f.click("provider:claude");
    f.settle("the key lookup", |s| s.key_state == KeyState::Missing);
    f.click("ai-key");
    // A secure field takes no IME text; typed characters reach it as key events.
    f.rt.key(KeyEvent { key: Key::Text("sk-secret-123".into()), mods: Mods::default() });
    f.rt.frame(0.0);
    assert!(f.rt.state.key_edit.is_secure());
    f.click("ai-key-save");
    assert_eq!(f.rt.state.key_edit.text, "", "the field is cleared at once");
    f.settle("the key to be stored", |s| s.key_state == KeyState::Stored);
    let service = Provider::Claude.service().unwrap();
    assert_eq!(keys.read(service).unwrap().unwrap().secret(), b"sk-secret-123");
    // OpenAI has its own key.
    f.click("provider:openai");
    f.settle("the key lookup", |s| s.key_state == KeyState::Missing);
    f.click("provider:claude");
    f.settle("the key lookup", |s| s.key_state == KeyState::Stored);

    // The model is a setting; the key is not.
    f.click("ai-model");
    f.enter("claude-sonnet-5-5");
    f.click("settings-close");
    assert!(!f.rt.state.settings_open);
    let loaded = Settings::load(&f.settings());
    assert_eq!((loaded.ai_provider, loaded.ai_models[Provider::Claude.index()].as_str()), (Provider::Claude, "claude-sonnet-5-5"));
    fn holds_key(dir: &Path) -> bool {
        fs::read_dir(dir).unwrap().flatten().any(|e| {
            let path = e.path();
            if path.is_dir() { holds_key(&path) } else { fs::read(&path).is_ok_and(|b| String::from_utf8_lossy(&b).contains("sk-secret")) }
        })
    }
    assert!(!holds_key(f.tmp.path()), "the key is in no settings or project file");

    f.click("settings");
    f.settle("the key lookup", |s| s.key_state == KeyState::Stored);
    f.click("ai-key-remove");
    f.settle("the key to be removed", |s| s.key_state == KeyState::Missing);
    assert!(keys.read(service).unwrap().is_none());
}

#[test]
fn the_editors_ai_buttons_replace_only_what_was_sent_after_a_review() {
    fn fake(ask: &Ask, _: &Credentials) -> Result<String, String> {
        Ok(match ask.mode {
            Mode::Edit(cedarhub::ai::Edit::Develop) => { assert_eq!(ask.text, "A lamp that eats oil"); "A lamp that eats oil, refilled at the tower".to_string() }
            Mode::Edit(cedarhub::ai::Edit::English) => { assert_eq!(ask.text, "# Реле\nЛампа\n"); "# Relay\nLamp".to_string() }
            other => panic!("not asked for: {other:?}"),
        })
    }
    let mut f = fixture();
    f.rt.state.ai_runner = fake;
    f.rt.state.keys = Credentials::memory();
    f.click(&path_key("tree", Path::new("notes")));
    f.click(&path_key("tree", Path::new("notes/relay.md")));
    assert!(f.rt.find("menu:ai-text").is_some());
    let text = |f: &Fixture| f.rt.state.doc.as_ref().unwrap().edit.text.clone();
    f.rt.update(|s, _| {
        let edit = &mut s.doc.as_mut().unwrap().edit;
        edit.set_selection(0, edit.text.len());
        edit.insert("# Relay\nA lamp that eats oil\n");
        edit.set_selection(8, 28);
    });
    // The selection is what goes; nothing is sent before Send, nothing changes before the review.
    f.click("text-ai:develop");
    assert_eq!(stage(&f.rt.state), Some(AiStage::Confirm));
    assert_eq!(f.rt.state.ai_job.as_ref().unwrap().ask.text, "A lamp that eats oil");
    f.click("ai-send");
    f.settle("the reply", |s| stage(s) == Some(AiStage::Done));
    assert_eq!(text(&f), "# Relay\nA lamp that eats oil\n");
    f.click("ai-keep");
    assert_eq!(f.error(), None);
    assert_eq!(text(&f), "# Relay\nA lamp that eats oil, refilled at the tower\n");
    assert_eq!(fs::read_to_string(f.root().join("notes/relay.md")).unwrap(), "# Relay\n", "the file changes only on Save");
    // One undo brings the text back.
    f.rt.update(|s, _| s.undo());
    assert_eq!(text(&f), "# Relay\nA lamp that eats oil\n");

    // With nothing selected the whole text goes; Translate picks the language the text is not in.
    f.rt.update(|s, _| {
        let edit = &mut s.doc.as_mut().unwrap().edit;
        edit.set_selection(0, edit.text.len());
        edit.insert("# Реле\nЛампа\n");
        edit.set_selection(0, 0);
    });
    f.click("text-ai:translate");
    assert_eq!(f.rt.state.ai_job.as_ref().unwrap().ask.mode, Mode::Edit(cedarhub::ai::Edit::English));
    f.click("ai-language:russian");
    assert_eq!(f.rt.state.ai_job.as_ref().unwrap().ask.mode, Mode::Edit(cedarhub::ai::Edit::Russian));
    f.click("ai-language:english");
    f.click("ai-send");
    f.settle("the translation", |s| stage(s) == Some(AiStage::Done));
    // Text typed meanwhile is not written over.
    f.rt.update(|s, _| {
        let edit = &mut s.doc.as_mut().unwrap().edit;
        edit.set_selection(0, 0);
        edit.insert("!");
    });
    f.click("ai-keep");
    assert!(f.error().is_some());
    assert_eq!(text(&f), "!# Реле\nЛампа\n");
    // Asked again on the text as it is, the reply takes its place.
    f.rt.update(|s, _| { s.undo(); s.notice = None; });
    f.click("text-ai:translate");
    f.click("ai-send");
    f.settle("the translation", |s| stage(s) == Some(AiStage::Done));
    f.click("ai-keep");
    assert_eq!((f.error(), text(&f)), (None, "# Relay\nLamp\n".to_string()));

    // The same buttons stand over the notes of a task and the text of a block.
    f.cmd('s');
    f.click("tab:Blocks");
    f.add("Lamp");
    f.click("record-body");
    f.enter("A lamp that eats oil");
    f.click("text-ai:develop");
    assert_eq!(f.rt.state.ai_job.as_ref().unwrap().ask.text, "A lamp that eats oil");
    f.click("ai-send");
    f.settle("the reply", |s| stage(s) == Some(AiStage::Done));
    f.click("ai-keep");
    assert_eq!(f.rt.state.draft(Kind::Block).unwrap().body.text, "A lamp that eats oil, refilled at the tower");
    f.cmd('s');
    // The project's overview has none.
    f.click("tab:Files");
    f.click("tab:Overview");
    f.click("brief-edit");
    assert!(f.rt.find("game-field:genre").is_some() && f.rt.find("text-ai:develop").is_none());
}

#[test]
fn an_ai_revision_reaches_a_block_only_through_the_editor_and_save() {
    fn fake(ask: &Ask, _: &Credentials) -> Result<String, String> {
        assert_eq!((ask.mode, ask.text.as_str()), (Mode::Revise, "# Night watch\n\nThe lamp burns oil.\n"));
        Ok("The lamp burns oil.\n\nIt lasts six hours. (AI)".to_string())
    }
    let mut f = fixture();
    f.rt.state.ai_runner = fake;
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Blocks");
    let block = f.add("Night watch");
    f.click("record-body");
    f.enter("The lamp burns oil.");
    f.cmd('s');
    let stored = |f: &Fixture| f.db().blocks().unwrap().into_iter().find(|b| b.id == block).map(|b| (b.body_md, b.version)).unwrap();
    assert_eq!(stored(&f), ("The lamp burns oil.".to_string(), 2));
    let body = |f: &Fixture| f.rt.state.draft(Kind::Block).unwrap().body.text.clone();

    f.click("block-ai");
    assert_eq!(stage(&f.rt.state), Some(AiStage::Confirm));
    f.click("ai-send");
    f.settle("the reply", |s| stage(s) == Some(AiStage::Done));
    // The proposal is only shown: neither the editor nor the stored block has changed.
    assert_eq!((body(&f), stored(&f)), ("The lamp burns oil.".to_string(), ("The lamp burns oil.".to_string(), 2)));
    f.click("ai-keep");
    assert_eq!(body(&f), "The lamp burns oil.\n\nIt lasts six hours. (AI)");
    assert!(f.rt.state.dirty());
    assert_eq!(stored(&f).1, 2, "the block is not saved by the AI");
    // One undo brings the designer's text back; Save stores what the designer kept.
    f.rt.state.block_draft.as_mut().unwrap().body.undo();
    assert_eq!(body(&f), "The lamp burns oil.");
    f.rt.state.block_draft.as_mut().unwrap().body.redo();
    f.cmd('s');
    assert_eq!(stored(&f), ("The lamp burns oil.\n\nIt lasts six hours. (AI)".to_string(), 3));
    assert_eq!(f.db().block_history(&block).unwrap().len(), 3, "the earlier version stays in the history");
}

/// One `tools/call` to an MCP server started on the fixture with proposals allowed.
fn propose(f: &Fixture, tool: &str, arguments: serde_json::Value) -> String {
    let server = cedarhub::mcp::Server::open(&f.root(), true).unwrap();
    let request = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments,
        "_meta": { "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientInfo": { "name": "probe", "version": "1" } } } });
    server.handle(&request.to_string()).expect("a reply")
}

#[test]
fn mcp_proposals_change_nothing_until_applied_in_the_inbox() {
    let mut f = fixture();
    f.click("tab:Blocks");
    let block = f.add("Night watch");
    f.click("record-body");
    f.enter("The lamp burns oil for six hours.");
    f.cmd('s');
    assert_eq!(f.db().blocks().unwrap()[0].version, 2);

    // An MCP client leaves three proposals while the app is open.
    assert!(propose(&f, "propose_block_edit", serde_json::json!({ "id": block, "body": "The lamp burns oil for eight hours.", "note": "Six felt short." })).contains("\"isError\":false"));
    assert!(propose(&f, "propose_task", serde_json::json!({ "title": "Playtest the longer night", "notes": "Until dawn." })).contains("\"isError\":false"));
    assert!(propose(&f, "propose_block", serde_json::json!({ "title": "Fog", "body": "Fog rolls in at dusk." })).contains("\"isError\":false"));
    let db = f.db();
    assert_eq!((db.blocks().unwrap().len(), db.tasks().unwrap().len(), db.blocks().unwrap()[0].version), (1, 0, 2), "a proposal is not a change");

    f.click("tab:Inbox");
    assert_eq!(f.rt.state.proposals.len(), 3);
    assert!(f.rt.find("inbox-count").is_some());
    assert_eq!(f.rt.state.open_proposal().unwrap().source, "probe");
    assert_eq!((f.rt.state.proposed_now.text.as_str(), f.rt.state.proposed.text.as_str()), ("The lamp burns oil for six hours.", "The lamp burns oil for eight hours."));
    assert!(f.rt.find("proposal-note").is_some() && f.rt.find("proposal-stale").is_none());

    // Unsaved edits of that block in Blocks hold the proposal back.
    f.click("tab:Blocks");
    f.click("record-body");
    f.enter(" And smokes.");
    f.click("tab:Inbox");
    f.click("proposal-apply");
    assert!(f.error().unwrap().contains("unsaved edits"));
    assert_eq!(f.db().blocks().unwrap()[0].version, 2);
    f.click("tab:Blocks");
    f.cmd('s');
    f.click("tab:Inbox");
    assert!(f.rt.find("proposal-stale").is_some(), "the block moved on since the proposal");

    // Apply stores the text as a new version and refreshes the open editor.
    f.click("proposal-apply");
    assert_eq!(f.error(), None);
    let b = f.db().blocks().unwrap().remove(0);
    assert_eq!((b.body_md.as_str(), b.version), ("The lamp burns oil for eight hours.", 4));
    assert_eq!(f.rt.state.block_draft.as_ref().unwrap().body.text, "The lamp burns oil for eight hours.");
    assert!(!f.rt.state.dirty());
    assert_eq!(f.rt.state.proposals.len(), 2);

    // The next one is the task: reject it, then apply the new block.
    assert_eq!(f.rt.state.open_proposal().unwrap().title, "Playtest the longer night");
    f.click("proposal-reject");
    assert!(f.db().tasks().unwrap().is_empty());
    f.click("proposal-apply");
    let blocks = f.db().blocks().unwrap();
    assert!(blocks.iter().any(|b| b.title == "Fog" && b.body_md == "Fog rolls in at dusk."));
    assert!(f.rt.state.proposals.is_empty() && f.rt.find("inbox-count").is_none());
    assert!(f.db().proposals().unwrap().is_empty());
}

#[test]
fn text_wrap_can_be_switched_off_and_long_lines_scroll_sideways() {
    let mut f = fixture();
    f.open_relay();
    f.click("editor");
    f.cmd('a');
    f.enter(&format!("{}\nshort\n", "A long line that runs on and on. ".repeat(40)));
    let view = f.rt.presented(&path_key("editor-scroll", Path::new("notes/relay.md"))).unwrap().0;
    let wrapped = f.rt.presented("editor").unwrap().0;
    assert!(wrapped[2] <= view[2], "wrapped text fits the editor: {wrapped:?} in {view:?}");

    assert!(f.rt.find("scroll-bar-x").is_none(), "wrapped text needs no sideways bar");
    f.click("wrap");
    assert!(f.rt.find("scroll-bar-x").is_some(), "the sideways scroll bar shows");
    assert!(!f.rt.state.settings.text_wrap);
    assert!(fs::read_to_string(f.settings()).unwrap().contains("text_wrap = \"off\""));
    let wide = f.rt.presented("editor").unwrap().0;
    assert!(wide[2] > view[2] * 2.0 && wide[3] < wrapped[3], "lines run on: {wide:?}");
    // A sideways wheel moves the text under the viewport.
    f.rt.wheel_xy(view[0] + view[2] / 2.0, view[1] + 40.0, -300.0, 0.0);
    f.rt.frame(0.5);
    f.rt.frame(0.5);
    let moved = f.rt.presented("editor").unwrap().0;
    assert!((moved[0] - wide[0]).abs() > 100.0, "the editor scrolled sideways: {wide:?} to {moved:?}");
    assert!(!f.doc_text().contains("on.\n "), "wrapping never changes the text");

    // Back on: the line is not written when it is the default.
    f.click("wrap");
    assert!(f.rt.state.settings.text_wrap);
    assert!(!fs::read_to_string(f.settings()).unwrap().contains("text_wrap"));
    assert!(f.rt.presented("editor").unwrap().0[2] <= view[2]);
}

#[test]
fn the_board_moves_tasks_between_columns_and_tags_colour_and_filter_them() {
    let mut f = fixture();
    f.click("tab:Tasks");
    assert!(f.rt.find("board").is_some(), "the board shows when no task is open");
    let wind = f.add("Record wind");
    assert!(f.rt.find("board").is_none() && f.rt.find("record-title").is_some());
    // Tags are written at once; a new tag takes the next colour.
    f.click("tag-new");
    f.enter("audio");
    f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    f.rt.frame(0.0);
    assert_eq!(f.db().tasks().unwrap()[0].tags, ["audio"]);
    assert!(f.rt.state.tag_edit.text.is_empty());
    f.click("tag:audio");
    assert_eq!(f.db().tags().unwrap()[0].color, 1);
    let gate = f.add("Sketch the gate");
    // The picker shows only while the tag field has the focus: it offers the tags of other
    // tasks, a press puts one on, and a text that is no tag yet is offered as a new one.
    assert!(f.rt.find("tag-pick:audio").is_none());
    f.click("tag-new");
    assert!(f.rt.find("tag-pick:audio").is_some() && f.rt.find("tag-create").is_none());
    f.enter("aud");
    assert!(f.rt.find("tag-pick:audio").is_some() && f.rt.find("tag-create").is_some());
    f.click("tag-pick:audio");
    assert_eq!(f.db().tasks().unwrap().into_iter().find(|t| t.id == gate).unwrap().tags, ["audio"]);
    assert!(f.rt.find("tag-pick:audio").is_none(), "a tag the task has is not offered");
    f.click("untag:audio");
    f.click("record-title");
    assert!(f.rt.find("tag-offers").is_none(), "the picker goes with the focus");
    f.click("tag-new");
    f.enter("a,b");
    f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    f.rt.frame(0.0);
    assert!(f.error().unwrap().contains("without commas"));

    // Back to the board: a card per task, in the column of its status.
    f.click("task-board");
    assert!(f.rt.state.task_draft.is_none() && f.rt.find("board").is_some());
    let status = |f: &Fixture, id: &str| f.db().tasks().unwrap().into_iter().find(|t| t.id == id).unwrap().status;
    f.click(&format!("card-right:{wind}"));
    assert_eq!(status(&f, &wind), "doing");
    f.click(&format!("card-right:{wind}"));
    assert_eq!(status(&f, &wind), "done");
    assert!(f.db().tasks().unwrap().into_iter().find(|t| t.id == wind).unwrap().done_at.is_some());
    f.click(&format!("card-left:{gate}"));
    assert_eq!(status(&f, &gate), "backlog");

    // The tag filter narrows the board and the list; a second press shows all again.
    f.click("filter:audio");
    assert!(f.rt.find(&format!("card:{wind}")).is_some() && f.rt.find(&format!("card:{gate}")).is_none());
    assert!(f.rt.find(&format!("record:{gate}")).is_none());
    f.click("filter:audio");
    assert!(f.rt.find(&format!("card:{gate}")).is_some());

    // A card opens its task; unsaved text is asked about before the board comes back.
    f.click(&format!("card:{gate}"));
    f.click("record-body");
    f.enter("Two posts and a bar.");
    f.click("task-board");
    assert!(matches!(f.rt.state.prompt, Some(Prompt::Unsaved(_))));
    f.click("prompt-save");
    assert!(f.rt.state.task_draft.is_none());
    assert_eq!(f.db().tasks().unwrap().into_iter().find(|t| t.id == gate).unwrap().notes_md, "Two posts and a bar.");
    // Taking the last use of a tag away forgets the tag.
    f.click(&format!("card:{wind}"));
    f.click("untag:audio");
    assert!(f.db().tags().unwrap().is_empty() && f.rt.find("tag-filter").is_none());
}

#[test]
fn an_exported_document_shows_when_its_file_falls_behind_is_edited_or_is_gone() {
    use cedarhub::document::Export;
    let mut f = fixture();
    f.click("tab:Blocks");
    let controls = f.add("Controls");
    f.click("record-body");
    f.enter("WASD");
    f.cmd('s');
    f.click("tab:GDD");
    f.click("document-new");
    f.enter("GDD");
    f.click("document-add");
    f.click("section-add");
    f.click(&format!("pick:{controls}"));
    let id = f.rt.state.documents[0].id.clone();
    let state = |f: &Fixture| f.rt.state.export_state(&id);
    assert_eq!(state(&f), Export::Never);
    assert!(f.rt.find("document-export-state").is_none());

    f.click("document-export");
    assert_eq!(state(&f), Export::Current);
    assert_eq!(f.db().documents().unwrap()[0].exported.as_ref().map(|(path, _)| path.as_str()), Some("documents/GDD.md"));

    // The document moves on: a block gets a new version and the section takes it.
    f.click("tab:Blocks");
    f.click(&format!("record:{controls}"));
    f.click("record-body");
    f.cmd('a');
    f.enter("Arrows");
    f.cmd('s');
    f.click("tab:GDD");
    assert_eq!(state(&f), Export::Current, "a stale section still assembles to the exported text");
    f.click("section-update:0");
    assert_eq!(state(&f), Export::Behind);
    assert!(f.rt.find("document-export-state").is_some());
    f.click("document-export");
    f.click("prompt-replace");
    assert_eq!(state(&f), Export::Current);
    assert!(f.rt.find("document-export-state").is_none());

    // The file changed outside the export, then went away.
    fs::write(f.root().join("documents/GDD.md"), "# Mine\n").unwrap();
    f.click("tab:Stats");
    assert_eq!(state(&f), Export::Edited);
    fs::remove_file(f.root().join("documents/GDD.md")).unwrap();
    f.click("stats-refresh");
    assert_eq!(state(&f), Export::Missing);
    f.click("tab:GDD");
    assert!(f.rt.find("document-export-state").is_some());
}

#[test]
fn statistics_count_the_tracker_and_the_files_and_open_the_heaviest() {
    let mut f = fixture();
    fs::write(f.root().join("notes/big.png"), vec![0u8; 5000]).unwrap();
    f.click("tab:Tasks");
    let wind = f.add("Record wind");
    f.add("Sketch the gate");
    f.rt.update(|s, _| s.move_task(&wind, 1));
    f.rt.frame(0.0);

    f.click("tab:Stats");
    assert_eq!(f.rt.state.tab, Tab::Stats);
    for key in ["stats-tracker", "stats-pace", "stats-tags", "stats-blocks", "stats-documents", "stats-files", "stats-heavy", "stat:open", "stat:overdue"] {
        assert!(f.rt.find(key).is_some(), "{key} is shown");
    }
    let files = f.rt.state.files.clone().expect("the files are counted");
    assert_eq!((files.files, files.folders), (5, 8), "the required folders count, the hidden database folder does not");
    assert_eq!(files.heaviest[0], (PathBuf::from("notes/big.png"), 5000));
    assert_eq!(files.largest_folder.as_ref().map(|(p, _)| p.clone()), Some(PathBuf::from("notes")));
    let k = cedarhub::stats::tracker(&f.rt.state.tasks, &f.rt.state.tags, &f.rt.state.today);
    assert_eq!((k.total, k.open, k.overdue), (2, 2, 0));

    // A file added later is counted after Refresh, and nothing is written by looking.
    fs::write(f.root().join("late.txt"), "x").unwrap();
    assert_eq!(f.rt.state.files.as_ref().unwrap().files, 5);
    f.click("stats-refresh");
    assert_eq!(f.rt.state.files.as_ref().unwrap().files, 6);

    f.click("heavy:0");
    assert_eq!(f.rt.state.tab, Tab::Files);
    assert_eq!(f.rt.state.selected.as_deref(), Some(Path::new("notes/big.png")));
}

#[test]
fn settings_show_sections_and_a_stored_key_loads_the_model_list() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn listed(provider: Provider, keys: &Credentials) -> Result<Vec<String>, String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        assert!(keys.read(provider.service().unwrap()).unwrap().is_some(), "asked only with a key in place");
        Ok(vec!["claude-a".to_string(), "claude-b".to_string()])
    }
    let mut f = fixture();
    f.rt.state.models_runner = listed;
    f.rt.state.keys = Credentials::memory();
    f.click("settings");
    for id in ["appearance", "editor", "generation", "mcp", "updates", "ai"] {
        f.click(&format!("settings-page:{id}"));
        assert!(f.rt.find(&format!("settings-{id}")).is_some(), "{id} is a section");
    }
    assert!(f.rt.find("settings-appearance").is_none(), "one section shows at a time");
    assert!(f.rt.find("context-files").is_none(), "context files are gone from Settings");

    // Without a key nothing is asked.
    f.click("provider:claude");
    f.settle("the key lookup", |s| s.key_state == KeyState::Missing);
    assert_eq!(CALLS.load(Ordering::SeqCst), 0);
    assert!(f.rt.find("ai-models").is_none());

    // Saving a key loads the list; a press on a model takes it.
    f.click("ai-key");
    f.rt.key(KeyEvent { key: Key::Text("sk-test".into()), mods: Mods::default() });
    f.rt.frame(0.0);
    f.click("ai-key-save");
    f.settle("the models", |s| !s.model_lists[Provider::Claude.index()].is_empty());
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
    f.rt.frame(0.0);
    f.click("ai-model-pick:claude-b");
    assert_eq!(f.rt.state.settings.ai_models[Provider::Claude.index()], "claude-b");
    assert_eq!(Settings::load(&f.tmp.path().join("config/settings.toml")).ai_models[Provider::Claude.index()], "claude-b");

    // The list is kept for the session; Refresh asks again.
    f.click("settings-close");
    f.click("settings");
    f.settle("the key lookup", |s| s.key_state == KeyState::Stored);
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
    f.click("ai-models-load");
    f.settle("the refresh", |_| CALLS.load(Ordering::SeqCst) == 2);
    // The claude command cannot be asked, so its known model names are offered as they are.
    f.click("provider:claude_code");
    assert!(f.rt.find("ai-models-load").is_none());
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
    f.click("ai-model-pick:opus");
    assert_eq!(f.rt.state.settings.ai_models[Provider::ClaudeCode.index()], "opus");
}

#[test]
fn a_block_preset_adds_only_missing_blocks_and_the_user_saves_their_own() {
    let mut f = fixture();
    f.click("tab:Blocks");
    f.add("Combat");
    f.click("record-body");
    f.enter("# Flow\n\nSwords first.\n");
    f.cmd('s');
    let mine = f.rt.state.blocks[0].clone();

    f.click("block-presets");
    assert!(f.rt.find("preset:Core (any game)").is_some() && f.rt.find("preset:Platformer").is_some());
    f.click("preset:RPG");
    let rpg = cedarhub::presets::built_in().into_iter().find(|p| p.name == "RPG").unwrap();
    assert!(!f.root().join(".cedarhub").join("x").exists());
    assert_eq!(f.rt.state.blocks.len(), 1, "nothing is added by looking");
    f.click("preset-add");
    assert_eq!(f.error(), None);
    assert!(f.rt.state.prompt.is_none());
    assert_eq!(f.rt.state.blocks.len(), rpg.blocks.len(), "Combat was here already");
    let combat = f.rt.state.blocks.iter().find(|b| b.title == "Combat").unwrap();
    assert_eq!(combat, &mine, "an existing block is not touched");
    let stats = f.rt.state.blocks.iter().find(|b| b.title == "Character stats").unwrap();
    assert_eq!((stats.category.as_str(), stats.version, stats.status.as_str()), ("Systems", 1, "none"));
    assert!(stats.body_md.starts_with("## Attributes\n\n"));

    // The same preset again has nothing left to add.
    f.click("block-presets");
    f.click("preset:RPG");
    f.click("preset-add");
    assert!(f.rt.state.prompt.is_some());
    assert_eq!(f.rt.state.blocks.len(), rpg.blocks.len());

    // The project's blocks become a preset of the user's: headings only, kept in the config folder.
    f.click("preset-save");
    assert!(f.rt.find("preset-error").is_some(), "a preset needs a name");
    f.rt.update(|s, _| s.preset_name = rune::TextEdit::new("Station"));
    f.rt.frame(0.0);
    f.click("preset-save");
    assert!(f.rt.find("preset-error").is_none());
    let file = f.tmp.path().join("config/presets/Station.txt");
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("=== block: Combat\ncategory: \n# Flow\n") && !text.contains("Swords"), "{text}");
    assert!(f.rt.find("preset:Station").is_some());
    assert!(!f.root().join("presets").exists(), "nothing of it is written into the project");

    // Deleting it takes two presses.
    f.click("preset-delete");
    assert!(file.is_file());
    f.click("preset-delete");
    assert!(!file.exists() && f.rt.find("preset:Station").is_none());
}

#[test]
fn ai_task_suggestions_wait_in_the_inbox_until_applied() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn fake(ask: &Ask, _: &Credentials) -> Result<String, String> {
        assert_eq!((ask.mode, ask.text.as_str()), (Mode::Tasks, "# Night watch\n\nThe lamp burns oil.\n"));
        Ok(if CALLS.fetch_add(1, Ordering::SeqCst) == 0 { "I have no ideas.".to_string() } else { "Tasks:\n- Record wind :: Needed for the tower.\n2. Sketch the gate\n".to_string() })
    }
    let mut f = fixture();
    f.rt.state.ai_runner = fake;
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Blocks");
    f.add("Night watch");
    f.click("record-body");
    f.enter("The lamp burns oil.");
    f.cmd('s');
    let done = |s: &State| s.ai_job.as_ref().is_some_and(|j| j.stage == AiStage::Done);

    f.click("block-ai-tasks");
    assert_eq!(CALLS.load(Ordering::SeqCst), 0, "nothing is sent before Send");
    f.click("ai-send");
    f.settle("the reply", done);
    // A reply without task lines adds nothing and can be asked again.
    f.click("ai-keep");
    assert!(matches!(f.rt.state.ai_job.as_ref().unwrap().stage, AiStage::Failed(_)) && f.rt.state.proposals.is_empty());
    f.click("ai-send");
    f.settle("the second reply", done);
    f.click("ai-keep");

    assert!(f.rt.state.tasks.is_empty(), "a suggestion is not a task yet");
    let waiting: Vec<_> = f.rt.state.proposals.iter().map(|p| (p.title.clone(), p.body_md.clone())).collect();
    assert_eq!(waiting, [("Record wind".to_string(), "Needed for the tower.".to_string()), ("Sketch the gate".to_string(), String::new())]);
    assert!(f.rt.state.proposals[0].source.starts_with("CedarHub AI (Hermes"));
    assert!(f.rt.state.proposals[0].note.contains("the design block \"Night watch\""));

    f.click("tab:Inbox");
    f.click("proposal-apply");
    assert_eq!(f.rt.state.tasks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Record wind"]);
    f.click("proposal-reject");
    assert!(f.rt.state.proposals.is_empty() && f.rt.state.tasks.len() == 1);
}

#[test]
fn the_ai_chat_hides_sends_only_on_send_and_changes_nothing() {
    static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    fn fake(ask: &Ask, _: &Credentials) -> Result<String, String> {
        assert_eq!(ask.mode, Mode::Chat);
        let mut seen = SEEN.lock().unwrap();
        seen.push(ask.text.clone());
        if seen.len() == 3 { Err("Cannot reach Hermes: refused".to_string()) } else { Ok(format!("reply {}", seen.len())) }
    }
    let seen = || SEEN.lock().unwrap().clone();
    let mut f = fixture();
    f.rt.state.ai_runner = fake;
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Blocks");
    let block = f.add("Night watch");
    f.click("record-body");
    f.enter("The lamp burns oil.");
    f.cmd('s');

    assert!(f.rt.find("chat").is_none(), "the chat starts hidden");
    f.click("chat-toggle");
    assert!(f.rt.find("chat").is_some() && f.rt.find("chat-destination").is_some());
    assert!(Settings::load(&f.tmp.path().join("config/settings.toml")).chat_open);
    // Without a look in the project only the message goes; the choice is kept.
    f.click("chat-context");
    assert!(!Settings::load(&f.tmp.path().join("config/settings.toml")).chat_context);

    f.click("chat-input");
    f.enter("How long is the night?");
    assert!(seen().is_empty(), "typing sends nothing");
    f.click("chat-send");
    f.settle("the reply", |s| !s.chat_waiting);
    assert_eq!(seen(), ["How long is the night?\n"]);
    assert_eq!(f.rt.state.chat.iter().map(|t| (t.user, t.text.as_str())).collect::<Vec<_>>(), [(true, "How long is the night?"), (false, "reply 1")]);

    // The open block goes along only when ticked, and only once.
    f.click("chat-attach");
    f.click("chat-input");
    f.enter("And this block?");
    f.click("chat-send");
    f.settle("the second reply", |s| !s.chat_waiting);
    assert_eq!(seen()[1], "Earlier in this chat:\n\nDesigner: How long is the night?\n\nAssistant: reply 1\n\nAttached from the project (block \"Night watch\"):\n\n# Night watch\n\nThe lamp burns oil.\n\nThe designer's message now:\n\nAnd this block?\n");
    assert!(!f.rt.state.chat_attach && f.rt.state.chat[2].note == "with block \"Night watch\"");

    // A failure is shown and the message stays in the chat.
    f.click("chat-input");
    f.enter("Again");
    f.click("chat-send");
    f.settle("the failure", |s| !s.chat_waiting);
    assert!(f.rt.find("chat-error").is_some() && f.rt.state.chat.len() == 5);
    assert!(!seen()[2].contains("Attached from the project"));

    // Nothing in the project changed.
    let stored = f.db().blocks().unwrap().into_iter().find(|b| b.id == block).map(|b| (b.body_md, b.version)).unwrap();
    assert_eq!(stored, ("The lamp burns oil.".to_string(), 2));
    assert!(f.rt.state.proposals.is_empty() && f.rt.state.tasks.is_empty());

    f.click("chat-clear");
    assert!(f.rt.state.chat.is_empty() && f.rt.find("chat-error").is_none());
    f.click("chat-hide");
    assert!(f.rt.find("chat").is_none());
    assert!(!Settings::load(&f.tmp.path().join("config/settings.toml")).chat_open);
}

#[test]
fn a_card_is_dragged_to_another_column_and_a_plain_press_still_opens_it() {
    let mut f = fixture();
    f.click("tab:Tasks");
    let wind = f.add("Record wind");
    f.click("task-board");
    let status = |f: &Fixture| f.rt.state.tasks.iter().find(|t| t.id == wind).unwrap().status.clone();
    assert_eq!(status(&f), "todo");
    let centre = |f: &Fixture, key: &str| {
        let ([x, y, w, h], _) = f.rt.presented(key).unwrap_or_else(|| panic!("{key} is shown"));
        (x + w / 2.0, y + h / 2.0)
    };

    let (from, to) = (centre(&f, &format!("card-box:{wind}")), centre(&f, "column:done"));
    f.rt.pointer_move(from.0, from.1);
    f.rt.pointer_down(from.0, from.1);
    f.rt.pointer_move(from.0 + 40.0, from.1);
    f.rt.frame(0.0);
    assert_eq!(f.rt.state.dragging.as_deref(), Some(wind.as_str()));
    f.rt.pointer_move(to.0, to.1);
    f.rt.frame(0.0);
    assert_eq!(f.rt.state.drop_status, Some("done"));
    assert_eq!(status(&f), "todo", "nothing moves before the drop");
    f.rt.pointer_up(to.0, to.1);
    f.rt.frame(0.0);
    assert_eq!(status(&f), "done");
    assert!(f.rt.state.dragging.is_none() && f.rt.state.drop_status.is_none());
    assert!(f.db().tasks().unwrap()[0].done_at.is_some());

    // Dropped outside any column, the card stays where it was.
    let from = centre(&f, &format!("card-box:{wind}"));
    f.rt.pointer_move(from.0, from.1);
    f.rt.pointer_down(from.0, from.1);
    f.rt.pointer_move(from.0, from.1 + 40.0);
    f.rt.pointer_move(700.0, 20.0);
    f.rt.pointer_up(700.0, 20.0);
    f.rt.frame(0.0);
    assert_eq!(status(&f), "done");
    assert!(f.rt.state.dragging.is_none());

    f.click(&format!("card:{wind}"));
    assert_eq!(f.rt.state.task_draft.as_ref().map(|d| d.id.clone()), Some(wind.clone()));
    // So does a press on the card beside its title: here, the empty part of its last row.
    f.rt.update(|s, _| s.task_draft = None);
    f.rt.frame(0.1);
    let (x, y) = f.rt.find(&format!("card-left:{wind}")).unwrap();
    f.rt.pointer_down(x - 60.0, y);
    f.rt.pointer_up(x - 60.0, y);
    f.rt.frame(0.5);
    assert_eq!(f.rt.state.task_draft.as_ref().map(|d| d.id.clone()), Some(wind.clone()));
}

#[test]
fn a_card_held_over_another_column_shows_where_it_lands() {
    let mut f = fixture();
    f.click("tab:Tasks");
    let wind = f.add("Record wind");
    f.click("task-board");
    let centre = |f: &Fixture, key: &str| {
        let ([x, y, w, h], _) = f.rt.presented(key).unwrap_or_else(|| panic!("{key} is shown"));
        (x + w / 2.0, y + h / 2.0)
    };
    let (from, to) = (centre(&f, &format!("card-box:{wind}")), centre(&f, "column:doing"));
    f.rt.pointer_move(from.0, from.1);
    f.rt.pointer_down(from.0, from.1);
    f.rt.pointer_move(from.0 + 40.0, from.1);
    f.rt.frame(0.0);
    assert!(f.rt.find("card-landing").is_none(), "no ghost in the card's own column");
    f.rt.pointer_move(to.0, to.1);
    f.rt.frame(0.0);
    let ([x, _, w, _], _) = f.rt.presented("card-landing").expect("the ghost stands in the column under the pointer");
    let ([cx, _, cw, _], _) = f.rt.presented("column:doing").unwrap();
    assert!(x >= cx && x + w <= cx + cw);
    f.rt.pointer_up(to.0, to.1);
    f.rt.frame(0.0);
    assert!(f.rt.find("card-landing").is_none());
    assert_eq!(f.rt.state.tasks[0].status, "doing");
}

#[test]
fn a_task_takes_subtasks_one_level_deep_and_a_due_date_from_the_calendar() {
    let mut f = fixture();
    f.click("tab:Tasks");
    let dock = f.add("Build the dock");
    // Subtasks are written at once and stand under the task in the list.
    f.click("subtask-new");
    f.enter("Model the crane");
    f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    f.rt.frame(0.1);
    f.click("subtask-new");
    f.enter("Texture the crane");
    f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    f.rt.frame(0.1);
    assert_eq!(f.error(), None);
    let subs: Vec<String> = f.rt.state.subtasks(&dock).map(|t| t.id.clone()).collect();
    assert_eq!(subs.len(), 2);
    assert!(f.rt.find(&format!("record:{}", subs[0])).is_some());
    f.click(&format!("subtask-check:{}", subs[0]));
    assert_eq!(f.rt.state.tasks.iter().find(|t| t.id == subs[0]).unwrap().status, "done");

    // A subtask names its task and takes no subtasks itself.
    f.click(&format!("subtask:{}", subs[1]));
    assert_eq!(f.rt.state.task_draft.as_ref().unwrap().id, subs[1]);
    assert!(f.rt.find("subtask-new").is_none() && f.rt.find("task-parent").is_some());
    f.click("task-parent");
    assert_eq!(f.rt.state.task_draft.as_ref().unwrap().id, dock);

    // The calendar fills the Due field; Save writes it.
    f.rt.update(|s, _| s.today = "2026-12-09".to_string());
    f.click("due-calendar");
    assert!(f.rt.find("calendar-day:2026-12-31").is_some() && f.rt.find("calendar-day:2026-12-32").is_none());
    f.click("calendar-next");
    assert!(f.rt.find("calendar-day:2027-01-15").is_some());
    f.click("calendar-day:2027-01-15");
    assert!(f.rt.state.calendar.is_none() && f.rt.find("calendar").is_none());
    assert_eq!(f.rt.state.task_draft.as_ref().unwrap().extra.text, "2027-01-15");
    f.click("record-save");
    assert_eq!(f.error(), None);
    assert_eq!(f.db().tasks().unwrap().iter().find(|t| t.id == dock).unwrap().due_date.as_deref(), Some("2027-01-15"));
    f.click("due-calendar");
    assert!(f.rt.find("calendar-day:2027-01-15").is_some(), "it opens on the month of the date");
    f.click("calendar-clear");
    assert_eq!(f.rt.state.task_draft.as_ref().unwrap().extra.text, "");

    // The board shows the task as one card with its subtasks counted.
    f.click("record-save");
    f.click("task-board");
    assert!(f.rt.find(&format!("card:{dock}")).is_some() && f.rt.find(&format!("card:{}", subs[0])).is_none());
    assert!(f.rt.find(&format!("card-subs:{dock}")).is_some());

    // Deleting the task takes its subtasks along.
    f.click(&format!("card:{dock}"));
    f.click("record-delete");
    f.click("prompt-delete");
    assert!(f.db().tasks().unwrap().is_empty());
}

#[test]
fn the_tag_editor_renames_joins_recolours_and_deletes_tags() {
    let mut f = gallery();
    f.click("tab:Tasks");
    let wind = f.add("Record wind");
    f.rt.update(|s, _| {
        for tag in ["audio", "sound"] {
            s.tag_edit = rune::TextEdit::new(tag);
            s.add_tag();
        }
    });
    f.rt.frame(0.1);
    let root = f.rt.state.root.clone().unwrap();
    {
        let store = Store::open_existing(&root).unwrap().unwrap();
        store.tag_file(Path::new("art/a dock.png"), "dock").unwrap();
    }
    f.click("task-board");
    f.click("tags-edit");
    assert!(f.rt.find("tag-row:task:audio").is_some() && f.rt.find("tag-row:file:dock").is_some());

    // A press on a task tag changes its colour.
    let colour = |f: &Fixture, name: &str| f.rt.state.tags.iter().find(|g| g.name == name).map(|g| g.color);
    let before = colour(&f, "audio");
    f.click("tag-color:task:audio");
    assert_ne!(colour(&f, "audio"), before);

    // Renaming to the name of another tag joins the two.
    f.click("tag-rename:task:sound");
    f.cmd('a');
    f.enter("audio");
    f.click("tag-rename-ok");
    assert_eq!(f.error(), None);
    assert_eq!(f.rt.state.tags.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["audio"]);
    assert_eq!(f.rt.state.tasks.iter().find(|t| t.id == wind).unwrap().tags, ["audio"]);

    // A file tag gets a new name; spaces become a dash.
    f.click("tag-rename:file:dock");
    f.cmd('a');
    f.enter("old dock");
    f.click("tag-rename-ok");
    assert_eq!(f.error(), None);
    assert_eq!(f.db().file_tags(Path::new("art/a dock.png")).unwrap(), ["old-dock"]);

    // Delete takes two presses, and the task stays.
    f.click("tag-delete:task:audio");
    assert_eq!(f.rt.state.tags.len(), 1);
    f.click("tag-delete:task:audio");
    assert!(f.rt.state.tags.is_empty() && f.rt.state.tasks.len() == 1);
    f.click("tag-delete:file:old-dock");
    f.click("tag-delete:file:old-dock");
    assert!(f.db().file_tag_counts().unwrap().is_empty());
    f.click("prompt-cancel");
    assert!(f.rt.state.prompt.is_none());
}

#[test]
fn the_tree_marks_files_it_cannot_show_and_the_filter_hides_them() {
    let mut f = fixture();
    fs::create_dir_all(f.root().join("sources/deep")).unwrap();
    fs::write(f.root().join("sources/deep/hero.psd"), [0x38, 0x42, 0x50, 0x53, 0, 1, 0, 0]).unwrap();
    fs::create_dir_all(f.root().join("empty")).unwrap();
    fs::write(f.root().join("notes/layers.psd"), [0x38, 0x42, 0x50, 0x53, 0, 1, 0, 0]).unwrap();
    fs::write(f.root().join("notes/code.xyz"), "plain text with an odd extension\n").unwrap();
    f.rt.update(|s, _| {
        s.set_dir_open(Path::new("notes"), true);
        s.rebuild_rows();
    });
    f.rt.frame(0.1);
    let row = |f: &Fixture, rel: &str| f.rt.state.rows.iter().find(|r| r.rel == Path::new(rel)).map(|r| r.unsupported);
    assert_eq!(row(&f, "notes/layers.psd"), Some(true));
    assert_eq!(row(&f, "notes/code.xyz"), Some(false));
    assert_eq!(row(&f, "sources"), Some(false));
    assert!(f.rt.find(&path_key("tree-unsupported", Path::new("notes/layers.psd"))).is_some());

    f.click("tree-filter");
    assert_eq!(row(&f, "notes/layers.psd"), None);
    assert_eq!(row(&f, "sources"), None, "a folder with nothing to show goes too");
    assert!(row(&f, "notes/code.xyz").is_some() && row(&f, "empty").is_some() && row(&f, "notes").is_some());
    assert!(Settings::load(&f.settings()).hide_unsupported);
    f.click("tree-filter");
    assert!(row(&f, "notes/layers.psd").is_some() && row(&f, "sources").is_some());
    assert!(!Settings::load(&f.settings()).hide_unsupported);
}

#[test]
fn a_3d_model_opens_in_the_viewer_turns_and_zooms() {
    use cedarhub::app::AssetKind;
    let mut f = fixture();
    let cube = "v -1 -1 -1\nv 1 -1 -1\nv 1 1 -1\nv -1 1 -1\nv -1 -1 1\nv 1 -1 1\nv 1 1 1\nv -1 1 1\nf 1 2 3 4\nf 5 6 7 8\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\n";
    fs::write(f.root().join("notes/crate.obj"), cube).unwrap();
    fs::write(f.root().join("notes/broken.obj"), "v 0 0 0\n").unwrap();
    fs::write(f.root().join("notes/tower.fbx"), [0u8; 16]).unwrap();
    f.rt.update(|s, _| s.rebuild_rows());
    f.rt.frame(0.0);
    f.click_path("notes");
    f.click_path("notes/crate.obj");
    let view = |f: &Fixture| match &f.rt.state.asset.as_ref().expect("the model opens").kind {
        AssetKind::Model(m) => (m.view, m.mesh.triangles.len()),
        _ => panic!("not a model"),
    };
    let first = view(&f);
    assert_eq!(first.1, 12);
    assert!(f.rt.find("model-view").is_some() && f.rt.find("model-count").is_some() && f.rt.find("save").is_none());
    assert_eq!(f.disk("notes/crate.obj"), cube, "looking changes nothing");

    f.click("model-zoom-in");
    assert!(view(&f).0.zoom > first.0.zoom);
    let ([x, y, w, h], _) = f.rt.presented("model-view").unwrap();
    f.rt.pointer_move(x + w / 2.0, y + h / 2.0);
    f.rt.pointer_down(x + w / 2.0, y + h / 2.0);
    f.rt.pointer_move(x + w / 2.0 + 50.0, y + h / 2.0);
    f.rt.pointer_up(x + w / 2.0 + 50.0, y + h / 2.0);
    f.rt.frame(0.0);
    assert!(view(&f).0.yaw > first.0.yaw, "a drag turns the model");
    f.click("model-top");
    assert!(view(&f).0.pitch != first.0.pitch, "the model is seen from above");
    f.click("model-reset");
    assert_eq!(view(&f).0, first.0);

    // A file that is not a model keeps what was shown; FBX is named, not read.
    f.click_path("notes/broken.obj");
    assert!(f.error().is_some_and(|e| e.contains("no triangles")) && view(&f).1 == 12);
    f.click_path("notes/tower.fbx");
    assert!(matches!(f.rt.state.asset.as_ref().unwrap().kind, AssetKind::Foreign) && f.rt.find("menu:asset-more").is_some());
}

#[test]
fn a_sound_opens_in_the_player_without_playing() {
    use cedarhub::app::AssetKind;
    let mut f = fixture();
    // A one-sample 8-bit WAV.
    let mut wav = b"RIFF".to_vec();
    wav.extend_from_slice(&37u32.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    for v in [1u16, 1] { wav.extend_from_slice(&v.to_le_bytes()); }
    for v in [8000u32, 8000] { wav.extend_from_slice(&v.to_le_bytes()); }
    for v in [1u16, 8] { wav.extend_from_slice(&v.to_le_bytes()); }
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&1u32.to_le_bytes());
    wav.push(128);
    fs::write(f.root().join("notes/tap.wav"), &wav).unwrap();
    f.rt.update(|s, _| s.rebuild_rows());
    f.rt.frame(0.0);
    f.click_path("notes");
    f.click_path("notes/tap.wav");
    let asset = f.rt.state.asset.as_ref().expect("the sound opens in the player");
    let AssetKind::Sound(player, _) = &asset.kind else { panic!("not a sound") };
    assert!(!player.is_playing(), "nothing plays before Play");
    assert!(f.rt.state.doc.is_none());
    for key in ["asset-sound", "player-play", "player-bar", "player-time", "player-loop"] {
        assert!(f.rt.find(key).is_some(), "{key} is shown");
    }
    f.click("player-loop");
    assert!(f.rt.state.asset.as_ref().unwrap().kind.player().unwrap().looping());
    assert_eq!(fs::read(f.root().join("notes/tap.wav")).unwrap(), wav);
}

#[test]
fn the_gallery_lists_media_by_folder_sorts_and_moves_a_file_without_replacing() {
    let mut f = fixture();
    let png = [0x89u8, 0x50, 0x4e, 0x47];
    for d in ["refs/forest", "refs/gate"] {
        fs::create_dir_all(f.root().join(d)).unwrap();
    }
    for (file, n) in [("refs/b.png", 30), ("refs/a.png", 90), ("refs/tap.wav", 10), ("refs/forest/a.png", 5)] {
        let mut bytes = png.to_vec();
        bytes.resize(n, 0);
        fs::write(f.root().join(file), bytes).unwrap();
    }
    f.click("tab:Media");
    assert_eq!(f.rt.state.tab, Tab::Media);
    // The first look is the folder with the most media.
    assert_eq!(f.rt.state.media_dir, Path::new("refs"));
    let names = |f: &Fixture| f.rt.state.shown_media().map(|i| i.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&f), ["a.png", "b.png", "tap.wav"]);
    assert!(f.rt.find("media:refs|a.png").is_some() && f.rt.find("media-folder:refs|gate").is_some());

    f.click("media-sort:Size");
    assert_eq!(names(&f), ["tap.wav", "b.png", "a.png"]);
    f.click("media-sort:Size");
    assert_eq!(names(&f), ["a.png", "b.png", "tap.wav"]);
    f.click("media-kind:Sounds");
    assert_eq!(names(&f), ["tap.wav"]);
    f.click("media-kind:all");

    // Dragging a tile onto a folder moves the file there.
    let centre = |f: &Fixture, key: &str| {
        let ([x, y, w, h], _) = f.rt.presented(key).unwrap_or_else(|| panic!("{key} is shown"));
        (x + w / 2.0, y + h / 2.0)
    };
    let drag = |f: &mut Fixture, from: &str, to: &str| {
        let (a, b) = (centre(f, from), centre(f, to));
        f.rt.pointer_move(a.0, a.1);
        f.rt.pointer_down(a.0, a.1);
        f.rt.pointer_move(a.0 + 30.0, a.1 + 10.0);
        f.rt.pointer_move(b.0, b.1);
        f.rt.frame(0.0);
        f.rt.pointer_up(b.0, b.1);
        f.rt.frame(0.0);
    };
    drag(&mut f, "media:refs|b.png", "media-folder:refs|gate");
    assert!(f.root().join("refs/gate/b.png").is_file() && !f.root().join("refs/b.png").exists());
    assert_eq!(names(&f), ["a.png", "tap.wav"]);
    assert!(f.error().is_none());

    // A name taken in the target folder is never replaced.
    drag(&mut f, "media:refs|a.png", "media-folder:refs|forest");
    assert!(f.error().is_some_and(|e| e.contains("exists")), "{:?}", f.error());
    assert_eq!(fs::read(f.root().join("refs/forest/a.png")).unwrap().len(), 5);
    assert_eq!(fs::read(f.root().join("refs/a.png")).unwrap().len(), 90);

    fs::write(f.root().join("refs/gate/lamp.png"), TINY_PNG).unwrap();
    f.click("media-folder:refs|gate");
    assert_eq!(names(&f).len(), 2);
    // A press opens the file in place, and Back returns to the tiles.
    f.click("media:refs|gate|lamp.png");
    assert_eq!(f.rt.state.tab, Tab::Media);
    assert_eq!(f.rt.state.selected.as_deref(), Some(Path::new("refs/gate/lamp.png")));
    assert!(f.rt.find("asset-image").is_some() && f.rt.find("media-grid").is_none());
    f.click("asset-close");
    assert!(f.rt.state.asset.is_none());
    assert!(f.rt.find("media-grid").is_some() && f.rt.find("asset-close").is_none());

    // A file opened in Files closes too.
    f.click("tab:Files");
    f.click_path("refs");
    f.click_path("refs/gate");
    f.click_path("refs/gate/lamp.png");
    assert!(f.rt.find("asset-image").is_some());
    f.click("asset-close");
    assert!(f.rt.state.asset.is_none() && f.rt.find("asset-close").is_none());
}

#[test]
fn media_folders_fold_and_files_are_renamed_by_rule_and_deleted() {
    let mut f = fixture();
    fs::create_dir_all(f.root().join("refs/forest/deep")).unwrap();
    for file in ["refs/b.png", "refs/a.png", "refs/c.png", "refs/forest/x.png"] {
        fs::write(f.root().join(file), [0x89u8, 0x50, 0x4e, 0x47]).unwrap();
    }
    f.click("tab:Media");
    assert_eq!(f.rt.state.media_dir, Path::new("refs"));

    // Folding a folder hides the folders inside it, and nothing else.
    assert!(f.rt.find("media-folder:refs|forest|deep").is_some());
    f.click("media-fold:refs|forest");
    assert!(f.rt.find("media-folder:refs|forest|deep").is_none() && f.rt.find("media-folder:refs|forest").is_some());
    f.click("media-fold:refs|forest");
    assert!(f.rt.find("media-folder:refs|forest|deep").is_some());
    f.click("media-fold:refs");
    assert!(f.rt.find("media-folder:refs|forest").is_none());
    f.click("media-fold:refs");

    // One ticked file is renamed through the usual name dialog.
    f.click("media-pick:refs|c.png");
    f.click("media-rename");
    f.rt.update(|s, _| s.name_edit = rune::TextEdit::new("gate.png"));
    f.rt.frame(0.0);
    f.click("name-ok");
    assert_eq!(f.error(), None);
    assert!(f.root().join("refs/gate.png").is_file() && !f.root().join("refs/c.png").exists());
    assert_eq!(f.rt.state.tab, Tab::Media);

    // Several are renamed by a rule; the dialog shows the names first and a bad rule renames nothing.
    f.click("media-pick-all");
    assert_eq!(f.rt.state.picked().len(), 3);
    f.click("media-batch");
    assert!(f.rt.find("batch-preview").is_some());
    f.rt.update(|s, _| s.batch_rule = rune::TextEdit::new("same"));
    f.rt.frame(0.0);
    assert!(f.rt.find("batch-error").is_some(), "one name for three files is refused");
    f.click("batch-ok");
    assert!(f.root().join("refs/a.png").is_file(), "nothing is renamed by a refused rule");
    f.rt.update(|s, _| s.batch_rule = rune::TextEdit::new("lamp_{n:02}"));
    f.rt.frame(0.0);
    assert!(f.rt.find("batch-error").is_none());
    f.click("batch-ok");
    assert_eq!(f.error(), None);
    for (old, new) in [("a.png", "lamp_01.png"), ("b.png", "lamp_02.png"), ("gate.png", "lamp_03.png")] {
        assert!(f.root().join("refs").join(new).is_file() && !f.root().join("refs").join(old).exists(), "{old} is {new}");
    }
    assert!(f.rt.state.picked().is_empty());

    // Delete asks first and removes only the ticked files.
    f.click("media-pick:refs|lamp_02.png");
    f.click("media-pick:refs|lamp_03.png");
    f.click("media-delete");
    assert!(f.root().join("refs/lamp_02.png").is_file(), "nothing goes before the confirmation");
    f.click("prompt-cancel");
    assert!(f.root().join("refs/lamp_02.png").is_file());
    f.click("media-delete");
    f.click("prompt-delete");
    assert_eq!(f.error(), None);
    assert!(!f.root().join("refs/lamp_02.png").exists() && !f.root().join("refs/lamp_03.png").exists());
    assert!(f.root().join("refs/lamp_01.png").is_file() && f.root().join("refs/forest/x.png").is_file());
}

#[test]
fn the_unity_project_folder_is_marked_and_only_read() {
    let mut f = fixture();
    let game = f.root().join("Game");
    for dir in ["ProjectSettings", "Assets/Art"] {
        fs::create_dir_all(game.join(dir)).unwrap();
    }
    fs::write(game.join("ProjectSettings/ProjectVersion.txt"), "m_EditorVersion: 6000.6.4f1\n").unwrap();
    fs::write(game.join("Assets/Art/lamp.png"), [0x89u8, 0x50, 0x4e, 0x47]).unwrap();
    fs::write(game.join("Assets/notes.txt"), "from Unity").unwrap();
    fs::write(f.root().join("lamp.png"), [0x89u8, 0x50, 0x4e, 0x47]).unwrap();
    let root = f.root();
    f.rt.update(move |s, _| s.set_root(&root));
    f.rt.frame(0.0);
    assert_eq!(f.rt.state.game_dirs, [PathBuf::from("Game")]);
    assert!(f.rt.find("game-badge:Game").is_some(), "the tree marks the game folder");

    // A text file inside opens, but Save refuses it.
    f.click_path("Game");
    f.click_path("Game/Assets");
    f.click_path("Game/Assets/notes.txt");
    assert!(f.rt.find("doc-read-only").is_some());
    f.type_text("edit ");
    f.cmd('s');
    assert!(f.error().is_some_and(|e| e.contains("only reads")), "{:?}", f.error());
    assert_eq!(fs::read_to_string(game.join("Assets/notes.txt")).unwrap(), "from Unity");
    f.cmd('z');
    f.rt.update(|s, _| s.notice = None);

    // Delete, rename and new entries are refused inside it.
    f.click_path("Game/Assets/notes.txt");
    f.cmd('n');
    assert!(f.rt.find("name-ok").is_none() && f.error().is_some_and(|e| e.contains("only reads")));
    f.rt.update(|s, _| s.ask_delete());
    assert!(f.rt.state.prompt.is_none());

    // The gallery shows it without file commands, and nothing can be dragged into it.
    f.click("tab:Media");
    f.click("media-folder:Game|Assets|Art");
    assert!(f.rt.find("media-read-only").is_some() && f.rt.find("media-commands").is_none());
    assert!(f.rt.find("media-pick:Game|Assets|Art|lamp.png").is_none());
    f.rt.update(|s, _| s.move_media(Path::new("lamp.png"), Path::new("Game/Assets/Art")));
    assert!(f.error().is_some_and(|e| e.contains("only reads")));
    assert!(f.root().join("lamp.png").is_file());
    f.rt.update(|s, _| s.move_media(Path::new("Game/Assets/Art/lamp.png"), Path::new("")));
    assert!(game.join("Assets/Art/lamp.png").is_file());
}

#[test]
fn mermaid_diagrams_draw_beside_the_text_and_never_change_it() {
    let mut f = fixture();
    let text = "# Flow\n\n```mermaid\nflowchart LR\n  A[Gate] --> B[Tower]\n```\n\n```mermaid\nnot a diagram\n```\n";
    fs::write(f.root().join("notes/flow.md"), text).unwrap();
    f.rt.update(|s, _| s.rebuild_rows());
    f.rt.frame(0.0);
    f.click_path("notes");
    f.click_path("notes/relay.md");
    assert!(f.rt.find("diagram-pane").is_none() && f.rt.find("diagrams").is_none(), "no pane without a diagram");
    f.click_path("notes/flow.md");
    assert!(f.rt.find("diagram-pane").is_some() && f.rt.find("diagram:0").is_some());
    assert!(f.rt.find("diagram-error:1").is_some(), "a block that is not a diagram says so");
    assert!(!f.rt.state.doc.as_ref().unwrap().dirty() && f.disk("notes/flow.md") == text);

    f.click("diagrams");
    assert!(f.rt.find("diagram-pane").is_none() && !f.rt.state.settings.diagrams);
    assert!(!Settings::load(&f.tmp.path().join("config/settings.toml")).diagrams);
    f.click("diagrams");
    assert!(f.rt.find("diagram-pane").is_some());

    // A new .mmd file starts with a diagram and draws at once.
    f.rt.update(|s, _| s.selected = None);
    f.cmd('n');
    f.cmd('a');
    f.enter("map.mmd");
    f.click("name-ok");
    assert!(f.disk("map.mmd").starts_with("flowchart TD\n"));
    assert!(f.doc_text().starts_with("flowchart TD\n") && f.rt.find("diagram:0").is_some());
}

#[test]
fn statistics_show_a_unity_project_and_leave_its_generated_folders_out() {
    let mut f = fixture();
    f.click("tab:Stats");
    assert!(f.rt.state.unity.is_none());
    assert!(f.rt.find("stats-unity").is_none(), "no Unity card without a Unity project");
    let before = f.rt.state.files.as_ref().unwrap().files;

    let game = f.root().join("Game");
    for dir in ["ProjectSettings", "Assets/Scenes", "Library"] {
        fs::create_dir_all(game.join(dir)).unwrap();
    }
    fs::write(game.join("ProjectSettings/ProjectVersion.txt"), "m_EditorVersion: 6000.6.4f1\n").unwrap();
    fs::write(game.join("Assets/Scenes/Dock.unity"), "scene").unwrap();
    fs::write(game.join("Library/cache.bin"), vec![0u8; 9000]).unwrap();
    f.click("stats-refresh");

    let unity = f.rt.state.unity.clone().expect("the Unity project is read");
    assert_eq!((unity.dir.as_path(), unity.version.as_str(), unity.scenes), (Path::new("Game"), "6000.6.4f1", 1));
    for key in ["stats-unity", "stat:unity-version", "stat:unity-scenes", "stats-unity-lists"] {
        assert!(f.rt.find(key).is_some(), "{key} is shown");
    }
    let files = f.rt.state.files.clone().unwrap();
    assert_eq!(files.files, before + 2, "Library is not counted");
    assert!(files.heaviest.iter().all(|(rel, _)| !rel.starts_with("Game/Library")));
    assert!(!game.join(".cedarhub").exists() && fs::read_dir(&game).unwrap().count() == 3, "nothing is written into the Unity project");
}

/// The smallest GLB: one triangle.
fn triangle_glb() -> Vec<u8> {
    let mut json = br#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"buffers":[{"byteLength":36}],"bufferViews":[{"buffer":0,"byteLength":36}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}]}"#.to_vec();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let bin: Vec<u8> = [0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0].iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend((12 + 8 + json.len() as u32 + 8 + bin.len() as u32).to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(&json);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(&bin);
    out
}

/// A stand-in for Blender: for every model of its job list it writes a picture and, when asked,
/// a ready GLB, and notes the start in `runs`.
#[cfg(unix)]
fn fake_blender(f: &Fixture) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let dir = f.tmp.path();
    fs::write(dir.join("tri.glb"), triangle_glb()).unwrap();
    image::RgbaImage::from_pixel(8, 6, image::Rgba([200, 80, 40, 255])).save(dir.join("shot.png")).unwrap();
    let fake = dir.join("blender");
    fs::write(&fake, format!(r#"#!/bin/sh
for a; do list=$a; done
echo run >> '{0}/runs'
paths() {{ grep -o "\"$1\":\"[^\"]*" "$list" | cut -d'"' -f4; }}
paths glb | while read p; do cp '{0}/tri.glb' "$p"; done
n=0
paths png | while read p; do cp '{0}/shot.png' "$p"; echo "CEDARHUB done $n"; n=$((n+1)); done
paths turn | while read p; do echo turn >> '{0}/turns'; cp '{0}/shot.png' "$p"; echo "CEDARHUB done $n"; n=$((n+1)); done
"#, dir.display())).unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    fake
}

#[cfg(unix)]
#[test]
fn a_blender_file_opens_through_a_kept_copy_and_is_never_changed() {
    let mut f = fixture();
    let fake = fake_blender(&f);
    let runs = |f: &Fixture| fs::read_to_string(f.tmp.path().join("runs")).unwrap_or_default().lines().count();
    fs::write(f.root().join("notes/hero.blend"), "BLENDER").unwrap();
    fs::write(f.root().join("notes/old.dae"), "<COLLADA/>").unwrap();
    f.rt.update(|s, _| { s.blender = Some(fake.clone()); s.settings.model_previews = false; });
    f.click_path("notes");

    // Collada is not offered: Blender 5 does not read it.
    f.click_path("notes/old.dae");
    assert!(f.rt.find("asset-foreign").is_some() && f.rt.find("asset-blender").is_none());

    // With previews switched off, only the button starts Blender.
    f.click_path("notes/hero.blend");
    f.rt.update(|s, _| { s.poll(); });
    assert!(f.rt.find("asset-blender").is_some());
    assert!(f.rt.state.blender_busy.is_none() && runs(&f) == 0, "opening the file starts nothing");
    f.click("asset-blender");
    assert_eq!(f.rt.state.blender_busy.as_deref(), Some(Path::new("notes/hero.blend")));
    f.settle("the copy", |s| s.blender_busy.is_none());
    assert_eq!(f.error(), None);
    assert!(f.rt.find("model-view").is_some(), "the converted model is in the viewer");
    assert_eq!(f.disk("notes/hero.blend"), "BLENDER", "the source is only read");
    let names: Vec<_> = fs::read_dir(f.root().join("notes")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(names.len(), 3, "nothing is written beside it: {names:?}");

    // The next time the copy is there: no button, no Blender.
    f.click_path("notes/old.dae");
    f.click_path("notes/hero.blend");
    f.settle("the kept copy", |s| s.blender_busy.is_none());
    assert!(f.rt.find("model-view").is_some() && runs(&f) == 1);

    // With no Blender and no copy, the button is not there.
    f.rt.update(|s, _| s.blender = None);
    fs::write(f.root().join("notes/hero.blend"), "BLENDER 2").unwrap();
    f.click_path("notes/old.dae");
    f.click_path("notes/hero.blend");
    assert!(f.rt.find("asset-blender").is_none() && f.rt.find("menu:asset-more").is_some());
}

#[cfg(unix)]
#[test]
fn models_get_pictures_from_blender_once() {
    let mut f = fixture();
    let fake = fake_blender(&f);
    let runs = |f: &Fixture| fs::read_to_string(f.tmp.path().join("runs")).unwrap_or_default().lines().count();
    fs::create_dir_all(f.root().join("models")).unwrap();
    for name in ["a.fbx", "b.obj", "c.blend"] {
        fs::write(f.root().join("models").join(name), name).unwrap();
    }
    fs::write(f.root().join("models/d.dae"), "<COLLADA/>").unwrap();
    f.rt.update(|s, _| { s.blender = Some(fake); s.settings.model_turn = false; });
    f.click("tab:Media");
    f.rt.update(|s, _| s.open_media_dir(Path::new("models")));
    f.rt.frame(0.0);
    let tile = |f: &Fixture, name: &str| f.rt.find(&path_key("media-model", Path::new(name))).is_some();
    assert!(!tile(&f, "models/a.fbx") && f.rt.state.preview_waits(Path::new("models/a.fbx")));
    f.settle("the pictures", |s| !s.preview_waits(Path::new("models/a.fbx")) && s.busy(cedarhub::app::Busy::Previews).is_none());
    f.rt.frame(0.0);
    assert!(tile(&f, "models/a.fbx") && tile(&f, "models/b.obj") && tile(&f, "models/c.blend") && !tile(&f, "models/d.dae"));
    assert_eq!(runs(&f), 1, "one start of Blender for all of them");
    assert_eq!(fs::read_dir(f.root().join("models")).unwrap().count(), 4, "nothing is written into the project");

    // Another look, and a file that was moved, start nothing; a changed file is drawn again.
    fs::create_dir_all(f.root().join("moved")).unwrap();
    fs::rename(f.root().join("models/a.fbx"), f.root().join("moved/z.fbx")).unwrap();
    f.rt.update(|s, _| { s.refresh_media(); s.open_media_dir(Path::new("moved")); });
    f.rt.frame(0.0);
    f.rt.update(|s, _| { s.poll(); });
    assert!(tile(&f, "moved/z.fbx") && runs(&f) == 1);
    fs::write(f.root().join("moved/z.fbx"), "changed").unwrap();
    f.rt.update(|s, _| s.open_media_dir(Path::new("moved")));
    f.rt.frame(0.0);
    f.settle("the new picture", |s| !s.preview_waits(Path::new("moved/z.fbx")));
    assert_eq!(runs(&f), 2);

    // Settings: switched off, a new model keeps its word.
    f.rt.update(|s, _| s.toggle_model_previews());
    assert!(!Settings::load(&f.settings()).model_previews);
    fs::write(f.root().join("moved/y.fbx"), "new").unwrap();
    f.rt.update(|s, _| { s.refresh_media(); s.poll(); });
    f.rt.frame(0.0);
    assert!(!f.rt.state.preview_waits(Path::new("moved/y.fbx")) && runs(&f) == 2);
}

#[cfg(unix)]
#[test]
fn models_turn_on_their_tiles_after_one_more_run_of_blender() {
    let mut f = fixture();
    let fake = fake_blender(&f);
    let lines = |f: &Fixture, name: &str| fs::read_to_string(f.tmp.path().join(name)).unwrap_or_default().lines().count();
    fs::create_dir_all(f.root().join("models")).unwrap();
    for name in ["a.fbx", "b.obj"] {
        fs::write(f.root().join("models").join(name), name).unwrap();
    }
    f.rt.update(|s, _| s.blender = Some(fake));
    assert!(f.rt.state.settings.model_turn, "on unless it is switched off");
    f.click("tab:Media");
    f.rt.update(|s, _| s.open_media_dir(Path::new("models")));
    let turns = |s: &State| ["models/a.fbx", "models/b.obj"].iter().all(|rel| s.turntable(Path::new(rel), s.tile(), 1.0).is_some());
    f.settle("the turntables", |s| turns(s) && s.busy(cedarhub::app::Busy::Previews).is_none());
    // The pictures first, then a turntable for each, in one start or in two: the first model may
    // be ready before the second one is.
    let runs = lines(&f, "runs");
    assert!(matches!(runs, 2 | 3) && lines(&f, "turns") == 2, "{runs} starts");
    assert!(f.rt.find(&path_key("media-model", Path::new("models/a.fbx"))).is_some());
    assert_eq!(fs::read_dir(f.root().join("models")).unwrap().count(), 2, "nothing is written into the project");

    // The sheet moves behind the tile, frame by frame, without the window being drawn anew.
    let at = f.rt.state.turn_tile.get();
    f.rt.update(|s, _| {
        assert!(s.turn_tick().is_some());
        std::thread::sleep(std::time::Duration::from_millis(cedarhub::previews::TURN_MS + 10));
        s.turn_tick();
    });
    assert_ne!(f.rt.state.turn_tile.get(), at);

    // Another section stops it; back again, what was drawn is read and Blender is not asked.
    f.click("tab:Tasks");
    f.rt.update(|s, _| assert!(s.turn_tick().is_none()));
    f.click("tab:Media");
    f.settle("the kept turntables", turns);
    assert_eq!(lines(&f, "runs"), runs);

    // Switched off, the models stand still.
    f.rt.update(|s, _| s.toggle_model_turn());
    assert!(!Settings::load(&f.settings()).model_turn && !turns(&f.rt.state));
    f.rt.update(|s, _| assert!(s.turn_tick().is_none()));
}

#[test]
fn ai_generated_material_waits_in_the_inbox_as_a_block_proposal() {
    use cedarhub::ai::Gen;
    fn fake(ask: &Ask, _: &Credentials) -> Result<String, String> {
        assert_eq!((ask.mode, ask.text.as_str()), (Mode::Generate(Gen::Names), "# Night watch\n\nThe lamp burns oil.\n"));
        Ok("- **Lamp**: Emberglass, Oilwick\n".to_string())
    }
    let mut f = fixture();
    f.rt.state.ai_runner = fake;
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Blocks");
    f.add("Night watch");
    f.click("record-body");
    f.enter("The lamp burns oil.");
    f.cmd('s');

    f.click("block-ai-generate");
    assert_eq!(f.rt.state.ai_job.as_ref().unwrap().ask.mode, Mode::Generate(Gen::Ideas));
    f.click("ai-kind:Names");
    f.click("ai-send");
    f.settle("the reply", |s| s.ai_job.as_ref().is_some_and(|j| j.stage == AiStage::Done));
    assert!(f.rt.find("ai-kinds").is_none(), "the kind cannot change after sending");
    f.click("ai-keep");

    assert_eq!(f.rt.state.blocks.len(), 1, "nothing is a block yet");
    let p = f.rt.state.proposals[0].clone();
    assert_eq!(p.title, "Names: Night watch");
    assert!(p.body_md.starts_with("> Generated by AI (Hermes") && p.body_md.ends_with("- **Lamp**: Emberglass, Oilwick\n"));
    assert_eq!(f.rt.state.blocks[0].body_md, "The lamp burns oil.", "the source block is not touched");

    f.click("tab:Inbox");
    f.click("proposal-apply");
    assert_eq!(f.rt.state.blocks.len(), 2);
    assert!(f.rt.state.blocks.iter().any(|b| b.title == "Names: Night watch"));
}

#[test]
fn work_in_the_background_shows_a_moving_indicator_with_its_time_and_the_real_reason_when_it_fails() {
    use cedarhub::app::{Busy, GenStage};
    use cedarhub::generate::Request;
    fn slow(_: &Request, _: &Credentials) -> Result<Vec<Vec<u8>>, String> {
        cedarhub::generate::note("Step 2 of 3: Leonardo is drawing (asked 1 time(s), every 3 seconds).");
        std::thread::sleep(std::time::Duration::from_millis(1800));
        // What Leonardo says when it refuses with status 200.
        cedarhub::leonardo::created(200, br#"{"errors":[{"message":"Not enough api tokens","extensions":{"code":"unexpected"}}]}"#).map(|_| Vec::new())
    }
    let mut f = fixture();
    f.rt.state.gen_runner = slow;
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Generate");
    f.click("gen-start:image");
    assert!(f.rt.find("status-busy").is_none() && f.rt.state.busy(Busy::Generate).is_none());
    f.click("gen-prompt");
    f.enter("A lamp in fog");
    f.click("gen-send");
    // The indicator is there at once, in the form and in the status bar, and it moves.
    assert!(f.rt.find("gen-waiting").is_some() && f.rt.find("status-busy").is_some());
    f.settle("the indicator to move", |s| s.busy_frame >= 3 && s.busy(Busy::Generate).is_some_and(|secs| secs >= 1));
    assert!(f.rt.find("gen-waiting-time").is_some() && f.rt.find("gen-waiting-detail").is_some(), "what the provider reported is shown");
    // It is seen from another screen too.
    f.click("tab:Tasks");
    assert!(f.rt.find("status-busy").is_some());
    f.click("tab:Generate");
    f.settle("the failure", |s| s.gen_job.as_ref().is_some_and(|j| matches!(j.stage, GenStage::Failed(_))));
    let GenStage::Failed(why) = f.rt.state.gen_job.as_ref().unwrap().stage.clone() else { unreachable!() };
    assert_eq!(why, "Leonardo started no generation. It answered 200: Not enough api tokens (unexpected)");
    // Nothing is in work, so nothing moves any more.
    assert!(f.rt.find("status-busy").is_none() && f.rt.find("gen-waiting").is_none());
    let frame = f.rt.state.busy_frame;
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        f.rt.frame(0.02);
    }
    assert!(f.rt.state.busy_frame <= frame + 1);
}

#[test]
fn a_generated_picture_is_sent_only_on_send_and_saved_only_on_save() {
    use cedarhub::app::GenStage;
    use cedarhub::generate::{Request, What};
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn fake(request: &Request, _: &Credentials) -> Result<Vec<Vec<u8>>, String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        assert_eq!((request.what, request.prompt.as_str(), request.size.as_str()), (What::Image, "A lamp in fog", "1536x1024"));
        assert_eq!(request.provider(), "OpenAI");
        // A 1 x 1 PNG.
        Ok(vec![vec![0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89,
            0, 0, 0, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0, 5, 0, 1, 0xff, 0x89, 0x99, 0x3d, 0x1d,
            0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82]])
    }
    let mut f = fixture();
    f.rt.state.gen_runner = fake;
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Generate");
    assert!(f.rt.find("gen-empty").is_some() && f.rt.state.gen_job.is_none());
    f.click("gen-start:image");
    assert!(f.rt.state.prompt.is_none(), "the form is part of the tab, not a dialog");
    f.click("tab:Media");
    assert!(f.rt.find("media-generate-image").is_none(), "generation lives in its own tab");
    f.click("tab:Generate");

    // An empty prompt sends nothing.
    f.click("gen-send");
    assert!(matches!(f.rt.state.gen_job.as_ref().unwrap().stage, GenStage::Failed(_)));
    f.click("gen-size:1536x1024");
    f.click("gen-prompt");
    f.enter("A lamp in fog");
    assert_eq!(CALLS.load(Ordering::SeqCst), 0, "nothing is sent before Send");
    f.click("gen-send");
    f.settle("the picture", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
    assert!(f.rt.find("gen-picture").is_some());
    assert!(f.saved_none(), "nothing is written before Save");

    f.click("gen-keep");
    assert_eq!(f.error(), None);
    assert!(f.root().join("PreProduction/Concept/a-lamp-in-fog.png").is_file());
    assert_eq!(f.rt.state.tab, Tab::Generate);
    assert!(f.rt.find("asset-image").is_some(), "the saved picture is open, in Generate");

    // A second one with the same prompt gets its own name; Discard writes nothing.
    // The form kept the prompt and the size, and the saved file is listed in the tab.
    f.click("asset-close");
    f.click("tab:Generate");
    assert!(f.rt.find(&path_key("generated", Path::new("PreProduction/Concept/a-lamp-in-fog.png"))).is_some());
    f.click("gen-send");
    f.settle("the second picture", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    // Another kind cannot take the form's place while a result waits.
    f.click("gen-start:sound");
    assert!(f.error().is_some() && f.rt.state.gen_job.as_ref().unwrap().what == What::Image);
    f.click("gen-cancel");
    assert_eq!(fs::read_dir(f.root().join("PreProduction/Concept")).unwrap().count(), 1);
    let job = f.rt.state.gen_job.as_ref().unwrap();
    assert!(job.stage == GenStage::Edit && job.results.is_empty() && job.prompt.text == "A lamp in fog");
    // Close puts the form away.
    f.click("gen-cancel");
    assert!(f.rt.state.gen_job.is_none());
}

#[test]
fn the_tree_has_a_context_menu_and_files_move_between_folders() {
    use cedarhub::app::Prompt;
    let mut f = fixture();
    fs::create_dir_all(f.root().join("art")).unwrap();
    fs::write(f.root().join("art/other.txt"), "taken").unwrap();
    f.rt.update(|s, _| s.rebuild_rows());
    f.rt.frame(0.0);

    // A right click opens the menu for that row; a press outside closes it and changes nothing.
    let (x, y) = f.rt.find(&path_key("tree", Path::new("win.txt"))).unwrap();
    f.rt.secondary_down(x, y);
    f.rt.secondary_up(x, y);
    f.rt.frame(0.5);
    assert!(f.rt.find("tree-menu").is_some());
    assert_eq!(f.rt.state.selected.as_deref(), Some(Path::new("win.txt")));
    f.rt.pointer_down(900.0, 500.0);
    f.rt.pointer_up(900.0, 500.0);
    f.rt.frame(0.5);
    assert!(f.rt.state.tree_menu.is_none() && f.rt.state.prompt.is_none());

    // Rename and Delete are the same dialogs the buttons open.
    let menu = |f: &mut Fixture, rel: &str, item: &str| {
        let (x, y) = f.rt.find(&path_key("tree", Path::new(rel))).unwrap();
        f.rt.secondary_down(x, y);
        f.rt.secondary_up(x, y);
        f.rt.frame(0.5);
        f.click(&format!("tree-menu:{item}"));
    };
    menu(&mut f, "win.txt", "rename");
    assert!(matches!(f.rt.state.prompt, Some(Prompt::Name(_))));
    f.click("prompt-cancel");
    menu(&mut f, "win.txt", "delete");
    assert_eq!(f.rt.state.prompt, Some(Prompt::Delete(PathBuf::from("win.txt"))));
    f.click("prompt-cancel");
    assert!(f.root().join("win.txt").is_file());

    // Move to: the folder list; the file's own folder cannot be picked.
    menu(&mut f, "win.txt", "move");
    assert_eq!(f.rt.state.prompt, Some(Prompt::MoveTo(PathBuf::from("win.txt"))));
    f.click(&path_key("move-to", Path::new("")));
    assert!(f.rt.state.prompt.is_some(), "it is there already");
    f.click(&path_key("move-to", Path::new("notes")));
    assert_eq!(f.error(), None);
    assert!(f.root().join("notes/win.txt").is_file() && !f.root().join("win.txt").exists());

    // A name taken in the target folder is refused and the file stays.
    menu(&mut f, "other.txt", "move");
    f.click(&path_key("move-to", Path::new("art")));
    assert!(f.error().is_some());
    assert_eq!(f.disk("other.txt"), "other");
    assert_eq!(f.disk("art/other.txt"), "taken");

    // Dragging a file row onto a folder row moves it too.
    let from = f.rt.find(&path_key("tree", Path::new("blob.bin"))).unwrap();
    let to = f.rt.find(&path_key("tree", Path::new("art"))).unwrap();
    f.rt.pointer_move(from.0, from.1);
    f.rt.pointer_down(from.0, from.1);
    f.rt.pointer_move(from.0 + 40.0, from.1);
    f.rt.frame(0.1);
    f.rt.pointer_move(to.0, to.1);
    f.rt.frame(0.1);
    assert_eq!(f.rt.state.tree_drop.as_deref(), Some(Path::new("art")));
    f.rt.pointer_up(to.0, to.1);
    f.rt.frame(0.5);
    assert_eq!(f.error(), None);
    assert!(f.root().join("art/blob.bin").is_file() && !f.root().join("blob.bin").exists());
    assert!(f.rt.state.tree_drop.is_none());

    // A folder has no "Move to".
    let (x, y) = f.rt.find(&path_key("tree", Path::new("art"))).unwrap();
    f.rt.secondary_down(x, y);
    f.rt.secondary_up(x, y);
    f.rt.frame(0.5);
    assert!(f.rt.find("tree-menu:move").is_none() && f.rt.find("tree-menu:new-file").is_some());
}

#[test]
fn a_game_style_is_saved_once_and_goes_with_every_picture_until_none_is_picked() {
    use cedarhub::app::GenStage;
    use cedarhub::generate::{Request, Via};
    static SENT: std::sync::Mutex<Vec<Request>> = std::sync::Mutex::new(Vec::new());
    fn fake(request: &Request, _: &Credentials) -> Result<Vec<Vec<u8>>, String> {
        SENT.lock().unwrap().push(request.clone());
        Ok(vec![TINY_PNG.to_vec()])
    }
    let mut f = fixture();
    f.rt.state.gen_runner = fake;
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Generate");
    f.click("gen-start:image");
    f.click("gen-via:leonardo");
    f.form_click("gen-model:openai/gpt-image-2.6-flare");
    assert!(f.rt.find("gen-game-style:none").is_some() && f.rt.find("gen-style-delete").is_none());

    // A style needs its words and a name; it is a file next to the settings, never in the project.
    f.form_click("gen-style-save");
    assert!(f.error().is_some_and(|e| e.contains("name")), "{:?}", f.error());
    f.form_click("gen-style-text");
    f.enter("muted teal and rust, pixel grain");
    f.form_click("gen-style-name");
    f.enter("Cedar");
    f.form_click("gen-style-save");
    assert_eq!(f.error(), None);
    let file = f.root().join("../config/styles/Cedar.json");
    let saved = fs::read_to_string(&file).unwrap();
    assert!(saved.contains("muted teal and rust") && saved.contains("gpt-image-2.6-flare"), "{saved}");
    assert!(f.disk("../config/settings.toml").contains("gen_style = \"Cedar\""));
    assert!(f.rt.find("gen-game-style:Cedar").is_some());
    // The same name again is refused: a style is never replaced.
    f.form_click("gen-style-name");
    f.enter("Cedar");
    f.form_click("gen-style-save");
    assert!(f.error().is_some_and(|e| e.contains("already")), "{:?}", f.error());
    assert_eq!(fs::read_to_string(&file).unwrap(), saved);

    // The words go after the prompt, and the waiting screen shows the prompt as it went.
    f.click("gen-prompt");
    f.enter("A gate at night.");
    f.click("gen-send");
    f.settle("the picture", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    let sent = SENT.lock().unwrap().clone();
    assert_eq!((sent[0].prompt.as_str(), sent[0].via, sent[0].model()), ("A gate at night, muted teal and rust, pixel grain", Via::Leonardo, "GPT Image 2.6 Flare"));
    f.click("gen-cancel");

    // A form opened later starts in the style, on its model.
    f.click("gen-cancel");
    assert!(f.rt.state.gen_job.is_none());
    f.rt.update(|s, _| {
        s.settings.leonardo_model.clear();
        s.settings.image_via.clear();
    });
    f.click("gen-start:image");
    let job = f.rt.state.gen_job.as_ref().unwrap();
    assert_eq!((job.via, job.leonardo.model().id, job.style_text.text.as_str()), (Via::Leonardo, "openai/gpt-image-2.6-flare", "muted teal and rust, pixel grain"));

    // None takes the words away; Delete takes two presses and removes only the style's file.
    f.form_click("gen-game-style:none");
    assert_eq!(f.rt.state.gen_job.as_ref().unwrap().style_text.text, "");
    assert!(!f.disk("../config/settings.toml").contains("gen_style"));
    f.form_click("gen-game-style:Cedar");
    f.form_click("gen-style-delete");
    assert!(file.is_file(), "the first press only asks");
    f.form_click("gen-style-delete");
    assert!(!file.exists() && f.rt.find("gen-game-style:Cedar").is_none());
    assert!(f.root().join("PreProduction/Concept").read_dir().map_or(true, |mut d| d.next().is_none()), "nothing was saved into the project");
}

#[test]
fn statistics_show_what_generation_cost_as_the_providers_reported_it() {
    let mut f = fixture();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let old = now - 90 * 24 * 3600;
    fs::create_dir_all(f.root().join("../config")).unwrap();
    fs::write(f.root().join("../config/spending.tsv"), format!("{old}\tLeonardo\timage\t4\t24\tcredits\n{now}\tLeonardo\timage\t1\t7\tcredits\n{now}\tElevenLabs\tsound\t1\t\tcredits\nnot a line\n")).unwrap();
    f.click("tab:Stats");
    assert!(f.rt.find("spending:all:Leonardo").is_some() && f.rt.find("spending:month:Leonardo").is_some());
    assert!(f.rt.find("spending:month:ElevenLabs").is_some() && f.rt.find("spending-note").is_some());
    let all = cedarhub::spend::summary(&f.rt.state.spending, 0);
    assert_eq!((all[0].requests, all[0].results, all[0].cost()), (2, 5, "31 credits (reported)".to_string()));
    assert_eq!(all[1].cost(), "cost not reported by the provider");
    assert_eq!(cedarhub::spend::summary(&f.rt.state.spending, now - 3600)[0].cost(), "7 credits (reported)");
}

#[test]
fn the_update_is_looked_for_and_installed_only_after_a_confirmation() {
    use cedarhub::app::UpdateState;
    use cedarhub::update::Found;
    static INSTALLED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    fn found(_: &Path) -> Result<Found, String> {
        Ok(Found { behind: 2, subjects: vec!["Style presets".to_string(), "Spending".to_string()] })
    }
    fn install(repo: &Path, dest: &Path) -> Result<String, String> {
        assert!(cedarhub::update::is_checkout(repo));
        INSTALLED.lock().unwrap().push(dest.to_path_buf());
        Ok("Installed /Applications/CedarHub.app".to_string())
    }
    let mut f = fixture();
    f.rt.state.update_checker = |_| Err("git fetch failed: no network".to_string());
    f.rt.state.update_installer = install;
    assert_eq!(f.rt.state.update, UpdateState::Idle, "nothing is looked for on its own in a build that is not installed");
    f.click("settings");
    f.click("settings-page:updates");
    assert!(f.rt.find("update-not-installed").is_some());
    f.click("update-check");
    f.settle("the check", |s| !matches!(s.update, UpdateState::Checking));
    assert_eq!(f.rt.state.update, UpdateState::Failed("git fetch failed: no network".to_string()));

    // New commits, but this build is not an installed app: there is nothing to replace.
    f.rt.state.update_checker = found;
    f.click("update-check");
    f.settle("the check", |s| matches!(s.update, UpdateState::Found(_)));
    assert!(f.rt.find("update-install").is_none() && f.rt.find("update-chip").is_some());
    f.rt.update(|s, _| s.ask_update());
    assert!(f.rt.state.prompt.is_none());

    // An installed app: Update asks first, and only its second press runs the script.
    let dest = f.root().join("../Applications");
    f.rt.update(|s, _| s.update_dest = Some(dest.clone()));
    f.rt.frame(0.5);
    f.click("update-install");
    assert!(f.rt.find("prompt-update").is_some() && INSTALLED.lock().unwrap().is_empty());
    f.click("prompt-cancel");
    assert!(INSTALLED.lock().unwrap().is_empty() && matches!(f.rt.state.update, UpdateState::Found(_)));
    f.click("update-install");
    f.click("prompt-update");
    f.settle("the install", |s| matches!(s.update, UpdateState::Installed(_)));
    assert_eq!(INSTALLED.lock().unwrap().clone(), vec![dest]);
    assert!(f.rt.find("update-chip").is_none() && f.rt.find("update-install").is_none());
}

#[test]
fn leonardo_takes_references_a_seed_and_a_size_of_ones_own_only_where_the_model_does() {
    use cedarhub::app::GenStage;
    use cedarhub::generate::Request;
    use cedarhub::leonardo;
    static SENT: std::sync::Mutex<Vec<Request>> = std::sync::Mutex::new(Vec::new());
    fn fake(request: &Request, _: &Credentials) -> Result<Vec<Vec<u8>>, String> {
        SENT.lock().unwrap().push(request.clone());
        Ok(vec![TINY_PNG.to_vec()])
    }
    let mut f = fixture();
    f.rt.state.gen_runner = fake;
    f.rt.state.keys = Credentials::memory();
    std::fs::write(f.root().join("gate.png"), TINY_PNG).unwrap();
    std::fs::write(f.root().join("not-a-picture.png"), "text").unwrap();
    let (gate, bad) = (f.root().join("gate.png"), f.root().join("not-a-picture.png"));
    f.click("tab:Generate");
    f.click("gen-start:image");
    f.click("gen-via:leonardo");
    let pick = |f: &mut Fixture, key: &str| {
        let ((cx, cy), (_, y)) = (f.rt.find("gen-options-scroll").unwrap(), f.rt.find(key).unwrap_or_else(|| panic!("{key} is on the form")));
        f.rt.wheel_xy(cx, cy, 0.0, cy - y);
        f.rt.frame(0.5);
        f.click(key);
    };
    // Nano Banana 3 takes only its listed sizes: a ratio, then one of three sizes of it.
    assert!(f.rt.find("gen-ref-add").is_some() && f.rt.find("gen-size:custom").is_none() && f.rt.find("gen-levels").is_none());
    pick(&mut f, "gen-ratio:16:9");
    pick(&mut f, "gen-size:2720x1530");
    assert_eq!(f.rt.state.gen_job.as_ref().unwrap().leonardo.dimensions(), (2720, 1530));
    pick(&mut f, "gen-ratio:1:1");
    assert_eq!(f.rt.state.gen_job.as_ref().unwrap().leonardo.dimensions(), (2048, 2048), "the scale stays with another ratio");
    f.rt.update(|s, _| s.gen_ref_path(&bad));
    assert!(f.error().is_some_and(|e| e.contains("not a PNG")), "{:?}", f.error());
    assert!(f.rt.state.gen_job.as_ref().unwrap().refs.is_empty());

    // GPT Image 2.6 Flare takes a size of one's own; references stay with a change of model.
    f.rt.update(|s, _| s.gen_ref_path(&gate));
    pick(&mut f, "gen-model:openai/gpt-image-2.6-flare");
    for _ in 0..leonardo::MAX_REFS {
        f.rt.update(|s, _| s.gen_ref_path(&gate));
    }
    assert!(f.error().is_some_and(|e| e.contains("At most 6")), "{:?}", f.error());
    f.rt.frame(0.5);
    f.form_click("gen-ref-drop:6");
    assert_eq!(f.rt.state.gen_job.as_ref().unwrap().refs.len(), 5);
    assert!(f.rt.find("gen-refs-note").is_some());
    pick(&mut f, "gen-transparency");
    pick(&mut f, "gen-count:3");
    // It starts from the listed size and is brought inside the model's limits.
    pick(&mut f, "gen-size:custom");
    assert_eq!(f.rt.state.gen_job.as_ref().unwrap().width.text, "1024");
    pick(&mut f, "gen-width");
    f.rt.update(|s, _| s.gen_job.as_mut().unwrap().width = rune::TextEdit::new("5001"));
    f.rt.update(|s, _| s.gen_job.as_mut().unwrap().height = rune::TextEdit::new("771"));
    f.click("gen-prompt");
    f.enter("A guard");
    assert!(SENT.lock().unwrap().is_empty(), "nothing is sent before Send");
    f.click("gen-send");
    f.settle("the picture", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    let sent = SENT.lock().unwrap().clone();
    let body: serde_json::Value = serde_json::from_str(&leonardo::create(&sent[0].leonardo, &sent[0].prompt, "k").body).unwrap();
    let parameters = &body["parameters"];
    assert_eq!((parameters["width"].as_u64(), parameters["height"].as_u64(), parameters["quantity"].as_u64()), (Some(3840), Some(1280), Some(3)));
    assert_eq!(parameters["transparency"], serde_json::json!(true));
    let refs = parameters["guidances"]["image_reference"].as_array().unwrap();
    assert_eq!((refs.len(), refs[0]["image"]["type"].as_str()), (5, Some("BASE64")));
    assert!(refs[0]["image"]["data"].as_str().is_some_and(|d| !d.is_empty()));
    assert_eq!(body["public"], serde_json::json!(false));

    // Back to the model with listed sizes: the size of one's own goes away.
    f.click("gen-cancel");
    pick(&mut f, "gen-model:google/gemini-nano-banana-3");
    let job = f.rt.state.gen_job.as_ref().unwrap();
    assert_eq!((job.leonardo.custom, job.leonardo.dimensions(), job.refs.len()), (None, (1024, 1024), 5));
}

#[test]
fn concept_art_from_leonardo_takes_a_model_and_settings_and_keeps_the_pictures_picked() {
    use cedarhub::app::GenStage;
    use cedarhub::generate::{Request, Via, What};
    use cedarhub::leonardo;
    static SENT: std::sync::Mutex<Vec<Request>> = std::sync::Mutex::new(Vec::new());
    fn fake(request: &Request, _: &Credentials) -> Result<Vec<Vec<u8>>, String> {
        SENT.lock().unwrap().push(request.clone());
        // Two pictures, the second one a JPEG by its first bytes (the stand-in decodes as PNG).
        Ok(vec![TINY_PNG.to_vec(), TINY_PNG.to_vec()])
    }
    let mut f = fixture();
    f.rt.state.gen_runner = fake;
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Generate");
    f.click("gen-start:image");
    assert!(f.rt.find("gen-via:openai").is_some() && f.rt.find("gen-models").is_none(), "OpenAI is where it starts");
    f.click("gen-via:leonardo");
    assert!(f.rt.find("gen-models").is_some() && f.rt.find("gen-levels").is_none(), "Nano Banana 3 has no quality setting");

    // The settings scroll on their own, so each one is brought into sight before the press.
    let pick = |f: &mut Fixture, key: &str| {
        let ((cx, cy), (_, y)) = (f.rt.find("gen-options-scroll").unwrap(), f.rt.find(key).unwrap());
        f.rt.wheel_xy(cx, cy, 0.0, cy - y);
        f.rt.frame(0.5);
        f.click(key);
    };
    // Picks a model does not take go away with the model.
    pick(&mut f, "gen-model:openai/gpt-image-2.6-flare");
    pick(&mut f, "gen-level:HIGH");
    pick(&mut f, "gen-model:google/gemini-nano-banana-3");
    assert!(f.rt.find("gen-level:HIGH").is_none());
    assert_eq!(f.rt.state.gen_job.as_ref().unwrap().leonardo.level, None);
    pick(&mut f, "gen-model:openai/gpt-image-2.6-flare");
    pick(&mut f, "gen-level:HIGH");
    pick(&mut f, "gen-style:Game Concept");
    pick(&mut f, "gen-complexity:MEDIUM");
    pick(&mut f, "gen-size:1376x768");
    pick(&mut f, "gen-count:2");
    f.click("gen-prompt");
    f.enter("The gate of the station at night");
    assert!(SENT.lock().unwrap().is_empty(), "nothing is sent before Send");
    f.click("gen-send");
    f.settle("the pictures", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));

    let sent = SENT.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    let request = &sent[0];
    assert_eq!((request.what, request.via, request.provider(), request.model()), (What::Image, Via::Leonardo, "Leonardo", "GPT Image 2.6 Flare"));
    assert_eq!(request.prompt, "The gate of the station at night");
    let body: serde_json::Value = serde_json::from_str(&leonardo::create(&request.leonardo, &request.prompt, "k").body).unwrap();
    assert_eq!(body, serde_json::json!({
        "model": "openai/gpt-image-2.6-flare", "public": false,
        "parameters": { "prompt": "The gate of the station at night", "width": 1376, "height": 768, "quantity": 2, "quality": "HIGH",
            "style_ids": ["09d2b5b5-d7c5-4c02-905d-9f84051640f4"], "complexity": "MEDIUM", "prompt_enhance": "OFF" },
    }));

    // Both pictures are here; nothing is a file yet.
    assert!(f.rt.find("gen-picture").is_some() && f.rt.find("gen-result:2").is_some());
    assert!(f.saved_none());
    f.click("gen-result:2");
    assert_eq!(f.rt.state.gen_job.as_ref().unwrap().shown, 1);
    f.click("gen-keep-all");
    assert_eq!(f.error(), None);
    assert!(f.root().join("PreProduction/Concept/the-gate-of-the-station-at.png").is_file());
    assert!(f.root().join("PreProduction/Concept/the-gate-of-the-station-at 2.png").is_file());

    // The dialog opens on Leonardo and that model the next time, and "Save this one" keeps one.
    assert_eq!((f.rt.state.settings.image_via.as_str(), f.rt.state.settings.leonardo_model.as_str()), ("leonardo", "openai/gpt-image-2.6-flare"));
    assert!(f.disk("../config/settings.toml").contains("leonardo_model = \"openai/gpt-image-2.6-flare\""));
    f.click("asset-close");
    f.click("tab:Generate");
    f.click("gen-cancel");
    f.click("gen-start:image");
    assert!(f.rt.find("gen-style:Game Concept").is_some(), "Concept Art is still picked");
    f.click("gen-prompt");
    f.enter("Fog");
    f.click("gen-send");
    f.settle("the second pair", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    f.click("gen-keep");
    assert!(f.root().join("PreProduction/Concept/fog.png").is_file());
    assert_eq!(fs::read_dir(f.root().join("PreProduction/Concept")).unwrap().count(), 3);
}

#[test]
fn the_prompt_writer_asks_ai_for_a_prompt_for_the_picked_model_and_only_fills_the_form() {
    use cedarhub::ai::{Ask, Mode, Provider};
    use cedarhub::app::{AiStage, GenStage};
    use cedarhub::generate::Request;
    use cedarhub::keys::Credentials;
    use std::sync::Mutex;
    static ASKS: Mutex<Vec<Ask>> = Mutex::new(Vec::new());
    fn writer(ask: &Ask, _: &Credentials) -> Result<String, String> {
        ASKS.lock().unwrap().push(ask.clone());
        Ok("```\nA station gate at night in thick fog, one lamp, wide shot.\nNegative: text, logo\n```\n".to_string())
    }
    fn never(_: &Request, _: &Credentials) -> Result<Vec<Vec<u8>>, String> {
        panic!("the prompt writer generates nothing");
    }
    let mut f = fixture();
    f.rt.state.ai_runner = writer;
    f.rt.state.gen_runner = never;
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Generate");
    f.click("gen-start:image");
    f.click("gen-via:leonardo");

    // With no brief and no reference there is nothing to ask about.
    f.click("gen-write");
    assert!(f.error().is_some() && f.rt.state.prompt.is_none());

    // A reference is only read into memory; a file that is not a picture is refused.
    fs::write(f.root().join("ref.png"), TINY_PNG).unwrap();
    fs::write(f.root().join("fake.png"), "not a picture").unwrap();
    let (good, bad) = (f.root().join("ref.png"), f.root().join("fake.png"));
    f.rt.update(|s, _| s.gen_ref_path(&bad));
    assert!(f.error().is_some_and(|e| e.contains("not a PNG")));
    f.rt.update(|s, _| s.gen_ref_path(&good));
    f.rt.frame(0.5);
    assert_eq!(f.rt.state.gen_job.as_ref().unwrap().refs.len(), 1);
    assert!(f.rt.find("gen-ref:1").is_some() && !f.root().join("attachments").exists());
    f.click("gen-brief");
    f.enter("the gate at night");

    // The first press only shows what would go, and where.
    f.click("gen-write");
    assert_eq!(f.rt.state.prompt, Some(Prompt::Ai));
    assert!(ASKS.lock().unwrap().is_empty(), "nothing is sent before Send");
    let ask = f.rt.state.ai_job.as_ref().unwrap().ask.clone();
    assert_eq!((ask.mode, ask.provider, ask.images.len()), (Mode::Prompt, Provider::Hermes, 1));
    assert!(ask.text.contains("Target model: Leonardo Nano Banana 3 (google/gemini-nano-banana-3)") && ask.text.contains("Brief:\nthe gate at night"));
    assert!(ask.text.contains("no separate negative prompt") && ask.text.contains("1 attached (ref.png)"));
    assert!(f.rt.state.ai_job.as_ref().unwrap().subject.contains("1 reference picture(s) (ref.png)"));
    f.click("ai-send");
    f.settle("the prompt", |s| s.ai_job.as_ref().is_some_and(|j| j.stage == AiStage::Done));
    assert_eq!(f.rt.state.gen_job.as_ref().unwrap().prompt.text, "", "the reply is reviewed first");

    // Kept, it fills the prompt, and that is all.
    f.click("ai-keep");
    let job = f.rt.state.gen_job.as_ref().unwrap();
    assert_eq!(job.prompt.text, "A station gate at night in thick fog, one lamp, wide shot.");
    assert!(job.stage == GenStage::Edit && f.rt.state.prompt.is_none() && f.saved_none());
    assert_eq!(ASKS.lock().unwrap().len(), 1);

    // The claude command gets no pictures.
    f.rt.update(|s, _| s.settings.ai_provider = Provider::ClaudeCode);
    f.rt.frame(0.5);
    f.click("gen-write");
    let job = f.rt.state.ai_job.as_ref().unwrap();
    assert!(job.ask.images.is_empty() && job.subject.contains("not sent"));
    assert!(job.ask.text.contains("picked but not attached"));
    f.click("prompt-cancel");
    f.click("gen-ref-drop:1");
    assert!(f.rt.state.gen_job.as_ref().unwrap().refs.is_empty());
}

#[test]
fn a_picture_is_made_from_blocks_the_game_and_pictures_of_the_project() {
    use cedarhub::app::{GenStage, PictureUse, Source};
    use cedarhub::generate::Request;
    use std::sync::Mutex;
    static ASKS: Mutex<Vec<Ask>> = Mutex::new(Vec::new());
    static SENT: Mutex<Vec<Request>> = Mutex::new(Vec::new());
    fn writer(ask: &Ask, _: &Credentials) -> Result<String, String> {
        ASKS.lock().unwrap().push(ask.clone());
        Ok("A radio tower in fog.".to_string())
    }
    fn fake(request: &Request, _: &Credentials) -> Result<Vec<Vec<u8>>, String> {
        SENT.lock().unwrap().push(request.clone());
        Ok(vec![TINY_PNG.to_vec()])
    }
    let mut f = gallery();
    f.rt.state.ai_runner = writer;
    f.rt.state.gen_runner = fake;
    f.rt.state.keys = Credentials::memory();
    fs::create_dir_all(f.root().join(".cedarhub")).unwrap();
    fs::write(f.root().join(".cedarhub/game.json"), r#"{"setting": "A station by a cold sea."}"#).unwrap();
    f.click("tab:Blocks");
    let block = |f: &mut Fixture, title: &str, category: &str, body: &str| {
        let id = f.add(title);
        f.rt.update(|s, _| {
            let draft = s.block_draft.as_mut().unwrap();
            (draft.extra, draft.body) = (rune::TextEdit::new(category), rune::TextEdit::new(body));
            assert!(s.save_record(Kind::Block));
        });
        f.rt.frame(0.1);
        id
    };
    block(&mut f, "Russell", "Character", "## Outfit\nA navy coat.\n");
    block(&mut f, "Empty", "Place", "");
    let tower = block(&mut f, "Relay tower", "Place of work", "# Look\nA rusty radio tower.\n");

    // From the block itself: the form opens on it, and nothing is sent.
    f.rt.update(|s, tx| s.request(cedarhub::app::Intent::Record(Kind::Block, tower.clone()), tx));
    f.rt.frame(0.1);
    f.click("block-picture");
    assert_eq!((f.error(), f.rt.state.tab), (None, Tab::Generate));
    assert_eq!(f.rt.state.gen_sources, [Source::Item(cedarhub::find::Ref::Record(Kind::Block, tower))]);
    f.click("gen-via:leonardo");

    // More is ticked in the picker: the game's description, and a card, which goes as a card.
    f.click("gen-source-add");
    assert!(f.rt.find("source:Relay tower").is_some() && f.rt.find("source:Empty").is_none());
    f.click("source:About the game");
    f.click("source-search");
    f.enter("character");
    assert!(f.rt.find("source:Relay tower").is_none());
    f.click("source:Russell");
    f.click("prompt-cancel");
    assert!(f.rt.find("gen-source:3").is_some() && f.rt.find("gen-card:Russell").is_some());

    // A picture of the project is taken by a press, and dropped by another.
    f.click("gen-ref-add");
    assert_eq!((f.rt.state.prompt.clone(), f.rt.state.picture_use), (Some(Prompt::Picture), PictureUse::Reference));
    let gate = path_key("picture", Path::new("art/b gate.png"));
    for left in [1, 0, 1] {
        f.click(&gate);
        assert_eq!((f.error(), f.rt.state.gen_job.as_ref().unwrap().refs.len()), (None, left));
    }
    f.click("prompt-cancel");
    assert!(f.rt.find("gen-ref:1").is_some() && !f.root().join("attachments").exists());

    // With no word typed the writer gets all of it, in the text the confirmation shows.
    f.click("gen-shot:place");
    f.click("gen-write");
    let ask = f.rt.state.ai_job.as_ref().expect("the confirmation opens").ask.clone();
    for part in ["### Relay tower (design block)\n# Look\nA rusty radio tower.", "### About the game (overview)\nSetting: A station by a cold sea.", "- Russell: Outfit: A navy coat.", "Kind of picture: an environment concept", "Brief:\n(none; choose one strong picture"] {
        assert!(ask.text.contains(part), "{part} in {}", ask.text);
    }
    assert!(!ask.text.contains("### Russell") && ask.images.len() == 1 && ASKS.lock().unwrap().is_empty());
    f.click("ai-send");
    f.settle("the prompt", |s| s.ai_job.as_ref().is_some_and(|j| j.stage == AiStage::Done));
    f.click("ai-keep");
    f.click("gen-send");
    f.settle("the picture", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    let sent = SENT.lock().unwrap().clone();
    assert_eq!((sent[0].prompt.as_str(), sent[0].leonardo.refs.len()), ("A radio tower in fog.", 1));
    f.click("gen-cancel");

    // Without AI: the texts go into the prompt as they are.
    f.click("gen-sources-put");
    let prompt = f.rt.state.gen_job.as_ref().unwrap().prompt.text.clone();
    assert_eq!(prompt, "A radio tower in fog.\nRelay tower: Look: A rusty radio tower.\nAbout the game: Setting: A station by a cold sea.");
    assert_eq!((ASKS.lock().unwrap().len(), SENT.lock().unwrap().len()), (1, 1));
}

#[test]
fn a_long_confirmation_text_stays_inside_its_dialog() {
    let mut f = fixture();
    let long = PathBuf::from("art/a_very_long_folder_name_without_any_spaces_in_it_at_all/and_a_file_name_that_goes_on_and_on_for_review.glb");
    f.rt.update(|s, _| s.prompt = Some(Prompt::ToBlender(long)));
    f.rt.frame(0.5);
    let ([dx, dy, dw, dh], _) = f.rt.presented("prompt").unwrap();
    let ([x, y, w, h], _) = f.rt.presented("prompt-body").unwrap();
    assert!(x >= dx && x + w <= dx + dw, "the text is {w} wide in a dialog {dw} wide");
    assert!(y >= dy && y + h <= dy + dh && h > 100.0, "the text wraps onto several lines");
    let (_, wh) = cedarhub::WINDOW_SIZE;
    assert!(dy >= 0.0 && dy + dh <= wh, "the dialog is inside the window");
}

#[test]
fn the_leonardo_key_is_kept_in_the_credential_store_only() {
    let mut f = fixture();
    f.rt.state.keys = Credentials::memory();
    f.click("settings");
    f.click("settings-page:generation");
    f.settle("the key states", |s| s.media_keys.iter().all(|k| k.state == cedarhub::ai::KeyState::Missing));
    for (id, service, secret) in [("leonardo-key", cedarhub::leonardo::SERVICE, "leo-secret-1")] {
        f.click(id);
        for c in secret.chars() {
            f.rt.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
        }
        f.click(&format!("{id}-save"));
        f.settle("the key is stored", |s| s.media_keys.iter().filter(|k| k.state == cedarhub::ai::KeyState::Stored).count() >= 1 && s.media_keys.iter().all(|k| k.edit.text.is_empty()));
        let stored = f.rt.state.keys.read(service).unwrap().expect("the key is in the store");
        assert_eq!(stored.secret(), secret.as_bytes());
    }
    f.click("settings-close");
    let settings = f.disk("../config/settings.toml");
    assert!(!settings.contains("secret"), "{settings}");
    f.click("settings");
    f.click("leonardo-key-remove");
    f.settle("the key is gone", |s| s.media_keys[1].state == cedarhub::ai::KeyState::Missing);
    assert!(f.rt.state.keys.read(cedarhub::leonardo::SERVICE).unwrap().is_none());
}

#[test]
fn a_generated_sound_needs_its_own_key_and_opens_in_the_player() {
    use cedarhub::app::GenStage;
    use cedarhub::generate::{Request, What};
    fn fake(request: &Request, _: &Credentials) -> Result<Vec<Vec<u8>>, String> {
        assert_eq!((request.what, request.seconds), (What::Sound, 5));
        Ok(vec![b"ID3 not really a sound".to_vec()])
    }
    let mut f = fixture();
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Generate");
    f.click("gen-start:sound");
    f.click("gen-seconds:5");
    f.click("gen-prompt");
    f.enter("Wind in the wires");
    // The real sender, with no key stored: the provider is never reached.
    f.click("gen-send");
    f.settle("the refusal", |s| s.gen_job.as_ref().is_some_and(|j| matches!(j.stage, GenStage::Failed(_))));
    assert!(matches!(&f.rt.state.gen_job.as_ref().unwrap().stage, GenStage::Failed(e) if e.starts_with("No API key for ElevenLabs")));

    f.rt.state.gen_runner = fake;
    f.click("gen-send");
    f.settle("the sound", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    assert!(f.rt.find("gen-sound").is_some());
    f.click("gen-keep");
    assert_eq!(fs::read(f.root().join("PreProduction/Concept/wind-in-the-wires.mp3")).unwrap(), b"ID3 not really a sound");
    assert!(f.rt.find("player-play").is_some(), "the saved sound is in the player");
}

#[test]
fn a_file_goes_into_the_unity_project_only_after_a_confirmation() {
    let mut f = fixture();
    let game = f.root().join("Game");
    fs::create_dir_all(game.join("ProjectSettings")).unwrap();
    fs::create_dir_all(game.join("Assets")).unwrap();
    fs::write(game.join("ProjectSettings/ProjectVersion.txt"), "m_EditorVersion: 6000.6.4f1\n").unwrap();
    fs::write(f.root().join("notes/crate.obj"), "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    f.click("tab:Stats");
    f.click("tab:Files");
    f.click_path("notes");
    f.click_path("notes/crate.obj");

    f.click("asset-to-unity");
    assert!(!game.join("Assets/CedarHub").exists(), "nothing is copied before the confirmation");
    f.click("prompt-cancel");
    assert!(!game.join("Assets/CedarHub").exists());

    f.click("asset-to-unity");
    f.click("prompt-to-unity");
    assert_eq!(f.error(), None);
    assert!(game.join("Assets/CedarHub/crate.obj").is_file() && f.root().join("notes/crate.obj").is_file());
    // Again: a second copy, nothing replaced.
    f.click("asset-to-unity");
    f.click("prompt-to-unity");
    assert!(game.join("Assets/CedarHub/crate 2.obj").is_file());
}

#[test]
fn a_model_is_generated_and_sent_to_blender_only_on_explicit_presses() {
    use cedarhub::app::GenStage;
    use cedarhub::generate::{Request, What};
    static IMPORTS: std::sync::Mutex<Vec<(String, PathBuf)>> = std::sync::Mutex::new(Vec::new());
    fn generate(request: &Request, _: &Credentials) -> Result<Vec<Vec<u8>>, String> {
        assert_eq!((request.what, request.prompt.as_str(), request.command.as_str()), (What::Model, "a rusty lamp", "uvx mcp-for-blender"));
        Ok(vec![triangle_glb()])
    }
    fn import(command: &str, src: &Path) -> Result<String, String> {
        IMPORTS.lock().unwrap().push((command.to_string(), src.to_path_buf()));
        Ok("Imported into the Blender scene (1 new objects).".to_string())
    }
    let mut f = fixture();
    f.rt.state.gen_runner = generate;
    f.rt.state.to_blender_runner = import;
    f.click("tab:Generate");
    f.click("gen-start:model");
    f.click("gen-prompt");
    f.enter("a rusty lamp");
    f.click("gen-send");
    f.settle("the model", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    f.click("gen-keep");
    assert_eq!(f.error(), None);
    assert!(f.root().join("PreProduction/Concept/a-rusty-lamp.glb").is_file());
    assert!(f.rt.find("model-view").is_some(), "the saved model is in the viewer");

    f.click("asset-to-blender");
    assert!(IMPORTS.lock().unwrap().is_empty(), "nothing reaches Blender before the confirmation");
    f.click("prompt-to-blender");
    f.settle("the import", |s| s.to_blender_busy.is_none());
    let imports = IMPORTS.lock().unwrap().clone();
    assert_eq!(imports.len(), 1);
    assert!(imports[0].0 == "uvx mcp-for-blender" && imports[0].1.ends_with("PreProduction/Concept/a-rusty-lamp.glb"));
    assert_eq!(f.error(), None);
}

#[test]
fn a_unity_editor_tool_runs_only_after_connect_and_a_confirmation() {
    use cedarhub::app::UnityStage;
    use cedarhub::mcp_client::Tool;
    static LISTED: AtomicUsize = AtomicUsize::new(0);
    static RAN: AtomicUsize = AtomicUsize::new(0);
    fn list(command: &str, project: &Path) -> Result<Vec<Tool>, String> {
        LISTED.fetch_add(1, Ordering::SeqCst);
        assert!(command.is_empty() && project.ends_with("project/Game"), "{}", project.display());
        Ok(vec![
            Tool { name: "scene_info".to_string(), description: "Reads the open scene".to_string(), schema: serde_json::Value::Null, read_only: true },
            Tool { name: "create_object".to_string(), description: "Adds a GameObject".to_string(), schema: serde_json::json!({ "properties": { "name": { "type": "string" }, "parent": { "type": "string" } }, "required": ["name"] }), read_only: false },
        ])
    }
    fn call(_: &str, _: &Path, tool: &str, arguments: &serde_json::Value) -> Result<String, String> {
        RAN.fetch_add(1, Ordering::SeqCst);
        assert_eq!((tool, arguments), ("create_object", &serde_json::json!({ "name": "Lamp" })));
        Ok("Created Lamp".to_string())
    }
    let mut f = fixture();
    assert!(f.rt.find("unity-editor").is_none(), "no button without a Unity project");
    let game = f.root().join("Game");
    fs::create_dir_all(game.join("ProjectSettings")).unwrap();
    fs::write(game.join("ProjectSettings/ProjectVersion.txt"), "m_EditorVersion: 6000.6.4f1\n").unwrap();
    let root = f.root();
    f.rt.update(move |s, _| s.set_root(&root));
    f.rt.state.unity_lister = list;
    f.rt.state.unity_caller = call;
    f.rt.frame(0.0);

    // Opening the dialog starts nothing.
    f.click("unity-editor");
    assert_eq!(f.rt.state.unity_editor.as_ref().unwrap().stage, UnityStage::Idle);
    assert_eq!(LISTED.load(Ordering::SeqCst), 0);
    f.click("unity-connect");
    f.settle("the tools", |s| s.unity_editor.as_ref().is_some_and(|j| j.stage == UnityStage::Ready));
    assert_eq!((LISTED.load(Ordering::SeqCst), RAN.load(Ordering::SeqCst)), (1, 0));
    f.rt.frame(0.0);

    // Picking a tool fills its required arguments; bad JSON goes nowhere.
    f.click("unity-tool:create_object");
    assert_eq!(f.rt.state.unity_editor.as_ref().unwrap().arguments.text, "{\n  \"name\": \"\"\n}");
    f.rt.update(|s, _| s.unity_editor.as_mut().unwrap().arguments = rune::TextEdit::new("{name}"));
    f.rt.frame(0.0);
    f.click("unity-ask-run");
    assert!(f.rt.find("unity-error").is_some());
    assert_eq!(f.rt.state.unity_editor.as_ref().unwrap().stage, UnityStage::Ready);
    f.rt.update(|s, _| s.unity_editor.as_mut().unwrap().arguments = rune::TextEdit::new("{\"name\": \"Lamp\"}"));
    f.rt.frame(0.0);

    // Run only shows what would run; Back leaves Unity alone.
    f.click("unity-ask-run");
    assert!(f.rt.find("unity-warning").is_some() && f.rt.find("unity-run").is_some());
    assert_eq!(RAN.load(Ordering::SeqCst), 0);
    f.click("unity-back");
    assert_eq!(RAN.load(Ordering::SeqCst), 0);
    f.click("unity-ask-run");
    f.click("unity-run");
    f.settle("the answer", |s| s.unity_editor.as_ref().is_some_and(|j| j.stage == UnityStage::Done));
    assert_eq!(RAN.load(Ordering::SeqCst), 1);
    assert_eq!(f.rt.state.unity_editor.as_ref().unwrap().result.text, "Created Lamp");
    f.rt.frame(0.0);
    assert!(f.rt.find("unity-result").is_some());
    f.click("prompt-cancel");
    assert!(f.rt.state.unity_editor.is_none() && f.rt.state.prompt.is_none());
    assert!(!game.join("Assets").exists(), "CedarHub itself writes nothing into the Unity project");
}

#[test]
fn the_game_folder_opens_the_games_page_with_fields_screenshots_and_a_dashboard() {
    let mut f = fixture();
    let game = f.root().join("Game");
    fs::create_dir_all(game.join("ProjectSettings")).unwrap();
    fs::create_dir_all(game.join("Assets")).unwrap();
    fs::write(game.join("ProjectSettings/ProjectVersion.txt"), "m_EditorVersion: 6000.6.4f1\n").unwrap();
    fs::create_dir_all(f.root().join("screenshots")).unwrap();
    for name in ["a.png", "b.png", "c.png", "d.png", "e.png"] {
        fs::write(f.root().join("screenshots").join(name), TINY_PNG).unwrap();
    }
    let root = f.root();
    f.rt.update(move |s, _| s.set_root(&root));
    f.rt.frame(0.1);
    f.rt.update(|s, _| {
        s.create_record(Kind::Task, "Mix the night ambience");
        s.create_record(Kind::Task, "Model the relay tower");
        s.set_tab(cedarhub::app::Tab::Files);
    });
    f.rt.frame(0.1);

    // An ordinary folder is only a folder.
    f.click_path("notes");
    assert!(f.rt.find("game-page").is_none());

    // So is the game's folder; the Overview row shows the page. Nothing is written by opening it.
    f.click_path("Game");
    assert!(f.rt.find("game-page").is_none());
    f.click("tab:Overview");
    assert!(f.rt.find("game-page").is_some() && f.rt.find("game-unsaved").is_none());
    assert!(!f.root().join(".cedarhub/game.json").exists());
    assert!(f.rt.find("game-stat:open").is_some() && f.rt.find("game-next:1").is_some() && f.rt.find("game-next:3").is_none());
    assert!(f.rt.find("game-stat:unity-version").is_some());

    // Three panels show three of the five pictures, and a turn moves each one on.
    let shown = |f: &Fixture| -> Vec<PathBuf> { (0..3).filter_map(|i| f.rt.state.game_page.as_ref().unwrap().shot(i).cloned()).collect() };
    let before = shown(&f);
    assert_eq!(before.len(), 3);
    assert!(f.rt.find("game-panel:0").is_some() && f.rt.find("game-panel:2").is_some() && f.rt.find("game-panel:3").is_none());
    f.rt.update(|s, _| s.game_step());
    f.rt.frame(1.0);
    let after = shown(&f);
    assert_eq!(after[0], before[1]);
    assert_eq!(after[1], before[2]);
    assert!(!before.contains(&after[2]));

    // A field is written only by Save, into .cedarhub/game.json.
    f.click("brief-edit");
    f.click("game-field:genre");
    f.enter("Cozy survival");
    assert!(f.rt.find("game-unsaved").is_some() && f.rt.state.dirty());
    assert!(!f.root().join(".cedarhub/game.json").exists());
    f.click("game-save");
    assert_eq!(f.error(), None);
    let saved: serde_json::Value = serde_json::from_str(&f.disk(".cedarhub/game.json")).unwrap();
    assert_eq!(saved["genre"], "Cozy survival");
    assert!(f.rt.find("game-unsaved").is_none() && !f.rt.state.dirty());

    // Revert drops an unsaved edit; the saved text stays.
    f.click("brief-edit");
    f.click("game-field:genre");
    f.enter(" and more");
    assert!(f.rt.state.dirty());
    f.click("game-revert");
    assert!(!f.rt.state.dirty());
    assert_eq!(f.rt.state.game_page.as_ref().unwrap().fields[1].text, "Cozy survival");

    // Another tab puts the page away; Overview brings it back with what was saved.
    f.click("tab:Files");
    f.click_path("other.txt");
    assert!(f.rt.find("game-page").is_none());
    f.click("tab:Overview");
    assert!(f.rt.find("game-page").is_some());
    // The file that was open is still in Project Files.
    f.click("tab:Files");
    assert!(f.rt.find("game-page").is_none() && f.rt.find("editor").is_some());
    f.click("tab:Overview");
    assert_eq!(f.rt.state.game_page.as_ref().unwrap().fields[1].text, "Cozy survival");

    // A task of "Next up" opens in Tasks.
    let ((cx, cy), (_, y)) = (f.rt.find("game-scroll").unwrap(), f.rt.find("game-next:1").unwrap());
    f.rt.wheel_xy(cx, cy, 0.0, cy - y);
    f.rt.frame(0.5);
    f.click("game-next:1");
    assert_eq!(f.rt.state.tab, cedarhub::app::Tab::Tasks);
    assert!(f.rt.state.task_draft.is_some());
}

#[test]
fn a_card_gives_a_named_character_its_description_and_pictures_and_can_be_switched_off() {
    use cedarhub::app::{AiStage, GenStage};
    use cedarhub::ai::Ask;
    use cedarhub::generate::Request;
    static ASKS: std::sync::Mutex<Vec<Ask>> = std::sync::Mutex::new(Vec::new());
    static SENT: std::sync::Mutex<Vec<Request>> = std::sync::Mutex::new(Vec::new());
    fn writer(ask: &Ask, _: &Credentials) -> Result<String, String> {
        ASKS.lock().unwrap().push(ask.clone());
        Ok("A tall grey-bearded man of sixty in a navy coat on a beach at dusk.".to_string())
    }
    fn painter(request: &Request, _: &Credentials) -> Result<Vec<Vec<u8>>, String> {
        SENT.lock().unwrap().push(request.clone());
        Ok(vec![TINY_PNG.to_vec()])
    }
    let mut f = fixture();
    f.rt.state.ai_runner = writer;
    f.rt.state.gen_runner = painter;
    f.rt.state.keys = Credentials::memory();
    fs::create_dir_all(f.root().join("art")).unwrap();
    fs::write(f.root().join("art/russell.png"), TINY_PNG).unwrap();

    // "+ Card" makes a block of the category Character with the card's headings.
    f.click("tab:Blocks");
    f.click("block-card");
    assert_eq!(f.error(), None);
    let card = f.rt.state.blocks.iter().find(|b| b.title == "New character").cloned().expect("the card is a block");
    assert_eq!(card.category, "Character");
    assert!(card.body_md.starts_with("Aliases:") && card.body_md.contains("## Appearance"));
    // The user fills it in; here the store stands in for the editor, and a picture is attached.
    let picture = f.root().join("art/russell.png");
    f.rt.update(move |s, _| s.attach_path(&picture));
    f.rt.update(|s, _| {
        let draft = s.block_draft.as_mut().unwrap();
        draft.title = rune::TextEdit::new("Russell");
        draft.body = rune::TextEdit::new("Aliases: Рассел, the keeper\n\n## Appearance\nA tall man of sixty with a grey beard.\n\n## Outfit\nA navy coat.\n");
        assert!(s.save_record(Kind::Block));
        s.set_tab(cedarhub::app::Tab::Generate);
    });
    f.rt.frame(0.1);
    assert_eq!(f.rt.state.cards.len(), 1);
    assert_eq!(f.rt.state.cards[0].refs, [PathBuf::from("art/russell.png")]);

    f.click("gen-start:image");
    f.click("gen-via:leonardo");
    f.click("gen-model:google/gemini-nano-banana-3");
    assert!(f.rt.find("gen-cards").is_none(), "no card is named yet");

    // The brief names the card in Russian, with a case ending: the chip shows.
    f.click("gen-brief");
    f.enter("нарисуй Расселла на пляже");
    assert!(f.rt.find("gen-card:Russell").is_some() && f.rt.find("gen-cards-note").is_some());

    // The writer is told who Russell is, in the text the confirmation shows.
    f.click("gen-write");
    let ask = f.rt.state.ai_job.as_ref().unwrap().ask.clone();
    assert!(ask.text.contains("- Russell: Appearance: A tall man of sixty with a grey beard. Outfit: A navy coat."), "{}", ask.text);
    assert!(ask.images.is_empty(), "the card's picture does not go to the AI provider");
    f.click("ai-send");
    f.settle("the prompt", |s| s.ai_job.as_ref().is_some_and(|j| j.stage == AiStage::Done));
    f.click("ai-keep");

    // Send: the written prompt has the description, so it is not added again; the card's
    // picture goes to Leonardo as a reference.
    f.click("gen-send");
    f.settle("the picture", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    let sent = SENT.lock().unwrap().clone();
    assert_eq!(sent[0].prompt, "A tall grey-bearded man of sixty in a navy coat on a beach at dusk.");
    assert_eq!(sent[0].leonardo.refs.len(), 1);
    assert_eq!(sent[0].leonardo.refs[0].name, "russell.png (Russell)");
    assert!(f.rt.state.gen_job.as_ref().unwrap().refs.is_empty(), "the form's own references are not changed");
    f.click("gen-cancel");

    // A prompt typed by hand that names the card gets the description after it.
    f.rt.update(|s, _| s.gen_set(|job| {
        job.brief = rune::TextEdit::new("");
        job.prompt = rune::TextEdit::new("The keeper at the gate");
        job.cards_written.clear();
    }));
    f.rt.frame(0.1);
    assert!(f.rt.find("gen-card:Russell").is_some());
    f.click("gen-send");
    f.settle("the picture", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    let sent = SENT.lock().unwrap().clone();
    assert!(sent[1].prompt.starts_with("The keeper at the gate\nRussell: Appearance: A tall man of sixty"), "{}", sent[1].prompt);
    assert_eq!(sent[1].leonardo.refs.len(), 1);
    f.click("gen-cancel");

    // Switched off, the name goes as it is written: no description, no picture.
    f.click("gen-card:Russell");
    assert_eq!(f.rt.state.gen_cast().iter().map(|(_, on)| *on).collect::<Vec<_>>(), [false]);
    f.click("gen-send");
    f.settle("the picture", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    let sent = SENT.lock().unwrap().clone();
    assert_eq!(sent[2].prompt, "The keeper at the gate");
    assert!(sent[2].leonardo.refs.is_empty());
    assert_eq!(ASKS.lock().unwrap().len(), 1);
}

#[test]
fn a_skin_is_picked_in_settings_and_kept_and_the_first_one_is_stored_as_nothing() {
    use cedarhub::ui::theme::{SKINS, Theme};
    let mut f = fixture();
    f.click("settings");
    for skin in &SKINS {
        assert!(f.rt.find(&format!("skin:{}", skin.id)).is_some(), "{}", skin.id);
    }
    assert_eq!(f.rt.state.settings.skin, "");
    f.click("skin:reef");
    assert_eq!(f.error(), None);
    assert_eq!(f.rt.state.settings.skin, "reef");
    assert!(f.disk("../config/settings.toml").contains("skin = \"reef\""));
    // The window is drawn with the picked skin's colours, and a skin changes only colours.
    let (first, reef) = (Theme::new(2.0, ""), Theme::new(2.0, "reef"));
    assert!(first.bg != reef.bg && first.paper != reef.paper && first.body.size == reef.body.size);
    // A name no skin has is the first skin.
    assert!(Theme::new(2.0, "nothing").bg == first.bg);
    f.click("skin:cedar");
    assert_eq!(f.rt.state.settings.skin, "cedar", "the look of the first versions is still there");
    f.click("skin:twilight");
    assert_eq!(f.rt.state.settings.skin, "");
    assert!(!f.disk("../config/settings.toml").contains("skin ="));
}

#[test]
fn the_list_of_blocks_is_ordered_as_picked_and_the_order_is_kept() {
    let mut f = fixture();
    f.click("tab:Blocks");
    f.add("Combat");
    assert!(f.rt.find("block-sorts").is_none(), "one block needs no order");
    f.add("Anchor");
    f.add("Boats");
    let titles = |f: &Fixture| f.rt.state.blocks.iter().map(|b| b.title.clone()).collect::<Vec<_>>();
    assert_eq!(titles(&f), ["Anchor", "Boats", "Combat"], "by category, then title");
    // Ordered by category the list is in groups; other orders show none.
    assert!(f.rt.find("block-group:No category").is_some());
    f.click("record-extra");
    f.enter("Systems");
    f.cmd('s');
    assert_eq!(f.error(), None);
    assert_eq!(titles(&f), ["Anchor", "Combat", "Boats"]);
    assert!(f.rt.find("block-group:No category").is_some() && f.rt.find("block-group:Systems").is_some());

    // The time a block was made: the first one first, a second press the newest first.
    f.click("block-sort:Created");
    assert_eq!(f.error(), None);
    assert_eq!(titles(&f), ["Combat", "Anchor", "Boats"]);
    assert!(f.rt.find("block-group:Systems").is_none());
    f.click("block-sort:Created");
    assert_eq!(titles(&f), ["Boats", "Anchor", "Combat"]);
    assert_eq!(Settings::load(&f.tmp.path().join("config/settings.toml")).block_order, "created desc");
    // A new block takes its place in the order.
    f.add("Docks");
    assert_eq!(titles(&f)[0], "Docks");

    f.click("block-sort:Name");
    assert_eq!(titles(&f), ["Anchor", "Boats", "Combat", "Docks"]);
    f.click("block-sort:Name");
    assert_eq!(titles(&f), ["Docks", "Combat", "Boats", "Anchor"]);
    f.click("block-sort:Category");
    assert_eq!(titles(&f), ["Anchor", "Combat", "Docks", "Boats"]);
    assert_eq!(Settings::load(&f.tmp.path().join("config/settings.toml")).block_order, "");
}

/// The project for the viewer tests: three pictures in `art`, one in `refs`, and two folders
/// inside each other.
fn gallery() -> Fixture {
    let f = fixture();
    for dir in ["art", "refs", "deep/inner"] {
        fs::create_dir_all(f.root().join(dir)).unwrap();
    }
    for name in ["art/a dock.png", "art/b gate.png", "art/c lamp.png", "refs/russell.png"] {
        fs::write(f.root().join(name), TINY_PNG).unwrap();
    }
    fs::write(f.root().join("art/readme.txt"), "not a picture").unwrap();
    f
}

#[test]
fn a_picture_goes_into_the_text_from_the_project_or_from_the_disk() {
    let mut f = gallery();
    f.rt.update(|s, _| s.rebuild_rows());
    f.rt.frame(0.0);
    f.click_path("notes");
    f.click_path("notes/relay.md");
    let text = |f: &Fixture| f.rt.state.doc.as_ref().unwrap().edit.text.clone();
    // The button stands in the formatting bar, which shows while the text has the focus.
    f.click("editor");
    f.rt.update(|s, _| { let e = &mut s.doc.as_mut().unwrap().edit; let end = e.text.len(); e.set_selection(end, end); });
    f.click("format:image");
    assert_eq!(f.rt.state.prompt, Some(Prompt::Picture));
    assert_eq!(f.rt.state.pictures.len(), 4);
    // Typing narrows the pictures; a press puts one in, by a path relative to the document.
    f.click("picture-search");
    f.enter("gate");
    assert!(f.rt.find(&path_key("picture", Path::new("art/b gate.png"))).is_some() && f.rt.find(&path_key("picture", Path::new("refs/russell.png"))).is_none());
    f.click(&path_key("picture", Path::new("art/b gate.png")));
    assert!(f.rt.state.prompt.is_none());
    assert_eq!(text(&f), "# Relay\n![b gate](../art/b%20gate.png)\n");
    assert!(f.rt.state.inline_image(Path::new("notes/relay.md"), "../art/b%20gate.png").is_some(), "the preview finds it");
    assert_eq!(fs::read_to_string(f.root().join("notes/relay.md")).unwrap(), "# Relay\n", "the file changes only on Save");
    f.rt.update(|s, _| s.undo());
    assert_eq!(text(&f), "# Relay\n");

    // A picture from outside the project is copied into attachments/ first; nothing is replaced.
    let outside = f.tmp.path().join("shot.png");
    fs::write(&outside, TINY_PNG).unwrap();
    f.click("editor");
    f.rt.update(|s, _| { let e = &mut s.doc.as_mut().unwrap().edit; e.set_selection(0, 0); });
    f.click("format:image");
    f.rt.update(|s, _| s.picture_path(&outside));
    f.rt.frame(0.0);
    assert!(f.root().join("attachments/shot.png").is_file() && outside.is_file());
    assert_eq!(text(&f), "![shot](../attachments/shot.png)\n# Relay\n");
    // A file that is no picture is refused, and nothing is copied.
    f.click("format:image");
    f.rt.update(|s, _| s.picture_path(&f_secret(s)));
    f.rt.frame(0.0);
    assert!(f.error().is_some() && !f.root().join("attachments/secret.txt").exists());
}

fn f_secret(s: &State) -> std::path::PathBuf {
    s.root.as_ref().unwrap().path().parent().unwrap().join("secret.txt")
}

#[test]
fn the_viewer_walks_the_pictures_of_a_folder_and_the_tree_folds_at_once() {
    let mut f = gallery();
    f.rt.update(|s, _| s.rebuild_rows());
    f.rt.frame(0.0);
    f.click_path("art");
    f.click_path("deep");
    f.click_path("deep/inner");
    f.click_path("art/b gate.png");
    assert_eq!(f.rt.state.image_place(), Some((1, 3)), "the text file is not counted");
    let shown = |f: &Fixture| f.rt.state.asset.as_ref().unwrap().name.clone();
    f.click("asset-next");
    assert_eq!(shown(&f), "c lamp.png");
    f.click("asset-next");
    assert_eq!(shown(&f), "a dock.png", "after the last comes the first");
    f.click("asset-prev");
    assert_eq!(shown(&f), "c lamp.png");
    // The arrow keys do the same while the picture has the focus.
    f.click("asset-image");
    f.rt.key(KeyEvent { key: Key::Left, mods: Mods::default() });
    f.rt.frame(0.0);
    assert_eq!(shown(&f), "b gate.png");
    assert_eq!(f.error(), None);
    // A lone picture has nothing to walk to.
    f.click_path("refs");
    f.click_path("refs/russell.png");
    assert!(f.rt.find("asset-next").is_none() && f.rt.find("asset-prev").is_none());

    // Collapse hierarchy folds every folder; the open file stays.
    assert!(f.rt.state.rows.iter().any(|r| r.open));
    f.click("tree-collapse");
    assert!(f.rt.state.rows.iter().all(|r| !r.open && r.depth == 0));
    assert_eq!(shown(&f), "russell.png");
    f.click_path("deep");
    assert!(f.rt.state.rows.iter().any(|r| r.name == "inner" && !r.open), "folders inside are folded too");
}

#[test]
fn a_dragged_file_and_a_dragged_card_show_a_ghost_at_the_pointer() {
    let mut f = gallery();
    f.click("tab:Media");
    f.click("media-folder:art");
    let centre = |f: &Fixture, key: &str| {
        let ([x, y, w, h], _) = f.rt.presented(key).unwrap_or_else(|| panic!("{key} is shown"));
        (x + w / 2.0, y + h / 2.0)
    };
    let (a, b) = (centre(&f, "media:art|a dock.png"), centre(&f, "media-folder:refs"));
    assert!(f.rt.state.ghost.is_none());
    f.rt.pointer_move(a.0, a.1);
    f.rt.pointer_down(a.0, a.1);
    f.rt.pointer_move(a.0 + 30.0, a.1 + 10.0);
    f.rt.pointer_move(a.0 + 60.0, a.1 + 40.0);
    f.rt.frame(0.0);
    let ghost = f.rt.state.ghost.clone().expect("the tile is lifted");
    assert_eq!((ghost.label.as_str(), ghost.file, ghost.more), ("a dock.png", true, 0));
    // Over the tiles, where nothing takes the file, the ghost still follows the pointer.
    assert!(f.rt.state.drag_at.is_some());
    let ([x, y, ..], _) = f.rt.presented("drag-ghost").expect("the ghost is drawn");
    assert!((x - (a.0 + 74.0)).abs() < 2.0 && (y - (a.1 + 54.0)).abs() < 2.0, "{x} {y}");
    f.rt.pointer_move(b.0, b.1);
    f.rt.frame(0.0);
    f.rt.pointer_up(b.0, b.1);
    f.rt.frame(0.0);
    assert!(f.rt.state.ghost.is_none() && f.rt.state.drag_at.is_none() && f.rt.find("drag-ghost").is_none());
    assert!(f.root().join("refs/a dock.png").is_file(), "the drop still moves the file");

    // A drop where nothing takes the file changes nothing.
    let (a, away) = (centre(&f, "media:art|b gate.png"), centre(&f, "media-title"));
    f.rt.pointer_move(a.0, a.1);
    f.rt.pointer_down(a.0, a.1);
    f.rt.pointer_move(a.0 + 30.0, a.1 + 10.0);
    f.rt.pointer_move(away.0, away.1);
    f.rt.frame(0.0);
    assert!(f.rt.find("drag-ghost").is_some());
    f.rt.pointer_up(away.0, away.1);
    f.rt.frame(0.0);
    assert!(f.rt.state.ghost.is_none() && f.root().join("art/b gate.png").is_file());
    assert_eq!(f.error(), None);
}

#[test]
fn generated_files_go_into_the_picked_folder_and_back_returns_to_generate() {
    use cedarhub::app::GenStage;
    use cedarhub::generate::Request;
    use cedarhub::keys::Credentials;
    fn fake(_: &Request, _: &Credentials) -> Result<Vec<Vec<u8>>, String> {
        Ok(vec![TINY_PNG.to_vec()])
    }
    let mut f = gallery();
    f.rt.state.gen_runner = fake;
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Generate");
    assert_eq!(f.rt.state.gen_dir(), Path::new("PreProduction/Concept"));
    f.click("generated-folder");
    assert!(f.rt.find(&path_key("save-into", Path::new("PreProduction/Concept"))).is_some(), "the usual folder is offered");
    f.click(&path_key("save-into", Path::new("art")));
    assert_eq!(f.error(), None);
    assert!(f.rt.state.prompt.is_none());
    assert_eq!(f.rt.state.gen_dir(), Path::new("art"));
    assert_eq!(Settings::load(&f.settings()).gen_dir, "art");
    // The list shows what is in that folder.
    assert_eq!(f.rt.state.generated.len(), 3);

    f.click("gen-start:image");
    f.click("gen-via:openai");
    f.click("gen-prompt");
    f.enter("A lamp in fog");
    f.click("gen-send");
    f.settle("the picture", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    assert!(f.rt.find("gen-dir").is_some(), "the folder can still be changed before Save");
    f.click("gen-keep");
    assert_eq!(f.error(), None);
    assert!(f.root().join("art/a-lamp-in-fog.png").is_file() && f.saved_none());
    // The saved picture is shown in Generate itself, next to the list; Close puts it away.
    assert_eq!(f.rt.state.tab, Tab::Generate);
    assert!(f.rt.find("asset-image").is_some() && f.rt.find("generated").is_some());
    f.click("asset-close");
    assert_eq!(f.rt.state.tab, Tab::Generate);
    assert!(f.rt.state.asset.is_none() && f.rt.find("gen-title").is_some(), "the form is back");
    // The same from the list of saved files; the walk follows the list.
    f.click(&path_key("generated", Path::new("art/b gate.png")));
    assert!(f.rt.state.tab == Tab::Generate && f.rt.find("asset-image").is_some());
    assert!(f.rt.find("generated-series:b gate").is_some(), "the list stays beside the picture");
    assert_eq!(f.rt.state.image_place().map(|(_, count)| count), Some(4));
    f.click("asset-next");
    assert_eq!(f.rt.state.tab, Tab::Generate);
    // A launcher puts the form in the picture's place.
    f.click("gen-start:sound");
    assert!(f.rt.state.asset.is_none() && f.rt.find("gen-title").is_some());
    f.click("gen-cancel");
    // A picture shown in Generate does not follow to Media.
    f.click(&path_key("generated", Path::new("art/b gate.png")));
    f.click("tab:Media");
    assert!(f.rt.state.asset.is_none() && f.rt.find("media-grid").is_some());
    f.click("tab:Generate");
    // A file opened in Media itself goes back to its folder.
    f.click("tab:Media");
    f.click("media-folder:art");
    f.click("media:art|b gate.png");
    f.click("asset-close");
    assert!(f.rt.state.tab == Tab::Media && f.rt.find("media-grid").is_some());

    // A picked folder that is gone falls back to the usual one.
    f.rt.update(|s, _| s.settings.gen_dir = "no/such".to_string());
    assert_eq!(f.rt.state.gen_dir(), Path::new("PreProduction/Concept"));
    // Files of one prompt are one series; the number of a taken name tells them apart.
    assert_eq!(cedarhub::media::series("russel-an-anthro-upright 10.jpg"), ("russel an anthro upright".to_string(), Some(10)));
    assert_eq!(cedarhub::media::series("a-lamp-in-fog.png"), ("a lamp in fog".to_string(), None));
    assert_eq!(cedarhub::media::series("level 2 map.png"), ("level 2 map".to_string(), None));
}

#[test]
fn a_picture_gets_tags_and_the_search_finds_it_by_tag_and_by_name() {
    let mut f = gallery();
    f.click("tab:Media");
    f.click("media-folder:art");
    f.click("media:art|a dock.png");
    assert!(!f.root().join(".cedarhub").exists());
    f.click("file-tag-new");
    f.enter("Night scene");
    f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    f.rt.frame(0.0);
    assert_eq!(f.error(), None);
    assert_eq!(f.rt.state.asset_tags, ["Night-scene"], "spaces become a dash");
    f.click("file-tag-new");
    f.enter("dock");
    f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    f.rt.frame(0.0);
    assert!(f.rt.find("file-tag:dock").is_some());
    f.click("asset-close");
    f.click("media-folder:refs");
    f.click("media:refs|russell.png");
    assert!(f.rt.find("file-tag-pick:dock").is_none(), "the picker waits for a press on the field");
    f.click("file-tag-new");
    assert!(f.rt.find("file-tag-pick:dock").is_some());
    f.enter("night-scene");
    f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    f.rt.frame(0.0);
    assert_eq!(f.rt.state.asset_tags, ["Night-scene"], "one tag, however it is typed");
    // The tags the project has are offered; typing narrows them and offers a new one.
    assert!(f.rt.find("file-tag-pick:dock").is_some() && f.rt.find("file-tag-pick:Night-scene").is_none());
    assert!(f.rt.find("file-tag-create").is_none());
    f.click("file-tag-new");
    f.enter("ni");
    assert_eq!(f.rt.state.tag_choices(), (vec![], Some("ni".to_string())));
    assert!(f.rt.find("file-tag-pick:dock").is_none());
    f.click("file-tag-create");
    assert_eq!(f.rt.state.asset_tags, ["ni", "Night-scene"]);
    f.click("file-untag:ni");
    f.click("file-tag-new");
    f.enter("DO");
    assert_eq!(f.rt.state.tag_choices().0, ["dock"]);
    f.click("file-tag-pick:dock");
    assert_eq!(f.error(), None);
    assert_eq!(f.rt.state.asset_tags, ["dock", "Night-scene"]);
    assert!(f.rt.state.file_tag_edit.text.is_empty());
    f.click("file-untag:dock");
    f.rt.update(|s, _| s.file_tag_edit = rune::TextEdit::new("Dock"));
    assert_eq!(f.rt.state.tag_choices().1, None, "a tag spelled so exists");
    f.rt.update(|s, _| s.file_tag_edit = rune::TextEdit::new(""));
    f.click("asset-close");
    assert_eq!(fs::read(f.root().join("refs/russell.png")).unwrap(), TINY_PNG, "the file is not changed by a tag");

    let found = |f: &Fixture| f.rt.state.shown_media().map(|i| i.name.clone()).collect::<Vec<_>>();
    assert_eq!(f.rt.state.media_tags, [("dock".to_string(), 1), ("Night-scene".to_string(), 2)]);
    // A tag chip shows its files from the whole project.
    f.click("media-tag:Night-scene");
    assert_eq!(found(&f), ["a dock.png", "russell.png"]);
    assert!(f.rt.find("media-search-clear").is_some());
    // Words: each must be in the name or in a tag.
    f.click("media-search");
    f.rt.update(|s, _| s.media_query = rune::TextEdit::new("gate"));
    f.click("media-find");
    assert_eq!(found(&f), ["b gate.png"]);
    f.rt.update(|s, _| s.media_query = rune::TextEdit::new("night RUSS"));
    f.click("media-find");
    assert_eq!(found(&f), ["russell.png"]);
    f.rt.update(|s, _| s.media_query = rune::TextEdit::new("#dock"));
    f.click("media-find");
    assert_eq!(found(&f), ["a dock.png"]);
    // Opened from the search, the viewer walks what was found.
    f.click("media-tag:Night-scene");
    f.click("media:art|a dock.png");
    assert_eq!(f.rt.state.image_place(), Some((0, 2)));
    f.click("asset-next");
    assert_eq!(f.rt.state.asset.as_ref().unwrap().name, "russell.png");
    f.click("asset-close");
    assert_eq!(found(&f).len(), 2, "Back returns to what was found");
    f.click("media-search-clear");
    assert!(f.rt.state.media_found.is_none());

    // Tags follow a moved file, and a removed tag is gone.
    f.rt.update(|s, _| s.move_media(Path::new("art/a dock.png"), Path::new("refs")));
    f.click("media-tag:dock");
    assert_eq!(f.rt.state.shown_media().map(|i| i.rel.clone()).collect::<Vec<_>>(), [PathBuf::from("refs/a dock.png")]);
    f.click("media:refs|a dock.png");
    f.click("file-untag:dock");
    assert_eq!(f.rt.state.asset_tags, ["Night-scene"]);
    f.click("asset-close");
    assert_eq!(found(&f), Vec::<String>::new());
    assert_eq!(f.error(), None);
}

#[test]
fn a_skin_of_ones_own_starts_as_a_copy_and_its_colours_are_typed() {
    use cedarhub::ui::theme::{SKINS, Theme, parse_palette};
    let mut f = fixture();
    f.click("settings");
    f.click("skin:reef");
    assert!(f.rt.find("palette").is_none());
    f.click("skin:custom");
    assert_eq!(f.error(), None);
    assert_eq!(f.rt.state.settings.skin, "custom");
    let stored = |f: &Fixture| Settings::load(&f.settings());
    assert_eq!(parse_palette(&stored(&f).skin_custom).unwrap()[0], SKINS[4].colors[0], "it starts as the skin in use");
    assert!(f.rt.find("palette").is_some() && f.rt.find("palette-weak").is_none());

    // A valid colour shows at once and is kept by Return.
    f.rt.update(|s, _| s.palette_edits[0] = rune::TextEdit::new("102030"));
    assert!(Theme::of(2.0, "custom", &f.rt.state.palette_live()).bg == rune::color::hex("#102030").unwrap());
    assert_eq!(parse_palette(&stored(&f).skin_custom).unwrap()[0], SKINS[4].colors[0], "not stored before Return");
    f.click("palette:0");
    f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    f.rt.frame(0.0);
    assert_eq!(parse_palette(&stored(&f).skin_custom).unwrap()[0], "#102030");
    // Something that is not a colour changes nothing.
    f.rt.update(|s, _| s.palette_edits[1] = rune::TextEdit::new("blue"));
    f.rt.update(|s, _| s.palette_keep());
    assert_eq!(parse_palette(&stored(&f).skin_custom).unwrap()[1], SKINS[4].colors[1]);
    // Text in the colour of the panel is named as hard to read.
    let panel = SKINS[4].colors[3];
    f.rt.update(|s, _| s.palette_edits[6] = rune::TextEdit::new(panel));
    f.rt.frame(0.0);
    assert!(f.rt.find("palette-weak").is_some());

    // Another skin and back: the user's colours are still there, kept on the way.
    f.click("skin:lava");
    assert_eq!(f.rt.state.settings.skin, "lava");
    f.click("skin:custom");
    let own = parse_palette(&stored(&f).skin_custom).unwrap();
    assert_eq!((own[0].as_str(), own[6].as_str()), ("#102030", panel));
    // Starting again from a built-in skin takes two presses.
    f.rt.update(|s, _| s.palette_copy("candy"));
    assert_eq!(parse_palette(&f.rt.state.settings.skin_custom).unwrap()[0], "#102030");
    f.rt.update(|s, _| s.palette_copy("candy"));
    assert_eq!(parse_palette(&stored(&f).skin_custom).unwrap()[0], SKINS[5].colors[0]);
    assert_eq!(f.error(), None);
}

/// A screen that is switched to stands whole in the first frame: nothing fades or slides in,
/// so the pixel text is never drawn half-way.
#[test]
fn a_switched_screen_is_whole_at_once() {
    let mut f = gallery();
    for (tab, key) in [("Media", "media-folders"), ("Stats", "stats"), ("Files", "tree"), ("Media", "media-search-row")] {
        let (x, y) = f.rt.find(&format!("tab:{tab}")).unwrap();
        f.rt.pointer_down(x, y);
        f.rt.pointer_up(x, y);
        f.rt.frame(0.016);
        let (first, opacity) = f.rt.presented(key).unwrap_or_else(|| panic!("no {key}"));
        assert_eq!(opacity, 1.0, "{key} fades in");
        f.rt.frame(0.5);
        f.rt.frame(0.5);
        let (settled, _) = f.rt.presented(key).unwrap();
        assert_eq!(first, settled, "{key} moves after its first frame");
    }
    // A dialog too.
    let (x, y) = f.rt.find("settings").unwrap();
    f.rt.pointer_down(x, y);
    f.rt.pointer_up(x, y);
    f.rt.frame(0.016);
    for key in ["settings-dialog", "settings-version"] {
        assert_eq!(f.rt.presented(key).unwrap().1, 1.0, "{key} fades in");
    }
}

#[test]
fn media_files_get_stars_a_description_and_comments_and_the_shown_one_can_be_deleted() {
    let enter = |f: &mut Fixture| {
        f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        f.rt.frame(0.0);
    };
    let mut f = gallery();
    f.click("tab:Media");
    // One button folds every folder with folders inside, the next press unfolds them.
    assert!(f.rt.find("media-folder:deep|inner").is_some());
    f.click("media-fold-all");
    assert!(f.rt.find("media-folder:deep|inner").is_none() && f.rt.find("media-folder:deep").is_some());
    f.click("media-fold-all");
    assert!(f.rt.find("media-folder:deep|inner").is_some());

    f.click("media-folder:art");
    // Tiles in three sizes; the choice is kept.
    assert_eq!(f.rt.state.tile(), 132.0);
    f.click("media-tile:l");
    assert_eq!(f.rt.state.tile(), 264.0);
    assert_eq!(Settings::load(&f.settings()).media_tile, "l");
    f.click("media-tile:m");
    assert_eq!(Settings::load(&f.settings()).media_tile, "");

    f.click("media:art|b gate.png");
    assert!(!f.root().join(".cedarhub").exists(), "looking writes nothing");
    assert!(f.rt.find("asset-created").is_some() && f.rt.find("asset-generated").is_none());
    // Stars: a press gives them, the same press again takes them away.
    f.click("asset-star:2");
    assert_eq!(f.error(), None);
    assert_eq!(f.rt.state.asset_meta.rating, 2);
    f.click("asset-star:2");
    assert_eq!(f.rt.state.asset_meta.rating, 0);
    f.click("asset-star:3");
    // A description is kept by its Save button, or when the viewer moves on.
    f.click("asset-desc");
    f.enter("The north gate at night");
    assert!(f.rt.state.description_dirty());
    f.click("asset-desc-save");
    assert!(!f.rt.state.description_dirty() && f.rt.find("asset-desc-save").is_none());
    f.click("asset-desc");
    f.rt.update(|s, _| s.asset_desc = rune::TextEdit::new("The north gate"));
    f.click("asset-next");
    assert_eq!(f.rt.state.asset.as_ref().unwrap().name, "c lamp.png");
    assert_eq!(f.rt.state.asset_meta.rating, 0);
    f.click("asset-star:1");
    f.click("asset-prev");
    assert_eq!(f.rt.state.asset_meta.description, "The north gate");
    assert_eq!(f.rt.state.asset_meta.rating, 3);
    // Comments, newest kept in a list; each can be removed.
    for body in ["Too dark", "Try a warmer lamp"] {
        f.click("comment-new");
        f.enter(body);
        enter(&mut f);
    }
    assert_eq!(f.error(), None);
    assert_eq!(f.rt.state.asset_comments.len(), 2);
    let first = f.rt.state.asset_comments.iter().find(|c| c.body == "Too dark").unwrap().id;
    f.click(&format!("comment-delete:{first}"));
    assert_eq!(f.rt.state.asset_comments.iter().map(|c| c.body.as_str()).collect::<Vec<_>>(), ["Try a warmer lamp"]);
    assert_eq!(fs::read(f.root().join("art/b gate.png")).unwrap(), TINY_PNG, "the file itself is not changed");
    f.click("asset-close");

    // The gallery filters by stars.
    let shown = |f: &Fixture| f.rt.state.shown_media().map(|i| i.name.clone()).collect::<Vec<_>>();
    f.click("media-stars:1");
    assert_eq!(shown(&f), ["b gate.png", "c lamp.png"]);
    f.click("media-stars:2");
    assert_eq!(shown(&f), ["b gate.png"]);
    f.click("media-stars:0");
    assert_eq!(shown(&f), ["a dock.png"]);
    f.click("media-stars:any");
    assert_eq!(shown(&f).len(), 3);

    // Delete in the viewer asks first, then shows the next picture.
    f.click("media:art|b gate.png");
    f.click("asset-delete");
    assert!(f.root().join("art/b gate.png").exists(), "nothing is deleted before the answer");
    f.click("prompt-delete");
    assert_eq!(f.error(), None);
    assert!(!f.root().join("art/b gate.png").exists());
    assert_eq!(f.rt.state.asset.as_ref().unwrap().name, "c lamp.png");
    assert_eq!(f.rt.state.image_place(), Some((1, 2)));
    // What was kept about the deleted file is gone with it.
    let store = cedarhub::store::Store::open_existing(&cedarhub::workspace::Root::open(&f.root()).unwrap()).unwrap().unwrap();
    assert!(store.file_comments(Path::new("art/b gate.png")).unwrap().is_empty());
    assert_eq!(store.file_meta(Path::new("art/b gate.png")).unwrap().rating, 0);
    // The last picture of a folder closes the viewer.
    f.click("asset-delete");
    f.click("prompt-delete");
    f.click("asset-delete");
    f.click("prompt-delete");
    assert!(f.rt.state.asset.is_none() && f.rt.find("media-empty").is_some());
}

#[test]
fn a_generated_picture_keeps_its_prompt_and_settings() {
    use cedarhub::app::GenStage;
    use cedarhub::generate::Request;
    use cedarhub::keys::Credentials;
    fn fake(_: &Request, _: &Credentials) -> Result<Vec<Vec<u8>>, String> {
        Ok(vec![TINY_PNG.to_vec()])
    }
    let mut f = gallery();
    f.rt.state.gen_runner = fake;
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Generate");
    f.click("gen-start:image");
    f.click("gen-via:openai");
    f.click("gen-prompt");
    f.enter("A lamp in fog");
    f.click("gen-send");
    f.settle("the picture", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    f.click("gen-keep");
    assert_eq!(f.error(), None);
    // The saved picture opens with what made it.
    assert!(f.rt.find("asset-generated").is_some());
    assert_eq!(f.rt.state.asset_meta.prompt, "A lamp in fog");
    assert!(f.rt.state.asset_meta.settings.contains("OpenAI"), "{}", f.rt.state.asset_meta.settings);
    // It stays with the file when the file is renamed.
    let store = cedarhub::store::Store::open_existing(&cedarhub::workspace::Root::open(&f.root()).unwrap()).unwrap().unwrap();
    store.rename_path(Path::new("PreProduction/Concept/a-lamp-in-fog.png"), Path::new("art/lamp.png")).unwrap();
    assert_eq!(store.file_meta(Path::new("art/lamp.png")).unwrap().prompt, "A lamp in fog");
}

#[test]
fn settings_manage_the_mcp_server() {
    let mut f = fixture();
    f.click("settings");
    f.click("settings-page:mcp");
    assert!(f.rt.find("settings-mcp").is_some());
    // The card stands below the fold of the test window, so its switches are pressed by name.
    let press = |f: &mut Fixture, key: &str| {
        assert!(f.rt.find(key).is_some(), "no {key}");
        let key = key.to_string();
        f.rt.update(move |s, _| match key.as_str() {
            "mcp-toggle" => s.toggle_mcp(),
            "mcp-proposals" => s.toggle_mcp_proposals(),
            "mcp-copy-config" => s.mcp_copied = 2,
            tool => s.toggle_mcp_tool(tool.trim_start_matches("mcp-tool:")),
        });
        f.rt.frame(0.0);
    };
    // The command names this project and asks for no flag.
    let command = f.rt.state.mcp_command().unwrap();
    assert!(command.contains(" --mcp ") && command.ends_with(&f.root().to_string_lossy().to_string()) || command.ends_with('"'), "{command}");
    let config: serde_json::Value = serde_json::from_str(&f.rt.state.mcp_config().unwrap()).unwrap();
    assert_eq!(config["mcpServers"]["cedarhub"]["args"][0], "--mcp");
    press(&mut f, "mcp-copy-config");
    assert_eq!(f.rt.state.mcp_copied, 2);

    // Nothing is written while the choices are the usual ones.
    let saved = |f: &Fixture| fs::read_to_string(f.settings()).unwrap_or_default();
    assert!(!saved(&f).contains("mcp"));
    press(&mut f, "mcp-tool:read_file");
    press(&mut f, "mcp-tool:add_note");
    assert!(saved(&f).contains("mcp_off = \"add_note,read_file\""), "{}", saved(&f));
    press(&mut f, "mcp-proposals");
    press(&mut f, "mcp-toggle");
    assert!(saved(&f).contains("mcp = \"off\"") && saved(&f).contains("mcp_proposals = \"on\""));
    // The server reads the same file.
    let policy = cedarhub::mcp::Policy::of(&Settings::load(&f.settings()));
    assert!(policy.off && policy.propose && policy.hidden == ["add_note", "read_file"]);
    // And back.
    press(&mut f, "mcp-toggle");
    press(&mut f, "mcp-proposals");
    press(&mut f, "mcp-tool:read_file");
    press(&mut f, "mcp-tool:add_note");
    assert!(!saved(&f).contains("mcp"), "{}", saved(&f));
}

#[test]
fn the_palette_finds_and_does_and_links_lead_both_ways() {
    let mut f = fixture();
    fs::write(f.root().join("notes/watch.md"), "# Night watch\nThe keeper fills the lamp. See [[relay]] and [[Lamp oil]] and [[nowhere]].\n").unwrap();
    f.rt.update(|s, _| s.rebuild_rows());
    f.click("tab:Blocks");
    let block = f.add("Lamp oil");
    f.click("record-body");
    f.enter("Six minutes of light. Written up in [[notes/watch]].");
    f.cmd('s');
    assert_eq!(f.error(), None);

    // Cmd+K: with nothing typed, the commands and the screens.
    let key = |k: Key| KeyEvent { key: k, mods: Mods::default() };
    f.cmd('k');
    assert_eq!(f.rt.state.prompt, Some(Prompt::Palette));
    assert!(f.rt.state.palette_results().iter().any(|r| r.title == "Settings") && f.rt.find("palette:0").is_some());
    // The mark goes down line by line and stays where it was put.
    for at in 1..=4 {
        f.rt.key(key(Key::Down));
        f.rt.frame(0.1);
        assert_eq!(f.rt.state.palette_mark(), at);
    }
    // Words find things by name, and texts by what they say, with the line that matched.
    f.enter("keeper lamp");
    let found = f.rt.state.palette_results();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].kind, found[0].title.as_str(), found[0].line.as_str()), ("file", "notes/watch.md", "The keeper fills the lamp. See [[relay]] and [[Lamp oil]] and [[nowhere]]."));
    // Return goes there.
    f.rt.key(key(Key::Enter));
    f.rt.frame(0.0);
    assert!(f.rt.state.prompt.is_none());
    assert_eq!((f.rt.state.tab, f.rt.state.doc.as_ref().map(|d| d.rel.clone())), (Tab::Files, Some(PathBuf::from("notes/watch.md"))));

    // The file names what it links to; a name nothing goes by is marked and leads nowhere.
    let links = f.rt.state.links_here();
    assert_eq!(links.iter().map(|(n, to)| (n.as_str(), to.is_some())).collect::<Vec<_>>(), [("relay", true), ("Lamp oil", true), ("nowhere", false)]);
    assert_eq!(f.rt.state.backlinks_here(), [cedarhub::find::Ref::Record(Kind::Block, block.clone())]);
    assert!(f.rt.find("wiki-to:2").is_some() && f.rt.find("wiki-from:0").is_some());
    // A link leads to the block, and the block shows where it is linked from.
    f.click("wiki-to:1");
    assert_eq!((f.rt.state.tab, f.rt.state.block_draft.as_ref().map(|d| d.id.clone())), (Tab::Blocks, Some(block.clone())));
    assert_eq!(f.rt.state.backlinks_here(), [cedarhub::find::Ref::File(PathBuf::from("notes/watch.md"))]);
    f.click("wiki-from:0");
    assert_eq!(f.rt.state.tab, Tab::Files);

    // The arrows move the mark; a command is done by Return.
    f.cmd('k');
    f.enter("graph");
    assert_eq!(f.rt.state.palette_results()[0].title, "Link graph");
    f.rt.key(key(Key::Down));
    f.rt.key(key(Key::Up));
    f.rt.frame(0.0);
    assert_eq!(f.rt.state.palette_at, 0);
    f.rt.key(key(Key::Enter));
    f.rt.frame(0.0);
    assert_eq!(f.rt.state.prompt, Some(Prompt::Graph));
    let (graph, count) = f.rt.state.link_graph();
    // The block and the file name each other: one line for the pair.
    assert_eq!(count, 2, "{graph}");
    assert!(graph.contains("\"Lamp oil\"") && graph.contains("\"notes/relay.md\"") && f.rt.find("graph").is_some(), "{graph}");
    f.click("prompt-cancel");

    // A link is put into the text from the same list; nothing is written before Save.
    f.click("editor");
    f.rt.update(|s, _| { let e = &mut s.doc.as_mut().unwrap().edit; e.set_selection(0, 0); });
    f.click("format:wiki");
    assert!(f.rt.state.palette_insert && f.rt.state.palette_results().iter().all(|r| r.kind != "do"));
    f.enter("relay");
    f.click("palette:0");
    assert!(f.rt.state.doc.as_ref().unwrap().edit.text.starts_with("[[relay]]# Night watch"));
    assert!(fs::read_to_string(f.root().join("notes/watch.md")).unwrap().starts_with("# Night watch"));
}

#[test]
fn commits_name_tasks_the_log_tells_the_day_and_the_timeline_shows_due_dates() {
    let mut f = fixture();
    // A stand-in for git: two commits of today, one names task #1 and one names both.
    fs::create_dir_all(f.root().join(".git")).unwrap();
    f.rt.state.git_reader = |_, _| {
        let today = cedarhub::store::local_stamp(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()).unwrap();
        let day = today.split(' ').next().unwrap().to_string();
        Ok(cedarhub::gitlog::parse(&format!("abc1234\u{1f}{day} 14:05\u{1f}Dana\u{1f}Fix the gate collider #1\u{1f}\u{1e}def5678\u{1f}{day} 09:00\u{1f}Dana\u{1f}Lamp oil\u{1f}Part of #1 and #2.\u{1e}")))
    };
    f.click("tab:Tasks");
    let gate = f.add("Fix the gate");
    f.click("task-board");
    let lamp = f.add("Lamp oil");
    assert_eq!(f.rt.state.tasks.iter().map(|t| t.number).collect::<Vec<_>>(), [1, 2]);

    // The open task lists the commits that name its number.
    f.rt.update(|s, _| s.set_tab(Tab::Tasks));
    f.rt.frame(0.0);
    assert!(f.rt.find("task-commit:def5678").is_some() && f.rt.find("task-commit:abc1234").is_none(), "task #2 is named by one commit");
    assert_eq!(f.rt.state.task_commits(1).len(), 2);

    // A due date puts it on the timeline; a milestone is a mark of its own.
    let due = f.rt.state.day_of(&f.rt.state.today.clone(), 5).0;
    f.rt.update(|s, _| s.task_draft.as_mut().unwrap().extra = rune::TextEdit::new(due.clone()));
    f.cmd('s');
    f.click("task-milestone");
    assert!(f.rt.state.tasks.iter().any(|t| t.id == lamp && t.milestone));
    f.click("task-board");
    assert!(f.rt.find("board").is_some() && f.rt.find(&format!("card-number:{gate}")).is_some());
    f.click("task-view:timeline");
    let line = f.rt.state.timeline();
    assert_eq!((line.rows.len(), line.undated), (1, 1));
    assert_eq!(line.rows[0].2 - line.today, 5, "due five days after today");
    assert!(f.rt.find(&format!("milestone:{lamp}")).is_some() && f.rt.find("timeline-today").is_some());
    f.click(&format!("timeline:{lamp}"));
    assert_eq!(f.rt.state.task_draft.as_ref().map(|d| d.id.clone()), Some(lamp.clone()));

    // The dev log: today's tasks and commits; a commit leads to the task it names.
    f.click("tab:Log");
    let today = f.rt.state.today.clone();
    let day = f.rt.state.log.first().cloned().expect("today is in the log");
    assert_eq!((day.date.as_str(), day.added.len(), day.done.len(), day.commits.len()), (today.as_str(), 2, 0, 2));
    assert!(f.rt.find("commit-task:def5678:2").is_some());
    // The day's note is made once from what the day shows, then only opened.
    f.click(&format!("log-note:{today}"));
    assert_eq!(f.error(), None);
    let note = PathBuf::from(format!("devlog/{today}.md"));
    assert_eq!((f.rt.state.tab, f.rt.state.doc.as_ref().map(|d| d.rel.clone())), (Tab::Files, Some(note.clone())));
    let text = fs::read_to_string(f.root().join(&note)).unwrap();
    assert!(text.starts_with(&format!("# Dev log {today}\n\n## New tasks\n\n- #1 Fix the gate\n- #2 Lamp oil\n\n## Commits\n\n- `abc1234` Fix the gate collider #1 (14:05)\n")) && text.ends_with("## Notes\n\n"), "{text}");
    // The same by week and by month, each with a note of its own and an AI entry to confirm.
    for (view, (name, from, to)) in [("weeks", cedarhub::stats::week(&today).unwrap()), ("months", cedarhub::stats::month(&today).unwrap())] {
        f.click("tab:Log");
        f.click(&format!("log-view:{view}"));
        let card = f.rt.state.log.first().cloned().unwrap();
        assert_eq!((card.date.as_str(), card.commits.len(), card.added.len()), (name.as_str(), 2, 2));
        f.click(&format!("log-ai:{name}"));
        let job = f.rt.state.ai_job.as_ref().expect("asks first");
        assert!(job.ask.text.contains("- Lamp oil\n") && job.subject == "2 commits", "{}", job.ask.text);
        f.click("prompt-cancel");
        f.click(&format!("log-note:{name}"));
        assert_eq!(f.error(), None);
        let text = fs::read_to_string(f.root().join(format!("devlog/{name}.md"))).unwrap();
        assert!(text.starts_with(&format!("# Dev log {name} ({from} to {to})\n")) && text.contains(&format!("({} 14:05)", &today[5..])), "{text}");
    }
    f.click("tab:Log");
    f.click("log-view:days");
    fs::write(f.root().join(&note), "mine").unwrap();
    f.click("tab:Log");
    f.click(&format!("log-note:{today}"));
    assert_eq!(fs::read_to_string(f.root().join(&note)).unwrap(), "mine", "an existing note is never rewritten");
}

#[test]
fn a_project_becomes_a_repository_and_ticked_commits_become_a_dev_log() {
    static SENT: AtomicUsize = AtomicUsize::new(0);
    fn fake(ask: &Ask, _: &Credentials) -> Result<String, String> {
        SENT.fetch_add(1, Ordering::SeqCst);
        assert_eq!(ask.mode, Mode::Devlog(cedarhub::ai::Edit::English));
        assert!(ask.text.contains("- Hang the lamp") && ask.text.contains("Files: A lamp.txt") && !ask.text.contains("Dig the well"), "{}", ask.text);
        Ok("# The lamp is up\n\nIt shines.".to_string())
    }
    let mut f = fixture();
    f.rt.state.ai_runner = fake;
    f.click("tab:Log");
    f.click("log-view:commits");
    // Nothing is made before the question is answered.
    f.click("git-init");
    assert!(f.rt.state.prompt == Some(Prompt::GitInit) && !f.root().join(".git").exists());
    f.click("prompt-cancel");
    assert!(!f.root().join(".git").exists());
    f.click("git-init");
    f.click("prompt-git-init");
    assert_eq!(f.error(), None);
    assert!(f.root().join(".git").is_dir() && f.root().join(".gitignore").is_file());
    f.settle("the state of the folder", |s| s.commit_desk.status.is_some());
    assert!(f.rt.find("git-changes").is_some() && f.rt.find("commits-empty").is_some(), "nothing is committed by itself");

    let root = f.root();
    let git = |args: &[&str]| assert!(std::process::Command::new("git").arg("-C").arg(&root).args(["-c", "user.name=Dana", "-c", "user.email=d@example.com", "-c", "commit.gpgsign=false"]).args(args).status().unwrap().success());
    for (file, message) in [("well.txt", "Dig the well"), ("lamp.txt", "Hang the lamp"), ("gate.txt", "Mend the gate")] {
        fs::write(root.join(file), message).unwrap();
        git(&["add", file]);
        git(&["commit", "-qm", message]);
    }
    f.click("log-refresh");
    f.settle("the new state of the folder", |s| s.commit_desk.status.as_ref().is_some_and(|st| !st.changes.iter().any(|c| c.path == "gate.txt")));
    let hashes: Vec<String> = f.rt.state.period_commits().iter().map(|c| c.hash.clone()).collect();
    assert_eq!(hashes.len(), 3);
    f.click(&format!("commit-open:{}", hashes[1]));
    assert_eq!(f.rt.state.commit_desk.open.as_ref().unwrap().1, [cedarhub::gitlog::Change { what: 'A', path: "lamp.txt".to_string() }]);

    // Shift ticks a range; the list is written without AI.
    f.click(&format!("commit-pick:{}", hashes[0]));
    f.rt.physical_input(rune::PhysicalInput::Modifiers(Mods { shift: true, ..Mods::default() }));
    f.click(&format!("commit-pick:{}", hashes[1]));
    f.rt.physical_input(rune::PhysicalInput::Modifiers(Mods::default()));
    assert_eq!(f.rt.state.commit_desk.picked.len(), 2);
    let name = format!("devlog/{} dev log", f.rt.state.commits[0].day);
    f.click("devlog-list");
    assert_eq!(f.error(), None);
    let text = f.disk(&format!("{name}.md"));
    assert!(text.ends_with("- Hang the lamp\n- Mend the gate\n"), "{text}");
    assert_eq!(f.rt.state.doc.as_ref().map(|d| d.rel.clone()), Some(PathBuf::from(format!("{name}.md"))));

    // With AI: shown and confirmed first, kept as a file of its own.
    f.click("tab:Log");
    f.click("devlog-ai");
    assert!(f.rt.state.prompt == Some(Prompt::Ai) && SENT.load(Ordering::SeqCst) == 0);
    f.click("ai-language:english");
    f.click("ai-send");
    f.settle("the entry", |s| s.ai_job.as_ref().is_some_and(|j| j.stage == cedarhub::app::AiStage::Done));
    assert!(!f.root().join(format!("{name} 2.md")).exists());
    f.click("ai-keep");
    assert_eq!(f.error(), None);
    let text = f.disk(&format!("{name} 2.md"));
    assert!(text.starts_with("<!-- Written by AI (") && text.ends_with("# The lamp is up\n\nIt shines.\n"), "{text}");
    assert_eq!(SENT.load(Ordering::SeqCst), 1);
}

#[test]
fn a_picture_gives_its_colours_a_variation_names_its_source_and_a_board_lays_things_out() {
    use cedarhub::app::GenStage;
    use cedarhub::generate::Request;
    use cedarhub::keys::Credentials;
    fn fake(_: &Request, _: &Credentials) -> Result<Vec<Vec<u8>>, String> {
        Ok(vec![TINY_PNG.to_vec()])
    }
    let mut f = gallery();
    f.rt.state.gen_runner = fake;
    f.rt.state.keys = Credentials::memory();

    // A generated picture, then a variation of it: the form starts on its prompt.
    f.click("tab:Generate");
    f.click("gen-start:image");
    f.click("gen-via:openai");
    f.click("gen-prompt");
    f.enter("A lamp in fog");
    f.click("gen-send");
    f.settle("the picture", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    f.click("gen-keep");
    assert_eq!(f.error(), None);
    let first = PathBuf::from("PreProduction/Concept/a-lamp-in-fog.png");
    assert_eq!(f.rt.state.asset.as_ref().map(|a| a.rel.clone()), Some(first.clone()));
    f.click("asset-vary");
    assert_eq!(f.error(), None);
    let job = f.rt.state.gen_job.as_ref().expect("the form is open");
    assert_eq!((job.prompt.text.as_str(), job.parent.clone()), ("A lamp in fog", Some(first.clone())));
    assert!(f.rt.find("gen-parent").is_some());
    f.click("gen-prompt");
    f.enter(", at dawn");
    f.click("gen-send");
    f.settle("the variation", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    f.click("gen-keep");
    assert_eq!(f.error(), None);
    // The new picture names its source, and the source lists the variation.
    let second = f.rt.state.asset.as_ref().map(|a| a.rel.clone()).unwrap();
    assert_ne!(second, first);
    assert_eq!(f.rt.state.asset_meta.parent, "PreProduction/Concept/a-lamp-in-fog.png");
    f.click("asset-parent");
    assert_eq!(f.rt.state.asset.as_ref().map(|a| a.rel.clone()), Some(first.clone()));
    assert_eq!(f.rt.state.asset_children, [cedarhub::workspace::slashed(&second)]);
    assert!(f.rt.find("asset-child:0").is_some());

    // The colours of the picture: kept as a block, or made into the user's own skin.
    f.click("asset-colors");
    assert_eq!(f.error(), None);
    assert_eq!(f.rt.state.prompt, Some(Prompt::Swatches));
    assert!(!f.rt.state.swatches.is_empty() && f.rt.find("swatch:0").is_some());
    f.click("swatch-skin");
    assert_eq!(f.rt.state.settings.skin, "custom");
    assert!(cedarhub::ui::theme::parse_palette(&f.rt.state.settings.skin_custom).is_some());
    // A skin of one's own is replaced only on the second press.
    f.click("asset-colors");
    let before = f.rt.state.settings.skin_custom.clone();
    f.rt.update(|s, _| s.settings.skin_custom = cedarhub::ui::theme::SKINS[1].colors.join(","));
    f.click("swatch-skin");
    assert!(f.rt.state.swatch_armed && f.rt.find("swatch-warning").is_some() && f.rt.state.settings.skin_custom != before);
    f.click("swatch-block");
    assert_eq!(f.error(), None);
    let block = f.rt.state.blocks.iter().find(|b| b.title == "Palette: a-lamp-in-fog.png").expect("the palette is a block");
    assert!(block.category == "Palette" && block.body_md.contains("| 1 | `#"), "{}", block.body_md);
    assert_eq!(f.rt.state.tab, Tab::Blocks);

    // A board: pictures of the project and notes, laid out by hand.
    f.click("tab:Boards");
    assert!(f.rt.find("board-empty").is_some());
    f.click("board-new");
    f.enter("Station at night");
    f.click("board-add");
    assert_eq!(f.rt.state.boards.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(), ["Station at night"]);
    f.click("board-note");
    f.enter("Cold light, warm lamp");
    f.click("board-tool:Move");
    f.click("board-picture");
    assert_eq!(f.rt.state.prompt, Some(Prompt::Picture));
    f.click(&path_key("picture", Path::new("art/b gate.png")));
    assert!(f.rt.state.prompt.is_none());
    let items = f.rt.state.board_items.clone();
    assert_eq!(items.iter().map(|i| (i.kind.as_str(), i.target.as_str(), i.body.as_str())).collect::<Vec<_>>(), [("note", "", "Cold light, warm lamp"), ("image", "art/b gate.png", "")]);
    assert!((items[0].x, items[0].y) != (items[1].x, items[1].y), "new things do not pile up");
    // The picked thing moves by steps from the keyboard, on the grid.
    let picture = items[1].id;
    assert_eq!(f.rt.state.board_pick, Some(picture));
    f.click("board-move:down");
    f.click("board-move:right");
    let moved = f.rt.state.board_items.iter().find(|i| i.id == picture).cloned().unwrap();
    assert_eq!((moved.x - items[1].x, moved.y - items[1].y), (22.0, 22.0));
    // And by a drag to a place on the canvas.
    let place = |f: &Fixture, key: &str| f.rt.presented(key).unwrap_or_else(|| panic!("{key} is shown")).0;
    let ([x, y, w, h], canvas) = (place(&f, &format!("board-item:{}", items[0].id)), place(&f, "board-canvas"));
    let a = (x + w / 2.0, y + h / 2.0);
    let to = (canvas[0] + 500.0, canvas[1] + 300.0);
    f.rt.pointer_move(a.0, a.1);
    f.rt.pointer_down(a.0, a.1);
    f.rt.pointer_move(a.0 + 30.0, a.1 + 10.0);
    f.rt.pointer_move(to.0, to.1);
    f.rt.frame(0.0);
    f.rt.pointer_up(to.0, to.1);
    f.rt.frame(0.0);
    let note = f.rt.state.board_items.iter().find(|i| i.id == items[0].id).cloned().unwrap();
    let (dx, dy) = (to.0 - a.0, to.1 - a.1);
    assert!((note.x - items[0].x - dx as f64).abs() <= 9.0 && (note.y - items[0].y - dy as f64).abs() <= 9.0, "the note goes as far as the hand, to the grid or to a neighbour's edge");
    // A renamed picture stays on the board; a removed thing only leaves the board.
    let store = cedarhub::store::Store::open_existing(&cedarhub::workspace::Root::open(&f.root()).unwrap()).unwrap().unwrap();
    store.rename_path(Path::new("art/b gate.png"), Path::new("art/gate.png")).unwrap();
    f.click("tab:Boards");
    assert_eq!(f.rt.state.board_items[1].target, "art/gate.png");
    if f.rt.state.board_pick != Some(picture) {
        f.click(&format!("board-item:{picture}"));
    }
    assert_eq!(f.rt.state.board_pick, Some(picture));
    f.click("board-remove");
    assert_eq!(f.rt.state.board_items.len(), 1);
    assert!(f.root().join("art/b gate.png").exists());
    // The board goes on the second press.
    f.click("board-delete");
    assert_eq!(f.rt.state.boards.len(), 1);
    f.click("board-delete");
    assert!(f.rt.state.boards.is_empty() && f.rt.find("board-empty").is_some());
}

#[test]
fn a_board_resizes_docks_draws_and_holds_texts() {
    let mut f = fixture();
    // A grey 24-bit BMP of a size.
    let bmp = |w: u32, h: u32| {
        let data = (w * 3).div_ceil(4) * 4 * h;
        let mut out = b"BM".to_vec();
        for n in [54 + data, 0, 54, 40, w, h, 1 | 24 << 16, 0, data, 2835, 2835, 0, 0] {
            out.extend(n.to_le_bytes());
        }
        out.resize((54 + data) as usize, 120);
        out
    };
    fs::write(f.root().join("art/wide.bmp"), bmp(80, 40)).unwrap();
    fs::write(f.root().join("art/tall.bmp"), bmp(40, 80)).unwrap();
    f.click("tab:Boards");
    f.click("board-new");
    f.enter("Wall");
    f.click("board-add");
    for name in ["art/wide.bmp", "art/tall.bmp"] {
        f.click("board-picture");
        f.click(&path_key("picture", Path::new(name)));
    }
    let [wide, tall] = f.rt.state.board_items.iter().map(|i| i.id).collect::<Vec<_>>()[..] else { panic!("two pictures") };
    let rect = |f: &Fixture, id: i64| f.rt.state.board_rect(f.rt.state.board_item(id).unwrap());
    assert_eq!((rect(&f, wide)[2], rect(&f, wide)[3], rect(&f, tall)[3]), (176.0, 88.0, 352.0), "a picture stands in its own shape");
    // A drag from one place to another, with a few stops.
    let drag = |f: &mut Fixture, a: (f32, f32), b: (f32, f32)| {
        f.rt.pointer_move(a.0, a.1);
        f.rt.pointer_down(a.0, a.1);
        for k in 1..=4 {
            f.rt.pointer_move(a.0 + (b.0 - a.0) * k as f32 / 4.0, a.1 + (b.1 - a.1) * k as f32 / 4.0);
            f.rt.frame(0.0);
        }
        f.rt.pointer_up(b.0, b.1);
        f.rt.frame(0.5);
        f.rt.frame(0.5);
    };
    let place = |f: &Fixture, key: &str| f.rt.presented(key).unwrap_or_else(|| panic!("{key} is shown")).0;
    let center = |r: [f32; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);

    // The corner of the one picked thing resizes it; the shape stays, and so it does in the database.
    f.click(&format!("board-item:{wide}"));
    assert_eq!(f.rt.state.board_picks(), [wide]);
    let corner = center(place(&f, "board-corner"));
    // The other picture stands 22 points to the right: the edge docks to it.
    drag(&mut f, corner, (corner.0 + 20.0, corner.1 + 4.0));
    assert_eq!(f.rt.state.board_picks(), [wide], "the picked thing stays picked");
    let r = rect(&f, wide);
    assert_eq!((r[0] + r[2], r[2] / r[3]), (rect(&f, tall)[0], 2.0));
    f.click("board-size:less");
    assert!(rect(&f, wide)[2] < r[2]);

    // A moved thing docks to the edge of its neighbour.
    let (t, to) = (center(place(&f, &format!("board-item:{tall}"))), rect(&f, wide));
    let gap = to[0] + to[2] - rect(&f, tall)[0];
    drag(&mut f, t, (t.0 + gap + 5.0, t.1 + 4.0));
    assert_eq!(rect(&f, tall)[..2], [to[0] + to[2], to[1]]);
    assert!(f.rt.state.desk.hand.is_none() && f.rt.state.desk.guides == (None, None));

    // A rectangle on the empty canvas picks both; a drag of one moves both, and Row docks them.
    let canvas = place(&f, "board-canvas");
    let on = |x: f32, y: f32| (canvas[0] + x, canvas[1] + y);
    drag(&mut f, on(5.0, 400.0), on(500.0, 30.0));
    assert_eq!(f.rt.state.board_picks().len(), 2);
    let before = [rect(&f, wide), rect(&f, tall)];
    let w = center(place(&f, &format!("board-item:{wide}")));
    drag(&mut f, w, (w.0 + 110.0, w.1 + 44.0));
    let after = [rect(&f, wide), rect(&f, tall)];
    assert!(after[0][0] > before[0][0] && after[0][0] - before[0][0] == after[1][0] - before[1][0] && after[0][1] - before[0][1] == after[1][1] - before[1][1]);
    assert_eq!(f.rt.state.board_picks().len(), 2);
    f.click("board-row");
    let (a, b) = (rect(&f, wide), rect(&f, tall));
    assert_eq!((a[1], a[3]), (b[1], b[3]));
    assert!((a[0] + a[2] - b[0]).abs() < 0.01 && (b[2] / b[3] - 0.5).abs() < 0.01);
    // Join ties an arrow to both; the same again removes it.
    f.click("board-join");
    assert_eq!(f.rt.state.desk.lines.iter().map(|l| (l.kind.as_str(), l.a.is_some(), l.b.is_some())).collect::<Vec<_>>(), [("arrow", true, true)]);
    f.click("board-join");
    assert!(f.rt.state.desk.lines.is_empty());

    // Names and the grid are switched off, and the choice is kept.
    assert!(f.rt.find(&format!("board-name:{wide}")).is_some());
    f.click("board-names");
    f.click("board-grid");
    assert!(f.rt.find(&format!("board-name:{wide}")).is_none());
    let kept = fs::read_to_string(f.settings()).unwrap();
    assert!(kept.contains("board_names = \"off\"") && kept.contains("board_grid = \"off\""));

    // A text is typed on the canvas and written as it is typed; an empty one goes.
    f.click("board-text");
    assert_eq!(f.error(), None);
    assert!(f.rt.find("board-typing").is_some());
    f.enter("Cold light, \nwarm lamp");
    let text = f.rt.state.board_pick.unwrap();
    f.click("board-color:2");
    f.click("board-tool:Brush");
    let item = f.rt.state.board_item(text).unwrap();
    assert_eq!((item.kind.as_str(), item.body.as_str(), item.color), ("text", "Cold light, \nwarm lamp", 2));
    f.click("board-text");
    f.click("board-tool:Brush");
    assert_eq!(f.rt.state.board_items.len(), 3);

    // The brush draws over the things and moves nothing; the arrow follows the thing it starts on.
    let before = f.rt.state.board_items.clone();
    let w = center(place(&f, &format!("board-item:{wide}")));
    drag(&mut f, w, (w.0 + 60.0, w.1 + 90.0));
    assert_eq!(f.rt.state.board_items, before);
    f.click("board-width:L");
    f.click("board-tool:Arrow");
    let free = on(60.0, 420.0);
    drag(&mut f, w, free);
    let lines = f.rt.state.desk.lines.clone();
    assert_eq!(lines.iter().map(|l| (l.kind.as_str(), l.color, l.width, l.a, l.b)).collect::<Vec<_>>(), [("pen", 2, 4.0, None, None), ("arrow", 2, 11.0, Some(wide), None)]);
    let route = f.rt.state.board_route(&lines[1]);
    f.click("board-tool:Move");
    f.click(&format!("board-item:{wide}"));
    f.click("board-move:right");
    assert_ne!(f.rt.state.board_route(&lines[1])[0], route[0]);
    assert_eq!(f.rt.state.board_route(&lines[1])[1], route[1]);
    // The eraser takes a line away, and only a line.
    f.click("board-tool:Eraser");
    let end = f.rt.state.board_route(&lines[1])[1];
    drag(&mut f, on(end[0] - 40.0, end[1]), on(end[0] + 10.0, end[1]));
    assert_eq!(f.rt.state.desk.lines.iter().map(|l| l.kind.as_str()).collect::<Vec<_>>(), ["pen"]);
    assert_eq!(f.rt.state.board_items.len(), 3);
    // All of it is read again as it was left.
    let (items, lines) = (f.rt.state.board_items.clone(), f.rt.state.desk.lines.clone());
    f.click("tab:Tasks");
    f.click("tab:Boards");
    assert_eq!((&f.rt.state.board_items, &f.rt.state.desk.lines), (&items, &lines));
    assert_eq!(f.error(), None);
}

#[test]
fn a_board_is_drawn_larger_and_smaller_is_moved_by_the_hand_and_resized_by_each_corner() {
    let mut f = fixture();
    f.click("tab:Boards");
    f.click("board-new");
    f.enter("Wall");
    f.click("board-add");
    f.click("board-note");
    f.enter("One line");
    f.click("board-tool:Move");
    let place = |f: &Fixture, key: &str| f.rt.presented(key).unwrap_or_else(|| panic!("{key} is shown")).0;
    let center = |r: [f32; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let drag = |f: &mut Fixture, a: (f32, f32), by: (f32, f32)| {
        f.rt.pointer_move(a.0, a.1);
        f.rt.pointer_down(a.0, a.1);
        for k in 1..=4 {
            f.rt.pointer_move(a.0 + by.0 * k as f32 / 4.0, a.1 + by.1 * k as f32 / 4.0);
            f.rt.frame(0.0);
        }
        f.rt.pointer_up(a.0 + by.0, a.1 + by.1);
        f.rt.frame(0.5);
        f.rt.frame(0.5);
    };
    let note = f.rt.state.board_items[0].id;
    let rect = |f: &Fixture, id: i64| f.rt.state.board_rect(f.rt.state.board_item(id).unwrap());
    let own = rect(&f, note);

    // Half as large: what is drawn shrinks, what is stored does not.
    for _ in 0..3 {
        f.click("board-zoom:less");
    }
    assert_eq!(f.rt.state.desk.zoom.0, 0.5);
    let key = format!("board-item:{note}");
    assert!((place(&f, &key)[2] - own[2] / 2.0).abs() < 1.0, "{:?}", place(&f, &key));
    assert_eq!(rect(&f, note), own, "a note is as high as it was");
    // A drag goes as far on the board as the hand does on the screen.
    let at = center(place(&f, &key));
    drag(&mut f, at, (110.0, 55.0));
    let moved = rect(&f, note);
    assert!((moved[0] - own[0] - 220.0).abs() <= 9.0 && (moved[1] - own[1] - 110.0).abs() <= 9.0, "{own:?} {moved:?}");

    // A shape drawn at that scale stands where it was drawn; each corner holds the one across.
    f.click("board-tool:Rectangle");
    let canvas = place(&f, "board-canvas");
    drag(&mut f, (canvas[0] + 220.0, canvas[1] + 220.0), (110.0, 55.0));
    let shape = f.rt.state.board_pick.unwrap();
    assert_eq!(rect(&f, shape), [440.0, 440.0, 220.0, 110.0]);
    let corner = center(place(&f, "board-corner:up-left"));
    drag(&mut f, corner, (-22.0, -11.0));
    assert_eq!(rect(&f, shape), [396.0, 418.0, 264.0, 132.0]);
    let corner = center(place(&f, "board-corner:left"));
    drag(&mut f, corner, (22.0, -11.0));
    assert_eq!(rect(&f, shape), [440.0, 418.0, 220.0, 110.0]);

    // The hand moves the board and nothing on it; Fit brings everything back into sight.
    f.click("board-zoom:one");
    assert_eq!(f.rt.state.desk.zoom.0, 1.0);
    f.click("board-tool:Pan");
    let (items, canvas) = (f.rt.state.board_items.clone(), place(&f, "board-canvas"));
    let c = center(place(&f, "board-scroll"));
    drag(&mut f, c, (-120.0, -90.0));
    let now = place(&f, "board-canvas");
    assert!((now[0] - canvas[0] + 120.0).abs() < 2.0 && (now[1] - canvas[1] + 90.0).abs() < 2.0, "{canvas:?} {now:?}");
    assert_eq!(f.rt.state.board_items, items);
    f.click("board-fit");
    let window = place(&f, "board-scroll");
    for key in [key, format!("board-item:{shape}")] {
        let [x, y, w, h] = place(&f, &key);
        assert!(x >= window[0] && y >= window[1] && x + w <= window[0] + window[2] && y + h <= window[1] + window[3], "{key} is in sight");
    }
    // The arrow keys move what is picked, Delete takes it off.
    f.click("board-tool:Move");
    f.click(&format!("board-item:{shape}"));
    if f.rt.state.board_pick.is_none() {
        f.click(&format!("board-item:{shape}"));
    }
    f.rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
    f.rt.frame(0.0);
    assert_eq!(rect(&f, shape)[0], 462.0);
    f.rt.key(KeyEvent { key: Key::Backspace, mods: Mods::default() });
    f.rt.frame(0.0);
    assert_eq!(f.rt.state.board_items.len(), 1);
    assert_eq!(f.error(), None);
}

#[test]
fn a_board_thing_is_stretched_by_each_side_locked_and_put_over_or_under_others() {
    let mut f = fixture();
    f.click("tab:Boards");
    f.click("board-new");
    f.enter("Wall");
    f.click("board-add");
    f.rt.update(|s, _| s.board_add_container());
    f.rt.frame(0.5);
    let frame = f.rt.state.board_pick.expect("a new container is picked");
    f.rt.update(|s, _| { s.board_move(frame, 88.0, 88.0); s.board_pick_only(Some(frame)); });
    f.rt.frame(0.5);
    let rect = |f: &Fixture, id: i64| f.rt.state.board_rect(f.rt.state.board_item(id).unwrap());
    let pull = |f: &mut Fixture, key: &str, dx: f32, dy: f32| {
        let [x, y, w, h] = f.rt.presented(key).unwrap_or_else(|| panic!("{key} is shown")).0;
        let a = (x + w / 2.0, y + h / 2.0);
        f.rt.pointer_move(a.0, a.1);
        f.rt.pointer_down(a.0, a.1);
        for k in 1..=4 {
            f.rt.pointer_move(a.0 + dx * k as f32 / 4.0, a.1 + dy * k as f32 / 4.0);
            f.rt.frame(0.0);
        }
        f.rt.pointer_up(a.0 + dx, a.1 + dy);
        f.rt.frame(0.5);
        f.rt.frame(0.5);
    };
    // A side changes only itself, whatever the hand does across it.
    let [x, y, w, h] = rect(&f, frame);
    pull(&mut f, "board-side:right", 88.0, 60.0);
    assert_eq!(rect(&f, frame), [x, y, w + 88.0, h]);
    pull(&mut f, "board-side:down", 50.0, 44.0);
    assert_eq!(rect(&f, frame), [x, y, w + 88.0, h + 44.0]);
    pull(&mut f, "board-side:left", -44.0, 0.0);
    assert_eq!(rect(&f, frame), [x - 44.0, y, w + 132.0, h + 44.0]);
    pull(&mut f, "board-side:up", 0.0, 22.0);
    assert_eq!(rect(&f, frame), [x - 44.0, y + 22.0, w + 132.0, h + 22.0]);
    // There is no largest size but the canvas.
    f.rt.update(|s, _| s.board_stretch(frame, (1, 1), 3000.0, 2000.0));
    assert!(rect(&f, frame)[2] > 2500.0 && rect(&f, frame)[3] > 1800.0, "{:?}", rect(&f, frame));
    f.rt.update(|s, _| { s.board_stretch(frame, (1, 1), 90000.0, 90000.0); s.board_drop(false); });
    let r = rect(&f, frame);
    assert_eq!((r[0] + r[2], r[1] + r[3]), cedarhub::app::BOARD_SIZE);
    f.click("board-undo");
    f.rt.update(|s, _| s.board_pick_only(Some(frame)));
    f.rt.frame(0.5);

    // Held at the edge of the window, a side goes on while the board moves under it.
    let before = rect(&f, frame)[2];
    let [x, y, w, h] = f.rt.presented("board-side:right").unwrap().0;
    let (a, edge) = ((x + w / 2.0, y + h / 2.0), f.rt.presented("board-scroll").unwrap().0);
    f.rt.pointer_move(a.0, a.1);
    f.rt.pointer_down(a.0, a.1);
    f.rt.pointer_move(edge[0] + edge[2] - 60.0, a.1);
    f.rt.frame(0.0);
    f.rt.pointer_move(edge[0] + edge[2] - 6.0, a.1);
    for _ in 0..30 {
        f.rt.frame(0.02);
        f.rt.update(|s, tx| if s.desk.pulling { s.board_held(tx) });
    }
    assert!(f.rt.state.desk.pulling && rect(&f, frame)[2] > before + (edge[0] + edge[2] - 6.0 - a.0) + 200.0, "{:?}", rect(&f, frame));
    f.rt.pointer_up(edge[0] + edge[2] - 6.0, a.1);
    f.rt.frame(0.5);
    assert!(!f.rt.state.desk.pulling && f.rt.state.desk.held.is_none());
    f.click("board-undo");
    f.rt.update(|s, tx| { s.board_pick_only(Some(frame)); tx.scroll_to_instant("board-scroll", 0.0, 0.0); });
    f.rt.frame(0.5);

    // Locked: it is picked, but not moved, resized or taken off, until it is unlocked.
    f.click("board-lock");
    assert!(f.rt.state.board_item(frame).unwrap().locked);
    assert!(f.rt.find("board-corner").is_none() && f.rt.find("board-remove").is_none() && f.rt.find(&format!("board-locked:{frame}")).is_some());
    let still = rect(&f, frame);
    f.rt.update(|s, _| { s.board_nudge(1.0, 0.0); s.board_drag(frame, 50.0, 50.0, false); s.board_drop(false); s.board_stretch(frame, (1, 1), 50.0, 50.0); s.set_board_color(3); });
    assert_eq!((rect(&f, frame), f.rt.state.board_item(frame).unwrap().color), (still, 0));
    f.rt.update(|s, _| { s.board_pick_only(Some(frame)); s.board_remove(); });
    assert!(f.error().is_some() && f.rt.state.board_items.len() == 1, "it says why nothing happened");
    // A drag on it picks what stands over it.
    f.rt.update(|s, _| s.board_add_note());
    f.rt.frame(0.5);
    let note = f.rt.state.board_pick.unwrap();
    f.rt.update(|s, _| { s.desk.text = Some((note, rune::TextEdit::new("Cold light"))); s.board_typed(); s.board_text_done(); s.board_move(note, still[0] + 66.0, still[1] + 66.0); s.board_pick_only(None); });
    f.rt.frame(0.5);
    let [x, y, _, _] = f.rt.presented(&format!("board-item:{frame}")).unwrap().0;
    f.rt.pointer_move(x + 30.0, y + 40.0);
    f.rt.pointer_down(x + 30.0, y + 40.0);
    for k in 1..=4 {
        f.rt.pointer_move(x + 30.0 + 30.0 * k as f32, y + 40.0 + 20.0 * k as f32);
        f.rt.frame(0.0);
    }
    f.rt.pointer_up(x + 150.0, y + 120.0);
    f.rt.frame(0.5);
    assert_eq!((f.rt.state.board_picks(), rect(&f, frame)), (vec![note], still));
    // The keyboard locks and unlocks too, and the choice is kept with the board.
    f.rt.update(|s, _| s.board_pick_only(Some(frame)));
    f.cmd('l');
    assert!(!f.rt.state.board_item(frame).unwrap().locked);

    // Over and under: a new note lies over the older one until that is brought to the front.
    f.rt.update(|s, _| s.board_add_note());
    f.rt.frame(0.5);
    let newer = f.rt.state.board_pick.unwrap();
    f.rt.update(|s, _| { s.desk.text = Some((newer, rune::TextEdit::new("Fog"))); s.board_typed(); s.board_text_done(); s.board_pick_only(Some(note)); });
    f.rt.frame(0.5);
    let order = |f: &Fixture| f.rt.state.board_order().iter().map(|i| i.id).collect::<Vec<_>>();
    assert_eq!(order(&f), [frame, note, newer]);
    f.click("board-front");
    assert_eq!(order(&f), [frame, newer, note]);
    f.click("board-back");
    assert_eq!(order(&f), [note, frame, newer]);
    f.click("board-undo");
    assert_eq!(order(&f), [frame, newer, note]);
}

#[test]
fn a_map_names_its_paths_marks_its_places_and_tells_what_cannot_be_reached() {
    let mut f = fixture();
    fs::create_dir_all(f.root().join("art")).unwrap();
    image::RgbaImage::from_pixel(80, 40, image::Rgba([40, 80, 60, 255])).save(f.root().join("art/ground.png")).unwrap();
    f.click("tab:Maps");
    f.click("board-new");
    f.enter("The station");
    f.click("board-add");
    for (n, name) in ["Gate", "Yard", "Tower"].iter().enumerate() {
        f.click("board-place");
        f.enter(name);
        f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        f.rt.frame(0.0);
        f.rt.update(|s, _| s.board_move(s.board_pick.unwrap(), 44.0 + 286.0 * n as f32, 198.0));
        f.rt.frame(0.5);
    }
    let [gate, yard, tower] = f.rt.state.board_items.iter().map(|i| i.id).collect::<Vec<_>>()[..] else { panic!("three places") };
    f.click(&format!("board-item:{gate}"));
    f.click("board-path");
    f.click(&format!("board-item:{yard}"));
    f.click(&format!("board-item:{yard}"));
    f.click("board-path");
    f.click(&format!("board-item:{tower}"));
    assert_eq!(f.rt.state.board_edges.len(), 2);

    // A mark on a place. From Start on, the map says what no way leads to.
    assert!(f.rt.state.board_lost().is_empty() && f.rt.find("board-lost").is_none());
    f.click(&format!("board-item:{gate}"));
    f.click("board-mark:Start");
    assert!(f.rt.find(&format!("board-marked:{gate}")).is_some() && f.rt.state.board_lost().is_empty());

    // The path between the yard and the tower: a name, one way, locked.
    f.click(&format!("board-path-knob:{yard}-{tower}"));
    f.enter("Ladder");
    f.click("board-path-way:2");
    f.click("board-path-look:1");
    let edge = f.rt.state.board_picked_path().cloned().expect("it stays picked");
    assert_eq!((edge.name.as_str(), edge.way, edge.look), ("Ladder", 2, 1));
    assert_eq!(f.rt.state.board_lost(), [tower], "one way down only");
    assert!(f.rt.find("board-lost").is_some());
    // A press on a thing lets go of the path; a name typed last is kept.
    f.click("board-path-name");
    f.cmd('a');
    f.enter("Old ladder");
    f.click(&format!("board-item:{yard}"));
    assert!(f.rt.state.desk.path.is_none());
    assert_eq!(f.rt.state.board_edges.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["", "Old ladder"]);
    f.click("board-undo");
    assert_eq!(f.rt.state.board_edges[1].name, "Ladder");

    // A picture as the ground: under everything, locked.
    f.rt.update(|s, _| s.ask_board_ground());
    f.rt.frame(0.5);
    f.click(&path_key("picture", Path::new("art/ground.png")));
    assert_eq!(f.error(), None);
    let ground = f.rt.state.board_order()[0].clone();
    assert_eq!((ground.kind.as_str(), ground.locked, ground.w, ground.h), ("image", true, 1760.0, 880.0));

    // Removed by its own button. Boards and maps each come back to what was open in them.
    f.click(&format!("board-path-knob:{yard}-{tower}"));
    f.click("board-path-remove");
    assert_eq!(f.rt.state.board_edges.len(), 1);
    let map = f.rt.state.board.clone();
    f.click("tab:Boards");
    assert!(f.rt.state.board.is_none() && f.rt.find("board-empty").is_some());
    f.click("tab:Maps");
    assert_eq!((f.rt.state.board.clone(), f.rt.state.board_items.len()), (map, 4));
}

#[test]
fn a_board_undoes_holds_shapes_and_containers_and_takes_another_name() {
    let mut f = fixture();
    fs::write(f.root().join("art/gate.png"), TINY_PNG).unwrap();
    f.click("tab:Boards");
    f.click("board-new");
    f.enter("Wall");
    f.click("board-add");
    let place = |f: &Fixture, key: &str| f.rt.presented(key).unwrap_or_else(|| panic!("{key} is shown")).0;
    let center = |r: [f32; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let rect = |f: &Fixture, id: i64| f.rt.state.board_rect(f.rt.state.board_item(id).unwrap());
    let drag = |f: &mut Fixture, a: (f32, f32), b: (f32, f32)| {
        f.rt.pointer_move(a.0, a.1);
        f.rt.pointer_down(a.0, a.1);
        for k in 1..=4 {
            f.rt.pointer_move(a.0 + (b.0 - a.0) * k as f32 / 4.0, a.1 + (b.1 - a.1) * k as f32 / 4.0);
            f.rt.frame(0.0);
        }
        f.rt.pointer_up(b.0, b.1);
        f.rt.frame(0.5);
        f.rt.frame(0.5);
    };
    let twice = |f: &mut Fixture, at: (f32, f32)| {
        for _ in 0..2 {
            f.rt.pointer_down(at.0, at.1);
            f.rt.pointer_up(at.0, at.1);
            f.rt.frame(0.0);
        }
        f.rt.frame(0.5);
        f.rt.frame(0.5);
        assert!(f.rt.find("board-typing").is_some());
    };
    let shift_z = |f: &mut Fixture| {
        f.rt.key(KeyEvent { key: Key::Command('z'), mods: Mods { cmd: true, shift: true, ..Mods::default() } });
        f.rt.frame(0.0);
    };

    // The board gets another name; Esc leaves it.
    f.click("board-rename");
    f.enter("Gate wall");
    f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    f.rt.frame(0.0);
    assert_eq!(f.rt.state.boards[0].title, "Gate wall");
    f.click("board-rename");
    f.enter("Nothing");
    f.rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    f.rt.frame(0.0);
    assert!(f.rt.state.boards[0].title == "Gate wall" && f.rt.find("menu:boards").is_some());

    // A shape is drawn from corner to corner, gets a text, and the text is set.
    let canvas = place(&f, "board-canvas");
    let on = |x: f32, y: f32| (canvas[0] + x, canvas[1] + y);
    f.click("board-tool:Ellipse");
    drag(&mut f, on(330.0, 44.0), on(550.0, 154.0));
    let shape = f.rt.state.board_pick.unwrap();
    let item = f.rt.state.board_item(shape).unwrap();
    assert_eq!((item.kind.as_str(), item.target.as_str(), rect(&f, shape)), ("shape", "ellipse", [330.0, 44.0, 220.0, 110.0]));
    assert_eq!(f.rt.state.desk.tool, cedarhub::board::Tool::Move);
    f.click("board-text-size:L");
    f.click("board-text-align:Right");
    f.click("board-text-look:Fill");
    f.click("board-text-ink:3");
    f.click("board-color:4");
    let item = f.rt.state.board_item(shape).unwrap().clone();
    assert_eq!((item.text_size, item.align, item.look, item.ink, item.color), (2, 2, 0, 3, 4));
    let at = center(place(&f, &format!("board-item:{shape}")));
    twice(&mut f, at);
    f.enter("Lamp");
    f.enter(" room");
    f.click("board-tool:Move");
    assert_eq!(f.rt.state.board_item(shape).unwrap().body, "Lamp room");

    // Typing is one step back; then the five settings, then the shape itself.
    f.cmd('z');
    assert_eq!(f.rt.state.board_item(shape), Some(&item));
    f.cmd('z');
    assert_eq!(f.rt.state.board_item(shape).unwrap().color, 0);
    for _ in 0..4 {
        f.click("board-undo");
    }
    assert_eq!(f.rt.state.board_item(shape).unwrap().text_size, 1);
    f.click("board-undo");
    assert!(f.rt.state.board_items.is_empty() && !f.rt.state.board_can_undo());
    for _ in 0..6 {
        shift_z(&mut f);
    }
    assert_eq!(f.rt.state.board_item(shape), Some(&item));
    f.click("board-redo");
    assert_eq!(f.rt.state.board_item(shape).unwrap().body, "Lamp room");
    assert!(!f.rt.state.board_can_redo());

    // A container is put around the picked picture. It lies under it, though it came later,
    // stands without a subtitle, and moves with what lies on it.
    f.click("board-picture");
    f.click(&path_key("picture", Path::new("art/gate.png")));
    let picture = f.rt.state.board_pick.unwrap();
    f.click("board-container");
    let area = f.rt.state.board_pick.unwrap();
    assert!(area > picture && f.rt.state.board_item(area).unwrap().body.is_empty());
    let (a, p) = (rect(&f, area), rect(&f, picture));
    assert!(a[0] <= p[0] && a[1] <= p[1] && a[0] + a[2] > p[0] + p[2] && a[1] + a[3] > p[1] + p[3]);
    f.click(&format!("board-item:{picture}"));
    assert_eq!(f.rt.state.board_picks(), [picture], "the picture is over the container");
    let q = place(&f, &format!("board-item:{area}"));
    let foot = (q[0] + q[2] / 2.0, q[1] + q[3] - 8.0);
    drag(&mut f, foot, (foot.0 + 44.0, foot.1 + 154.0));
    let (a2, p2) = (rect(&f, area), rect(&f, picture));
    assert!(a2[1] > a[1] && (a2[0] - a[0], a2[1] - a[1]) == (p2[0] - p[0], p2[1] - p[1]), "{a:?} {a2:?} {p:?} {p2:?}");
    assert_eq!(rect(&f, shape), [330.0, 44.0, 220.0, 110.0], "what lies beside it stays");
    f.cmd('z');
    assert_eq!((rect(&f, area), rect(&f, picture)), (a, p), "one step takes both back");
    // A subtitle is typed into it, and taken away again; the container stays.
    for (typed, kept) in [("The way in", "The way in"), ("", "")] {
        let q = place(&f, &format!("board-item:{area}"));
        twice(&mut f, (q[0] + q[2] / 2.0, q[1] + q[3] - 8.0));
        f.cmd('a');
        if typed.is_empty() {
            f.rt.key(KeyEvent { key: Key::Backspace, mods: Mods::default() });
            f.rt.frame(0.0);
        } else {
            f.enter(typed);
        }
        f.click("board-tool:Move");
        assert_eq!(f.rt.state.board_item(area).unwrap().body, kept);
    }

    // Esc during a drag puts everything back, and is no step.
    let before = (rect(&f, area), rect(&f, picture));
    let at = center(place(&f, &format!("board-item:{picture}")));
    f.rt.pointer_move(at.0, at.1);
    f.rt.pointer_down(at.0, at.1);
    for k in 1..=3 {
        f.rt.pointer_move(at.0 + 30.0 * k as f32, at.1);
        f.rt.frame(0.0);
    }
    assert_ne!(rect(&f, picture), before.1);
    f.rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    f.rt.frame(0.0);
    f.rt.pointer_up(at.0 + 90.0, at.1);
    f.rt.frame(0.5);
    assert_eq!((rect(&f, area), rect(&f, picture)), before);

    // A thing taken off comes back with the arrow tied to it; one sweep of the eraser is one step.
    assert_eq!(f.rt.state.board_picks(), [picture], "the cancelled drag left it picked");
    f.rt.physical_input(rune::PhysicalInput::Modifiers(Mods { shift: true, ..Mods::default() }));
    f.click(&format!("board-item:{shape}"));
    f.rt.physical_input(rune::PhysicalInput::Modifiers(Mods::default()));
    assert_eq!(f.rt.state.board_picks(), [picture, shape]);
    f.click("board-join");
    assert_eq!(f.rt.state.desk.lines.len(), 1);
    f.click("board-remove");
    assert!(f.rt.state.desk.lines.is_empty() && f.rt.state.board_items.len() == 1);
    f.cmd('z');
    assert_eq!((f.rt.state.board_items.len(), f.rt.state.desk.lines.len()), (3, 1));
    let c = center(place(&f, "board-scroll"));
    f.click("board-tool:Brush");
    drag(&mut f, (c.0, c.1 + 60.0), (c.0 + 60.0, c.1 + 60.0));
    drag(&mut f, (c.0, c.1 + 90.0), (c.0 + 60.0, c.1 + 90.0));
    assert_eq!(f.rt.state.desk.lines.len(), 3);
    f.click("board-tool:Eraser");
    drag(&mut f, (c.0 + 30.0, c.1 + 50.0), (c.0 + 30.0, c.1 + 100.0));
    assert_eq!(f.rt.state.desk.lines.len(), 1);
    f.cmd('z');
    assert_eq!(f.rt.state.desk.lines.len(), 3);
    assert_eq!(f.error(), None);
    // Another tab and back: the steps are still there.
    f.click("tab:Tasks");
    f.click("tab:Boards");
    assert!(f.rt.state.board_can_undo());
}

#[test]
fn a_map_joins_places_by_paths_the_lore_is_checked_and_the_duck_gives_tasks() {
    static SENT: AtomicUsize = AtomicUsize::new(0);
    fn fake(ask: &Ask, _: &Credentials) -> Result<String, String> {
        SENT.fetch_add(1, Ordering::SeqCst);
        match ask.mode {
            Mode::Lore => {
                assert!(ask.text.contains("The gate is of oak.") && Mode::Lore.system().contains("## Contradictions"));
                Ok("## Contradictions\n\n- Gate: oak in one place, iron in another.\n\n## Glossary\n\n- Gate: the way in.\n".to_string())
            }
            Mode::Duck => {
                assert_eq!(ask.text, "I want a fog that hides the gate, and the lamp should cut it");
                Ok("- Draw the fog :: It hides the gate.\n- Make the lamp cut the fog :: The lamp is the tool.\n".to_string())
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    let mut f = fixture();
    f.rt.state.ai_runner = fake;
    f.rt.state.keys = Credentials::memory();
    let done = |s: &State| s.ai_job.as_ref().is_some_and(|j| j.stage == AiStage::Done);

    // A place that exists as a block, then a world map.
    f.click("tab:Blocks");
    let gate = f.add("Gate");
    f.click("record-body");
    f.enter("The gate is of oak.");
    f.cmd('s');
    let store = cedarhub::store::Store::open_existing(&cedarhub::workspace::Root::open(&f.root()).unwrap()).unwrap().unwrap();
    let yard = store.add_block_with("Yard", "Place", "## What it is\n\nA yard of gravel.\n").unwrap();
    f.click("tab:Maps");
    assert!(f.rt.find("board-empty").is_some());
    f.click("board-new");
    f.enter("The station");
    f.click("board-add");
    assert_eq!(f.error(), None);
    // A Place block that is not on the map is offered; a typed name uses the block of that
    // title, or makes a new Place block.
    f.click(&format!("board-place:{yard}"));
    f.click("board-place");
    f.enter("gate");
    f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    f.rt.frame(0.0);
    f.click("board-place");
    f.enter("Tower");
    f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    f.rt.frame(0.0);
    assert_eq!(f.error(), None);
    let tower = f.rt.state.blocks.iter().find(|b| b.title == "Tower").expect("a new place is a block").clone();
    assert_eq!(tower.category, "Place");
    let items = f.rt.state.board_items.clone();
    assert_eq!(items.iter().map(|i| (i.kind.as_str(), i.target.clone())).collect::<Vec<_>>(), [("block", yard.clone()), ("block", gate.clone()), ("block", tower.id.clone())]);
    assert!(f.rt.find(&format!("board-place:{yard}")).is_none(), "a place on the map is not offered again");
    // A path: Path on the picked thing, then a press on the other end. The same again removes it.
    assert_eq!(f.rt.state.board_pick, Some(items[2].id));
    f.click("board-path");
    assert_eq!(f.rt.state.board_link, Some(items[2].id));
    f.click(&format!("board-item:{}", items[0].id));
    assert_eq!(f.rt.state.board_edges.iter().map(|e| (e.a, e.b)).collect::<Vec<_>>(), [(items[0].id, items[2].id)]);
    assert!(f.rt.find("board-edge:0").is_some() && f.rt.state.board_link.is_none());
    f.click("board-path");
    f.click(&format!("board-item:{}", items[0].id));
    assert!(f.rt.state.board_edges.is_empty());
    f.click("board-path");
    f.click(&format!("board-item:{}", items[1].id));
    assert_eq!(f.rt.state.board_edges.len(), 1);
    // A thing taken off the map takes its paths along; the block stays.
    f.click("board-remove");
    assert!(f.rt.state.board_edges.is_empty() && f.rt.state.board_items.len() == 2 && f.rt.state.blocks.iter().any(|b| b.id == tower.id));
    // Moodboards are a list of their own.
    f.click("tab:Boards");
    assert!(f.rt.state.boards.is_empty());

    // The lore check of a design document: confirmed, read, kept as a file.
    f.click("tab:Blocks");
    f.add("Gate again");
    f.click("record-body");
    f.enter("The gate is of iron.");
    f.cmd('s');
    f.click("tab:GDD");
    f.click("document-new");
    f.enter("Lore");
    f.click("document-add");
    f.click("section-add");
    f.click(&format!("pick:{gate}"));
    f.click("document-ai-lore");
    assert_eq!(SENT.load(Ordering::SeqCst), 0, "nothing is sent before Send");
    f.click("ai-send");
    f.settle("the check", done);
    f.click("ai-keep");
    assert_eq!(f.error(), None);
    let kept = fs::read_to_string(f.root().join("documents/Lore (AI lore check).md")).unwrap();
    assert!(kept.starts_with("> An AI check for contradictions") && kept.contains("oak in one place"), "{kept}");

    // The duck: what was said becomes task proposals, after the same confirmation.
    f.click("tab:Tasks");
    f.click("duck-open");
    assert_eq!(f.rt.state.prompt, Some(Prompt::Duck));
    f.click("duck-tasks");
    assert!(f.error().is_some(), "an empty duck sends nothing");
    f.click("duck-text");
    f.enter("I want a fog that hides the gate, and the lamp should cut it");
    f.click("duck-tasks");
    assert_eq!((f.rt.state.prompt.clone(), SENT.load(Ordering::SeqCst)), (Some(Prompt::Ai), 1));
    f.click("ai-send");
    f.settle("the tasks", done);
    f.click("ai-keep");
    assert!(f.rt.state.tasks.is_empty(), "a suggestion is not a task yet");
    assert_eq!(f.rt.state.proposals.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(), ["Draw the fog", "Make the lamp cut the fog"]);
    assert!(f.rt.state.proposals[0].note.contains("rubber duck"));
}

#[test]
fn a_pasted_screenshot_becomes_a_file_and_shows_in_the_text() {
    use rune::{ClipboardContent, ClipboardImage};
    let mut f = fixture();
    let clipboard = rune::clipboard::memory();
    f.rt.use_clipboard(&clipboard);
    let paste = |f: &mut Fixture| { f.rt.update(|_, tx| tx.request_paste()); f.rt.frame(0.0); f.rt.frame(0.0); };
    let shot = ClipboardImage::from_png(TINY_PNG.to_vec()).expect("a PNG");
    let names = |f: &Fixture| { let mut n: Vec<String> = fs::read_dir(f.root().join("attachments")).map(|d| d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default(); n.sort(); n };

    // In a Markdown file: the picture is saved into attachments/ and named from the file's folder.
    f.click_path("notes");
    f.click_path("notes/relay.md");
    f.click("editor");
    f.rt.update(|s, _| { let d = s.doc.as_mut().unwrap(); let end = d.edit.text.len(); d.edit.set_selection(end, end); });
    clipboard.set_content(ClipboardContent::new("").with_image(shot.clone()));
    paste(&mut f);
    assert_eq!(f.error(), None);
    let first = names(&f);
    assert!(first.len() == 1 && first[0].starts_with("pasted-20") && first[0].ends_with(".png"), "{first:?}");
    let stem = first[0].trim_end_matches(".png").to_string();
    assert_eq!(fs::read(f.root().join("attachments").join(&first[0])).unwrap(), TINY_PNG);
    let text = f.rt.state.doc.as_ref().unwrap().edit.text.clone();
    assert_eq!(text, format!("# Relay\n![{stem}](../attachments/{stem}.png)\n"));
    assert!(f.rt.state.inline_image(Path::new("notes/relay.md"), &format!("../attachments/{stem}.png")).is_some(), "the editor draws it");
    assert_eq!(fs::read_to_string(f.root().join("notes/relay.md")).unwrap(), "# Relay\n", "the file changes only on Save");
    // Text on the clipboard is pasted as text.
    clipboard.set_content(ClipboardContent::new("plain"));
    paste(&mut f);
    assert!(f.rt.state.doc.as_ref().unwrap().edit.text.ends_with("plain"));
    f.cmd('s');

    // In the notes of a task: a second picture gets a name of its own.
    f.click("tab:Tasks");
    f.add("Gate spec");
    f.click("record-body");
    clipboard.set_content(ClipboardContent::new("").with_image(shot));
    paste(&mut f);
    assert_eq!(f.error(), None);
    let second = names(&f);
    assert_eq!(second.len(), 2, "nothing is replaced: {second:?}");
    let body = f.rt.state.task_draft.as_ref().unwrap().body.text.clone();
    assert!(body.starts_with("![pasted-20") && body.contains("](attachments/pasted-20") && body.ends_with(".png)\n"), "{body}");

    // A text file that is not Markdown takes no pictures.
    f.cmd('s');
    f.click("tab:Files");
    f.click_path("other.txt");
    f.click("editor");
    paste(&mut f);
    assert_eq!(f.rt.state.doc.as_ref().unwrap().edit.text, "other");
    assert_eq!(names(&f).len(), 2);
}

#[test]
fn blocks_fold_by_category_move_by_hand_and_a_category_has_a_page() {
    let mut f = fixture();
    f.click("tab:Blocks");
    for title in ["Anchor", "Boats", "Combat"] {
        f.add(title);
        f.click("record-extra");
        f.enter("Systems");
        f.cmd('s');
    }
    f.add("Lore");
    assert_eq!(f.error(), None);
    let titles = |f: &Fixture| f.rt.state.blocks.iter().map(|b| b.title.clone()).collect::<Vec<_>>();
    assert_eq!(titles(&f), ["Lore", "Anchor", "Boats", "Combat"]);
    let id = |f: &Fixture, title: &str| f.rt.state.blocks.iter().find(|b| b.title == title).unwrap().id.clone();

    // Dragging Combat onto the upper half of Anchor puts it first in Systems, and the list keeps
    // the order set by hand from then on.
    f.click("block-sort:Custom");
    let place = |f: &Fixture, key: &str| f.rt.presented(key).unwrap_or_else(|| panic!("{key} is shown")).0;
    let ([x, y, w, h], [tx, ty, _, th]) = (place(&f, &format!("record:{}", id(&f, "Combat"))), place(&f, &format!("record:{}", id(&f, "Anchor"))));
    let (a, b) = ((x + w / 2.0, y + h / 2.0), (tx + 30.0, ty + th / 4.0));
    f.rt.pointer_move(a.0, a.1);
    f.rt.pointer_down(a.0, a.1);
    f.rt.pointer_move(a.0 + 10.0, a.1 - 30.0);
    f.rt.pointer_move(b.0, b.1);
    f.rt.frame(0.0);
    f.rt.pointer_up(b.0, b.1);
    f.rt.frame(0.0);
    assert_eq!(f.error(), None);
    assert_eq!(titles(&f), ["Lore", "Combat", "Anchor", "Boats"]);
    assert_eq!(Settings::load(&f.tmp.path().join("config/settings.toml")).block_order, "custom");
    // The open block moves by its buttons too; a block does not leave its category.
    f.click(&format!("record:{}", id(&f, "Anchor")));
    f.click("block-down");
    assert_eq!(titles(&f), ["Lore", "Combat", "Boats", "Anchor"]);
    f.click("block-up");
    f.click("block-up");
    assert_eq!(titles(&f), ["Lore", "Anchor", "Combat", "Boats"]);
    f.rt.update(|s, _| { let (a, l) = (s.blocks[1].id.clone(), s.blocks[0].id.clone()); s.move_block(&a, &l, false); });
    assert!(f.error().is_some_and(|e| e.contains("inside its category")));
    // Another order and back: the hand-set order is kept.
    f.click("block-sort:Name");
    f.click("block-sort:Custom");
    assert_eq!(titles(&f), ["Lore", "Anchor", "Combat", "Boats"]);

    // A category folds; the choice is kept.
    f.click("block-fold:Systems");
    assert!(f.rt.find(&format!("record:{}", id(&f, "Boats"))).is_none() && f.rt.find("block-group:Systems").is_some());
    assert_eq!(Settings::load(&f.tmp.path().join("config/settings.toml")).block_folded, "systems");
    f.click("block-fold:No category");
    assert!(f.rt.find(&format!("record:{}", id(&f, "Lore"))).is_none());
    f.click("block-fold:Systems");
    f.click("block-fold:No category");
    assert!(f.rt.find(&format!("record:{}", id(&f, "Boats"))).is_some() && f.rt.find(&format!("record:{}", id(&f, "Lore"))).is_some());
    assert_eq!(Settings::load(&f.tmp.path().join("config/settings.toml")).block_folded, "");

    // Statuses are marked apart in the list.
    f.click("status:finished");
    f.click(&format!("record:{}", id(&f, "Combat")));
    f.click("status:review");
    assert_eq!(f.rt.state.blocks.iter().map(|b| b.status.as_str()).collect::<Vec<_>>(), ["none", "finished", "review", "none"]);

    // The name of a category opens its page: text kept by Save, the blocks of the category listed.
    f.click("block-page:Systems");
    assert!(f.rt.find("category-title").is_some() && f.rt.find(&format!("category-block:{}", id(&f, "Boats"))).is_some());
    assert!(f.rt.find(&format!("category-block:{}", id(&f, "Lore"))).is_none());
    f.click("record-body");
    f.enter("How the station's systems fit together.");
    assert!(f.rt.state.block_draft.as_ref().unwrap().dirty());
    // Leaving with unsaved text asks first.
    f.click(&format!("record:{}", id(&f, "Lore")));
    assert!(matches!(f.rt.state.prompt, Some(Prompt::Unsaved(_))));
    f.click("prompt-cancel");
    f.cmd('s');
    assert_eq!(f.error(), None);
    let store = cedarhub::store::Store::open_existing(&cedarhub::workspace::Root::open(&f.root()).unwrap()).unwrap().unwrap();
    assert_eq!(store.category_page("Systems").unwrap(), "How the station's systems fit together.");
    assert_eq!(f.rt.state.blocks.len(), 4, "a page is not a block");
    f.click(&format!("category-block:{}", id(&f, "Boats")));
    assert_eq!(f.rt.state.block_draft.as_ref().unwrap().title.text, "Boats");
    f.click("block-page:Systems");
    assert_eq!(f.rt.state.block_draft.as_ref().unwrap().body.text, "How the station's systems fit together.");
}

#[test]
fn pictures_tick_by_range_and_rectangle_and_a_media_folder_is_deleted() {
    let mut f = fixture();
    fs::create_dir_all(f.root().join("refs/old")).unwrap();
    for name in ["a", "b", "c", "d", "e"] {
        fs::write(f.root().join(format!("refs/{name}.png")), TINY_PNG).unwrap();
    }
    fs::write(f.root().join("refs/old/x.png"), TINY_PNG).unwrap();
    f.click("tab:Media");
    f.click("media-folder:refs");
    let picked = |f: &Fixture| f.rt.state.media_picked.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();

    // A tick, then Shift on another file ticks everything between.
    f.click("media-pick:refs|b.png");
    f.rt.physical_input(rune::PhysicalInput::Modifiers(Mods { shift: true, ..Mods::default() }));
    f.click("media:refs|d.png");
    f.rt.physical_input(rune::PhysicalInput::Modifiers(Mods::default()));
    assert_eq!(picked(&f), ["b.png", "c.png", "d.png"]);
    assert!(f.rt.state.asset.is_none(), "a Shift-press ticks, it does not open");
    // Cmd on a file ticks or unticks only that one.
    f.rt.physical_input(rune::PhysicalInput::Modifiers(Mods { cmd: true, ..Mods::default() }));
    f.click("media:refs|c.png");
    f.rt.physical_input(rune::PhysicalInput::Modifiers(Mods::default()));
    assert_eq!(picked(&f), ["b.png", "d.png"]);

    // A rectangle drawn from the space around the tiles ticks the tiles it touches, in place of
    // the ticks before.
    let at = |f: &Fixture, key: &str| f.rt.presented(key).unwrap_or_else(|| panic!("{key} is shown")).0;
    let ([bx, by, bw, bh], [ex, ey, ew, _], [cx, cy, cw, ch]) = (at(&f, "media-body"), at(&f, "media-tile:refs|e.png"), at(&f, "media-tile:refs|d.png"));
    let start = (ex + ew + 6.0, ey + 4.0);
    assert!(start.0 < bx + bw - 4.0 && start.1 > by && start.1 < by + bh, "the press is inside the tiles' area, beside the last tile");
    f.rt.pointer_move(start.0, start.1);
    f.rt.pointer_down(start.0, start.1);
    f.rt.pointer_move(start.0 + 20.0, start.1 + 10.0);
    f.rt.pointer_move(cx + cw / 2.0, cy + ch / 2.0);
    f.rt.frame(0.0);
    assert!(f.rt.find("media-marquee").is_some());
    f.rt.pointer_up(cx + cw / 2.0, cy + ch / 2.0);
    f.rt.frame(0.0);
    assert_eq!(picked(&f), ["d.png", "e.png"]);
    assert!(f.rt.find("media-marquee").is_none());

    // The shown folder is deleted with what it holds, after a question.
    f.click("media-folder:refs|old");
    f.click("media-delete-folder");
    assert!(matches!(&f.rt.state.prompt, Some(Prompt::Delete(rel)) if rel == Path::new("refs/old")));
    f.click("prompt-delete");
    assert_eq!(f.error(), None);
    assert!(!f.root().join("refs/old").exists() && f.root().join("refs/a.png").exists());
    assert_eq!(f.rt.state.media_dir, Path::new("refs"));
    // The project folder itself is never offered.
    f.rt.update(|s, _| s.media_dir = PathBuf::new());
    f.rt.frame(0.0);
    assert!(f.rt.find("media-delete-folder").is_none());
}

#[test]
fn a_picture_path_from_the_project_top_shows_and_the_picker_and_calendar_behave() {
    let mut f = fixture();
    fs::create_dir_all(f.root().join("Art/Logo")).unwrap();
    fs::create_dir_all(f.root().join("docs")).unwrap();
    fs::write(f.root().join("Art/Logo/Logo_Mark_512x512.png"), TINY_PNG).unwrap();
    // A path written from the project's top, in a text one folder down, is found too.
    assert!(f.rt.state.inline_image(Path::new("docs/spec.md"), "Art/Logo/Logo_Mark_512x512.png").is_some());
    assert!(f.rt.state.inline_image(Path::new("docs/spec.md"), "../Art/Logo/Logo_Mark_512x512.png").is_some());
    assert!(f.rt.state.inline_image(Path::new("docs/spec.md"), "Art/Logo/none.png").is_none());

    // The picture picker: larger, with a size for the previews.
    f.click("tab:Blocks");
    f.add("Lamp");
    f.click("record-body");
    f.rt.update(|s, _| s.ask_picture());
    f.rt.frame(0.0);
    let [_, _, w, _] = f.rt.presented("prompt").unwrap().0;
    assert!(w > 704.0, "the dialog takes the room it has: {w}");
    f.click("picture-tile:l");
    assert_eq!(f.rt.state.settings.media_tile, "l");
    f.click("picture-tile:m");
    f.click("prompt-cancel");

    // The category of a block: typed, or picked from those of other blocks.
    f.click("record-extra");
    f.enter("Systems");
    f.cmd('s');
    f.add("Gate");
    f.click("record-extra");
    f.click("category-pick:Systems");
    assert_eq!(f.rt.state.block_draft.as_ref().unwrap().extra.text, "Systems");
    f.cmd('s');
    assert_eq!(f.rt.state.blocks.iter().filter(|b| b.category == "Systems").count(), 2);

    // The calendar opens on a press of the due date field and keeps its top from month to month.
    f.click("tab:Tasks");
    f.add("Oil");
    f.click("record-extra");
    assert!(f.rt.state.calendar.is_some());
    let top = |f: &Fixture| f.rt.presented("calendar").unwrap().0;
    let first = top(&f);
    for _ in 0..12 {
        f.click("calendar-next");
        assert_eq!(top(&f)[1], first[1], "{:?}", f.rt.state.calendar);
        assert_eq!(top(&f)[3], first[3]);
    }
}

#[test]
fn every_project_has_its_folders_and_they_stay_while_their_contents_are_free() {
    use cedarhub::workspace::REQUIRED_DIRS;
    let mut f = fixture();
    assert_eq!(REQUIRED_DIRS, ["Art", "Docs", "Game", "PreProduction/Concept", "PreProduction/References", "Screenshots"]);
    for dir in REQUIRED_DIRS {
        assert!(f.root().join(dir).is_dir(), "{dir} is made when the project opens");
    }
    assert!(matches!(&f.rt.state.notice, Some(Notice::Info(n)) if n.contains("PreProduction/Concept") && !n.contains("Art")), "what was added is said; `art` was there: {:?}", f.rt.state.notice);

    // Neither Delete nor Rename opens its dialog, for the project's own spelling too.
    f.click_path("PreProduction");
    for dir in ["art", "PreProduction", "PreProduction/Concept"] {
        assert!(f.rt.find(&path_key("tree-required", Path::new(dir))).is_some(), "{dir} has an icon of its own");
        f.rt.update(|s, _| s.selected = Some(PathBuf::from(dir)));
        f.rt.update(|s, _| s.ask_delete());
        assert!(f.rt.state.prompt.is_none() && f.error().is_some_and(|e| e.contains("every project has")), "{dir}");
        f.rt.update(|s, _| s.ask_rename());
        assert!(f.rt.state.prompt.is_none(), "{dir}");
    }
    // Media refuses the same.
    fs::write(f.root().join("PreProduction/Concept/a.txt"), "a").unwrap();
    f.rt.update(|s, _| {
        s.media_dir = PathBuf::from("PreProduction/Concept");
        s.ask_delete_media_folder();
    });
    assert!(f.rt.state.prompt.is_none() && f.root().join("PreProduction/Concept/a.txt").is_file());

    // What is inside, a folder of the same name deeper down included, is renamed and deleted as usual.
    fs::create_dir_all(f.root().join("PreProduction/Concept/Art")).unwrap();
    f.rt.update(|s, _| {
        s.rebuild_rows();
        s.selected = Some(PathBuf::from("PreProduction/Concept/Art"));
        s.ask_delete();
    });
    assert!(f.rt.state.prompt.is_some());
}

#[test]
fn files_that_went_into_preproduction_keep_their_tags_links_and_places_on_boards() {
    let mut f = fixture();
    let root = f.root();
    // As it was before: pictures in `Concept/AI`, with a tag, stars and a place on a board.
    fs::create_dir_all(root.join("Concept/AI")).unwrap();
    for name in ["gate.png", "stays.png"] { fs::write(root.join("Concept/AI").join(name), TINY_PNG).unwrap(); }
    f.click("tab:Tasks");
    f.add("Draw the gate");
    f.rt.update(|s, _| s.settings.gen_dir = "Concept/AI".to_string());
    let (gate, stays) = (Path::new("Concept/AI/gate.png"), Path::new("Concept/AI/stays.png"));
    let store = cedarhub::store::Store::open(&cedarhub::workspace::Root::open(&root).unwrap()).unwrap().expect("the first task makes the database");
    for file in [gate, stays] { store.tag_file(file, "gate").unwrap(); }
    store.set_file_rating(gate, 2).unwrap();
    // One of them is moved outside CedarHub, and the project is opened again.
    let new = root.join("PreProduction/Concept/AI");
    fs::create_dir_all(&new).unwrap();
    fs::rename(root.join(gate), new.join("gate.png")).unwrap();
    f.rt.update(|s, _| s.set_root(&root));
    assert_eq!(f.error(), None);
    let s = &f.rt.state;
    assert!(matches!(&s.notice, Some(Notice::Info(n)) if n.starts_with("1 file was found")), "{:?}", s.notice);
    
    let moved = Path::new("PreProduction/Concept/AI/gate.png");
    assert_eq!(store.file_tags(moved).unwrap(), ["gate"]);
    assert!(store.file_tags(gate).unwrap().is_empty());
    assert_eq!(store.file_tags(stays).unwrap(), ["gate"], "a file that is still there keeps its record");
    assert_eq!(s.gen_dir(), Path::new("Concept/AI"), "the picked folder is still there");
    // Once the old folder is gone, the picked one is found in the new place, and nothing is made anew.
    fs::remove_dir_all(root.join("Concept")).unwrap();
    f.rt.update(|s, _| s.set_root(&root));
    assert_eq!(f.rt.state.gen_dir(), Path::new("PreProduction/Concept/AI"));
    assert!(!root.join("Concept").exists() && !root.join("References").exists());
}

#[test]
fn the_wizard_makes_an_empty_project_and_opens_it() {
    let mut f = fixture();
    let parent = fs::canonicalize(f.tmp.path()).unwrap();
    f.click("project-new");
    assert!(f.rt.find("wizard-name").is_some());
    assert_eq!(fs::canonicalize(&f.rt.state.wizard.as_ref().unwrap().parent).unwrap(), parent, "it starts beside the open project");
    // A name that is taken is refused and nothing is made.
    f.click("wizard-name");
    f.enter("project");
    f.click("wizard-next");
    assert!(f.rt.find("wizard-error").is_some() && f.rt.state.wizard.as_ref().unwrap().step == 0);
    f.cmd('a');
    f.rt.update(|s, _| s.wizard.as_mut().unwrap().name = rune::TextEdit::new("Night Line"));
    f.click("wizard-next");
    f.click("wizard-field:pitch");
    f.enter("A lamp keeper on the last line");
    f.click("wizard-next");
    f.click("wizard-back");
    f.click("wizard-next");
    f.click("wizard-preset:Platformer");
    f.click("wizard-next");
    assert!(!parent.join("Night Line").exists(), "nothing is written before Create");
    f.click("wizard-next");
    assert_eq!(f.error(), None);
    let root = parent.join("Night Line");
    for dir in cedarhub::workspace::REQUIRED_DIRS {
        assert!(root.join(dir).is_dir(), "{dir}");
    }
    let s = &f.rt.state;
    assert!(s.wizard.is_none() && s.prompt.is_none() && s.tab == Tab::Overview);
    assert_eq!(fs::canonicalize(s.root.as_ref().unwrap().path()).unwrap(), root);
    assert!(fs::read_to_string(root.join(".cedarhub/game.json")).unwrap().contains("A lamp keeper on the last line"));
    f.click("tab:Blocks");
    assert!(!f.rt.state.blocks.is_empty(), "the preset's blocks are there");
    assert_eq!(f.disk("notes/relay.md"), "# Relay\n", "the project open before is as it was");
}

#[test]
fn the_wizard_is_left_without_a_trace() {
    let mut f = fixture();
    let before = fs::read_dir(f.tmp.path()).unwrap().count();
    f.click("project-new");
    f.click("wizard-name");
    f.enter("Never made");
    f.click("wizard-next");
    f.click("prompt-cancel");
    assert!(f.rt.find("wizard-next").is_none());
    assert_eq!(fs::read_dir(f.tmp.path()).unwrap().count(), before);
}

#[test]
fn the_tabs_stand_in_the_order_asked_for_and_the_concepts_tab_says_what_it_is_for() {
    let mut f = fixture();
    let labels: Vec<_> = Tab::ALL.iter().map(|t| t.label()).collect();
    assert_eq!(labels, ["Overview", "Project Files", "Media", "Tasks", "Inbox", "Design Library", "GDD", "Boards", "World Maps", "Resources", "Dialogues", "Localization", "Data Tables", "Music", "AI Concepts", "Tools", "Log", "Stats"]);
    let y = |key| f.rt.find(key).unwrap().1;
    assert!(y("tab:Files") < y("tab:Media") && y("tab:Media") < y("tab:Tasks"));
    assert!(y("tab:Blocks") < y("tab:GDD"));
    f.click("tab:Overview");
    assert!(f.rt.state.game_shown());
    f.click("tab:Generate");
    assert!(f.rt.find("gen-purpose").is_some());
}

#[test]
fn music_is_asked_for_with_its_length_and_saved_into_concept() {
    use cedarhub::app::GenStage;
    use cedarhub::generate::{Request, What};
    static SENT: std::sync::Mutex<Vec<Request>> = std::sync::Mutex::new(Vec::new());
    fn fake(request: &Request, _: &Credentials) -> Result<Vec<Vec<u8>>, String> {
        SENT.lock().unwrap().push(request.clone());
        Ok(vec![b"ID3 not really music".to_vec()])
    }
    let mut f = fixture();
    f.rt.state.keys = Credentials::memory();
    f.rt.state.gen_runner = fake;
    f.click("tab:Generate");
    f.click("gen-start:music");
    f.click("gen-seconds:60");
    f.click("gen-prompt");
    f.enter("Slow synths for a night shift");
    assert!(SENT.lock().unwrap().is_empty(), "nothing goes before Send");
    f.click("gen-send");
    f.settle("the music", |s| s.gen_job.as_ref().is_some_and(|j| j.stage == GenStage::Done));
    {
        let sent = SENT.lock().unwrap();
        assert_eq!((sent.len(), sent[0].what, sent[0].seconds, sent[0].instrumental), (1, What::Music, 60, true));
    }
    f.click("gen-keep");
    assert!(f.root().join("PreProduction/Concept/slow-synths-for-a-night-shift.mp3").is_file());
    assert!(f.rt.find("player-play").is_some());
}

#[test]
fn updates_come_from_the_repository_picked_and_a_wrong_folder_is_refused() {
    use cedarhub::app::UpdateState;
    use cedarhub::update::Found;
    static ASKED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    fn check(repo: &Path) -> Result<Found, String> {
        ASKED.lock().unwrap().push(repo.to_path_buf());
        Ok(Found { behind: 0, subjects: Vec::new() })
    }
    let mut f = fixture();
    f.rt.state.update_checker = check;
    let moved = f.tmp.path().join("moved/hub");
    fs::create_dir_all(moved.join("scripts")).unwrap();
    f.rt.update(|s, _| s.set_update_repo(&moved));
    assert!(matches!(&f.rt.state.update, UpdateState::Failed(e) if e.contains("is not the CedarHub repository")));
    assert_eq!(f.rt.state.settings.update_repo, "");

    fs::create_dir_all(moved.join(".git")).unwrap();
    fs::write(moved.join("scripts/install-app.sh"), "").unwrap();
    fs::write(moved.join("Cargo.toml"), "[package]\nname = \"cedarhub\"\n").unwrap();
    f.rt.update(|s, _| s.set_update_repo(&moved));
    assert_eq!(Settings::load(&f.settings()).update_repo, moved.to_string_lossy());
    f.click("settings");
    f.click("settings-page:updates");
    assert!(f.rt.find("update-repo").is_some());
    f.click("update-check");
    f.settle("the check", |s| s.update == UpdateState::UpToDate);
    assert_eq!(ASKED.lock().unwrap().clone(), vec![moved]);
}

#[test]
fn sidebar_fits_a_small_window_without_losing_the_saved_width() {
    assert_eq!(Settings::parse("sidebar = \"open\"").sidebar_width, Some(220));
    assert_eq!(Settings::parse("sidebar = \"folded\"").sidebar_width, Some(60));
    let mut f = fixture_at((960.0, 640.0), 1.0);
    assert_eq!(f.rt.presented("sidebar").unwrap().0[2], 60.0);
    f.rt.update(|s, _| s.settings.sidebar_width = Some(420));
    f.rt.frame(0.5);
    f.rt.frame(0.5);
    assert_eq!(f.rt.presented("sidebar").unwrap().0[2], 240.0);
    assert_eq!(f.rt.state.settings.sidebar_width, Some(420));
    let (x, _) = f.rt.find("sidebar-resize").unwrap();
    assert!((230.0..240.0).contains(&x), "grip at {x}");
    f.click("tab:Blocks");
    assert_eq!(f.rt.state.tab, Tab::Blocks);
}

#[test]
fn sidebar_resizes_and_the_last_projects_are_one_press_away() {
    let mut f = fixture();
    assert!(f.rt.find("sidebar-fold").is_none());
    let drag = |f: &mut Fixture, dx: f32| {
        let (x, y) = f.rt.find("sidebar-resize").unwrap();
        f.rt.pointer_down(x, y);
        f.rt.pointer_move(x + dx / 2.0, y);
        f.rt.pointer_move(x + dx, y);
        f.rt.pointer_up(x + dx, y);
        f.rt.frame(0.5);
        f.rt.frame(0.5);
    };
    let width = |f: &Fixture| f.rt.presented("sidebar").unwrap().0[2];
    drag(&mut f, 80.0);
    assert_eq!(width(&f), 300.0);
    assert_eq!(Settings::load(&f.settings()).sidebar_width, Some(300));
    drag(&mut f, 400.0);
    assert_eq!(width(&f), 420.0);
    drag(&mut f, -350.0);
    assert_eq!(width(&f), 60.0);
    f.click("tab:Tasks");
    assert_eq!(f.rt.state.tab, Tab::Tasks);
    f.rt.update(|_, tx| tx.focus("sidebar-resize", true));
    f.rt.frame(0.0);
    f.rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
    f.rt.frame(0.1);
    assert_eq!(width(&f), 220.0);
    assert_eq!(Settings::load(&f.settings()).sidebar_width, Some(220));

    // The card of the project lists the folders opened before, not the one that is open.
    let other = f.tmp.path().join("second");
    fs::create_dir_all(&other).unwrap();
    let (first, go) = (f.root(), other.clone());
    f.rt.update(move |s, tx| s.request(Intent::OpenRoot(go), tx));
    f.rt.frame(0.5);
    f.click("menu:project");
    assert!(f.rt.find("project-recent:0").is_some() && f.rt.find("project-recent:1").is_none());
    f.click("project-recent:0");
    assert_eq!(f.rt.state.root.as_ref().unwrap().path().canonicalize().unwrap(), first.canonicalize().unwrap());
}

/// Reading a text, giving it the whole window, and finding files and blocks by a few letters.
#[test]
fn a_text_is_read_widened_and_found() {
    let mut f = fixture();
    f.open_relay();
    f.click("text-mode:preview");
    assert!(f.rt.find("editor").is_none() && f.rt.find("format-bar").is_none(), "Preview only reads");
    f.click("text-mode:edit");
    assert!(f.rt.find("editor").is_some());
    f.click("text-wide");
    assert!(f.rt.find("sidebar").is_none() && f.rt.find("tree").is_none());
    f.click("text-wide");
    assert!(f.rt.find("sidebar").is_some());
    assert_eq!(f.doc_text(), "# Relay\n", "none of it changes the text");

    f.click("file-find");
    f.enter("oth");
    let found: Vec<_> = f.rt.state.found_files();
    assert_eq!(found, [PathBuf::from("other.txt")]);

    f.click("tab:Blocks");
    let lamp = f.add("Lamp");
    let gate = f.add("Gate");
    f.click("block-find");
    f.enter("lam");
    assert!(f.rt.find(&format!("record:{lamp}")).is_some() && f.rt.find(&format!("record:{gate}")).is_none());
}

/// The board shows the tasks asked for, in the order asked for; nothing is written.
#[test]
fn the_board_filters_and_sorts_and_a_task_hides_its_details() {
    let mut f = fixture();
    f.click("tab:Tasks");
    let wind = f.add("Wind");
    assert!(f.rt.find("priority:3").is_some());
    f.click("priority:3");
    f.click("record-details");
    assert!(f.rt.find("priority:3").is_none() && f.rt.find("record-title").is_some());
    f.click("record-details");
    assert!(f.rt.find("priority:3").is_some());
    let gate = f.add("Gate");
    f.click("task-board");
    let order = |f: &Fixture| f.rt.state.board_tasks().map(|t| t.id.clone()).collect::<Vec<_>>();
    assert_eq!(order(&f), [wind.clone(), gate.clone()], "by priority first");
    f.click("menu:task-sort");
    f.click("task-sort:title");
    assert_eq!(order(&f), [gate, wind.clone()]);
    f.click("menu:task-filter");
    f.click("task-only:high");
    assert_eq!(order(&f), [wind]);
}

/// The brief is read until it is asked to be written.
#[test]
fn the_brief_is_read_until_edited() {
    let mut f = fixture();
    f.click("tab:Overview");
    f.settle("the overview", |s| s.game_page.is_some());
    assert!(f.rt.find("game-fields").is_none() && f.rt.find("brief-empty").is_some());
    f.click("brief-write");
    assert!(f.rt.find("game-fields").is_some());
    f.click("game-field:pitch");
    f.enter("A keeper and a radio.");
    f.cmd('s');
    assert!(f.disk(".cedarhub/game.json").contains("A keeper and a radio."));
}

impl Fixture {
    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.rt.frame(0.0);
    }
    /// The folder of a Unity project inside the project, seen by CedarHub.
    fn with_unity(&mut self) {
        let game = self.root().join("Game");
        fs::create_dir_all(game.join("ProjectSettings")).unwrap();
        fs::create_dir_all(game.join("Assets")).unwrap();
        fs::write(game.join("ProjectSettings/ProjectVersion.txt"), "m_EditorVersion: 6000.6.4f1\n").unwrap();
        let root = self.root();
        self.rt.update(|s, _| s.set_root(&root));
        self.rt.frame(0.0);
    }
}

#[test]
fn a_milestone_shows_its_tasks_and_what_is_in_its_way_and_closes_when_they_are_done() {
    let mut f = fixture();
    f.click("tab:Tasks");
    f.click("task-view:milestones");
    f.click("goal-new");
    f.enter("Demo");
    f.key(Key::Enter);
    let goal = f.rt.state.tasks[0].id.clone();
    assert!(f.rt.state.tasks[0].milestone && f.rt.find(&format!("goal-card:{goal}")).is_some());
    f.click(&format!("goal-add:{goal}"));
    f.click("new-task-title");
    f.enter("Walk");
    f.key(Key::Enter);
    let walk = f.rt.state.tasks.iter().find(|t| t.title == "Walk").unwrap().clone();
    assert_eq!(walk.goal.as_deref(), Some(goal.as_str()));
    assert!(f.rt.find(&format!("goal-close:{goal}")).is_none());

    // What blocks a task is written in the task, and is named on the milestone.
    f.click(&format!("goal-task:{}", walk.id));
    f.click("record-blocked");
    f.enter("No skeleton yet");
    f.cmd('s');
    assert!(f.rt.find("menu:task-goal").is_some());
    f.click("task-board");
    assert!(f.rt.find(&format!("goal-way:{}", walk.id)).is_some());
    assert_eq!(f.rt.state.goals()[0].way[0].2, "No skeleton yet");
    f.click("task-view:board");
    assert!(f.rt.find(&format!("card-blocked:{}", walk.id)).is_some());

    // Every task done: the milestone can be marked as reached, and only by a press.
    f.click("task-view:milestones");
    f.click(&format!("goal-check:{}", walk.id));
    assert_eq!(f.rt.state.tasks.iter().find(|t| t.id == goal).unwrap().status, "todo");
    f.click(&format!("goal-close:{goal}"));
    assert_eq!(f.rt.state.tasks.iter().find(|t| t.id == goal).unwrap().status, "done");

    // A task is put under a milestone, or taken out, in the task itself.
    f.rt.update(|s, _| s.open_record(Kind::Task, &walk.id));
    f.rt.frame(0.5);
    f.click("goal-pick:none");
    assert!(f.rt.state.tasks.iter().all(|t| t.goal.is_none()));
}

#[test]
fn focus_shows_one_task_keeps_its_time_and_writes_the_day_into_the_dev_log() {
    let mut f = fixture();
    f.click("tab:Tasks");
    let walk = f.add("Walk");
    f.click("task-board");
    f.click("focus-open");
    assert!(f.rt.state.focus_shown() && f.rt.find("focus-title").is_some());
    assert!(f.rt.find("tab:Tasks").is_none(), "nothing else is on the screen");
    f.click("focus-minutes:15");
    f.click("focus-toggle");
    assert_eq!(f.rt.state.tasks[0].status, "doing");
    f.rt.update(|s, _| s.focus.as_mut().unwrap().passed = std::time::Duration::from_secs(300));
    // Esc leaves the screen; the timer goes on in the top bar and leads back.
    f.key(Key::Escape);
    assert!(!f.rt.state.focus_shown());
    f.click("focus-chip");
    assert!(f.rt.state.focus_shown());
    f.click("focus-toggle");
    assert!(f.rt.state.focus.as_ref().unwrap().since.is_none());

    fs::create_dir_all(f.root().join("devlog")).unwrap();
    let note = format!("devlog/{}.md", f.rt.state.today);
    fs::write(f.root().join(&note), "# My day\n\nMine.\n").unwrap();
    f.click("focus-done");
    assert_eq!(f.rt.state.tasks.iter().find(|t| t.id == walk).unwrap().status, "done");
    f.add_day();
    f.click("day-words");
    f.enter("A calm one.");
    assert_eq!(f.disk(&note), "# My day\n\nMine.\n", "nothing is written before the press");
    f.click("day-write");
    let text = f.disk(&note);
    assert!(text.starts_with("# My day\n\nMine.\n\n## End of the day, "), "{text}");
    assert!(text.contains("A calm one.") && text.contains("- Walk: 5 min") && text.contains("#1 Walk"), "{text}");
}

impl Fixture {
    fn add_day(&mut self) {
        self.rt.update(|s, _| s.ask_day());
        self.rt.frame(0.5);
    }
}

#[test]
fn a_data_table_is_typed_like_a_sheet_and_goes_to_unity_after_a_look() {
    let mut f = fixture();
    f.with_unity();
    f.click("tab:Data");
    f.click("sheet-preset:items");
    assert_eq!(f.rt.state.sheets.sheet().unwrap().class, "Item");
    // A new row starts with its id; Tab goes to the next cell, a number must be one.
    f.click("row-add");
    f.enter("lamp oil");
    f.key(Key::Tab);
    assert_eq!(f.rt.state.sheets.rows[0].name, "lamp_oil");
    f.enter("Oil");
    f.key(Key::Enter);
    f.click("cell:lamp_oil:Price");
    f.enter("many");
    f.key(Key::Enter);
    assert!(f.error().is_some() && f.rt.state.sheets.typing);
    f.set_field("cell-edit", "12");
    f.key(Key::Enter);
    f.click("cell:lamp_oil:Kind");
    f.click("cell-pick:Tool");
    let cell = |f: &Fixture, name: &str| { let s = &f.rt.state.sheets; s.rows[0].cell(s.columns.iter().find(|c| c.name == name).unwrap().id).to_string() };
    assert_eq!((cell(&f, "Title").as_str(), cell(&f, "Price").as_str(), cell(&f, "Kind").as_str()), ("Oil", "12", "Tool"));

    // A column of one's own.
    f.click("column-add");
    f.enter("Glows");
    f.click("column-kind:bool");
    f.click("column-save");
    f.rt.update(|s, _| { let id = s.sheets.columns.last().unwrap().id; let row = s.sheets.rows[0].id; s.sheets.cell = Some((row, id)); s.cell_set("true"); });

    // The export names its files first, then writes; what was changed by hand is said.
    f.click("sheets-export");
    let class = "Game/Assets/CedarHub/Data/Item.cs";
    assert!(!f.root().join(class).exists());
    f.click("export-write");
    assert!(f.disk(class).contains("public bool glows;") && f.disk("Game/Assets/CedarHub/Data/Items.json").contains("items.lamp_oil.title"));
    f.click("sheets-export");
    assert!(f.rt.find("export-same").is_some());
    f.click("prompt-cancel");
    fs::write(f.root().join(class), "// mine").unwrap();
    f.click("sheets-export");
    assert!(f.rt.find("export-foreign").is_some());
    f.click("prompt-cancel");
    assert_eq!(f.disk(class), "// mine");

    // A row goes on the second press.
    f.click("cell:lamp_oil:id");
    f.click("row-delete");
    assert_eq!(f.rt.state.sheets.rows.len(), 1);
    f.click("row-delete");
    assert!(f.rt.state.sheets.rows.is_empty());
}

#[test]
fn a_dialogue_is_built_as_a_tree_played_and_written_as_json() {
    let mut f = fixture();
    f.click("tab:Dialogues");
    f.click("talk-new");
    f.enter("Gate");
    f.key(Key::Enter);
    let pick = |f: &Fixture, text: &str| f.rt.state.talk.nodes.iter().find(|n| n.text == text).unwrap_or_else(|| panic!("no line {text}")).id;
    if f.rt.state.talk.nodes.is_empty() {
        f.click("node-first");
    }
    f.click("node-text");
    f.enter("Who goes there?");
    f.click("node-speaker");
    f.enter("Guard");
    f.click("node-add-choice");
    f.click("node-text");
    f.enter("A friend.");
    f.click("node-add-beside");
    f.click("node-text");
    f.enter("I have the key.");
    f.click("node-needs");
    f.enter("has_key &&");
    assert!(cedarhub::dialogue::tests_of(&f.rt.state.talk.fields[2].text).is_err());
    f.rt.update(|s, _| s.talk.fields[2] = rune::TextEdit::new("has_key"));
    f.click("node-add-line");
    f.click("node-text");
    f.enter("Come in.");
    assert_eq!(f.rt.state.talk.fields[0].text, "Guard", "the speaker above goes on");

    // An answer leads back to the question: pressed in the tree.
    let (friend, ask) = (pick(&f, "A friend."), pick(&f, "Who goes there?"));
    f.click(&format!("node:{friend}"));
    f.click("node-jump");
    f.click(&format!("node:{ask}"));
    assert_eq!(f.rt.state.talk.nodes.iter().find(|n| n.id == friend).unwrap().jump, Some(ask));
    f.click("talk-view:graph");
    assert!(f.rt.find("talk-graph").is_some());

    // Played: the answer with a condition is closed until its variable is set.
    f.click("talk-view:play");
    let key = pick(&f, "I have the key.");
    assert_eq!(f.rt.state.talk.play.as_ref().unwrap().open, [(friend, true), (key, false)]);
    f.click("play-more:has_key");
    f.click(&format!("play:{key}"));
    assert_eq!(f.rt.state.talk.play.as_ref().unwrap().said.last().unwrap().1, "Come in.");
    assert!(f.rt.find("play-end").is_some());

    // Without a Unity project the export goes into the project's own folder.
    f.click("talk-export");
    f.click("export-write");
    let file = f.rt.state.root.as_ref().unwrap().path().join("exports/Dialogues/Gate.json");
    let file = if file.exists() { file } else { find_file(&f.root(), "Gate.json").expect("the dialogue is written") };
    let json: serde_json::Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    assert_eq!(json["nodes"].as_array().unwrap().len(), 4);
}

fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(dir).ok()?.flatten().find_map(|e| if e.path().is_dir() { find_file(&e.path(), name) } else { (e.file_name() == name).then(|| e.path()) })
}

#[test]
fn texts_are_taken_in_translated_after_a_look_and_go_old_when_the_source_changes() {
    use cedarhub::ai::Ask;
    use cedarhub::keys::Credentials;
    fn fake(ask: &Ask, _: &Credentials) -> Result<String, String> {
        assert!(ask.text.contains("items.key.title = Ключ от {door}"), "{}", ask.text);
        Ok("Here you are:\nitems.key.title = The key of {door}\nother.key = Nothing".to_string())
    }
    let mut f = fixture();
    f.rt.state.ai_runner = fake;
    f.rt.state.keys = Credentials::memory();
    f.click("tab:Data");
    f.click("sheet-preset:items");
    f.click("row-add");
    f.enter("key");
    f.key(Key::Tab);
    f.enter("Ключ от {door}");
    // Leaving the section keeps the cell.
    f.click("tab:Texts");
    assert!(f.rt.find("texts-waiting").is_some());
    f.click("texts-collect");
    assert_eq!(f.rt.state.texts.list[0].ru, "Ключ от {door}");
    f.click("texts-only:no-en");
    assert!(f.rt.find("text:items.key.title").is_some());

    f.click("texts-ai:en");
    assert_eq!(f.rt.state.texts.list[0].en, "");
    f.click("ai-send");
    f.settle("the translation", |s| matches!(s.ai_job.as_ref().map(|j| &j.stage), Some(cedarhub::app::AiStage::Done)));
    assert_eq!(f.rt.state.texts.list[0].en, "", "nothing is taken before it was read");
    f.click("ai-keep");
    assert_eq!(f.rt.state.texts.list[0].en, "The key of {door}");

    // The source changes in its table: the translation is out of date until it is looked at.
    f.click("texts-only:all");
    f.click("text:items.key.title");
    f.click("text-ru");
    f.rt.update(|s, _| s.texts.fields[1] = rune::TextEdit::new("Старый ключ от {gate}"));
    f.rt.frame(0.0);
    assert!(f.rt.find("text-marks").is_some());
    f.click("text-save");
    assert_eq!(f.rt.state.texts.list[0].stale, "en");
    f.click("text-checked");
    assert_eq!(f.rt.state.texts.list[0].stale, "");

    // A CSV file is shown as numbers first; only what is missing is taken unless asked.
    let csv = f.tmp.path().join("in.csv");
    fs::write(&csv, "Key,English(en),Russian(ru)\nitems.key.title,Other,Другое\nmenu.start,Start,Начать\n").unwrap();
    f.rt.update(|s, _| s.csv_path(&csv));
    f.rt.frame(0.5);
    f.click("texts-take");
    let text = |f: &Fixture, key: &str| f.rt.state.texts.list.iter().find(|e| e.name == key).map(|e| e.en.clone());
    assert_eq!((text(&f, "menu.start").as_deref(), text(&f, "items.key.title").as_deref()), (Some("Start"), Some("The key of {door}")));
}

/// A synth that comes back 10 ms after it was asked, and a sound card that plays when told.
#[derive(Default)]
struct Wired {
    mixer: Option<std::sync::Arc<std::sync::Mutex<cedarhub::audio::Mixer>>>,
    on: std::sync::Arc<std::sync::Mutex<Vec<bool>>>,
    sender: cedarhub::audio::Sender,
    wires: cedarhub::audio::Wires,
    recording: bool,
    frames: usize,
    /// The messages sent, each with its frame since the start.
    sent: Vec<(usize, [u8; 3])>,
    keys: Vec<cedarhub::audio::Pressed>,
}

impl Wired {
    fn play(&mut self, frames: usize) -> f32 {
        let mut loud = 0f32;
        let mixer = self.mixer.clone().expect("something plays");
        for _ in 0..frames / 480 {
            let mut mixer = mixer.lock().unwrap();
            let due = self.sender.due(&mixer.loops, mixer.place, &self.on.lock().unwrap());
            self.sent.extend(due.into_iter().map(|m| (self.frames, m)));
            let mut out = [0f32; 960];
            mixer.fill(&mut out, 2);
            loud = out.iter().fold(loud, |a, v| a.max(v.abs()));
            self.frames += 480;
        }
        loud
    }
}

struct Plug(std::sync::Arc<std::sync::Mutex<Wired>>);

impl cedarhub::audio::Rig for Plug {
    fn ports(&self) -> cedarhub::audio::Ports {
        cedarhub::audio::Ports { midi_out: vec!["Synth".into()], midi_in: vec!["Synth".into()], audio_in: vec![("Interface".into(), 2)] }
    }
    fn start(&mut self, mixer: std::sync::Arc<std::sync::Mutex<cedarhub::audio::Mixer>>, on: std::sync::Arc<std::sync::Mutex<Vec<bool>>>, wires: &cedarhub::audio::Wires, record: bool) -> Result<(), String> {
        *self.0.lock().unwrap() = Wired { mixer: Some(mixer), on, wires: wires.clone(), recording: record, ..Wired::default() };
        Ok(())
    }
    fn stop(&mut self) -> Option<cedarhub::audio::Take> {
        let w = self.0.lock().unwrap();
        w.recording.then(|| {
            let lead = 1000;
            let mut frames = vec![[0f32; 2]; lead + w.frames];
            for (at, _) in w.sent.iter().filter(|(_, m)| m[0] & 0xf0 == 0x90) {
                for (i, f) in frames.iter_mut().skip(lead + at + 480).take(2000).enumerate() { *f = [(i as f32 * 0.1).cos() * 0.5; 2]; }
            }
            cedarhub::audio::Take { frames, lead }
        })
    }
    fn keys(&mut self) -> Vec<cedarhub::audio::Pressed> {
        std::mem::take(&mut self.0.lock().unwrap().keys)
    }
}

impl Fixture {
    fn music_for(&mut self, rig: &std::sync::Arc<std::sync::Mutex<Wired>>, frames: usize) -> f32 {
        let loud = rig.lock().unwrap().play(frames);
        self.rt.update(|s, _| { s.music_tick(); });
        self.rt.frame(0.1);
        loud
    }
}

fn the_store(f: &Fixture) -> cedarhub::store::Store {
    cedarhub::store::Store::open_existing(&cedarhub::workspace::Root::open(&f.root()).unwrap()).unwrap().unwrap()
}

fn a_piece() -> (Fixture, std::sync::Arc<std::sync::Mutex<Wired>>) {
    let mut f = fixture();
    let rig = std::sync::Arc::new(std::sync::Mutex::new(Wired::default()));
    f.rt.state.rig = Box::new(Plug(rig.clone()));
    f.click("tab:Music");
    f.click("piece-new");
    f.enter("Night watch");
    f.key(Key::Enter);
    (f, rig)
}

#[test]
fn a_piece_is_written_from_patterns_and_by_hand_and_undone() {
    let (mut f, rig) = a_piece();
    let notes = |f: &Fixture| f.rt.state.music.clip().map_or(0, |c| c.notes.len());
    f.click("cell:Bass:Explore");
    f.click("menu:music-pattern");
    f.click("pattern:Octaves");
    let laid = notes(&f);
    assert!(laid > 8, "{laid}");
    // The keyboard writes too: a note where it stands, and out again.
    f.rt.update(|_, tx| tx.focus("music-roll", true));
    f.rt.frame(0.1);
    f.rt.state.music.at = (1, 30);
    f.key(Key::Enter);
    assert_eq!(notes(&f), laid + 1);
    assert!(rig.lock().unwrap().play(4800) > 0.01, "a note just put is heard");
    f.key(Key::Enter);
    assert_eq!(notes(&f), laid);
    f.click("music-undo");
    f.click("music-undo");
    f.click("music-undo");
    assert_eq!(notes(&f), 0, "back before the pattern");
    f.click("music-redo");
    assert_eq!(notes(&f), laid);

    // By hand: a press makes a note, a drag makes it longer, a press on it takes it out.
    f.rt.update(|s, _| { s.clear_cell(); s.roll_down(4, 33, false, false); s.roll_move(9, 33); s.roll_up(false); });
    let clip = f.rt.state.music.clip().unwrap().clone();
    assert_eq!((clip.notes.len(), clip.notes[0].at, clip.notes[0].len), (1, 4, 6));
    f.rt.update(|s, _| { s.roll_down(5, 33, false, false); s.roll_move(7, 35); s.roll_up(false); });
    let n = f.rt.state.music.clip().unwrap().notes[0];
    assert_eq!((n.at, n.key, n.len), (6, 35, 6));
    f.rt.update(|s, _| { s.roll_down(6, 35, false, false); s.roll_up(false); });
    assert_eq!(notes(&f), 0);
    f.rt.frame(0.1);

    // What is typed is kept when the hand goes elsewhere, and all of it is in the project.
    f.rt.update(|s, _| { s.music.part_name = rune::TextEdit::new("Sub"); s.music.bpm = rune::TextEdit::new("120"); });
    f.rt.frame(0.1);
    f.click("tab:Tasks");
    let store = the_store(&f);
    let kept = store.pieces().unwrap();
    let song = store.piece(kept[0].0).unwrap().unwrap();
    assert_eq!((kept[0].1.as_str(), song.bpm, song.parts[1].name.as_str()), ("Night watch", 120.0, "Sub"));
}

#[test]
fn the_music_goes_from_state_to_state_and_the_synth_is_played_and_recorded() {
    let (mut f, rig) = a_piece();
    f.rt.update(|s, _| { s.music.bpm = rune::TextEdit::new("240"); s.keep_music(); });
    f.click("cell:Bass:Explore");
    f.rt.update(|s, _| { s.section_edit(|x| x.bars = 1); s.put_idea(); });
    f.rt.frame(0.1);
    f.click("part-synth");

    // Nothing is picked yet: Record opens Devices and starts nothing.
    f.click("music-record");
    assert!(f.rt.find("midi-out:Synth").is_some());
    assert!(!f.rt.state.music.playing);
    f.click("midi-out:Synth");
    f.click("audio-in:Interface");
    f.click("delay-measure");
    f.music_for(&rig, 48_000 * 5 / 2);
    assert_eq!(f.rt.state.settings.audio_delay, 10, "{:?}", f.rt.state.notice);
    f.rt.update(|s, _| s.prompt_cancel());
    f.rt.frame(0.1);

    // The synth plays its part from Play, and the other state comes at the bar.
    f.click("music-play");
    f.music_for(&rig, 24_000);
    assert!(rig.lock().unwrap().sent.iter().any(|(_, m)| m[0] & 0xf0 == 0x90));
    assert_eq!(rig.lock().unwrap().wires.midi_out, "Synth");
    f.click("music-view:mix");
    f.click("go:Combat");
    assert_eq!(f.rt.state.music.place.next, Some(2));
    f.music_for(&rig, 48_000);
    assert_eq!(f.rt.state.music.place.state, 2);
    f.click("music-play");
    assert!(!f.rt.state.music.playing);

    // One round to bring the synth in, the second is kept as a file, moved by the delay.
    f.click("music-view:arrange");
    f.click("cell:Bass:Explore");
    f.click("music-record");
    f.music_for(&rig, 48_000 * 2);
    assert!(f.rt.find("music-now").is_some() && f.rt.state.music.taking.is_some());
    f.music_for(&rig, 48_000);
    assert!(f.rt.state.music.taking.is_none(), "{:?}", f.rt.state.music.place);
    let file = f.rt.state.music.clip().unwrap().file.clone();
    assert_eq!(file, "Music/Night watch/takes/Explore - Bass.wav", "{:?}", f.rt.state.notice);
    let sound = cedarhub::audio::read(fs::read(f.root().join(&file)).unwrap(), Path::new(&file)).unwrap();
    let first = f.rt.state.music.clip().unwrap().notes[0];
    assert_eq!((sound.len(), first.at), (48_000, 0));
    assert!(sound[0][0].abs() > 0.4, "the loop begins with its first note: {:?}", cedarhub::music::onset(&sound));
    // A second take gets a name of its own.
    f.click("music-record");
    f.music_for(&rig, 48_000 * 3);
    assert_eq!(f.rt.state.music.clip().unwrap().file, "Music/Night watch/takes/Explore - Bass 2.wav");
    assert!(f.root().join(&file).is_file());

    // The file plays in place of the synth now, and follows a rename of its folder. With nothing
    // in hand Space plays and stops.
    f.rt.update(|_, tx| tx.blur());
    f.rt.frame(0.1);
    f.key(Key::Text(" ".to_string()));
    assert!(f.music_for(&rig, 48_000) > 0.1);
    assert!(rig.lock().unwrap().sent.is_empty());
    f.click("music-play");
    the_store(&f).rename_path(Path::new("Music"), Path::new("Tunes")).unwrap();
    f.rt.update(|s, _| s.refresh_music());
    assert_eq!(f.rt.state.music.clip().unwrap().file, "Tunes/Night watch/takes/Explore - Bass 2.wav");
}

#[test]
fn keys_played_over_the_loop_become_notes() {
    let (mut f, rig) = a_piece();
    f.rt.update(|s, _| { s.settings.midi_in = "Synth".to_string(); s.music.bpm = rune::TextEdit::new("60"); s.keep_music(); });
    f.rt.frame(0.1);
    f.click("cell:Lead:Calm");
    f.click("music-keys");
    // The key is pressed the moment the frames are played: drawing the window in between would
    // count as time on a busy computer.
    let press_after = |f: &mut Fixture, frames: usize, bytes: [u8; 3]| {
        {
            let mut rig = rig.lock().unwrap();
            rig.play(frames);
            rig.keys.push((std::time::Instant::now(), bytes));
        }
        f.music_for(&rig, 0);
    };
    // Half a beat in: the third sixteenth, for a quarter note.
    press_after(&mut f, 24_000, [0x90, 72, 90]);
    press_after(&mut f, 48_000, [0x80, 72, 0]);
    let notes = f.rt.state.music.clip().unwrap().notes.clone();
    assert_eq!(notes.iter().map(|n| (n.at, n.key, n.len, n.vel)).collect::<Vec<_>>(), [(2, 72, 4, 90)]);
    f.click("music-keys");
    assert!(!f.rt.state.music.playing);
}

#[test]
fn music_is_given_to_places_and_exported_for_fmod() {
    use cedarhub::store::Kind;
    let (mut f, _) = a_piece();
    fs::create_dir_all(f.root().join("Sound")).unwrap();
    fs::write(f.root().join("Sound/Game.fspro"), "<xml/>").unwrap();
    f.click("cell:Drums:Combat");
    f.click("music-idea");
    let place = f.rt.state.create_record(Kind::Block, "Harbour").unwrap();
    f.rt.update(|s, _| { s.open_record(Kind::Block, &place); s.block_draft.as_mut().unwrap().extra = rune::TextEdit::new("Place"); s.save_record(Kind::Block); });
    f.rt.frame(0.1);
    f.click("tab:Music");
    f.click("music-view:cues");
    f.click(&format!("menu:music-cue:place:{place}"));
    f.click("cue:Night watch:Combat");
    assert_eq!(f.rt.state.cue_words(&format!("place:{place}")).as_deref(), Some("Night watch, Combat"));

    // The card of the place says it on the map.
    f.click("tab:Maps");
    f.click("board-new");
    f.enter("The coast");
    f.click("board-add");
    f.click(&format!("board-place:{place}"));
    let card = f.rt.state.board_items[0].id;
    assert!(f.rt.find(&format!("board-plays:{card}")).is_some());
    f.click("tab:Music");

    f.click("music-export");
    let files: Vec<String> = f.rt.state.export.as_ref().unwrap().files.iter().map(|(p, ..)| p.to_string_lossy().into_owned()).collect();
    assert_eq!(files, ["Music/Night watch/fmod/Night watch - Combat - Drums.wav", "Sound/Scripts/CedarHub Night watch.js", "Music/Night watch/fmod/Night watch.mid", "Music/CedarHubMusic.cs"]);
    assert!(!f.root().join("Music").exists(), "nothing is written before Write");
    f.click("export-write");
    let read = |p: &str| fs::read(f.root().join(p)).unwrap();
    assert!(read("Music/Night watch/fmod/Night watch - Combat - Drums.wav").starts_with(b"RIFF"));
    assert!(String::from_utf8(read("Sound/Scripts/CedarHub Night watch.js")).unwrap().contains("Night watch - Combat - Drums.wav"));
    assert!(String::from_utf8(read("Music/CedarHubMusic.cs")).unwrap().contains("[\"Harbour\"] = new Cue { Piece = \"Night watch\", State = \"Combat\" }"));
    // The same again changes nothing.
    f.click("music-export");
    assert!(!f.rt.state.export.as_ref().unwrap().changes());
}

#[test]
fn a_stem_made_by_ai_lands_in_its_cell() {
    use cedarhub::keys::Credentials;
    let (mut f, _) = a_piece();
    f.rt.state.gen_runner = |request, _| {
        assert!(request.prompt.contains("only the bass line") && request.prompt.contains("96 BPM"), "{}", request.prompt);
        Ok(vec![cedarhub::music::wav(&vec![[0.2; 2]; 4800], 48_000)])
    };
    f.rt.state.keys = Credentials::memory();
    f.click("cell:Bass:Danger");
    f.click("music-stem");
    assert_eq!(f.rt.state.tab, Tab::Generate);
    assert!(f.rt.state.gen_job.as_ref().is_some_and(|j| j.results.is_empty()), "nothing is sent yet");
    f.click("gen-send");
    f.settle("the music", |s| s.gen_job.as_ref().is_some_and(|j| !j.results.is_empty()));
    f.click("gen-keep");
    assert_eq!(f.rt.state.tab, Tab::Music);
    let desk = &f.rt.state.music;
    assert!(desk.clip().is_some_and(|c| c.file.starts_with("PreProduction/Concept/")), "{:?}", desk.clip());
    assert_eq!((desk.song.part(desk.part).unwrap().name.as_str(), desk.song.state(desk.state).unwrap().name.as_str()), ("Bass", "Danger"));
}

// ── Tools ───────────────────────────────────────────────────────────────────────────────────

/// A data text is checked, tidied, turned and saved; a file that is there is asked about.
#[test]
fn tools_check_turn_and_save_data() {
    use cedarhub::formats::Form;
    let mut f = fixture();
    fs::write(f.root().join("notes/items.json"), "{\"b\":1,\n\"a\" 2}").unwrap();
    f.click("tab:Tools");
    assert!(f.rt.find("tool-data").is_some());
    f.click("tool-open");
    f.click("tool-file:notes/items.json");
    assert_eq!(f.rt.state.bench.form, Form::Json);
    assert_eq!(f.rt.state.bench.check().as_ref().as_ref().unwrap_err().at, Some((2, 5)));
    f.click("tool-verdict-go");
    assert_eq!(f.rt.state.bench.data.focus, 12);
    f.rt.update(|s, _| s.bench.data.insert(":"));
    f.rt.frame(0.1);
    f.click("tool-tidy");
    assert_eq!(f.rt.state.bench.data.text, "{\n  \"b\": 1,\n  \"a\": 2\n}\n");

    // Back into the same file: the list of the export says what is replaced.
    f.click("tool-save");
    assert_eq!(f.rt.state.bench.save_path.text, "notes/items.json");
    f.click("tool-save-go");
    assert_eq!(f.rt.state.prompt, Some(Prompt::Export));
    assert!(fs::read_to_string(f.root().join("notes/items.json")).unwrap().contains("\"a\" 2"), "nothing is written before Write");
    f.rt.update(|s, _| s.export_write());
    f.rt.frame(0.1);
    assert_eq!(fs::read_to_string(f.root().join("notes/items.json")).unwrap(), "{\n  \"b\": 1,\n  \"a\": 2\n}\n");

    // Another form is another file, and it is written at once where nothing stands.
    f.click("tool-turn:toml");
    assert_eq!(f.rt.state.bench.data.text, "b = 1\na = 2\n");
    f.click("tool-save");
    f.rt.update(|s, _| s.bench.save_path = rune::TextEdit::new("../out.toml"));
    f.rt.frame(0.1);
    f.click("tool-save-go");
    assert!(!f.rt.state.bench.save_error.is_empty());
    assert!(!f.root().parent().unwrap().join("out.toml").exists());
    f.rt.update(|s, _| s.bench.save_path = rune::TextEdit::new("made/here/out.toml"));
    f.rt.frame(0.1);
    f.click("tool-save-go");
    assert_eq!(fs::read_to_string(f.root().join("made/here/out.toml")).unwrap(), "b = 1\na = 2\n");

    // The same check stands under a data file open in Project Files.
    fs::write(f.root().join("notes/bad.yaml"), "a: [1, 2\nb: 3\n").unwrap();
    f.rt.update(|s, _| { s.set_tab(Tab::Files); s.rebuild_rows(); });
    f.rt.frame(0.1);
    f.click_path("notes");
    f.click_path("notes/bad.yaml");
    assert!(f.rt.find("doc-verdict-go").is_some());
}

/// Two texts are compared, an expression is tried, folders are made, a script is written.
#[test]
fn tools_compare_try_and_make() {
    use cedarhub::bench::Tool;
    let mut f = fixture();
    let game = f.root().join("Game");
    fs::create_dir_all(game.join("ProjectSettings")).unwrap();
    fs::create_dir_all(game.join("Assets")).unwrap();
    fs::write(game.join("ProjectSettings/ProjectVersion.txt"), "m_EditorVersion: 6000.6.4f1\n").unwrap();
    let root = f.root();
    f.rt.update(move |s, _| s.set_root(&root));
    f.rt.frame(0.1);
    f.click("tab:Tools");
    f.click("tool:diff");
    f.rt.update(|s, _| (s.bench.left, s.bench.right) = (rune::TextEdit::new("{\"a\": 1, \"b\": 2}"), rune::TextEdit::new("b: 2\na: 3\n")));
    f.rt.frame(0.1);
    assert!(f.rt.find("tool-differs:0").is_some() && f.rt.find("tool-differs:1").is_none());

    f.click("tool:regex");
    f.rt.update(|s, _| (s.bench.pattern, s.bench.tried, s.bench.with) = (rune::TextEdit::new("HP (\\d+)"), rune::TextEdit::new("hp 10, hp 7"), rune::TextEdit::new("$1")));
    f.rt.frame(0.1);
    assert!(f.rt.find("tool-no-match").is_some());
    f.click("tool-flag:case");
    assert!(f.rt.find("tool-match:1").is_some());
    assert_eq!(*f.rt.state.bench.replacement(), Ok("10, 7".to_string()));

    f.click("tool:folders");
    f.rt.update(|s, _| { s.bench.outline = rune::TextEdit::new("Audio\n  Music\n  SFX\n"); s.bench.inside = rune::TextEdit::new("Docs"); });
    f.rt.frame(0.1);
    f.click("tool-make");
    assert!(f.root().join("Docs/Audio/Music").is_dir() && f.root().join("Docs/Audio/SFX").is_dir());
    let game = f.rt.state.game_dirs[0].clone();
    f.rt.update(move |s, _| s.bench.inside = rune::TextEdit::new(cedarhub::workspace::slashed(&game)));
    f.rt.frame(0.1);
    assert!(f.rt.find("tool-folders-error").is_some(), "the game's folder stays as it is");

    f.click("tool:script");
    f.click("tool-template:window");
    f.rt.update(|s, _| s.bench.name = rune::TextEdit::new("Level Window"));
    f.rt.frame(0.1);
    assert!(f.rt.find("tool-script-error").is_some());
    f.rt.update(|s, _| s.bench.name = rune::TextEdit::new("LevelWindow"));
    f.rt.frame(0.1);
    f.click("tool-write");
    assert_eq!(f.rt.state.prompt, Some(Prompt::Export));
    f.rt.update(|s, _| s.export_write());
    f.rt.frame(0.1);
    let script = f.root().join(f.rt.state.export_dir("Scripts", "").0).join("Editor/LevelWindow.cs");
    assert!(fs::read_to_string(script).unwrap().contains("class LevelWindow : EditorWindow"));

    f.click("tool:guid");
    f.click("tool-count:5");
    assert_eq!(f.rt.state.bench.guids.lines().count(), 5);

    // A tool is found by its words in the palette.
    f.rt.update(|s, _| { s.set_tab(Tab::Overview); s.ask_palette(false); s.palette_query = rune::TextEdit::new("uuid"); });
    assert!(f.rt.state.palette_results().iter().any(|r| r.go == cedarhub::app::Go::Tool(Tool::Guid)));
}

/// Logs, a database and the changes of the repository are read, never written.
#[test]
fn tools_look_inside() {
    let mut f = fixture();
    let root = f.root();
    fs::write(root.join("notes/game.log"), "Start\nerror: no lamp\nerror: no lamp\nwarning: dark\n").unwrap();
    f.rt.update(|s, _| s.unity_logs = Vec::new);
    f.click("tab:Tools");
    f.click("tool:log");
    f.click("tool-log-file");
    f.click("tool-file:notes/game.log");
    assert_eq!(f.rt.state.bench.log_entries().iter().map(|(_, e)| (e.head.as_str(), e.times)).collect::<Vec<_>>(), [("warning: dark", 1), ("error: no lamp", 2)], "newest first, the rest hidden");
    f.click("tool-level:Warnings");
    assert_eq!(f.rt.state.bench.log_entries().len(), 1);
    f.click("tool-entry:1");
    assert!(f.rt.find("tool-copy-entry").is_some());

    f.rt.update(|s, _| { s.create_record(Kind::Task, "Light the lamp"); });
    let before = fs::read(root.join(".cedarhub/cedarhub.db")).unwrap();
    f.click("tool:sql");
    f.click("tool-open");
    f.click("tool-file:.cedarhub/cedarhub.db");
    f.settle("the tables", |s| !s.bench.rows.rows.is_empty());
    f.click("tool-table:block");
    f.settle("the rows", |s| s.bench.rows.columns.iter().any(|c| c == "body_md"));
    f.rt.update(|s, _| { s.bench.sql = rune::TextEdit::new("DELETE FROM task"); s.run_sql(); });
    f.settle("the refusal", |s| !s.bench.sql_error.is_empty());
    assert_eq!(fs::read(root.join(".cedarhub/cedarhub.db")).unwrap(), before);

    // The real git, on a repository of its own.
    let git = |args: &[&str]| assert!(std::process::Command::new("git").arg("-C").arg(&root).args(["-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"]).args(args).output().unwrap().status.success(), "{args:?}");
    git(&["init", "--quiet"]);
    git(&["add", "notes", "other.txt"]);
    git(&["commit", "--quiet", "-m", "First"]);
    fs::write(root.join("other.txt"), "another\n").unwrap();
    fs::write(root.join("notes/new [1].md"), "one\ntwo\n").unwrap();
    f.click("tool:git");
    let paths: Vec<_> = f.rt.state.bench.changes.iter().map(|c| c.path.clone()).collect();
    assert!(paths.contains(&"other.txt".to_string()) && paths.contains(&"notes/new [1].md".to_string()), "{paths:?}");
    f.click("tool-change:other.txt");
    use cedarhub::tools::Side;
    assert!(f.rt.state.bench.diff.iter().any(|l| l.side == Side::Removed && l.text == "other") && f.rt.state.bench.diff.iter().any(|l| l.side == Side::Added && l.text == "another"));
    f.click("tool-change:notes/new [1].md");
    assert_eq!(f.rt.state.bench.diff.iter().filter(|l| l.side == Side::Added).count(), 2);
    let hash = f.rt.state.commits[0].hash.clone();
    f.click(&format!("tool-commit:{hash}"));
    assert_eq!(f.rt.state.bench.commit, Some(hash));
    assert!(f.rt.state.bench.diff.iter().any(|l| l.side == Side::Added));
}

/// Writes a PNG of one colour into the project.
fn flat_png(f: &Fixture, rel: &str, w: u32, h: u32, c: [u8; 4]) {
    let path = f.root().join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, cedarhub::pixels::file(&image::RgbaImage::from_pixel(w, h, image::Rgba(c)), cedarhub::pixels::Format::Png).unwrap()).unwrap();
}

/// A colour is picked, typed, kept as a block; a gradient and a noise become pictures.
#[test]
fn tools_make_colours_gradients_and_noise() {
    let mut f = fixture();
    f.click("tab:Tools");
    f.click("tool:colour");
    // The plane: the upper right corner is the pure hue.
    let ([_, _, w, h], _) = f.rt.presented("tool-colour-plane").unwrap();
    let (x, y) = f.rt.find("tool-colour-plane").unwrap();
    f.rt.pointer_down(x, y);
    f.rt.pointer_move(x + w / 2.0 - 0.1, y - h / 2.0 + 0.1);
    f.rt.pointer_up(x + w / 2.0 - 0.1, y - h / 2.0 + 0.1);
    f.rt.frame(0.5);
    let [_, sat, val] = f.rt.state.bench.craft.hand.hsv();
    assert!(sat > 0.98 && val > 0.98, "{sat} {val}");
    f.click("tool-colour:HEX");
    f.enter("#F80");
    f.rt.frame(0.1);
    assert_eq!(f.rt.state.bench.craft.hand.colour().hex(), "#FF8800");
    f.rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    f.rt.frame(0.1);
    assert!(f.rt.state.bench.craft.hand.typed.is_none());
    f.click("tool-keep");
    f.click("tool-palette");
    assert_eq!(f.rt.state.tab, Tab::Blocks);
    assert!(f.rt.state.blocks.iter().any(|b| b.category == "Palette" && b.body_md.contains("#FF8800")));

    // The main colours and a pixel of a picture.
    flat_png(&f, "art/sea.png", 8, 8, [0, 0, 200, 255]);
    f.click("tab:Tools");
    f.click("tool-open");
    f.click("tool-file:art/sea.png");
    f.rt.update(|s, _| s.craft_pixel(0.5, 0.5));
    assert_eq!(f.rt.state.bench.craft.hand.colour().hex(), "#0000C8");
    f.rt.frame(0.1);

    f.click("tool:gradient");
    f.click("tool-gradient:Grey");
    // A press between the marks makes a colour there.
    let (x, y) = f.rt.find("tool-stops").unwrap();
    f.press("tool-stops");
    assert_eq!(f.rt.state.bench.craft.gradient().stops.len(), 3);
    f.rt.pointer_down(x, y);
    f.rt.pointer_move(x + 60.0, y);
    f.rt.pointer_up(x + 60.0, y);
    f.rt.frame(0.5);
    let g = f.rt.state.bench.craft.gradient();
    assert!(g.stops.len() == 3 && g.stops[2].0 > 0.55, "{g:?}");
    f.click("tool-save");
    f.rt.update(|s, _| s.bench.save_path = rune::TextEdit::new("art/ramp"));
    f.rt.frame(0.1);
    f.click("tool-save-go");
    let saved = f.root().join("art/ramp.png");
    f.settle("the gradient", |_| saved.exists());
    assert_eq!(image::image_dimensions(&saved).unwrap(), (512, 64));

    f.click("tool:noise");
    f.settle("the noise", |s| s.bench.craft.drawn.is_some() && !s.bench.craft.drawing());
    let before = f.rt.state.bench.craft.drawn.as_ref().unwrap().of.clone();
    f.click("tool-another");
    f.settle("another noise", |s| s.bench.craft.drawn.as_ref().is_some_and(|d| d.of != before));
    assert!(f.rt.find("tool-noise").is_some());
    // A file that is there goes through the list first.
    f.click("tool-save");
    f.rt.update(|s, _| s.bench.save_path = rune::TextEdit::new("art/ramp.png"));
    f.rt.frame(0.1);
    f.click("tool-save-go");
    f.settle("the list", |s| s.prompt == Some(Prompt::Export));
    assert_eq!(image::image_dimensions(&saved).unwrap(), (512, 64), "nothing is replaced before Write");
}

/// Sprites become an atlas, a sheet plays and gives its frames, pictures and sounds get other
/// sizes and kinds.
#[test]
fn tools_pack_cut_resize_and_convert() {
    let mut f = fixture();
    for i in 0..5u8 { flat_png(&f, &format!("art/ui/s{i}.png"), 10 + i as u32, 12, [i + 1, 0, 0, 255]); }
    f.click("tab:Tools");
    f.click("tool:atlas");
    f.click("tool-add");
    f.click("tool-file:art/ui/s0.png");
    f.click("tool-file:art/ui/s0.png");
    assert!(f.rt.state.bench.craft.sources[0].is_empty(), "a second press drops it");
    f.click("tool-file-all:art/ui");
    assert_eq!(f.rt.state.bench.craft.sources[0].len(), 5);
    f.rt.update(|s, _| s.prompt_cancel());
    f.settle("the atlas", |s| s.bench.craft.drawn.as_ref().is_some_and(|d| d.result.as_ref().is_ok_and(|r| r.2.len() == 5)));
    f.click("tool-save");
    f.click("tool-save-go");
    let root = f.root();
    f.settle("the atlas on the disk", |_| root.join("Art/atlas.json").exists());
    let json: serde_json::Value = serde_json::from_str(&fs::read_to_string(f.root().join("Art/atlas.json")).unwrap()).unwrap();
    assert_eq!((json["frames"]["s4.png"]["frame"]["w"].as_u64(), json["meta"]["image"].as_str()), (Some(14), Some("atlas.png")));

    // A sheet of four frames, the third one clear.
    let mut sheet = image::RgbaImage::new(32, 8);
    for x in (0..32).filter(|x| x / 8 != 2) { sheet.put_pixel(x, 3, image::Rgba([x as u8, 9, 9, 255])); }
    fs::write(f.root().join("art/walk.png"), cedarhub::pixels::file(&sheet, cedarhub::pixels::Format::Png).unwrap()).unwrap();
    f.click("tool:sheet");
    f.click("tool-open");
    f.click("tool-file:art/walk.png");
    assert_eq!(f.rt.state.bench.craft.frames().len(), 4);
    f.click("tool-frame-next");
    assert_eq!(f.rt.state.bench.craft.frame, 1);
    f.click("tool-play");
    f.settle("the frames to go on", |s| s.bench.craft.frame != 1);
    f.click("tool-play");
    assert!(!f.rt.state.bench.craft.playing);
    f.click("tool-frames-save");
    f.settle("the list of frames", |s| s.prompt == Some(Prompt::Export));
    f.rt.update(|s, _| s.export_write());
    f.rt.frame(0.1);
    let mut names: Vec<String> = fs::read_dir(f.root().join("art/walk frames")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["walk_00.png", "walk_01.png", "walk_03.png"], "the clear one is left out");

    f.click("tool:resize");
    f.click("tool-add");
    f.enter("walk.png");
    f.rt.frame(0.1);
    f.click("tool-file:art/walk.png");
    f.rt.update(|s, _| s.prompt_cancel());
    f.rt.frame(0.1);
    f.rt.update(|s, _| s.bench.craft.out[0].1 = rune::TextEdit::new(""));
    f.rt.frame(0.1);
    assert!(f.rt.find("tool-batch-error").is_some(), "a picture does not replace itself");
    f.rt.update(|s, _| s.bench.craft.out[0].1 = rune::TextEdit::new("-half"));
    f.rt.frame(0.1);
    f.click("tool-format:WebP");
    f.click("tool-batch");
    let half = f.root().join("art/walk-half.webp");
    f.settle("the smaller picture", |_| half.exists());
    assert_eq!(image::open(&half).unwrap().to_rgba8().dimensions(), (16, 4));

    let tone: Vec<[f32; 2]> = (0..4800).map(|i| [(i as f32 * 0.05).sin() * 0.3; 2]).collect();
    fs::write(f.root().join("notes/bell.wav"), cedarhub::music::wav(&tone, 48000)).unwrap();
    f.click("tool:sounds");
    f.click("tool-add");
    f.click("tool-file:notes/bell.wav");
    f.rt.update(|s, _| s.prompt_cancel());
    f.rt.frame(0.1);
    f.click("tool-kind:OGG Vorbis");
    f.click("tool-mono");
    f.click("tool-batch");
    let bell = f.root().join("notes/bell-new.ogg");
    f.settle("the sound", |_| bell.exists());
    assert_eq!(cedarhub::audio::read_whole(fs::read(&bell).unwrap(), Path::new("bell.ogg")).unwrap().2, 1);
}

/// Files of a folder get names by a rule, also ones that wait for each other, and units and
/// vectors are counted.
#[test]
fn tools_rename_and_count() {
    let mut f = fixture();
    for (name, held) in [("a.txt", "1"), ("b.txt", "2"), ("c.txt", "3")] { fs::write(f.root().join("notes").join(name), held).unwrap(); }
    f.click("tab:Tools");
    f.click("tool:rename");
    f.click("tool-dir");
    f.click("tool-file:notes");
    assert_eq!(f.rt.state.bench.craft.names.len(), 4);
    f.rt.update(|s, _| {
        let c = &mut s.bench.craft;
        c.only = rune::TextEdit::new(".txt");
        (c.rule[0], c.rule[1]) = (rune::TextEdit::new("^(b?)(a?)(c?)$"), rune::TextEdit::new("x$3"));
        c.naming.regex = true;
    });
    f.rt.frame(0.1);
    assert!(f.rt.find("tool-names-error").is_some(), "two files would have one name");
    f.rt.update(|s, _| {
        let c = &mut s.bench.craft;
        (c.naming.regex, c.naming.digits) = (false, 1);
        (c.rule[0], c.rule[1], c.rule[2]) = (rune::TextEdit::new("a"), rune::TextEdit::new(""), rune::TextEdit::new("n"));
    });
    f.rt.frame(0.1);
    f.click("tool-rename");
    let held = |f: &Fixture, name: &str| fs::read_to_string(f.root().join("notes").join(name)).unwrap_or_default();
    assert_eq!((held(&f, "n1.txt"), held(&f, "nb2.txt"), held(&f, "nc3.txt")), ("1".to_string(), "2".to_string(), "3".to_string()));
    // Two names that change places: each stands in the way of the other.
    for (name, held) in [("ab.md", "first"), ("ba.md", "second")] { fs::write(f.root().join("notes").join(name), held).unwrap(); }
    f.rt.update(|s, _| {
        s.names_in(Path::new("notes"));
        let c = &mut s.bench.craft;
        (c.naming.regex, c.naming.digits, c.only) = (true, 0, rune::TextEdit::new("b .md"));
        (c.rule[0], c.rule[1], c.rule[2]) = (rune::TextEdit::new("^(.)(.)$"), rune::TextEdit::new("$2$1"), rune::TextEdit::new(""));
    });
    f.rt.frame(0.1);
    f.click("tool-rename");
    assert_eq!((held(&f, "ab.md"), held(&f, "ba.md")), ("second".to_string(), "first".to_string()));
    assert!(f.rt.state.bench.craft.names.iter().all(|n| !n.contains("cedarhub")), "nothing is left aside");

    f.click("tool:units");
    f.click("tool-unit:Pixels");
    f.enter("200");
    f.rt.frame(0.1);
    let c = &f.rt.state.bench.craft;
    assert_eq!(c.measure.all(200.0, c.unit, &c.scale())[0], ("Units", 2.0));
    f.click("tool:vectors");
    assert!(f.rt.find("tool-answer:Distance").is_some() && f.rt.find("tool-vector-error").is_none());
    f.rt.update(|s, _| s.bench.craft.a = rune::TextEdit::new("one"));
    f.rt.frame(0.1);
    assert!(f.rt.find("tool-vector-error").is_some());
}

#[test]
#[cfg(unix)]
fn a_terminal_runs_in_the_project() {
    let mut f = fixture();
    f.click("tab:Tools");
    f.tool(cedarhub::bench::Tool::Terminal);
    assert!(f.rt.find("term-none").is_some() && f.rt.state.terms.open.is_empty(), "nothing starts by itself");
    f.click("term-new");
    let shows = |s: &State, what: &str| s.terms.now().is_some_and(|t| t.text().contains(what));
    f.settle("the shell", |s| shows(s, "ready>"));
    // Started from the press, the keyboard is in it.
    f.enter("pwd; echo $((40+2))");
    f.press_return();
    f.settle("an answer", |s| shows(s, "42") && shows(s, "/project"));
    assert!(f.rt.state.terms.typed.text.is_empty());
    let (rows, cols) = f.rt.state.terms.now().unwrap().size();
    assert!(rows > 30 && cols > 100, "it fills its place: {rows} x {cols}");

    // A pasted text goes in, and does not run before Return.
    let clipboard = rune::clipboard::memory();
    f.rt.use_clipboard(&clipboard);
    clipboard.set_content(rune::ClipboardContent::new("echo pas''ted"));
    f.cmd('v');
    f.settle("the paste", |s| shows(s, "echo pas''ted"));
    assert!(!shows(&f.rt.state, "\npasted"));
    f.press_return();
    f.settle("the echo", |s| shows(s, "\npasted"));

    // Another project: what runs goes on. A closed tab ends its program.
    f.click("term-new");
    assert_eq!(f.rt.state.terms.open.len(), 2);
    let first = f.rt.state.terms.open[0].0;
    f.click(&format!("term-close:{}", f.rt.state.terms.at));
    assert_eq!(f.rt.state.terms.at, first);
    f.rt.update(|s, _| s.terms.now_mut().unwrap().send(b"exit 3\r"));
    f.settle("the end", |s| s.terms.now().unwrap().over() == Some(3));
    f.click(&format!("term-close:{first}"));
    assert!(f.rt.find("term-none").is_some());
}

#[test]
fn a_request_is_sent_read_and_kept() {
    let mut f = fixture();
    f.rt.state.web_send = |ask| {
        if ask.url.ends_with("/old") { return Ok(cedarhub::http::Reply { status: 302, reason: "Found".into(), headers: vec![("Location".into(), "/new".into())], body: Vec::new(), cut: false, millis: 1 }); }
        assert_eq!((ask.method.as_str(), ask.body.as_str()), ("POST", "{\"a\":1}"));
        Ok(cedarhub::http::Reply { status: 201, reason: "Created".into(), headers: vec![("Content-Type".into(), "application/json".into())], body: b"{\"ok\":true}".to_vec(), cut: false, millis: 5 })
    };
    f.click("tab:Tools");
    f.tool(cedarhub::bench::Tool::Http);
    f.set_field("web-url", "example.com/old?token=abc");
    f.rt.update(|s, _| s.web.url = rune::TextEdit::new("https://example.com/old"));
    f.rt.frame(0.1);
    f.click("web-send");
    f.settle("an answer", |s| s.web.reply.is_some());
    f.click("web-follow");
    assert_eq!(f.rt.state.web.url.text, "https://example.com/new", "another address is only put into the field");

    f.click("web-method:POST");
    f.click("web-part:body");
    f.rt.update(|s, _| { s.web.body = rune::TextEdit::new("{\"a\":1}"); s.web.headers = rune::TextEdit::new("Authorization: Bearer hunter2\nAccept: */*"); });
    f.rt.frame(0.1);
    f.click("web-send");
    f.settle("an answer", |s| s.web.reply.as_ref().is_some_and(|r| r.status == 201));
    assert_eq!(f.rt.state.web.text.as_deref(), Some("{\n  \"ok\": true\n}\n"));
    f.click("tool-save");
    f.click("tool-save-go");
    assert_eq!(fs::read_to_string(f.root().join("Docs/response.json")).unwrap(), "{\"ok\":true}", "the file is the answer as it came");

    f.click("web-keep");
    let kept = fs::read_to_string(f.settings().with_file_name("requests.json")).unwrap();
    assert!(kept.contains("example.com/new") && kept.contains("Accept") && !kept.contains("hunter2"), "{kept}");
    f.click("web-kept:0");
    assert!(f.rt.state.web.reply.is_none() && f.rt.state.web.method == "POST");
    f.click("web-drop:0");
    assert_eq!(f.rt.state.web.kept.len(), 1, "the first press only asks");
    f.click("web-drop:0");
    assert!(f.rt.state.web.kept.is_empty());
}

#[test]
fn a_script_is_played_and_its_wishes_wait() {
    let mut f = fixture();
    f.click("tab:Tools");
    f.tool(cedarhub::bench::Tool::Play);
    assert!(f.rt.find("play-drawn").is_some(), "the first sample draws");
    assert!(f.rt.state.play.run.as_ref().unwrap().error().is_none());
    f.rt.update(|s, _| { s.play.source = rune::TextEdit::new("const ui = require('@rune/ui'); let n = 0; module.exports = { render: () => ui.row({ key: 'burn', px: 12, py: 6, onPress: () => console.log('burnt ' + ++n) }, ['Burn']) };"); s.play_typed(); });
    f.rt.frame(0.1);
    f.click("burn");
    f.click("burn");
    assert_eq!(f.rt.state.play.run.as_ref().unwrap().console.borrow().last().unwrap().1, "burnt 2", "a press in what it draws reaches the script");
    f.rt.update(|s, _| { s.play.source = rune::TextEdit::new("const c = require('cedar'); c.write('Docs/new.md', 'lamp ' + c.files().length); c.task('Light it'); c.task('Walk');"); s.play_typed(); });
    f.rt.frame(0.1);
    assert!(f.rt.find("play-drawn").is_none());
    f.click("play-propose");
    assert_eq!(f.rt.state.proposals.len(), 2);
    assert!(f.rt.state.tasks.is_empty() && f.rt.find("play-propose").is_none());
    f.click("play-write");
    assert!(f.rt.state.prompt == Some(Prompt::Export) && !f.root().join("Docs/new.md").exists());
    f.rt.update(|s, _| s.export_write());
    f.rt.frame(0.1);
    assert!(f.disk("Docs/new.md").starts_with("lamp "));
    f.rt.update(|s, _| s.prompt_cancel());
    f.rt.frame(0.1);

    // A mistake says what it is, and the window goes on.
    f.rt.update(|s, _| { s.play.source = rune::TextEdit::new("nothing.here"); s.play_typed(); });
    f.rt.frame(0.1);
    assert!(f.rt.state.play.run.as_ref().unwrap().error().unwrap().contains("nothing"));

    f.set_field("play-as", "try");
    f.click("play-keep-as");
    assert_eq!(fs::read_to_string(f.settings().with_file_name("scripts").join("try.js")).unwrap(), "nothing.here");
    // Another project: what ran had read the one before, so it starts anew.
    f.rt.update(|s, _| { s.play.source = rune::TextEdit::new("console.log(require('cedar').files().length)"); s.play_typed(); });
    let other = f.tmp.path().join("other");
    fs::create_dir_all(&other).unwrap();
    f.rt.update(move |s, _| s.set_root(&other));
    let said = f.rt.state.play.run.as_ref().map(|r| r.console.borrow()[0].1.clone());
    assert!(said.is_none_or(|n| n == "0"));
}

#[test]
#[cfg(unix)]
fn a_macro_does_its_steps_one_after_another() {
    let mut f = fixture();
    f.click("tab:Tools");
    f.tool(cedarhub::bench::Tool::Shelf);
    f.set_field("shelf-name", "mark");
    f.click("shelf-new:sh");
    assert!(f.rt.state.shelf.text.text.starts_with("#!/bin/sh"));
    f.rt.update(|s, _| s.shelf.text = rune::TextEdit::new("#!/bin/sh\nsleep 0.3\necho \"$CEDARHUB_PROJECT\" > mark.txt\n"));
    f.rt.frame(0.1);
    // With changes, nothing else is opened over them.
    f.set_field("shelf-name", "Morning");
    f.click("shelf-new:macro");
    assert!(f.error().unwrap_or_default().contains("changes"));
    f.click("shelf-save");
    f.click("shelf-new:macro");
    f.set_field("shelf-find", "mark");
    f.click("shelf-add:Run mark.sh");
    f.set_field("shelf-find", "settings");
    f.press_return();
    f.set_field("shelf-find", "go to tasks");
    f.press_return();
    let names: Vec<String> = f.rt.state.shelf.picked().unwrap().steps.iter().map(|s| s.label()).collect();
    assert_eq!(names, ["Run mark.sh", "Settings", "Go to Tasks"]);
    assert_eq!(cedarhub::macros::load(f.settings().parent().unwrap()).unwrap()[0].steps.len(), 3);

    // From the search, as any command.
    f.cmd('k');
    f.enter("morning");
    f.press_return();
    f.settle("the script starts", |s| !s.terms.open.is_empty());
    assert!(!f.rt.state.settings_open, "the next step waits for the script");
    f.settle("Settings open", |s| s.settings_open);
    assert!(f.disk("mark.txt").trim().ends_with("project"));
    for _ in 0..5 { std::thread::sleep(std::time::Duration::from_millis(60)); f.rt.frame(0.1); }
    assert!(f.rt.state.tab == Tab::Tools && f.rt.state.shelf.march.is_some(), "and for its dialog");
    f.rt.update(|s, _| s.settings_open = false);
    f.settle("the end", |s| s.shelf.march.is_none());
    assert!(f.rt.state.tab == Tab::Tasks);

    // A script that fails stops what follows.
    fs::write(f.settings().with_file_name("scripts").join("mark.sh"), "exit 4\n").unwrap();
    f.rt.update(|s, _| { s.set_tab(Tab::Log); s.run_macro("Morning"); });
    f.settle("the stop", |s| s.shelf.march.is_none());
    assert!(f.error().unwrap_or_default().contains('4') && !f.rt.state.settings_open);
}

#[test]
fn a_new_task_is_filled_in_in_a_dialog_of_its_own() {
    let mut f = fixture();
    f.click("tab:Tasks");
    f.click("column-add:doing");
    assert_eq!(f.rt.state.prompt, Some(Prompt::NewTask));
    f.click("new-task-title");
    f.enter("Light the lamp");
    f.click("new-task-notes");
    f.enter("With oil");
    f.click("new-task-priority:3");
    f.click("new-task-tag");
    f.enter("night");
    f.key(Key::Enter);
    assert_eq!(f.rt.state.new_task.tags, ["night"]);
    // The calendar stands over the dialog and fills its date.
    f.click("due-calendar");
    assert!(f.rt.find("calendar-close").is_some());
    f.rt.update(|s, _| s.pick_due("2027-01-15"));
    f.rt.frame(0.0);
    assert!(f.rt.state.calendar.is_none() && f.rt.state.new_task.due.text == "2027-01-15");
    // Closed by mistake, it keeps what was typed; nothing was written.
    f.key(Key::Escape);
    assert!(f.rt.state.prompt.is_none() && f.rt.state.tasks.is_empty());
    f.cmd('n');
    assert_eq!((f.rt.state.new_task.title.text.as_str(), f.rt.state.new_task.status), ("Light the lamp", "doing"));
    // A wrong date is said in the dialog.
    f.set_field("new-task-due", "soon");
    f.click("new-task-create");
    assert!(f.rt.find("new-task-error").is_some() && f.rt.state.tasks.is_empty());
    f.set_field("new-task-due", "2027-01-15");
    f.click("new-task-create");
    assert_eq!(f.error(), None);
    let t = f.db().tasks().unwrap()[0].clone();
    assert_eq!((t.title.as_str(), t.notes_md.as_str(), t.status.as_str(), t.priority, t.due_date.as_deref(), t.tags.clone()), ("Light the lamp", "With oil", "doing", 3, Some("2027-01-15"), vec!["night".to_string()]));
    assert!(f.rt.state.prompt.is_none() && f.rt.state.task_draft.is_none(), "Create leaves the board in sight");
    f.cmd('n');
    assert!(f.rt.state.new_task.title.text.is_empty() && f.rt.state.new_task.tags.is_empty());
}

#[test]
fn the_picture_picker_shows_the_folders_and_narrows_by_tags_and_stars() {
    let mut f = gallery();
    f.rt.update(|s, _| s.rebuild_rows());
    f.rt.frame(0.0);
    f.click("tab:Tasks");
    f.add("Draw the gate");
    let db = f.db();
    let (gate, lamp, keeper) = (Path::new("art/b gate.png"), Path::new("art/c lamp.png"), Path::new("refs/russell.png"));
    db.set_file_rating(gate, 3).unwrap();
    db.set_file_rating(keeper, 1).unwrap();
    db.tag_file(lamp, "Night").unwrap();
    db.tag_file(keeper, "night").unwrap();
    f.rt.update(|s, _| s.ask_picture());
    f.rt.frame(0.0);
    let shown = |f: &Fixture| f.rt.state.picture_choices().iter().map(|i| i.name.clone()).collect::<Vec<_>>();
    let has = |f: &Fixture, names: &[&str]| { let mut a = shown(f); a.sort(); a == names };
    assert_eq!(shown(&f).len(), 4);
    let count = |f: &Fixture, dir: &str| f.rt.state.picture_tree().iter().find(|(rel, ..)| *rel == Path::new(dir)).map(|t| t.2);
    assert_eq!((count(&f, ""), count(&f, "art"), count(&f, "refs")), (Some(4), Some(3), Some(1)));
    f.click(&path_key("picture-dir", Path::new("art")));
    assert!(has(&f, &["a dock.png", "b gate.png", "c lamp.png"]));
    // Stars and a tag inside the folder, then in the whole project.
    f.click("picture-stars:1");
    assert!(has(&f, &["b gate.png"]));
    f.click("picture-stars:any");
    f.click("picture-tag:night");
    assert!(f.rt.state.picture_query.text == "#night" && has(&f, &["c lamp.png"]));
    f.click(&path_key("picture-dir", Path::new("")));
    assert!(has(&f, &["c lamp.png", "russell.png"]));
    f.click("picture-tag:night");
    assert!(f.rt.state.picture_query.text.is_empty() && shown(&f).len() == 4);
    f.click("picture-stars:0");
    assert!(has(&f, &["a dock.png", "c lamp.png"]));
    f.click(&path_key("picture", lamp));
    assert!(f.rt.state.task_draft.as_ref().unwrap().body.text.contains("c%20lamp.png"));
}

#[test]
fn a_world_map_has_ways_land_and_marks_and_resources_are_used_again() {
    let mut f = fixture();
    f.click("tab:Maps");
    f.click("board-new");
    f.enter("Harbour");
    f.key(Key::Enter);
    let drag = |f: &mut Fixture, points: &[(f32, f32)]| {
        let c = f.rt.presented("board-canvas").unwrap().0;
        let at = |p: (f32, f32)| (c[0] + p.0, c[1] + p.1);
        let a = at(points[0]);
        f.rt.pointer_move(a.0, a.1);
        f.rt.pointer_down(a.0, a.1);
        for p in &points[1..] {
            let p = at(*p);
            f.rt.pointer_move(p.0, p.1);
            f.rt.frame(0.0);
        }
        let b = at(points[points.len() - 1]);
        f.rt.pointer_up(b.0, b.1);
        f.rt.frame(0.0);
    };
    // Ways are drawn one after another; the land comes once, and the hand is back.
    f.click("board-element:road");
    drag(&mut f, &[(40.0, 100.0), (200.0, 110.0), (330.0, 180.0)]);
    f.click("board-element:bridge");
    drag(&mut f, &[(60.0, 200.0), (200.0, 200.0)]);
    f.click("board-element:forest");
    drag(&mut f, &[(350.0, 40.0), (520.0, 160.0)]);
    let s = &f.rt.state;
    assert_eq!(s.desk.lines.iter().map(|l| (l.kind.as_str(), l.width, l.points.len())).collect::<Vec<_>>(), [("road", 44.0, 3), ("bridge", 38.0, 2)]);
    assert!(s.board_items.len() == 1 && s.board_items[0].kind == "forest" && s.desk.tool == cedarhub::board::Tool::Move);

    // A resource that is not there yet is made by its name; the next mark finds it.
    let mark = |f: &mut Fixture, kind: &str, name: &str| {
        f.click(&format!("board-element:{kind}"));
        f.enter(name);
        f.rt.frame(0.0);
        f.rt.update(|s, _| s.board_text_done());
        f.rt.frame(0.0);
        f.rt.state.board_item(f.rt.state.board_pick.unwrap()).unwrap().clone()
    };
    let first = mark(&mut f, "resource", "Lamp oil");
    let second = mark(&mut f, "resource", "lamp OIL");
    assert!(first.target == second.target && !first.target.is_empty());
    assert_eq!(f.rt.state.resources().iter().map(|b| b.title.as_str()).collect::<Vec<_>>(), ["Lamp oil"]);
    assert_eq!(mark(&mut f, "save", "Pier").body, "Pier");
    let npc = mark(&mut f, "npc", "Guard");
    assert!(npc.target.is_empty() && f.rt.state.blocks.len() == 1, "an NPC needs no block");
    assert_eq!(f.error(), None);
    let count = f.rt.state.board_items.len();
    f.cmd('z');
    f.cmd('z');
    assert!(f.rt.state.board_items.len() < count);

    // The page tells where it is used and leads there.
    f.click("tab:Resources");
    let id = first.target.clone();
    assert_eq!(f.rt.state.stock.uses.iter().map(|u| (u.title.as_str(), u.count)).collect::<Vec<_>>(), [("Harbour", 2)]);
    f.click("resource-new");
    f.enter("Copper wire");
    f.key(Key::Enter);
    assert_eq!(f.rt.state.resources().len(), 2);
    f.click("resource-new");
    f.enter("copper WIRE");
    f.key(Key::Enter);
    assert!(f.rt.state.resources().len() == 2 && f.error().is_some(), "one resource of a name");
    f.click(&format!("resource-use:{id}:0"));
    assert!(f.rt.state.tab == Tab::Maps && f.rt.state.board_item(f.rt.state.board_pick.unwrap()).unwrap().target == id);
    // A mark is given another resource, and one is put on the map from the page.
    let wire = f.rt.state.resources().iter().find(|b| b.title == "Copper wire").unwrap().id.clone();
    f.click(&format!("board-offer:{wire}"));
    assert_eq!(f.rt.state.board_item(f.rt.state.board_pick.unwrap()).unwrap().target, wire);
    f.click("tab:Resources");
    f.click(&format!("resource-put:{wire}"));
    assert!(f.rt.state.tab == Tab::Maps && f.rt.state.board_items.iter().filter(|i| i.target == wire).count() == 2);
    assert_eq!(f.db().board_items(f.rt.state.board.as_ref().unwrap()).unwrap(), f.rt.state.board_items);
    // The eraser takes a way and leaves the land.
    f.click("board-tool:Eraser");
    drag(&mut f, &[(130.0, 190.0), (130.0, 210.0)]);
    assert!(f.rt.state.desk.lines.iter().all(|l| l.kind == "road") && f.rt.state.board_items.iter().any(|i| i.kind == "forest"));
}

#[test]
fn ways_are_drawn_from_point_to_point_or_by_hand() {
    use cedarhub::board::{Tool, smooth};
    let mut f = fixture();
    f.click("tab:Maps");
    f.click("board-new");
    f.enter("Valley");
    f.key(Key::Enter);
    let at = |f: &Fixture, p: (f32, f32)| { let c = f.rt.presented("board-canvas").unwrap().0; (c[0] + p.0, c[1] + p.1) };
    let press = |f: &mut Fixture, p: (f32, f32)| {
        let p = at(f, p);
        f.rt.pointer_move(p.0, p.1);
        f.rt.frame(0.0);
        f.rt.pointer_down(p.0, p.1);
        f.rt.pointer_up(p.0, p.1);
        f.rt.frame(0.0);
    };
    let points = |f: &Fixture| f.rt.state.desk.run.as_ref().map_or(0, |r| r.points.len());
    let kinds = |f: &Fixture| f.rt.state.desk.lines.iter().map(|l| l.kind.clone()).collect::<Vec<_>>();

    // By hand at first; the switch is kept.
    f.click("board-element:road");
    assert!(!f.rt.state.board_by_points());
    f.click("board-by:points");
    assert!(f.rt.state.board_by_points() && Settings::load(&f.tmp.path().join("config/settings.toml")).board_line);

    // Presses lay points, the way follows the pointer, a press on the last point ends it.
    press(&mut f, (60.0, 100.0));
    press(&mut f, (260.0, 100.0));
    press(&mut f, (260.0, 240.0));
    let p = at(&f, (400.0, 240.0));
    f.rt.pointer_move(p.0, p.1);
    f.rt.frame(0.0);
    assert!(points(&f) == 3 && f.rt.state.desk.run.as_ref().unwrap().aim == Some([400.0, 240.0]) && f.rt.state.desk.lines.is_empty());
    press(&mut f, (260.0, 240.0));
    assert!(points(&f) == 0 && kinds(&f) == ["road"]);
    // Straight but for the corner, also as it is drawn.
    let road = smooth(&f.rt.state.desk.lines[0].points);
    assert!(road.contains(&[60.0, 100.0]) && road.contains(&[260.0, 240.0]));
    assert!(road.iter().all(|p| p[1] == 100.0 || p[0] == 260.0 || (p[0] > 215.0 && p[1] < 145.0)), "{road:?}");
    assert_eq!(f.db().board_lines(f.rt.state.board.as_ref().unwrap()).unwrap(), f.rt.state.desk.lines);

    // Backspace and Cmd+Z take a point back, Return ends, Esc drops.
    f.click("board-element:river");
    press(&mut f, (60.0, 200.0));
    press(&mut f, (160.0, 200.0));
    press(&mut f, (200.0, 260.0));
    press(&mut f, (240.0, 200.0));
    f.key(Key::Backspace);
    f.cmd('z');
    assert!(points(&f) == 2 && kinds(&f) == ["road"]);
    f.key(Key::Enter);
    assert!(kinds(&f) == ["road", "river"] && f.rt.state.desk.lines[1].points.len() == 2);
    press(&mut f, (60.0, 260.0));
    press(&mut f, (160.0, 260.0));
    f.key(Key::Escape);
    assert!(points(&f) == 0 && kinds(&f) == ["road", "river"] && f.rt.state.desk.tool == Tool::River);
    // Shift keeps it level.
    press(&mut f, (60.0, 160.0));
    f.rt.update(|s, _| s.board_run_aim([260.0, 175.0], true));
    let aim = f.rt.state.desk.run.as_ref().unwrap().aim.unwrap();
    assert!((aim[1] - 160.0).abs() < 0.01 && (aim[0] - 260.0).abs() < 0.01);
    f.key(Key::Escape);

    // A drag lays both its ends; another tool keeps what was drawn; one point is no way.
    f.click("board-element:stream");
    let (a, b) = (at(&f, (60.0, 280.0)), at(&f, (200.0, 280.0)));
    f.rt.pointer_move(a.0, a.1);
    f.rt.pointer_down(a.0, a.1);
    f.rt.pointer_move(b.0, b.1);
    f.rt.frame(0.0);
    f.rt.pointer_up(b.0, b.1);
    f.rt.frame(0.0);
    assert_eq!(points(&f), 2);
    f.click("board-element:cliff");
    assert_eq!(kinds(&f), ["road", "river", "stream"]);
    press(&mut f, (300.0, 100.0));
    f.click("board-by:hand");
    assert!(points(&f) == 0 && kinds(&f).len() == 3);

    // By hand again, and undo takes a whole way.
    f.rt.pointer_move(a.0, a.1 - 100.0);
    f.rt.pointer_down(a.0, a.1 - 100.0);
    for k in 1..8 {
        f.rt.pointer_move(a.0 + k as f32 * 20.0, a.1 - 100.0 + (k % 3) as f32 * 8.0);
        f.rt.frame(0.0);
    }
    f.rt.pointer_up(a.0 + 140.0, a.1 - 92.0);
    f.rt.frame(0.0);
    assert!(kinds(&f).len() == 4 && kinds(&f)[3] == "cliff");
    f.cmd('z');
    assert_eq!(kinds(&f), ["road", "river", "stream"]);

    // Lakes, hills and mountains come at a press and are stored.
    for kind in ["lake", "hills", "mountains"] {
        f.click(&format!("board-element:{kind}"));
        press(&mut f, (420.0, 120.0));
        assert!(f.rt.state.desk.tool == Tool::Move && f.rt.state.board_items.last().unwrap().kind == kind);
    }
    assert_eq!(f.db().board_items(f.rt.state.board.as_ref().unwrap()).unwrap().len(), 3);
    assert_eq!(f.error(), None);
}

#[test]
fn a_resource_is_given_a_picture_of_the_project() {
    let mut f = gallery();
    f.click("tab:Resources");
    f.click("resource-new");
    f.enter("Dock plank");
    f.key(Key::Enter);
    let id = f.rt.state.resources()[0].id.clone();
    for name in ["art/a dock.png", "art/b gate.png"] {
        f.click(&format!("resource-picture:{id}"));
        assert_eq!(f.rt.state.prompt, Some(Prompt::Picture));
        f.click(&path_key("picture", Path::new(name)));
        assert_eq!(f.error(), None);
        assert_eq!(f.rt.state.block_picture(&id).map(|p| p.as_path()), Some(Path::new(name)));
    }
    assert!(f.root().join("art/a dock.png").is_file(), "the file stays");
}

#[test]
fn the_chat_knows_the_project_and_shows_what_it_was_told() {
    static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    fn fake(ask: &Ask, _: &Credentials) -> Result<String, String> {
        let mut seen = SEEN.lock().unwrap();
        seen.push(ask.text.clone());
        Ok(format!("reply {}", seen.len()))
    }
    let last = || SEEN.lock().unwrap().last().cloned().unwrap_or_default();
    let mut f = fixture();
    f.rt.state.ai_runner = fake;
    f.rt.state.keys = Credentials::memory();
    fs::write(f.root().join("notes/harbour-book.md"), "# Book\n\nThe storm of 1931 broke the pier.\n").unwrap();
    fs::write(f.root().join("notes/Lamp.cs"), "class Lamp { float oil = 3; }\n").unwrap();
    f.click("tab:Blocks");
    let write = |f: &mut Fixture, title: &str, body: &str| {
        let id = f.add(title);
        f.click("record-body");
        f.enter(body);
        f.cmd('s');
        id
    };
    let tower = write(&mut f, "Relay tower", "Sixty steps and a red door.");
    let russell = write(&mut f, "Russell", "Aliases: Рассел\n\nGrey beard, afraid of gulls. Lives in the [[Relay tower]].");
    let block = |id: &str| cedarhub::context::At::Item(cedarhub::find::Ref::Record(Kind::Block, id.to_string()));
    f.click("chat-toggle");

    // The name brings the block and what it links to, in sight before anything is sent.
    f.click("chat-input");
    f.enter("Чего боится Рассел?");
    let titles = |list: &[cedarhub::context::Source]| list.iter().filter(|s| !s.off).map(|s| s.title.clone()).collect::<Vec<_>>();
    assert!(last().is_empty() && f.rt.find("chat-sources:typed").is_some());
    assert_eq!(titles(&f.rt.state.chat_context.found), ["Russell", "Relay tower", "What the project has"]);
    f.click("chat-send");
    f.settle("the reply", |s| !s.chat_waiting);
    let sent = last();
    assert!(sent.contains("### Russell (design block)") && sent.contains("afraid of gulls") && sent.contains("red door") && sent.contains("Design blocks, No category:"));
    assert!(sent.ends_with("The designer's message now:\n\nЧего боится Рассел?\n") && !sent.contains("storm of 1931"));
    assert_eq!(titles(&f.rt.state.chat[1].sources), ["Russell", "Relay tower", "What the project has"]);

    // A source switched off under the answer: the same question can be asked without it.
    assert!(f.rt.find("chat-again").is_none());
    f.click("chat-source:1:1");
    assert_eq!(f.rt.state.chat_context.off, [block(&tower)]);
    f.click("chat-again");
    f.settle("the second reply", |s| !s.chat_waiting);
    assert!(last().contains("afraid of gulls") && !last().contains("red door") && !last().contains("Earlier in this chat"));
    assert!(f.rt.state.chat.len() == 2 && f.rt.state.chat[1].text == "reply 2" && f.rt.find("chat-again").is_none());

    // A question without a name is about the one named before; words find a file.
    f.click("chat-input");
    f.enter("Was he there in the storm?");
    assert_eq!(titles(&f.rt.state.chat_context.found), ["Russell", "harbour-book", "What the project has"]);
    f.click("chat-source:typed:0");
    assert!(f.rt.state.chat_context.off.contains(&block(&russell)) && !titles(&f.rt.state.chat_context.found).contains(&"Russell".to_string()));
    f.click("chat-send");
    f.settle("the third reply", |s| !s.chat_waiting);
    assert!(last().contains("1931") && !last().contains("### Russell"));

    // @ offers names; the pick is put in, and goes though it was switched off.
    f.click("chat-input");
    f.enter("Tell me of @Rus");
    assert_eq!(f.rt.state.chat_picks()[0].1, "Russell");
    f.key(Key::Enter);
    assert_eq!(f.rt.state.chat_edit.text, "Tell me of @Russell ");
    assert!(f.rt.find("chat-picks").is_none());
    f.enter("and @Lamp.cs");
    f.key(Key::Escape);
    assert!(f.rt.find("chat-picks").is_none() && f.rt.state.settings.chat_open);
    f.click("chat-send");
    f.settle("the fourth reply", |s| !s.chat_waiting);
    assert!(last().contains("### Russell (design block)") && last().contains("### Lamp.cs (file)\nclass Lamp"));

    // A source opens in its section; Clear forgets what was switched off.
    let at = f.rt.state.chat.len() - 1;
    f.click("tab:Tasks");
    f.click(&format!("chat-source-open:{at}:0"));
    assert!(f.rt.state.tab == Tab::Blocks && f.rt.state.block_draft.as_ref().unwrap().id == russell);
    f.click("chat-clear");
    assert!(f.rt.state.chat_context.off.is_empty());
    // A hidden file is not given, whatever is asked.
    fs::write(f.root().join(".env"), "SECRET=1").unwrap();
    f.click("chat-input");
    f.enter("What is in @.env and env?");
    f.click("chat-send");
    f.settle("the fifth reply", |s| !s.chat_waiting);
    assert!(!last().contains("SECRET"));
    assert_eq!(f.error(), None);
}

#[test]
fn a_map_has_heights_and_the_wheel_button_moves_it() {
    use cedarhub::relief::{self, PLAIN, Relief};
    use rune::PointerButton;
    let mut f = fixture();
    f.click("tab:Maps");
    f.click("board-new");
    f.enter("Valley");
    f.key(Key::Enter);
    let at = |f: &Fixture, p: (f32, f32)| { let c = f.rt.presented("board-canvas").unwrap().0; (c[0] + p.0, c[1] + p.1) };
    let drag = |f: &mut Fixture, from: (f32, f32), to: (f32, f32), button: PointerButton| {
        let (a, b) = (at(f, from), at(f, to));
        f.rt.pointer_move(a.0, a.1);
        f.rt.frame(0.0);
        f.rt.button_down(a.0, a.1, button);
        f.rt.pointer_move((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        f.rt.pointer_move(b.0, b.1);
        f.rt.frame(0.0);
        f.rt.button_up(b.0, b.1, button);
        f.rt.frame(0.0);
        f.rt.frame(0.0);
    };
    let height = |f: &Fixture, p: [f32; 2]| f.rt.state.desk.relief.as_ref().map(|r| r.at(p));
    let kept = |f: &Fixture| -> Option<Relief> { f.db().board_relief(f.rt.state.board.as_ref().unwrap()).unwrap() };

    // The wheel held down moves the map and nothing else, with the brush in hand too.
    let before = at(&f, (0.0, 0.0));
    drag(&mut f, (500.0, 400.0), (380.0, 330.0), PointerButton::Middle);
    let after = at(&f, (0.0, 0.0));
    assert_eq!((after.0 - before.0, after.1 - before.1), (-120.0, -70.0));
    f.click("board-relief:Raise");
    drag(&mut f, (500.0, 400.0), (620.0, 470.0), PointerButton::Middle);
    assert_eq!(at(&f, (0.0, 0.0)), before);
    assert!(!f.rt.state.desk.panning && f.rt.state.desk.relief.is_none() && f.rt.state.board_items.is_empty());

    // The first sweep of a brush makes the land; a sweep is one step of Undo.
    f.click("board-press:strong");
    drag(&mut f, (300.0, 250.0), (500.0, 250.0), PointerButton::Primary);
    let once = height(&f, [400.0, 250.0]).unwrap();
    assert!(once > PLAIN + 0.5 && height(&f, [1500.0, 1500.0]) == Some(PLAIN));
    assert_eq!(kept(&f).as_ref(), f.rt.state.desk.relief.as_deref());
    drag(&mut f, (300.0, 250.0), (500.0, 250.0), PointerButton::Primary);
    assert!(height(&f, [400.0, 250.0]).unwrap() > once);
    f.click("board-undo");
    assert_eq!(height(&f, [400.0, 250.0]), Some(once));
    assert_eq!(kept(&f).unwrap().at([400.0, 250.0]), once);

    // What a line stands for changes the numbers, not the land.
    f.click("board-metres:50");
    assert!(kept(&f).unwrap().metres == 50 && height(&f, [400.0, 250.0]) == Some(once));
    f.click("board-relief:Colours by height");
    assert!(kept(&f).unwrap().show & relief::COLOURS == 0 && !f.rt.state.relief_light());

    // A whole landscape keeps these choices, shows all of itself, and goes with Undo.
    f.click("board-relief:Island");
    let island = kept(&f).unwrap();
    assert!(island.metres == 50 && island.show & relief::COLOURS == 0 && island.at([0.0, 0.0]) < 0.0 && f.rt.state.desk.zoom.0 < 0.5);
    f.click("board-relief:remove");
    assert!(kept(&f).is_none() && f.rt.state.desk.relief.is_none());
    f.click("board-undo");
    assert_eq!(kept(&f), Some(island));

    // A moodboard has none.
    f.click("tab:Boards");
    assert!(f.rt.state.desk.relief.is_none());
}

#[test]
fn heights_go_to_unity_and_come_back() {
    let mut f = fixture();
    let game = f.root().join("Game");
    fs::create_dir_all(game.join("ProjectSettings")).unwrap();
    fs::create_dir_all(game.join("Assets")).unwrap();
    fs::write(game.join("ProjectSettings/ProjectVersion.txt"), "m_EditorVersion: 6000.6.4f1\n").unwrap();
    f.click("tab:Stats");
    f.click("tab:Maps");
    f.click("board-new");
    f.enter("North shore");
    f.key(Key::Enter);
    f.click("board-relief:Island");
    let island = f.rt.state.desk.relief.as_deref().cloned().unwrap();

    f.click("board-relief:unity");
    f.click("terrain-width:2000");
    f.click("terrain-side:257");
    f.click("terrain-files");
    let dir = game.join("Assets/CedarHub/Terrain");
    assert!(!dir.exists(), "nothing is written before Write");
    f.click("export-write");
    assert_eq!(f.error(), None);
    assert_eq!(fs::read(dir.join("North shore.raw")).unwrap().len(), 257 * 257 * 2);
    assert!(dir.join("Editor/CedarHubTerrainImporter.cs").is_file());
    let info: serde_json::Value = serde_json::from_str(&fs::read_to_string(dir.join("North shore.json")).unwrap()).unwrap();
    assert!(info["width"] == 2000.0 && info["resolution"] == 257 && info["lowest"] == -115.0);
    // The choice is remembered by the files.
    f.click("board-relief:unity");
    assert_eq!((f.rt.state.terrain.width, f.rt.state.terrain.side), (2000, 257));
    f.click("prompt-cancel");

    // Taken in again over another landscape: the same island, and Undo gives the other back.
    f.click("board-relief:Plain");
    let plain = f.rt.state.desk.relief.as_deref().cloned();
    f.rt.update(|s, _| s.heightmap_path(&dir.join("North shore.raw")));
    f.rt.frame(0.0);
    assert_eq!(f.rt.state.desk.relief.as_deref().cloned(), plain, "nothing changes before the press");
    f.click("terrain-take");
    let back = f.rt.state.desk.relief.as_deref().cloned().unwrap();
    assert!(back.metres == 10 && (back.at([2640.0, 1760.0]) - island.at([2640.0, 1760.0])).abs() < 0.5 && back.at([0.0, 0.0]) < 0.0);
    f.click("board-undo");
    assert_eq!(f.rt.state.desk.relief.as_deref().cloned(), plain);

    // What is no heightmap says so.
    fs::write(f.root().join("bad.raw"), b"12345").unwrap();
    let bad = f.root().join("bad.raw");
    f.rt.update(|s, _| s.heightmap_path(&bad));
    assert!(f.error().unwrap().contains("square") && f.rt.state.prompt.is_none());
}

#[test]
fn a_map_is_looked_at_aslant_and_things_get_a_height() {
    let mut f = fixture();
    f.click("tab:Maps");
    f.click("board-new");
    f.enter("North shore");
    f.key(Key::Enter);
    f.click("board-relief:Island");
    f.click("board-place");
    f.enter("Lighthouse");
    f.key(Key::Enter);
    let id = f.rt.state.board_items[0].id;
    f.rt.update(|s, _| s.board_pick_only(Some(id)));
    f.rt.frame(0.0);

    // Its own height, kept in the project; the usual one again; and back by Undo.
    assert_eq!(f.rt.state.board_tall(), Some((3.0, false)));
    f.click("board-tall:more");
    f.click("board-tall:more");
    assert_eq!(f.rt.state.board_tall(), Some((6.0, true)));
    let board = f.rt.state.board.clone().unwrap();
    assert_eq!(f.db().board_items(&board).unwrap()[0].tall, 6.0);
    f.click("board-tall:less");
    assert_eq!(f.rt.state.board_tall(), Some((4.0, true)));
    f.click("board-tall:usual");
    assert_eq!(f.rt.state.board_tall(), Some((3.0, false)));
    f.click("board-undo");
    assert_eq!(f.db().board_items(&board).unwrap()[0].tall, 4.0);

    // Aslant: the tools of the map are away, the picture fills its room.
    f.click("map-look:tilt");
    f.settle("the map to be laid out", |s| s.desk.tilt.shown().is_some());
    assert!(f.rt.find("board-undo").is_none() && f.rt.find("board-put").is_none());
    let ([x, y, w, h], _) = f.rt.presented("tilt-stage").unwrap();
    let cedarhub::tilt::Shown { size, names, .. } = f.rt.state.desk.tilt.shown().unwrap();
    assert!((size.0 as f32 - w).abs() < 2.0 && (size.1 as f32 - h).abs() < 2.0, "{size:?} in {w} x {h}");
    assert_eq!(names[0].0.text, "Lighthouse");

    // The hand turns and tilts it, Shift moves it, keys and buttons do the same.
    let before = f.rt.state.desk.tilt.view;
    f.rt.pointer_move(x + w / 2.0, y + h * 0.7);
    f.rt.pointer_down(x + w / 2.0, y + h * 0.7);
    f.rt.pointer_move(x + w / 2.0 + 30.0, y + h * 0.7 + 10.0);
    f.rt.pointer_move(x + w / 2.0 + 60.0, y + h * 0.7 + 30.0);
    f.rt.frame(0.0);
    f.rt.pointer_up(x + w / 2.0 + 60.0, y + h * 0.7 + 30.0);
    let turned = f.rt.state.desk.tilt.view;
    assert!(turned.yaw != before.yaw && turned.pitch > before.pitch && turned.at == before.at, "{before:?} {turned:?}");
    f.click("tilt-left");
    f.click("tilt-more");
    f.click("tilt-tall:High");
    let view = f.rt.state.desk.tilt.view;
    assert!(view.zoom > 1.0 && view.tall == 2.0 && view.yaw != turned.yaw);
    f.click("tilt-reset");
    assert_eq!(f.rt.state.desk.tilt.view, cedarhub::tilt::View { tall: 2.0, ..Default::default() });

    // Esc goes back to the map from above, wherever the focus is.
    f.key(Key::Escape);
    assert!(!f.rt.state.tilted());
    f.click("map-look:tilt");
    f.settle("the map again", |s| s.desk.tilt.shown().is_some());

    // A name leads to its thing on the map. Nothing of the map was changed by looking.
    f.click(&format!("tilt-name:{id}"));
    assert!(!f.rt.state.tilted() && f.rt.state.board_pick == Some(id));
    assert_eq!(f.db().board_items(&board).unwrap()[0].tall, 4.0);
    assert_eq!(f.error(), None);

    // A board of pictures has no such look.
    f.click("tab:Boards");
    f.click("board-new");
    f.enter("Mood");
    f.key(Key::Enter);
    assert!(f.rt.find("map-look:tilt").is_none());
}

#[test]
fn categories_take_an_order_and_a_look() {
    let mut f = fixture();
    f.click("tab:Blocks");
    for (title, category) in [("Anchor", "Alpha"), ("Boats", "Бета"), ("Combat", "Gamma"), ("Lore", "")] {
        f.add(title);
        f.click("record-extra");
        f.enter(category);
        f.cmd('s');
    }
    assert_eq!(f.error(), None);
    let order = |f: &Fixture| f.rt.state.category_keys();
    assert_eq!(order(&f), ["", "alpha", "gamma", "бета"], "by name until they are moved");

    // The menu of a category moves it; the order is kept with the project.
    f.click("block-group-menu:Бета");
    f.click("group-place:top");
    assert_eq!(f.error(), None);
    assert_eq!(order(&f), ["бета", "", "alpha", "gamma"]);
    f.click("block-group-menu:No category");
    f.click("group-place:bottom");
    f.click("block-group-menu:Gamma");
    f.click("group-place:up");
    assert_eq!(order(&f), ["бета", "gamma", "alpha", ""]);
    let stored = |f: &Fixture| f.db().blocks().unwrap().iter().map(|b| b.title.clone()).collect::<Vec<_>>();
    assert_eq!(stored(&f), ["Boats", "Combat", "Anchor", "Lore"], "other lists follow");

    // Dragged by its head onto the upper half of another one, it lands above it.
    let place = |f: &Fixture, key: &str| f.rt.presented(key).unwrap_or_else(|| panic!("{key} is shown")).0;
    let ([x, y, _, h], [tx, ty, _, th]) = (place(&f, "block-page:Alpha"), place(&f, "block-page:Бета"));
    let (a, b) = ((x + 30.0, y + h / 2.0), (tx + 30.0, ty + th / 4.0));
    f.rt.pointer_move(a.0, a.1);
    f.rt.pointer_down(a.0, a.1);
    f.rt.pointer_move(a.0 + 10.0, a.1 - 30.0);
    f.rt.pointer_move(b.0, b.1);
    f.rt.frame(0.0);
    f.rt.pointer_up(b.0, b.1);
    f.rt.frame(0.0);
    assert_eq!(order(&f), ["alpha", "бета", "gamma", ""]);

    // A list turned around moves what is seen; a category made later comes last.
    f.click("block-sort:Category");
    assert_eq!(order(&f), ["", "gamma", "бета", "alpha"]);
    f.click("block-group-menu:Alpha");
    f.click("group-place:up");
    assert_eq!(order(&f), ["", "gamma", "alpha", "бета"]);
    f.click("block-sort:Category");
    assert_eq!(order(&f), ["бета", "alpha", "gamma", ""]);
    f.add("Dunes");
    f.click("record-extra");
    f.enter("Aaa");
    f.cmd('s');
    assert_eq!(order(&f).last().map(String::as_str), Some("aaa"));

    // Importance and colour are kept apart from the order.
    f.click("block-group-menu:Gamma");
    f.click("group-level:Key");
    f.click("block-group-menu:Gamma");
    f.click("group-color:3");
    assert_eq!(f.error(), None);
    assert!(f.rt.state.menu.is_none());
    let look = f.db().categories().unwrap().into_iter().find(|c| c.name == "gamma").unwrap();
    assert_eq!((look.position, look.level, look.color), (3, 1, 3));
    assert_eq!(order(&f)[2], "gamma");

    // The five statuses.
    let id = f.rt.state.blocks.iter().find(|b| b.title == "Dunes").unwrap().id.clone();
    for status in ["in_progress", "draft", "review", "finished", "none"] {
        f.click(&format!("status:{status}"));
        assert_eq!(f.db().blocks().unwrap().iter().find(|b| b.id == id).unwrap().status, status);
    }
}

#[test]
fn the_window_and_the_texts_have_fonts_of_their_own() {
    let mut f = fixture();
    let check_choices = |f: &Fixture| {
        for face in ["Cedar Pixel", "Inter", "Departure Mono", "Verdana", "Georgia"] {
            assert!(f.rt.find(&format!("font-pick:{face}")).is_some(), "{face}");
        }
        assert!(f.rt.find("font-pick:Menlo").is_none());
        assert!(f.rt.find("font-find").is_none());
    };
    let kept = |f: &Fixture| {
        let s = Settings::load(&f.tmp.path().join("config/settings.toml"));
        (s.font_ui, s.font_text)
    };
    f.click("settings");
    f.click("font:ui");
    check_choices(&f);
    f.click("font-pick:Verdana");
    assert_eq!(kept(&f), ("Verdana".to_string(), String::new()));
    f.click("font:ui");
    assert!(f.rt.find("font-list").is_none());

    f.click("settings-page:editor");
    f.click("font:text");
    check_choices(&f);
    f.click("font-pick:Departure Mono");
    assert_eq!(kept(&f), ("Verdana".to_string(), "Departure Mono".to_string()));
    f.click("font-reset:text");
    assert_eq!(kept(&f), ("Verdana".to_string(), String::new()));
    f.click("settings-close");
    assert!(f.rt.state.font_pick.is_none());
    assert_eq!(f.error(), None);
}

impl Fixture {
    fn safety(&mut self) {
        self.rt.update(|s, _| { s.safety_tick(); });
        self.rt.frame(0.0);
    }
    /// CedarHub as it starts again with the same settings and project, after `self` stopped
    /// without closing.
    /// A second start of CedarHub. The state is large and a debug build copies it about, so it
    /// is not kept on the small stack of a test.
    fn again(&self) -> Box<State> {
        Box::new(State::new(Settings::default(), Some(self.settings()), Some(self.root())))
    }
    fn until_backed_up(&mut self) {
        for _ in 0..400 {
            self.safety();
            if !self.rt.state.safety.working() {
                // The copy may have been ready just after the look above: take it in.
                return self.safety();
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("no copy was made");
    }
}

#[test]
fn text_typed_before_a_crash_is_offered_again() {
    let mut f = fixture();
    f.rt.update(|s, _| s.set_tab(Tab::Tasks));
    f.rt.frame(0.0);
    f.add("Light the lamp");
    f.rt.update(|s, _| s.set_tab(Tab::Files));
    f.rt.frame(0.0);
    f.click_path("notes");
    f.click_path("notes/relay.md");
    f.rt.update(|s, _| {
        s.doc.as_mut().unwrap().edit.insert("The lamp hums. ");
        s.task_draft.as_mut().unwrap().body.insert("Needs oil");
    });
    f.safety();
    assert_eq!(f.disk("notes/relay.md"), "# Relay\n", "nothing is saved on its own");
    let task = f.rt.state.tasks[0].id.clone();
    f.db().delete(&task).unwrap();

    let mut s = f.again();
    assert_eq!(s.prompt, Some(Prompt::Recover));
    assert_eq!(s.safety.found.len(), 2);
    let at = s.safety.found.iter().position(|u| u.name == "relay.md").unwrap();
    s.recover(at);
    assert_eq!(s.tab, Tab::Files);
    let doc = s.doc.as_ref().unwrap();
    assert!(doc.edit.text.starts_with("The lamp hums. ") && doc.dirty());
    assert_eq!(s.prompt, Some(Prompt::Recover), "the task still waits");
    // A task that is gone gives its text to a new file.
    s.recover(0);
    assert_eq!(s.prompt, None);
    assert_eq!(f.disk("Docs/Light the lamp (recovered).md"), "Needs oil");
    // What is back in its editor is unsaved again, and a second crash does not take it.
    drop(s);
    let s = f.again();
    assert_eq!(s.safety.found.len(), 1);
    drop(s);

    // Saved, or given up at closing: nothing is offered.
    f.cmd('s');
    f.rt.update(|s, _| s.let_go());
    f.safety();
    let mut s = f.again();
    assert_eq!(s.safety.found.len(), 0);
    assert_eq!(s.prompt, None);
    s.let_go();
}

#[test]
fn the_database_is_copied_and_a_copy_comes_back() {
    let mut f = fixture();
    f.rt.update(|s, _| s.set_tab(Tab::Tasks));
    f.rt.frame(0.0);
    f.add("Light the lamp");
    f.until_backed_up();
    f.click("settings");
    f.click("settings-page:data");
    assert_eq!(f.rt.state.safety.copies.len(), 1, "one by itself");
    f.click("backup-now");
    f.until_backed_up();
    assert_eq!(f.rt.state.safety.copies.len(), 2);
    assert_eq!(f.rt.state.safety.copies[0].holds.as_deref(), Ok("1 task"));
    let name = f.rt.state.safety.copies[0].backup.path.file_name().unwrap().to_string_lossy().into_owned();

    f.click("settings-close");
    f.add("Open the gate");
    assert_eq!(f.db().tasks().unwrap().len(), 2);
    f.click("settings");
    f.click(&format!("backup-restore:{name}"));
    f.click("prompt-restore");
    assert!(f.error().is_none(), "{:?}", f.error());
    assert_eq!(f.db().tasks().unwrap().len(), 1);
    assert_eq!(f.rt.state.tasks.len(), 1);
    assert_eq!(f.rt.state.safety.copies[0].holds.as_deref(), Ok("2 tasks"), "what was there is kept");
}

#[test]
fn an_older_database_is_copied_before_it_is_upgraded() {
    let f = fixture();
    Store::create(&cedarhub::workspace::Root::open(&f.root()).unwrap()).unwrap().add_block("Lamp").unwrap();
    let db = f.root().join(".cedarhub/cedarhub.db");
    // Version 17, as 0.25.0 left it.
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch("DROP TABLE block_category; DROP TABLE check_skip; ALTER TABLE board_item DROP COLUMN tall; PRAGMA user_version = 17").unwrap();
    drop(conn);
    // When the copy cannot be made, the database stays as it is.
    let backups = f.settings().with_file_name("backups");
    fs::create_dir_all(f.settings().parent().unwrap()).unwrap();
    fs::write(&backups, "in the way").unwrap();
    let s = f.again();
    assert!(matches!(&s.notice, Some(Notice::Error(e)) if e.contains("was not opened")), "{:?}", s.notice);
    assert!(s.blocks.is_empty());
    let version = || rusqlite::Connection::open(&db).unwrap().query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(version(), 17);
    fs::remove_file(&backups).unwrap();
    let mut s = f.again();
    assert_eq!((version(), s.blocks.len()), (cedarhub::store::SCHEMA_VERSION, 1));
    s.load_copies();
    assert_eq!(s.safety.copies.iter().map(|c| (c.backup.schema, c.backup.why.label())).collect::<Vec<_>>(), [(17, "Before an upgrade")]);
}

#[test]
fn the_check_names_loose_ends_and_leads_there() {
    let mut f = fixture();
    fs::write(f.root().join("notes/relay.md"), "# Relay\n\nSee [[Nobody]].\n").unwrap();
    f.rt.update(|s, _| s.set_tab(Tab::Tasks));
    f.rt.frame(0.0);
    f.add("Light the lamp");
    let wait = |f: &mut Fixture| {
        for _ in 0..400 {
            f.rt.update(|s, _| { s.poll(); });
            if !f.rt.state.check.answer.is_pending() {
                return f.rt.frame(0.0);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the check did not end");
    };
    // The Overview says how it stands and leads to the list.
    f.rt.update(|s, _| s.set_tab(Tab::Overview));
    wait(&mut f);
    f.click("game-check-open");
    wait(&mut f);
    assert_eq!(f.rt.state.tab, Tab::Stats);
    let key = "broken_link:notes/relay.md:Nobody";
    f.click(&format!("check-open:{key}"));
    assert_eq!(f.rt.state.doc.as_ref().unwrap().name, "relay.md");
    f.rt.update(|s, _| s.show_check(true));
    wait(&mut f);
    f.click(&format!("check-skip:{key}"));
    assert!(f.rt.find(&format!("check-open:{key}")).is_none());
    f.click("check-again");
    wait(&mut f);
    assert!(f.rt.find(&format!("check-open:{key}")).is_none(), "it stays away");
    f.click("check-unskip");
    wait(&mut f);
    assert!(f.rt.find(&format!("check-open:{key}")).is_some());
    f.click("stats-view:numbers");
    assert!(f.rt.find("stats-tracker").is_some());
}

#[test]
fn a_thought_is_kept_from_anywhere() {
    let mut f = fixture();
    f.click_path("notes");
    f.click_path("notes/relay.md");
    f.cmd('j');
    f.click("capture-keep");
    assert!(f.rt.find("capture-error").is_some(), "nothing was typed");
    f.click("capture-text");
    f.enter("Fog at the gate\nIt lifts when the lamp is lit.");
    // Closed and opened again, it is still there.
    f.rt.update(|s, _| s.prompt_cancel());
    f.cmd('j');
    f.click("capture-tie");
    f.click("capture-keep");
    assert!(f.error().is_none(), "{:?}", f.error());
    let block = f.db().blocks().unwrap().remove(0);
    assert_eq!((block.title.as_str(), block.category.as_str(), block.body_md.as_str()), ("Fog at the gate", "Ideas", "It lifts when the lamp is lit."));
    assert_eq!(f.db().linked(&block.id).unwrap()[0].title, "notes/relay.md");
    assert_eq!(f.rt.state.tab, Tab::Files, "the work goes on where it was");

    f.cmd('j');
    f.click("capture:bug");
    f.click("capture-text");
    f.enter("The gate opens twice");
    f.click("capture-open");
    let task = f.db().tasks().unwrap().remove(0);
    assert_eq!((task.title.as_str(), task.status.as_str(), task.tags.as_slice()), ("The gate opens twice", "todo", ["bug".to_string()].as_slice()));
    assert_eq!(f.rt.state.task_draft.as_ref().unwrap().id, task.id);
    f.cmd('j');
    f.click("capture:decision");
    f.click("capture-text");
    f.enter("No double jump");
    f.click("capture-keep");
    let made = f.db().blocks().unwrap().into_iter().find(|b| b.title == "No double jump").unwrap();
    assert!(made.category == "Decisions" && made.body_md.starts_with("Decided 20"));
}

#[test]
fn a_name_in_a_text_becomes_a_link_by_one_press() {
    let mut f = fixture();
    f.rt.update(|s, _| s.set_tab(Tab::Blocks));
    f.rt.frame(0.0);
    let lamp = f.add("Lamp oil");
    let keeper = f.add("Keeper");
    f.click("record-body");
    f.enter("Fills the lamp oil at dusk.");
    f.cmd('s');
    f.rt.frame(0.0);
    assert!(f.rt.find("wiki-add:0").is_some(), "{:?}", f.rt.state.named.here);
    f.click("wiki-add:0");
    assert_eq!(f.rt.state.block_draft.as_ref().unwrap().body.text, "Fills the [[Lamp oil|lamp oil]] at dusk.");
    assert_eq!(f.db().blocks().unwrap().iter().find(|b| b.id == keeper).unwrap().body_md, "Fills the lamp oil at dusk.", "nothing is written before Save");
    f.rt.frame(0.0);
    assert!(f.rt.find("wiki-add:0").is_none() && f.rt.find("wiki-to:0").is_some());
    // Undo takes it back, and the other block says who names it.
    f.rt.update(|s, _| s.undo());
    assert_eq!(f.rt.state.block_draft.as_ref().unwrap().body.text, "Fills the lamp oil at dusk.");
    f.rt.update(|s, tx| s.go(&cedarhub::find::Ref::Record(Kind::Block, lamp.clone()), tx));
    f.rt.frame(0.0);
    f.click("wiki-in:0");
    assert_eq!(f.rt.state.block_draft.as_ref().unwrap().id, keeper);
}

#[test]
fn a_script_of_the_game_shows_what_uses_it() {
    let mut f = fixture();
    let put = |rel: &str, text: &str| {
        let at = f.root().join("Game").join(rel);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, text).unwrap();
    };
    let (script, prefab) = ("a".repeat(32), "b".repeat(32));
    put("ProjectSettings/ProjectVersion.txt", "m_EditorVersion: 6000.6.4f1\n");
    put("Assets/Lamp.cs", "class Lamp {}\n");
    put("Assets/Lamp.cs.meta", &format!("guid: {script}\n"));
    put("Assets/Lamp.prefab", &format!("%YAML 1.1\n  m_Script: {{fileID: 1, guid: {script}, type: 3}}\n"));
    put("Assets/Lamp.prefab.meta", &format!("guid: {prefab}\n"));
    f.rt.update(|s, _| s.show_check(true));
    for _ in 0..400 {
        f.rt.update(|s, _| { s.poll(); });
        if f.rt.state.check.report.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    f.rt.update(|s, tx| s.go(&cedarhub::find::Ref::File(PathBuf::from("Game/Assets/Lamp.cs")), tx));
    f.rt.frame(0.0);
    f.click("unity-by:0");
    assert_eq!(f.rt.state.doc.as_ref().unwrap().name, "Lamp.prefab");
    f.rt.frame(0.0);
    assert!(f.rt.find("unity-uses:0").is_some());
}

#[test]
fn blocks_become_files_of_the_repository_and_an_edit_there_comes_back_through_the_inbox() {
    let mut f = fixture();
    f.rt.update(|s, _| s.set_tab(Tab::Blocks));
    f.rt.frame(0.0);
    f.add("Night watch");
    f.add("Gate");
    let store = f.db();
    let mut watch = store.blocks().unwrap().into_iter().find(|b| b.title == "Night watch").unwrap();
    (watch.category, watch.body_md) = ("Mechanics".to_string(), "Eight hours in the dark.".to_string());
    store.save_block(&watch).unwrap();
    let blocks = f.root().join("Docs/Blocks");
    let open = |f: &mut Fixture| {
        f.rt.update(|s, _| { s.refresh_inbox(); });
        f.click("menu:block-sort");
        f.click("block-mirror");
    };

    // The dialog only shows; Write writes.
    open(&mut f);
    assert!(!blocks.exists());
    assert_eq!(f.rt.state.mirror.plan.rows.len(), 2);
    f.click("mirror-write");
    let file = blocks.join("Mechanics/Night watch.md");
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.ends_with("# Night watch\n\nEight hours in the dark.\n"), "{text}");
    assert!(fs::read_to_string(blocks.join("README.md")).unwrap().contains("Nothing written yet: Gate."));
    // Nothing is said twice: a search finds the block and not its file, and no check names it.
    let files = cedarhub::find::scan(f.rt.state.root.as_ref().unwrap());
    assert!(files.paths.iter().any(|p| p.ends_with("Night watch.md")) && !files.texts.iter().any(|(p, _)| p.ends_with("Night watch.md")));
    let late = |f: &Fixture| cedarhub::check::run(f.rt.state.root.as_ref().unwrap(), Some(&f.db())).unwrap().findings.into_iter().filter(|x| x.at == cedarhub::check::At::Mirror).map(|x| x.detail).collect::<Vec<_>>();
    assert!(late(&f).is_empty());

    // An agent edits the file: it is kept, and its text goes through the Inbox.
    fs::write(&file, text.replace("Eight", "Nine")).unwrap();
    assert_eq!(late(&f), ["Blocks: 1 edited in the repository"]);
    open(&mut f);
    f.click("mirror-take:Mechanics/Night watch.md");
    assert!(f.rt.find("mirror-take:Mechanics/Night watch.md").is_none(), "it waits in the Inbox");
    f.click("prompt-cancel");
    assert!(fs::read_to_string(&file).unwrap().contains("Nine hours"));
    f.rt.update(|s, _| s.set_tab(Tab::Inbox));
    f.rt.frame(0.0);
    f.click("proposal-apply");
    let now = f.db().blocks().unwrap().into_iter().find(|b| b.id == watch.id).unwrap();
    assert_eq!((now.body_md.as_str(), now.version), ("Nine hours in the dark.", 3));

    // Then the file is of the new version again; a deleted block takes its file along.
    f.rt.update(|s, _| s.set_tab(Tab::Blocks));
    f.rt.frame(0.0);
    open(&mut f);
    f.click("mirror-write");
    assert!(fs::read_to_string(&file).unwrap().contains(" v3 -->") && late(&f).is_empty());
    f.db().delete(&watch.id).unwrap();
    open(&mut f);
    f.click("mirror-write");
    assert!(!file.exists());
}

#[test]
fn cedar_menu_and_editor_keep_their_own_defaults() {
    let mut f = fixture();
    f.click("settings");
    f.click("font:ui");
    assert!(f.rt.find("font-pick:Cedar Pixel").is_some());
    f.click("font-pick:Inter");
    assert_eq!(f.rt.state.settings.font_ui, "Inter");
    f.click("font-reset:ui");
    assert_eq!(f.rt.state.settings.font_ui, "");
    assert!(f.rt.state.settings.font_text.is_empty());
    f.click("settings-close");
}

#[test]
fn pixel_menu_layout_keeps_navigation_and_actions_in_the_window() {
    for (size, scale) in [((960.0, 640.0), 1.0), ((1440.0, 900.0), 2.0), ((1720.0, 1300.0), 1.0)] {
        let mut f = fixture_at(size, scale);
        f.rt.update(|s, _| s.set_skin("cedar"));
        f.rt.frame(0.1);
        f.click("tab:Tasks");
        for key in ["palette-open", "tab:Tasks", "task-new", "task-view:board", "settings"] {
            let (x, y) = f.rt.find(key).unwrap_or_else(|| panic!("missing {key} at {size:?}"));
            assert!(x >= 0.0 && x < size.0 && y >= 0.0 && y < size.1, "{key} outside {size:?} at {x}, {y}");
        }
        f.click("tab:Overview");
        assert!(f.rt.find("game-banner").is_some() && f.rt.find("game-next").is_some());
    }
}
