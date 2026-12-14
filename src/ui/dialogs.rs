//! The dialogs: questions before something is done, pickers, and the small tools that open over
//! the window. Each is put together by [`Dialog`].

use std::path::Path;

use rune::{El, ImageFilter, ScrollSpec, SurfaceFit, TextEdit, col, el, row, text, text_input};
use rune_kit::ScrollBar;

use super::dialog::{Dialog, close, gap, paper, pick, scrim, well, when, words};
use super::icons::{self, icon, layered};
use super::kit::*;
use super::sprites::sprite;
use super::theme::{Cut, Theme};
use super::view::{bars, busy, path_key};
use crate::ai::Mode;
use crate::app::{AiStage, Draft, Intent, NameOp, Prompt, State};
use crate::store::Kind;

/// The dialog of the open prompt.
pub fn prompt(s: &State, t: &Theme, prompt: &Prompt) -> El {
    match prompt {
        Prompt::Name(op) => name(s, t, op),
        Prompt::Link => link(s, t),
        Prompt::Tags => tags(s, t),
        Prompt::NewTask => super::newtask::dialog(s, t),
        Prompt::TerrainOut => super::terrain::out(s, t),
        Prompt::TerrainIn => super::terrain::take(s, t),
        Prompt::Mirror => super::mirror::dialog(s, t),
        Prompt::Capture => super::capture::dialog(s, t),
        Prompt::Picture => picture(s, t),
        Prompt::Palette => palette(s, t),
        Prompt::Graph => graph(s, t),
        Prompt::Export => super::focus::export(s, t),
        Prompt::Day => super::focus::day(s, t),
        Prompt::Column => super::sheets::column(s, t),
        Prompt::Texts => super::texts::incoming(s, t),
        Prompt::ToolFile => super::tools::file_dialog(s, t),
        Prompt::ToolSave => super::tools::save_dialog(s, t),
        Prompt::Devices => super::music::devices(s, t),
        Prompt::Sound => super::music::sounds(s, t),
        Prompt::Swatches => swatches(s, t),
        Prompt::Sources => super::generate::sources_dialog(s, t),
        Prompt::Duck => duck(s, t),
        Prompt::History => history(s, t),
        Prompt::AddSection => section(s, t),
        Prompt::Ai => ai(s, t),
        Prompt::MoveTo(rel) => folder(s, t, Some(rel)),
        Prompt::SaveInto => folder(s, t, None),
        Prompt::BatchRename(files) => batch(s, t, files.len()),
        Prompt::Presets => presets(s, t),
        Prompt::UnityEditor => unity(s, t),
        Prompt::NewProject => wizard(s, t),
        Prompt::Recover => recover(s, t),
        _ => question(s, t, prompt),
    }
}

/// How tall a list in a dialog may be: what the window leaves, within `least` and `most`.
pub(super) fn tall(t: &Theme, taken: f32, least: f32, most: f32) -> f32 {
    (t.window.1 - taken).clamp(least, most)
}

/// The questions: what will happen, and the buttons that answer.
fn question(s: &State, t: &Theme, prompt: &Prompt) -> El {
    let name = s.doc.as_ref().map(|d| d.name.clone()).unwrap_or_default();
    let trash = s.delete == crate::workspace::Delete::Trash;
    let cancel = || close(t, "Cancel").autofocus();
    let shown = |title: &str, art: &'static str, about: String, yes: Vec<El>| {
        let mut foot = vec![cancel(), gap()];
        foot.extend(yes);
        Dialog::new(title, art, 560.0).alert().open(t, |s: &mut State| s.prompt_cancel(), words(t, about, t.text).key("prompt-body"), foot)
    };
    // What takes something away has its button in the colour of danger.
    let delete = |act: fn(&mut State)| {
        vec![el().key("prompt-delete").role("button").label("Delete").focusable(true).h(34.0).px(16.0).center().cut(t.danger, t.danger).hot(t).focus_ring(2.0, 2.0, t.focus)
            .child(text("Delete").font(t.strong).color(t.bar)).on_press(act)]
    };
    match prompt {
        Prompt::DeleteDocument(id) => shown("Delete the document?", "gdd", format!("The design document \"{}\" goes; its blocks stay. This cannot be undone.", s.documents.iter().find(|d| &d.id == id).map(|d| d.title.clone()).unwrap_or_default()), delete(|s: &mut State| s.delete_document_confirm())),
        Prompt::DeleteMany(files) => {
            let how = if trash { format!("They move to {}.", crate::paths::TRASH) } else { "This cannot be undone.".to_string() };
            let names: Vec<String> = files.iter().take(6).map(|f| f.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
            let more = if files.len() > 6 { format!(" and {} more", files.len() - 6) } else { String::new() };
            shown(&format!("Delete {} files?", files.len()), "files", format!("{}{more}. {how}", names.join(", ")), delete(|s: &mut State| s.delete_many_confirm()))
        }
        Prompt::DeleteRecord(kind, id) => {
            let (what, art, title) = match kind {
                Kind::Task => ("task", "tasks", s.tasks.iter().find(|t| &t.id == id).map(|t| t.title.clone())),
                _ => ("block", "block", s.blocks.iter().find(|b| &b.id == id).map(|b| b.title.clone())),
            };
            shown(&format!("Delete the {what}?"), art, format!("\"{}\" goes with its links. This cannot be undone.", title.unwrap_or_default()), delete(|s: &mut State| s.delete_record_confirm()))
        }
        Prompt::Delete(rel) => {
            let is_dir = s.is_folder(rel);
            let how = if trash { format!("It moves to {}.", crate::paths::TRASH) } else { "This cannot be undone.".to_string() };
            let mut about = format!("{}{}. {how}", rel.display(), if is_dir { " and everything in it" } else { "" });
            if s.delete_drops_edits(rel) {
                about.push_str(" Unsaved changes in the open document will be lost.");
            }
            shown(if is_dir { "Delete the folder?" } else { "Delete the file?" }, if is_dir { "files" } else { "doc" }, about, delete(|s: &mut State| s.delete_confirm()))
        }
        Prompt::ToUnity(rel) => shown("Copy into Unity", "unity", format!("Copy {} into {}/ of the Unity project? Nothing is replaced and the file here stays. Unity imports the copy and writes its .meta file when its window is next active.", rel.display(), s.unity_import_dir().unwrap_or_default().display()),
            vec![button(t, "prompt-to-unity", "Copy", true, false).on_press(|s: &mut State| s.to_unity_confirm())]),
        Prompt::RestoreCopy(path) => {
            let copy = s.safety.copies.iter().find(|c| &c.backup.path == path);
            let (when, holds) = copy.map(|c| (c.when.clone(), c.holds.clone().unwrap_or_default())).unwrap_or_default();
            shown("Restore this copy?", "files", format!("Every task, block, document, board and dialogue goes back to what it was on {when} ({holds}), and so does the project brief. Files of the project are not touched. What is there now is kept as a copy first, so this can be undone the same way."),
                vec![button(t, "prompt-restore", "Restore", true, false).on_press(|s: &mut State| s.restore_confirm())])
        }
        Prompt::GitInit => shown("Create a git repository", "log", format!("Run git init in {}? It adds a hidden .git folder and, when there is none, a .gitignore that leaves out what Unity and the system make anew. Nothing is committed and nothing goes online.", s.root.as_ref().map(|r| r.path().display().to_string()).unwrap_or_default()),
            vec![button(t, "prompt-git-init", "Create", true, false).on_press(|s: &mut State| s.git_init_confirm())]),
        Prompt::Update => shown("Update CedarHub", "flag", format!("Take the new commits (git pull --ff-only in {}), build a release there and replace {}? It takes a few minutes and writes outside the project: only that app is replaced. CedarHub keeps running; the new build starts when you quit and open it again.",
                s.update_repo.as_ref().map(|r| r.display().to_string()).unwrap_or_default(), s.update_dest.as_ref().map(|d| d.join("CedarHub.app").display().to_string()).unwrap_or_default()),
            vec![button(t, "prompt-update", "Update", true, false).on_press(|s: &mut State| s.update_confirm())]),
        Prompt::ToBlender(rel) => shown("Import into Blender", "cube", format!("Import {} into the scene open in Blender? CedarHub starts the Blender MCP server ({}) and runs one import in the running Blender. Blender must be open with the MCP add-on started. The .blend file changes only when you save in Blender.", rel.display(), s.settings.blender_mcp),
            vec![button(t, "prompt-to-blender", "Import", true, false).on_press(|s: &mut State| s.to_blender_confirm())]),
        Prompt::ExportOver(rel) => shown("Replace the file?", "doc", format!("{} exists already. Replace it with this document?", rel.display()),
            vec![button(t, "prompt-replace", "Replace", true, false).on_press(|s: &mut State| s.export_replace())]),
        Prompt::Conflict => shown("File changed on disk", "doc", format!("{name} was changed outside CedarHub since it was opened."),
            vec![button(t, "prompt-reload", "Reload", false, false).help("Take the file from the disk; what you typed is lost").on_press(|s: &mut State| s.conflict_reload()),
                button(t, "prompt-overwrite", "Overwrite", true, false).help("Write your text over the one on the disk").on_press(|s: &mut State| s.conflict_overwrite())]),
        Prompt::Unsaved(intent) => {
            let title = |kind: Kind| s.draft(kind).map(|d| d.title.text.clone()).unwrap_or_default();
            let about = match intent {
                Intent::Open(_) => format!("{name} has unsaved changes."),
                Intent::Board => format!("\"{}\" has unsaved changes.", title(Kind::Task)),
                Intent::Record(kind, _) => format!("\"{}\" has unsaved changes.", title(*kind)),
                _ => {
                    let mut dirty = Vec::new();
                    if s.doc_dirty() {
                        dirty.push(name.clone());
                    }
                    dirty.extend(crate::app::RECORD_KINDS.into_iter().filter_map(|k| s.draft(k)).filter(|d| d.dirty()).map(|d| format!("\"{}\"", d.title.text)));
                    format!("Unsaved changes in {}.", dirty.join(", "))
                }
            };
            shown("Unsaved changes", "doc", about, vec![
                button(t, "prompt-discard", "Discard", false, false).on_press_tx(|s: &mut State, tx| s.prompt_discard(tx)),
                button(t, "prompt-save", "Save", true, false).on_press_tx(|s: &mut State, tx| s.prompt_save(tx))])
        }
        _ => unreachable!("has a dialog of its own"),
    }
}

/// Text an earlier run left unsaved: each goes back into its editor or is let go.
fn recover(s: &State, t: &Theme) -> El {
    use crate::drafts::Place;
    let mut list = col().w_full().gap(10.0);
    for (i, u) in s.safety.found.iter().enumerate() {
        let (what, art) = match u.place {
            Place::File => ("File", "doc"),
            Place::Task => ("Task", "tasks"),
            Place::Block => ("Block", "block"),
            Place::Game => ("Overview", "overview"),
        };
        let name = if u.name.trim().is_empty() { "Untitled".to_string() } else { u.name.clone() };
        let start: String = u.main().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(180).collect();
        let when = crate::store::local_stamp(u.at).unwrap_or_default();
        list = list.child(col().key(format!("unsaved:{i}")).role("group").label(format!("{what} {name}")).w_full().gap(8.0).padding(12.0).cut(t.bar, t.line_dim)
            .child(row().w_full().gap(10.0).items_center().child(sprite(art, 16.0, t.scale))
                .child(el().w(0.0).grow(1.0).min_w(0.0).child(text(name.clone()).font(t.strong).color(t.text).w_full().wrap_anywhere())))
            .child(words(t, format!("{what}, {when}. {}", u.size()), t.muted))
            .children((!start.is_empty()).then(|| words(t, start, t.text)))
            .child(row().w_full().gap(10.0)
                .child(button(t, &format!("unsaved-back:{i}"), "Put it back", true, false).label(format!("Put {name} back")).help("Opens it with this text, not saved yet").on_press(move |s: &mut State| s.recover(i)))
                .child(button(t, &format!("unsaved-drop:{i}"), if s.armed == format!("unsaved:{i}") { "Press again" } else { "Let it go" }, false, false).label(format!("Let {name} go")).on_press(move |s: &mut State| s.forget_unsaved(i)))));
    }
    Dialog::new("Text that was not saved", "doc", 620.0).about("CedarHub stopped without closing last time. This was typed and not saved.").held()
        .open(t, |s: &mut State| s.prompt_cancel(), list, vec![close(t, "Later").autofocus(), gap()])
}

/// The folder dialog: the project's folders. With a file, a press moves the file there; with
/// none, a press makes the folder the one generated files are saved into.
fn folder(s: &State, t: &Theme, rel: Option<&Path>) -> El {
    let saving = rel.is_none();
    let current = s.gen_dir();
    let from = match rel {
        Some(rel) => rel.parent().unwrap_or(Path::new("")),
        None => current.as_path(),
    };
    let line = |key: String, name: String, depth: usize, here: bool, off: bool, note: &str| pick(t, key, name.clone(), here).role("option").focusable(!off)
        .pl(10.0 + depth as f32 * 16.0).opacity(if off && !here { 0.45 } else { 1.0 })
        .child(layered(&[(icons::FOLDER, t.folder), (icons::FOLDER_SHADE, t.folder_shade)], (11.0, 8.0), 1.5))
        .child(el().grow(1.0).min_w(0.0).child(text(name).font(t.body).color(t.text).truncate()))
        .children((!note.is_empty()).then(|| text(note.to_string()).font(t.small).color(t.muted)));
    let mut list = col().w_full().gap(1.0).role("listbox").label("Folders").focus_group();
    for f in &s.media_folders {
        let (here, locked) = (f.rel == from, s.locked(&f.rel));
        let depth = f.rel.components().count();
        let name = if depth == 0 { "Project folder".to_string() } else { f.rel.file_name().unwrap_or_default().to_string_lossy().into_owned() };
        let to = f.rel.clone();
        // Generated files do not go loose into the project folder itself.
        let off = here || locked || (saving && depth == 0);
        let note = if locked { "read only" } else if !here { "" } else if saving { "picked" } else { "it is here" };
        list = list.child(line(path_key(if saving { "save-into" } else { "move-to" }, &f.rel), name, depth, here, off, note)
            .on_press(move |s: &mut State| if off { } else if saving { s.set_gen_dir(&to) } else { s.move_confirm(&to) }));
    }
    let usual = s.usual_gen_dir();
    if saving && !s.media_folders.iter().any(|f| f.rel == usual) {
        let here = current == usual;
        list = list.child(line(path_key("save-into", &usual), usual.display().to_string(), 1, here, here, if here { "picked" } else { "made on the first save" })
            .label(format!("{} (made on the first save)", usual.display()))
            .on_press(move |s: &mut State| if !here { let usual = s.usual_gen_dir(); s.set_gen_dir(&usual) }));
    }
    let (title, about) = match rel {
        Some(rel) => (format!("Move {}", rel.file_name().unwrap_or_default().to_string_lossy()), "Pick the folder it goes into. Nothing is replaced; links from tasks and blocks follow.".to_string()),
        None => ("Save generated files into".to_string(), format!("Pick the folder new results are saved into; now it is {}. Files saved before stay where they are. A folder is made in the project tree or in Media.", crate::workspace::slashed(&current))),
    };
    Dialog::new(&title, "files", 600.0).name(if saving { "Folder for generated files" } else { "Move file" }).about(about)
        .open(t, |s: &mut State| s.prompt_cancel(), well(t, "move-scroll", tall(t, 300.0, 180.0, 440.0), list), vec![close(t, "Cancel").autofocus()])
}

/// The dialog that asks for the name of a new or renamed entry.
fn name(s: &State, t: &Theme, op: &NameOp) -> El {
    let place = |dir: &Path| if dir.as_os_str().is_empty() { "the project folder".to_string() } else { dir.display().to_string() };
    let (title, art, about, action) = match op {
        NameOp::NewFile(dir) => ("New file", "doc", format!("It is made in {}.", place(dir)), "Create"),
        NameOp::NewDir(dir) => ("New folder", "files", format!("It is made in {}.", place(dir)), "Create"),
        NameOp::Rename(rel) => ("Rename", "doc", format!("A new name for {}. Links from tasks and blocks follow.", rel.display()), "Rename"),
        NameOp::RenameDocument(_) => ("Rename document", "gdd", "A new title for the design document.".to_string(), "Rename"),
    };
    let field = boxed_input(t, &s.name_edit, "name-input", "Name", "name").autofocus()
        .on_edit(|s: &mut State| &mut s.name_edit)
        .on_submit(|s: &mut State, tx| s.name_submit(tx));
    let body = col().w_full().gap(10.0).child(in_box(t, field).w_full())
        .children(s.name_error.as_ref().map(|why| words(t, why.clone(), t.danger).key("name-error").role("alert")));
    Dialog::new(title, art, 520.0).about(about).held()
        .open(t, |s: &mut State| s.prompt_cancel(), body, vec![close(t, "Cancel"), gap(), button(t, "name-ok", action, true, false).on_press_tx(|s: &mut State, tx| s.name_submit(tx))])
}

/// The batch rename dialog: a rule, and the names it gives before anything is renamed.
fn batch(s: &State, t: &Theme, count: usize) -> El {
    let field = boxed_input(t, &s.batch_rule, "batch-rule", "Rule", "{name} {n}").autofocus()
        .on_edit(|s: &mut State| { let now = s.batch_rule.text.clone(); if s.typed(&now) { s.batch_error = None; } &mut s.batch_rule })
        .on_submit(|s: &mut State, _| s.batch_rename_confirm());
    let preview = s.batch_preview();
    let mut list = col().key("batch-preview").w_full().gap(6.0);
    match &preview {
        Ok(names) => {
            let half = |name: &str, color| el().grow(1.0).w(0.0).min_w(0.0).child(text(name.to_string()).font(t.body).color(color).truncate());
            for (old, new) in names.iter().take(8) {
                list = list.child(row().w_full().gap(10.0).items_center().child(half(old, t.muted))
                    .child(icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 1.5, t.muted)).child(half(new, if old == new { t.muted } else { t.text })));
            }
            if names.len() > 8 {
                list = list.child(words(t, format!("and {} more", names.len() - 8), t.muted));
            }
        }
        Err(e) => list = list.child(words(t, e.clone(), t.danger).key("batch-error").role("alert")),
    }
    let body = col().w_full().gap(14.0).child(in_box(t, field).w_full()).child(list);
    Dialog::new(&format!("Rename {count} files"), "media", 660.0).name("Rename files").held()
        .about("{name} is the old name, {n} a number from 1 ({n:03} gives 001). Each file keeps its extension. Links from tasks and blocks follow.")
        .open(t, |s: &mut State| s.prompt_cancel(), body, vec![close(t, "Cancel"), gap(), when(preview.is_ok(), button(t, "batch-ok", "Rename", true, false)).on_press(|s: &mut State| s.batch_rename_confirm())])
}

/// The picker of a picture for the text: the project's pictures as tiles, a field that narrows
/// them, and a button for a file from the disk.
fn picture(s: &State, t: &Theme) -> El {
    let found = s.picture_choices();
    let refs = (s.picture_use == crate::app::PictureUse::Reference).then(|| s.gen_job.as_ref().map(|j| j.refs.as_slice()).unwrap_or_default());
    // The tiles take the size picked here or in Media (one setting, so thumbnails stay sharp).
    let side = s.tile();
    let mut tiles = row().key("pictures").role("listbox").label("Pictures of the project").w_full().gap(10.0).flex_wrap();
    for item in found.iter().take(s.picture_shown) {
        let rel = item.rel.clone();
        let shown = el().size(side, side * 0.75).center().fill(t.bar);
        let shown = match s.thumb(&item.rel, t.scale) {
            Some(image) => shown.pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear),
            None => shown.child(sprite("media", 32.0, t.scale)),
        };
        let place = item.rel.parent().map(crate::workspace::slashed).filter(|d| !d.is_empty()).unwrap_or_else(|| "project folder".to_string());
        let taken = refs.is_some_and(|refs| refs.iter().any(|r| r.rel.as_ref() == Some(&item.rel)));
        let shown = shown.children(stars(t, s.stars(&item.rel)));
        tiles = tiles.child(col().key(path_key("picture", &item.rel)).role("option").checked(taken).label(format!("{} {}", if refs.is_none() { "Insert" } else if taken { "Drop" } else { "Take" }, crate::workspace::slashed(&item.rel))).help(crate::workspace::slashed(&item.rel)).focusable(true)
            .w(side + 12.0).padding(6.0).gap(3.0).cut(if taken { t.selected } else { t.bg }, if taken { t.accent } else { t.line_dim }).hot(t).focus_ring(2.0, 2.0, t.focus)
            .child(shown)
            .child(row().w_full().gap(6.0).items_center().children(taken.then(|| icon(icons::TICK, (7.0, 5.0), 1.5, t.accent)))
                .child(el().grow(1.0).min_w(0.0).child(text(item.name.clone()).font(t.small).color(t.text).truncate())))
            .child(text(place).font(t.small).color(t.muted).w_full().truncate())
            .on_press(move |s: &mut State| s.insert_picture(&rel)));
    }
    let mut list = col().w_full().gap(10.0).child(tiles);
    if found.is_empty() {
        let (title, about) = if s.pictures.is_empty() { ("No pictures yet", "The project has no pictures yet. Take one from the disk: it is copied into attachments/.") } else { ("Nothing found", "No picture in this folder has these words, tags and stars. The project folder at the left looks everywhere.") };
        list = list.child(empty(t, "pictures-none", title, about, false));
    }
    if found.len() > s.picture_shown {
        list = list.child(row().child(button(t, "pictures-more", &format!("More ({} left)", found.len() - s.picture_shown), false, false)
            .on_press(|s: &mut State| s.picture_shown += crate::app::PICTURE_PAGE)));
    }
    let search = boxed_input(t, &s.picture_query, "picture-search", "Narrow the pictures by words of the path and by tags", "name, folder or #tag")
        .on_edit(|s: &mut State| { let now = s.picture_query.text.clone(); if s.typed(&now) { s.picture_shown = crate::app::PICTURE_PAGE; } &mut s.picture_query });
    let mut sizes = segments(t, "Preview size").key("picture-tiles");
    for (id, label, help) in [("s", "S", "Small previews"), ("", "M", "Middle previews"), ("l", "L", "Large previews")] {
        sizes = sizes.child(segment(t, &format!("picture-tile:{}", if id.is_empty() { "m" } else { id }), label, s.settings.media_tile == id).label(help.to_string()).help(help.to_string())
            .on_press(move |s: &mut State| s.set_media_tile(id)));
    }
    let (title, about, done) = match refs {
        None if s.picture_use != crate::app::PictureUse::Text => ("Pick a picture", "A picture from the disk is first copied into attachments/ in the project; nothing is replaced.".to_string(), "Cancel"),
        None => ("Insert a picture", "It goes into the text at the caret as a Markdown image on its own line. A picture from the disk is first copied into attachments/ in the project; nothing is replaced.".to_string(), "Cancel"),
        Some(refs) => ("Reference pictures", format!("{} of {} taken. A press takes a picture or drops it again. Pictures are only read: one from the disk is not copied into the project.", refs.len(), crate::leonardo::MAX_REFS), "Done"),
    };
    let failed = match (&s.notice, refs) {
        (Some(crate::app::Notice::Error(e)), Some(_)) => Some(words(t, e.clone(), t.danger).key("picture-error")),
        _ => None,
    };
    let mut rated = segments(t, "Stars").key("picture-stars");
    for (n, id, label, help) in [(None, "any", "Any", "Pictures with any stars or none"), (Some(1), "1", "1+", "One star or more"), (Some(2), "2", "2+", "Two stars or more"), (Some(3), "3", "3", "Three stars"), (Some(0), "0", "None", "Without stars")] {
        rated = rated.child(segment(t, &format!("picture-stars:{id}"), label, s.picture_stars == n).label(help.to_string()).help(help.to_string()).px(9.0)
            .children(n.is_some_and(|n| n > 0).then(|| icon(icons::STAR, (7.0, 7.0), 1.5, t.warn)))
            .on_press(move |s: &mut State| (s.picture_stars, s.picture_shown) = (n, crate::app::PICTURE_PAGE)));
    }
    // The tags of these pictures: a press puts one into the search, the next takes it out.
    let counts = s.picture_tag_counts();
    let words: Vec<String> = s.picture_query.text.split_whitespace().map(str::to_lowercase).collect();
    let chips = (!counts.is_empty()).then(|| row().key("picture-tags").role("group").label("Tags of the pictures").w_full().gap(6.0).items_center().flex_wrap().children(counts.into_iter().take(14).map(|(name, count)| {
        let (on, press) = (words.contains(&format!("#{name}")), name.clone());
        row().key(format!("picture-tag:{name}")).role("checkbox").label(format!("Tag {name}, {count} pictures")).checked(on).focusable(true).gap(4.0).items_center().hot(t).focus_ring(2.0, 2.0, t.focus)
            .opacity(if on || !words.iter().any(|w| w.starts_with('#')) { 1.0 } else { 0.5 })
            .child(tag_chip(t, &name, s.file_tag_color(&name))).child(text(count.to_string()).font(t.small).color(t.muted))
            .on_press(move |s: &mut State| s.picture_tag(&press))
    })));
    let high = tall(t, 380.0, 200.0, 1100.0);
    let pictures = col().grow(1.0).w(0.0).min_w(0.0).gap(10.0).children(chips)
        .child(col().key("pictures-scroll").w_full().h(high).scroll(ScrollSpec { stick_bottom: false }).child(list.pr(14.0)).scroll_bar_styled(bars(t, false)));
    let tree = col().w(if t.window.0 < 1100.0 { 190.0 } else { 250.0 }).child(well(t, "picture-tree", high + 30.0, picture_tree(s, t)).h(high + 30.0));
    let body = col().w_full().gap(10.0)
        .child(row().w_full().gap(10.0).items_center().flex_wrap().child(in_box(t, search).grow(1.0).min_w(200.0)).child(rated).child(sizes))
        .children(failed)
        .child(row().w_full().gap(14.0).items_start().child(tree).child(pictures));
    // As large as the window allows, with room around it.
    let disk = button(t, "picture-file", "From disk...", refs.is_none(), false).help(if refs.is_none() { "Pick a picture file on this computer; it is copied into the project" } else { "Pick picture files anywhere on this computer" }).on_press_tx(|s: &mut State, tx| s.ask_picture_file(tx));
    let done = button(t, "prompt-cancel", done, refs.is_some(), false).autofocus().on_press(|s: &mut State| s.prompt_cancel());
    Dialog::new(title, "media", (t.window.0 - 88.0).clamp(640.0, 1320.0)).about(about)
        .open(t, |s: &mut State| s.prompt_cancel(), body, if refs.is_none() { vec![done, gap(), disk] } else { vec![disk, gap(), done] })
}

/// The project's folders at the left of the picture picker, each with how many pictures lie in
/// it and below. A press shows those.
fn picture_tree(s: &State, t: &Theme) -> El {
    let mut list = col().w_full().gap(1.0).role("tree").label("Folders of the project").focus_group();
    for (rel, parent, count) in s.picture_tree() {
        let (depth, on) = (rel.components().count(), s.picture_dir == rel);
        let name = if depth == 0 { s.root.as_ref().map(|r| r.name()).unwrap_or_default() } else { rel.file_name().unwrap_or_default().to_string_lossy().into_owned() };
        let open = depth == 0 || s.picture_open.contains(rel);
        let (go, fold) = (rel.to_path_buf(), rel.to_path_buf());
        let chevron = if parent && depth > 0 {
            el().key(path_key("picture-fold", rel)).role("button").label(format!("{} the folders in {name}", if open { "Hide" } else { "Show" })).focusable(true)
                .size(18.0, 28.0).center().focus_ring(2.0, -2.0, t.focus)
                .child(if open { icon(icons::CHEVRON_DOWN, (5.0, 3.0), 1.5, t.muted) } else { icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 1.5, t.muted) })
                .on_press(move |s: &mut State| s.picture_fold(&fold))
        } else {
            el().size(18.0, 28.0)
        };
        list = list.child(pick(t, path_key("picture-dir", rel), format!("{name}, {count} pictures"), on).role("treeitem").min_h(28.0).pl(depth.saturating_sub(1) as f32 * 14.0).pr(8.0).gap(6.0)
            .child(chevron)
            .child(if crate::workspace::is_required(rel) { sprite(super::sprites::folder(rel), 16.0, t.scale) } else { layered(&[(icons::FOLDER, t.folder), (icons::FOLDER_SHADE, t.folder_shade)], (11.0, 8.0), 1.5) })
            .child(el().grow(1.0).min_w(0.0).child(text(name).font(t.body).color(if count == 0 && !on { t.muted } else { t.text }).truncate()))
            .children((count > 0).then(|| text(count.to_string()).font(t.mono_small).color(t.muted)))
            .on_press(move |s: &mut State| s.picture_folder(&go)));
    }
    list
}

/// The palette (Cmd+K): one field, and under it the commands and what the project holds for
/// the words typed. Up and Down move the mark, Return does the marked line.
fn palette(s: &State, t: &Theme) -> El {
    let found = s.palette_results();
    let at = s.palette_mark().min(found.len().saturating_sub(1));
    let mut list = col().key("palette-list").role("listbox").label("Results").w_full().gap(1.0).padding(8.0);
    for (i, item) in found.iter().enumerate() {
        let on = i == at;
        let art = match item.kind {
            "do" => icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 2.0, t.accent_hi),
            "go" => icon(icons::UNFOLD, (7.0, 7.0), 1.5, t.accent_hi),
            "task" => sprite("tasks", 16.0, t.scale),
            "block" => sprite("block", 16.0, t.scale),
            "gdd" => sprite("gdd", 16.0, t.scale),
            "tag" => sprite("flag", 16.0, t.scale),
            _ => sprite("doc", 16.0, t.scale),
        };
        let kind = match item.kind {
            "do" => "Command",
            "go" => "Screen",
            "task" => "Task",
            "block" => "Block",
            "gdd" => "GDD",
            "tag" => "Tag",
            _ => "File",
        };
        let mut said = col().grow(1.0).min_w(0.0).gap(1.0).child(text(item.title.clone()).font(if on { t.strong } else { t.body }).color(t.text).truncate());
        if !item.line.is_empty() {
            said = said.child(text(item.line.clone()).font(t.small).color(t.muted).truncate());
        }
        list = list.child(pick(t, format!("palette:{i}"), format!("{}: {}", item.kind, item.title), on).role("option").focusable(false).py(4.0)
            .child(el().w(18.0).center().child(art)).child(said)
            .child(text(kind).font(t.small).color(t.muted))
            .on_press_tx(move |s: &mut State, tx| s.palette_run(i, tx)));
    }
    if found.is_empty() {
        list = list.child(empty(t, "palette-none", "Nothing found", "Nothing in the project goes by these words or holds them.", false));
    }
    let (title, hint) = if s.palette_insert {
        ("Insert a link", "Link to a block, a task, a document or a file")
    } else {
        ("Search and commands", "A command, a file, a task, a block, a tag, or words of a text")
    };
    let field = boxed_input(t, &s.palette_query, "palette-input", title, hint).autofocus()
        .on_edit(|s: &mut State| &mut s.palette_query)
        .on_submit(|s: &mut State, tx| { let at = s.palette_mark(); s.palette_run(at, tx) });
    let tip = |key: &str, what: &str| row().gap(6.0).items_center().child(keycap(t, key)).child(text(what.to_string()).font(t.small).color(t.muted));
    let frame = col().w_full().cut(t.panel, t.line).padding(t.dot())
        .child(row().w_full().h(48.0).px(16.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.line_dim)
            .child(icon(icons::SEARCH, (7.0, 7.0), 2.0, t.accent_hi)).child(el().grow(1.0).min_w(0.0).child(field.color(t.text))))
        .child(col().key("palette-scroll").w_full().max_h(tall(t, 220.0, 200.0, 620.0)).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)))
        .child(row().w_full().h(34.0).px(16.0).gap(16.0).items_center().fill(t.bar).border_sides([1.0, 0.0, 0.0, 0.0], t.line_dim)
            .child(tip("Up Down", "move")).child(tip("Return", if s.palette_insert { "put [[name]] at the caret" } else { "open or run" })).child(tip("Esc", "close")));
    let dialog = col().key("prompt").role("dialog").label(title).w(720.0).max_w(t.window.0 - 44.0)
        .modal(true, |s: &mut State| s.prompt_cancel())
        .child(frame);
    scrim(t).child(col().w_full().pt(60.0).items_center().child(dialog))
}

/// The main colours of the open picture, with what can be made of them.
fn swatches(s: &State, t: &Theme) -> El {
    let name = s.asset.as_ref().map(|a| a.name.clone()).unwrap_or_default();
    let mut colors = row().key("swatches").role("list").label("Colours").w_full().gap(8.0).flex_wrap();
    for (i, c) in s.swatches.iter().enumerate() {
        let hex = crate::swatch::hex(*c);
        let fill = rune::color::hex(&hex).unwrap_or(t.paper);
        colors = colors.child(col().key(format!("swatch:{i}")).role("listitem").label(hex.clone()).w(84.0).gap(5.0).items_center()
            .child(el().size(84.0, 64.0).cut(fill, t.line))
            .child(text(hex).font(t.mono_small).color(t.text)));
    }
    let own = crate::ui::theme::parse_palette(&s.settings.skin_custom).is_some();
    let body = col().w_full().gap(14.0).child(colors)
        .children(s.swatch_armed.then(|| words(t, "This replaces the colours of your own skin (Custom). Press again to do it.", t.danger).key("swatch-warning")));
    Dialog::new("Colours of the picture", "media", 800.0).about(format!("The main colours of {name}, the ones that cover the most first. Found on this computer; nothing is sent anywhere."))
        .open(t, |s: &mut State| s.prompt_cancel(), body, vec![close(t, "Close").autofocus(), gap(),
            button(t, "swatch-skin", if s.swatch_armed { "Replace my skin" } else if own { "Use as my skin..." } else { "Use as my skin" }, false, false)
                .help("Make the skin Custom from these colours: a dark frame, light paper, the most vivid colour as the accent").on_press(|s: &mut State| s.swatches_to_skin()),
            button(t, "swatch-block", "Save as block", true, false).help("A new design block of the category Palette with the colours as a table").on_press_tx(|s: &mut State, tx| s.swatches_to_block(tx))])
}

/// The rubber duck: an idea said aloud (with the system's dictation) or typed, to be turned
/// into tasks by the AI provider after the usual confirmation.
fn duck(s: &State, t: &Theme) -> El {
    let field = text_input(&s.duck, t.body).key("duck-text").label("What you want to say").color(t.ink)
        .placeholder("Talk it through: what you want to make, what is in the way, what comes first...".to_string(), t.ink_muted).w_full()
        .caret(t.accent_hi, t.focus.alpha(0.45)).autofocus()
        .on_edit(|s: &mut State| &mut s.duck);
    let how = if cfg!(target_os = "macos") { "To speak, put the caret in the field and start the system's dictation (the microphone key, or Edit, Start Dictation). CedarHub records no sound: the words come from macOS as text." } else { "To speak, put the caret in the field and start the system's dictation (Win+H). CedarHub records no sound: the words come from the system as text." };
    let body = col().w_full().gap(10.0)
        .child(paper(t, "duck-scroll".to_string(), tall(t, 400.0, 130.0, 300.0), field))
        .child(text(how).key("duck-how").font(t.small).color(t.muted).w_full().wrap_anywhere());
    Dialog::new("Rubber duck", "chat", 800.0).held().about("Say or type an idea as it comes. \"Tasks...\" asks the AI provider of Settings to turn it into tasks; you see what goes before it is sent, and the tasks wait in the Inbox.")
        .open(t, |s: &mut State| s.prompt_cancel(), body, vec![close(t, "Close"),
            button(t, "duck-clear", "Clear", false, false).on_press(|s: &mut State| s.duck_clear()), gap(),
            button(t, "duck-tasks", "Tasks...", true, false).help("Open the confirmation of the AI request. Nothing is sent before Send there.").on_press(|s: &mut State| s.duck_tasks())])
}

/// The link graph: every `[[...]]` link of the texts and every link made by hand, drawn as
/// one diagram.
fn graph(s: &State, t: &Theme) -> El {
    let (source, count) = s.link_graph();
    let mut style = super::read::diagram_style(t).min_scale(0.5);
    (style.max_width, style.surface_border) = (1400.0, t.paper);
    style.surface = t.paper;
    let drawn = if count == 0 {
        empty(t, "graph-none", "Nothing is linked yet", "Write [[the name of a block, task, document or file]] in a text and save it, or use \"+ Link\" on a task or a block.", true)
    } else {
        match rune_mermaid::try_render(&source, &style) {
            Ok(drawn) => col().key("graph").role("img").label(format!("Link graph, {count} links")).child(drawn),
            Err(e) => words(t, format!("The graph cannot be drawn: {e}"), t.paper_danger).key("graph-error"),
        }
    };
    let body = col().key("graph-scroll").w_full().h(tall(t, 250.0, 220.0, 900.0)).padding(14.0).cut(t.paper, t.edge)
        .scroll_xy().child(drawn).scroll_bars_xy_styled(bars(t, true), bars(t, true).horizontal());
    Dialog::new("Link graph", "blocks", (t.window.0 - 88.0).clamp(640.0, 1400.0))
        .open(t, |s: &mut State| s.prompt_cancel(), body, vec![text(format!("{count} link{}", match count { 1 => "", 80 => "s (the first 80)", _ => "s" })).font(t.body).color(t.muted), gap(), close(t, "Close").autofocus()])
}

/// The AI request dialog: what is sent and where, then the wait, then the reply to review.
fn ai(s: &State, t: &Theme) -> El {
    let Some(job) = &s.ai_job else { return el() };
    let line = |name: &str, value: El| row().w_full().gap(12.0).items_start()
        .child(el().w(90.0).child(text(name.to_string()).font(t.body).color(t.muted)))
        .child(col().grow(1.0).min_w(0.0).child(value));
    let said = |value: String| words(t, value, t.text);
    // Read-only: these fields have no edit handler.
    let boxed = |key: &str, label: &str, edit: &TextEdit, h: f32| paper(t, format!("{key}-scroll"), h,
        text_input(edit, t.body).key(key.to_string()).label(label.to_string()).color(t.ink).w_full().caret(t.accent_hi, t.focus.alpha(0.45)));
    let send = |label: &str| button(t, "ai-send", label, true, false).on_press(|s: &mut State| s.ai_send());
    let facts = col().w_full().px(14.0).py(12.0).gap(8.0).cut(t.bg, t.line_dim)
        .child(line("Provider", said(format!("{}, {}", job.ask.provider.label(), job.ask.model_label()))))
        .child(line("Goes to", said(job.ask.destination())));
    let (body, foot) = match &job.stage {
        AiStage::Confirm => {
            let picks = |key: &str, label: &str, name: &str, list: Vec<El>| line(name, row().key(key.to_string()).role("radiogroup").label(label.to_string()).w_full().gap(6.0).flex_wrap().children(list));
            let extra = match job.ask.mode {
                Mode::Edit(picked @ (crate::ai::Edit::Russian | crate::ai::Edit::English)) | Mode::Devlog(picked) => Some(picks("ai-languages", "Language of the result", "Into",
                    [(crate::ai::Edit::Russian, "Russian"), (crate::ai::Edit::English, "English")].into_iter().map(|(into, label)| choice(t, format!("ai-language:{}", into.id()), label, into == picked)
                        .on_press(move |s: &mut State| s.ai_language(into))).collect())),
                Mode::Generate(picked) => Some(picks("ai-kinds", "What to generate", "Generate",
                    crate::ai::Gen::ALL.into_iter().map(|g| choice(t, format!("ai-kind:{}", g.label()), g.label(), g == picked).on_press(move |s: &mut State| s.ai_pick(g))).collect())),
                _ => None,
            };
            let what = format!("{}: {} characters. Nothing has been sent yet.", job.subject, job.ask.text.chars().count());
            (col().w_full().gap(12.0).child(facts.children(extra).child(line("Sends", said(what)))).child(boxed("ai-preview", "The text that will be sent (read-only)", &job.preview, tall(t, 440.0, 130.0, 420.0))),
                vec![close(t, "Cancel").autofocus(), gap(), send("Send")])
        }
        AiStage::Waiting => (col().w_full().gap(16.0).child(facts)
            .child(busy(s, t, "ai-waiting", crate::app::Busy::Ai, &format!("Sent to {}. Waiting for the reply.", job.ask.provider.label()), "The provider answers once, with the whole text, so there is no progress to show until then.", t.title)),
            vec![close(t, "Cancel").autofocus()]),
        AiStage::Failed(e) => (col().w_full().gap(12.0).child(facts).child(el().w_full().px(14.0).py(10.0).cut(t.danger.alpha(0.1), t.danger).child(words(t, e.clone(), t.danger).key("ai-error").role("alert"))),
            vec![close(t, "Close").autofocus(), gap(), send("Try again")]),
        AiStage::Done => {
            let (note, keep) = match job.ask.mode {
                Mode::Edit(_) => ("A proposal. It replaces the text that was sent, in the editor only: the file changes on Save, and Undo takes it back.", "Put into editor"),
                Mode::Format => ("AI text, source-only by instruction. Check it against the document before you rely on it.", "Save as file"),
                Mode::Suggest => ("AI suggestions, not design. Your blocks do not change.", "Save as file"),
                Mode::Revise => ("A proposal. Lines marked (AI) say something your text did not. It replaces the editor text; the block changes only on Save, and Undo takes it back.", "Put into editor"),
                Mode::Tasks | Mode::Duck => ("AI suggestions. Each line that starts with `-` becomes a task proposal in the Inbox; nothing is a task until you apply it there.", "Send to Inbox"),
                Mode::Lore => ("An AI check, not a verdict: it can miss contradictions and name ones that are not. Your blocks do not change.", "Save as file"),
                Mode::Devlog(_) => ("Written by AI from the commit messages. Check it before you publish it: a short message leaves it guessing.", "Save as file"),
                Mode::Strings(_) => ("A translation to read before it goes in. Only the keys that were sent are taken; you can change each text in the table afterwards.", "Put into the table"),
                Mode::Chat => ("", "Close"),
                Mode::Prompt => ("A prompt written by AI. It only fills the prompt field of the form, where you can edit it; nothing is generated before you press Send there.", "Use as prompt"),
                Mode::Generate(_) => ("AI material, not design. It becomes a block proposal in the Inbox; nothing is a block until you apply it there, and your blocks do not change.", "Send to Inbox"),
            };
            (col().w_full().gap(12.0).child(words(t, format!("{}, {}", job.ask.provider.label(), job.ask.model_label()), t.muted))
                .child(boxed("ai-result", "The reply (read-only)", &job.result, tall(t, 330.0, 170.0, 620.0)))
                .child(words(t, note, t.accent_hi).key("ai-note")),
                vec![close(t, "Discard").autofocus(), gap(), button(t, "ai-keep", keep, true, false).on_press(|s: &mut State| s.ai_keep())])
        }
    };
    Dialog::new(job.ask.mode.title(), "chat", 800.0).held().open(t, |s: &mut State| s.prompt_cancel(), body, foot)
}

/// The Unity editor dialog: connect, pick a tool, write its arguments, confirm, read the answer.
fn unity(s: &State, t: &Theme) -> El {
    use crate::app::UnityStage;
    let Some(job) = &s.unity_editor else { return el() };
    let shut = || close(t, "Close");
    let picked = job.picked.and_then(|at| job.tools.get(at));
    let boxed = |key: &str, label: &str, edit: &TextEdit, h: f32, editable: bool| {
        let field = text_input(edit, t.mono).key(key.to_string()).label(label.to_string()).color(t.ink).w_full().caret(t.accent_hi, t.focus.alpha(0.45));
        let field = if editable { field.on_edit(|s: &mut State| { let now = s.unity_editor.as_ref().map(|j| j.arguments.text.clone()).unwrap_or_default(); let fresh = s.typed(&now); let job = s.unity_editor.as_mut().expect("the dialog is open"); if fresh { job.error = None; } &mut job.arguments }) } else { field.read_only(true) };
        paper(t, format!("{key}-scroll"), h, field)
    };
    let connect = |label: &str, primary: bool| button(t, "unity-connect", label, primary, false).on_press(|s: &mut State| s.unity_connect());
    let back = |label: &str, primary: bool| button(t, "unity-back", label, primary, false).on_press(|s: &mut State| s.unity_back());
    let (body, foot) = match &job.stage {
        UnityStage::Idle | UnityStage::Listing => {
            let waiting = job.stage == UnityStage::Listing;
            (words(t, if waiting { "Asking the editor for its tools..." } else { "Nothing is started yet. Unity must be open on this project with its MCP server on; the first time, Unity asks you to approve CedarHub." }, t.text).key("unity-note"),
                vec![shut(), gap(), when(!waiting, connect("Connect", true)).autofocus()])
        }
        UnityStage::Failed(e) => {
            let mut foot = vec![shut(), gap()];
            foot.extend((!job.tools.is_empty()).then(|| back("Back to the tools", false)));
            foot.push(connect("Connect again", true));
            (words(t, e.clone(), t.danger).key("unity-error").role("alert"), foot)
        }
        UnityStage::Ready => {
            let h = tall(t, 340.0, 220.0, 460.0);
            let mut list = col().w_full().gap(1.0).role("listbox").label("Tools of the Unity editor").focus_group();
            for (i, tool) in job.tools.iter().enumerate() {
                let on = job.picked == Some(i);
                list = list.child(pick(t, format!("unity-tool:{}", tool.name), tool.name.clone(), on).role("option")
                    .child(el().grow(1.0).min_w(0.0).child(text(tool.name.clone()).font(t.body).color(t.text).truncate()))
                    .children(tool.read_only.then(|| tag(t, "reads", t.good)))
                    .on_press(move |s: &mut State| s.unity_pick(i)));
            }
            let mut detail = col().w(0.0).grow(1.0).min_w(0.0).gap(10.0);
            match picked {
                Some(tool) => {
                    let about: String = tool.description.chars().take(600).collect();
                    let optional = crate::unity::optional_arguments(&tool.schema);
                    detail = detail
                        .child(text(tool.name.clone()).key("unity-picked").font(t.card).color(t.title).truncate())
                        .child(col().w_full().max_h(110.0).scroll(ScrollSpec { stick_bottom: false })
                            .child(words(t, if about.is_empty() { "The editor gives no description.".to_string() } else { about }, t.text)).scroll_bar_styled(bars(t, false)))
                        .child(caption(t, "Arguments (JSON)", t.muted))
                        .child(boxed("unity-arguments", "Arguments as JSON", &job.arguments, 150.0, true))
                        .children((!optional.is_empty()).then(|| text(format!("Also takes: {}", optional.join(", "))).font(t.small).color(t.muted).w_full().wrap_anywhere()));
                }
                None => detail = detail.child(words(t, "Pick a tool on the left.", t.muted)),
            }
            detail = detail.children(job.error.as_ref().map(|e| words(t, e.clone(), t.danger).key("unity-error").role("alert")));
            (row().w_full().gap(18.0).items_start()
                .child(el().w((t.window.0 * 0.3).clamp(230.0, 320.0)).child(well(t, "unity-tools", h, list))).child(detail),
                vec![shut(), connect("Refresh tools", false), gap(),
                    when(picked.is_some(), button(t, "unity-ask-run", "Run...", true, false)).help("Shows what would run. Nothing runs before the next press.").on_press(|s: &mut State| s.unity_ask_run())])
        }
        UnityStage::Confirm | UnityStage::Running => {
            let waiting = job.stage == UnityStage::Running;
            let name = picked.map(|tool| tool.name.clone()).unwrap_or_default();
            let reads = picked.is_some_and(|tool| tool.read_only);
            (col().w_full().gap(12.0)
                .child(words(t, if waiting { format!("Running {name} in Unity...") } else { format!("Run {name} in the Unity editor with these arguments?") }, t.text).key("unity-confirm"))
                .child(boxed("unity-arguments-shown", "The arguments that are sent", &job.arguments, 190.0, false))
                .child(words(t, if reads { "The editor says this tool only reads. That is its own word." } else { "This tool can change the project open in Unity. CedarHub cannot undo it: use Undo in Unity or your version control." }, if reads { t.muted } else { t.warn }).key("unity-warning")),
                vec![if waiting { shut() } else { back("Back", false).autofocus() }, gap(), when(!waiting, button(t, "unity-run", "Run in Unity", true, false)).on_press(|s: &mut State| s.unity_run())])
        }
        UnityStage::Done => (col().w_full().gap(12.0)
            .child(words(t, format!("{} answered:", picked.map(|tool| tool.name.as_str()).unwrap_or("The tool")), t.text))
            .child(boxed("unity-result", "The answer (read-only)", &job.result, tall(t, 380.0, 180.0, 420.0), false)),
            vec![shut(), gap(), back("Back to the tools", true).autofocus()]),
    };
    Dialog::new("Unity editor", "unity", 1040.0).held().about("CedarHub starts the Unity MCP relay, which talks to the Unity editor open on this project. A tool runs only after you confirm it, and what it does is done in Unity: undo it there.")
        .open(t, |s: &mut State| s.prompt_cancel(), body, foot)
}

/// The block presets dialog: the presets on the left, the blocks of the shown one on the right.
fn presets(s: &State, t: &Theme) -> El {
    let mut list = col().w_full().gap(1.0).role("listbox").label("Presets").focus_group();
    for (i, p) in s.presets.iter().enumerate() {
        list = list.child(pick(t, format!("preset:{}", p.name), format!("{}, {} blocks", p.name, p.blocks.len()), i == s.preset_at).role("option")
            .child(el().grow(1.0).min_w(0.0).child(text(p.name.clone()).font(t.body).color(t.text).truncate()))
            .children(p.user.then(|| tag(t, "mine", t.violet)))
            .child(text(p.blocks.len().to_string()).font(t.mono_small).color(t.muted))
            .on_press(move |s: &mut State| s.pick_preset(i)));
    }
    let shown = s.presets.get(s.preset_at);
    let new = shown.map_or(0, |p| p.blocks.iter().filter(|b| !s.has_block_titled(&b.title)).count());
    let mut blocks = col().w_full();
    for b in shown.into_iter().flat_map(|p| &p.blocks) {
        let here = s.has_block_titled(&b.title);
        blocks = blocks.child(row().w_full().h(28.0).px(8.0).gap(12.0).items_center()
            .child(el().grow(1.0).min_w(0.0).child(text(b.title.clone()).font(t.body).color(if here { t.muted } else { t.text }).truncate()))
            .child(text(if here { "here already".to_string() } else { b.category.clone() }).font(t.small).color(t.muted)));
    }
    let h = tall(t, 410.0, 180.0, 400.0);
    let field = boxed_input(t, &s.preset_name, "preset-name", "Preset name", "name of a new preset")
        .on_edit(|s: &mut State| { let now = s.preset_name.text.clone(); if s.typed(&now) { s.preset_error = None; } &mut s.preset_name })
        .on_submit(|s: &mut State, _| s.preset_save());
    let can_save = !s.blocks.is_empty();
    let body = col().w_full().gap(14.0)
        .child(row().w_full().gap(14.0).items_start()
            .child(el().w(230.0).child(well(t, "preset-list", h, list)))
            .child(col().w(0.0).grow(1.0).min_w(0.0).gap(10.0)
                .child(words(t, shown.map(|p| p.about.clone()).unwrap_or_default(), t.text).key("preset-about"))
                .child(well(t, "preset-blocks", h - 40.0, blocks))))
        .child(row().w_full().gap(10.0).items_center().flex_wrap()
            .child(text("Keep this project's blocks as a preset").font(t.body).color(if can_save { t.text } else { t.muted }))
            .child(in_box(t, field).w(0.0).grow(1.0).min_w(160.0))
            .child(when(can_save, button(t, "preset-save", "Save preset", false, false)).help("Keeps the titles, categories and headings of the blocks, not their texts").on_press(|s: &mut State| s.preset_save())))
        .children(s.preset_error.as_ref().map(|e| words(t, e.clone(), t.danger).key("preset-error").role("alert")));
    let mut foot = vec![close(t, "Close")];
    if shown.is_some_and(|p| p.user) {
        foot.push(danger_button(t, "preset-delete", if s.preset_delete_armed { "Really delete?" } else { "Delete preset" }, false)
            .help("Deletes this preset of yours. Blocks already added stay.").on_press(|s: &mut State| s.preset_delete()));
    }
    foot.push(gap());
    foot.push(when(new > 0, button(t, "preset-add", &if new == 0 { "Nothing to add".to_string() } else { format!("Add {new} blocks") }, true, false)).on_press(|s: &mut State| s.preset_apply()));
    Dialog::new("Block presets", "blocks", 900.0).about("Prepared, empty blocks for the parts of a game. Adding a preset creates only the blocks this project does not have yet, each with headings to fill in.")
        .open(t, |s: &mut State| s.prompt_cancel(), body, foot)
}

/// The new project wizard: name and place, the game in a few words, the first blocks, a check.
fn wizard(s: &State, t: &Theme) -> El {
    use crate::app::Wizard;
    let Some(w) = &s.wizard else { return el() };
    let mut steps = row().key("wizard-steps").role("list").label("Steps").w_full().gap(8.0);
    for (i, name) in Wizard::STEPS.iter().enumerate() {
        let (on, past) = (i == w.step, i < w.step);
        let mark = el().size(22.0, 22.0).center().cut(if on || past { t.accent } else { t.bg }, if on || past { t.accent } else { t.line_dim });
        let mark = if past { mark.child(icon(icons::TICK, (7.0, 5.0), 1.5, on_accent(t))) } else { mark.child(text((i + 1).to_string()).font(t.mono_small).color(if on { on_accent(t) } else { t.muted })) };
        steps = steps.child(row().w(0.0).grow(1.0).min_w(0.0).gap(8.0).items_center().pb(10.0).border_sides([0.0, 0.0, 2.0, 0.0], if on { t.accent } else { t.line_dim })
            .label(format!("Step {} of {}: {name}{}", i + 1, Wizard::STEPS.len(), if on { ", current" } else { "" }))
            .child(mark).child(el().min_w(0.0).child(text(*name).font(if on { t.strong } else { t.body }).color(if on { t.text } else { t.muted }).truncate())));
    }
    let quiet = |line: &str| words(t, line, t.muted);
    let name = w.name.text.trim().to_string();
    let target = w.target();
    let page = match w.step {
        0 => {
            let field = boxed_input(t, &w.name, "wizard-name", "Project name", "the name of the game or its working title")
                .on_edit(|s: &mut State| {
                    let now = s.wizard.as_ref().map(|w| w.name.text.clone()).unwrap_or_default();
                    let fresh = s.typed(&now);
                    let w = s.wizard.as_mut().expect("the wizard is open");
                    if fresh { w.error = None; }
                    &mut w.name
                })
                .on_submit(|s: &mut State, _| s.wizard_step(true)).autofocus();
            col().w_full().gap(8.0)
                .child(text("Name").font(t.strong).color(t.text))
                .child(in_box(t, field).w_full())
                .child(text("Place").font(t.strong).color(t.text).pt(10.0))
                .child(row().w_full().gap(10.0).items_center()
                    .child(el().w(0.0).grow(1.0).min_w(0.0).px(10.0).py(7.0).cut(t.bg, t.line_dim).child(words(t, w.parent.display().to_string(), t.text).key("wizard-place")))
                    .child(button(t, "wizard-browse", "Browse...", false, false).on_press_tx(|s: &mut State, tx| s.wizard_ask_place(tx))))
                .child(quiet("CedarHub makes a new folder with this name there. An existing folder is never used or changed.").pt(4.0))
        }
        1 => {
            let mut page = col().w_full().gap(10.0).child(quiet("Everything here is optional and can be changed later in Overview."));
            for (at, field) in Wizard::FIELDS.iter().enumerate() {
                let (id, label, hint) = crate::game::FIELDS[*field];
                let edit = boxed_input(t, &w.fields[at], &format!("wizard-field:{id}"), label, hint)
                    .on_edit(move |s: &mut State| &mut s.wizard.as_mut().expect("the wizard is open").fields[at]);
                page = page.child(row().w_full().gap(12.0).items_center()
                    .child(el().w(90.0).child(text(label).font(t.strong).color(t.text)))
                    .child(in_box(t, edit).w(0.0).grow(1.0)));
            }
            page
        }
        2 => {
            let mut list = row().key("wizard-presets").role("radiogroup").label("Block preset").w_full().gap(8.0).flex_wrap()
                .child(choice(t, "wizard-preset:none".to_string(), "None", w.preset.is_none()).help("Start without blocks")
                    .on_press(|s: &mut State| if let Some(w) = s.wizard.as_mut() { w.preset = None }));
            for (i, p) in s.presets.iter().enumerate() {
                list = list.child(choice(t, format!("wizard-preset:{}", p.name), &format!("{} ({})", p.name, p.blocks.len()), w.preset == Some(i)).help(p.about.clone())
                    .on_press(move |s: &mut State| if let Some(w) = s.wizard.as_mut() { w.preset = Some(i) }));
            }
            let note = w.preset.and_then(|i| s.presets.get(i)).map_or("The project starts with no design blocks. A preset can be added later in Design Library.".to_string(), |p| {
                let titles: Vec<&str> = p.blocks.iter().map(|b| b.title.as_str()).collect();
                format!("{} {}", p.about, titles.join(", "))
            });
            col().w_full().gap(14.0)
                .child(quiet("A preset is a set of empty design blocks with headings to fill in."))
                .child(list)
                .child(words(t, note, t.text).key("wizard-preset-note"))
        }
        _ => {
            let line = |label: &str, value: String| row().w_full().gap(12.0).items_start()
                .child(el().w(90.0).child(text(label.to_string()).font(t.body).color(t.muted)))
                .child(col().w(0.0).grow(1.0).min_w(0.0).child(words(t, value, t.text)));
            let mut page = col().w_full().px(14.0).py(12.0).gap(10.0).cut(t.bg, t.line_dim)
                .child(line("New folder", target.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|_| name.clone())))
                .child(line("Inside it", crate::workspace::REQUIRED_DIRS.join(", ")));
            for (at, field) in Wizard::FIELDS.iter().enumerate() {
                let value = w.fields[at].text.trim();
                if !value.is_empty() {
                    page = page.child(line(crate::game::FIELDS[*field].1, value.to_string()));
                }
            }
            col().w_full().gap(12.0)
                .child(page.child(line("Blocks", w.preset.and_then(|i| s.presets.get(i)).map_or("none".to_string(), |p| format!("{} ({} blocks)", p.name, p.blocks.len())))))
                .child(quiet("Create writes this and opens the project. The project open now stays as it is on disk."))
        }
    };
    let last = w.step + 1 == Wizard::STEPS.len();
    let body = col().w_full().gap(18.0).child(steps)
        .child(col().key("wizard-page").w_full().h(tall(t, 290.0, 230.0, 290.0)).scroll(ScrollSpec { stick_bottom: false }).child(page.pr(14.0)).scroll_bar_styled(bars(t, false)))
        .children(w.error.as_ref().map(|e| words(t, e.clone(), t.danger).key("wizard-error").role("alert")));
    let mut foot = vec![close(t, "Cancel"), gap()];
    foot.extend((w.step > 0).then(|| button(t, "wizard-back", "Back", false, false).on_press(|s: &mut State| s.wizard_step(false))));
    foot.push(button(t, "wizard-next", if last { "Create project" } else { "Next" }, true, false).on_press(|s: &mut State| s.wizard_step(true)));
    Dialog::new("New project", "pad", 800.0).held().open(t, |s: &mut State| s.prompt_cancel(), body, foot)
}

/// The tag editor: every tag of tasks and of files with its count; a tag is renamed (a name
/// another tag has joins the two), recoloured (task tags) or deleted on the second press.
fn tags(s: &State, t: &Theme) -> El {
    let small = |key: String, label: &str, name: String| small_button(t, key, label, &name).h(28.0);
    let line = |files: bool, name: &str, color: i64, count: i64| {
        let id = format!("{}:{name}", if files { "file" } else { "task" });
        let (paint, rename, doom) = (name.to_string(), name.to_string(), name.to_string());
        let uses = format!("{count} {}", match (files, count == 1) {
            (true, true) => "file",
            (true, false) => "files",
            (false, true) => "task",
            (false, false) => "tasks",
        });
        let line = row().key(format!("tag-row:{id}")).w_full().min_h(36.0).px(8.0).gap(8.0).items_center();
        if s.tag_rename.as_ref() == Some(&(files, name.to_string())) {
            let field = boxed_input(t, &s.tag_rename_edit, "tag-rename-field", &format!("New name of {name}"), "new name").autofocus()
                .on_edit(|s: &mut State| &mut s.tag_rename_edit)
                .on_submit(|s: &mut State, _| s.apply_tag_rename());
            return line.child(in_box(t, field).w(0.0).grow(1.0))
                .child(small("tag-rename-ok".to_string(), "OK", "Rename (Return)".to_string()).on_press(|s: &mut State| s.apply_tag_rename()))
                .child(small("tag-rename-cancel".to_string(), "Cancel", "Keep the name".to_string()).on_press(|s: &mut State| s.tag_rename = None));
        }
        let doomed = s.tag_doomed.as_ref() == Some(&(files, name.to_string()));
        let mut chip = tag_chip(t, name, color).key(format!("tag-color:{id}"));
        if !files {
            chip = chip.role("button").label(format!("Change the colour of {name}")).help("Press to change the colour").focusable(true)
                .focus_ring(2.0, 2.0, t.focus).on_press(move |s: &mut State| s.cycle_tag_color(&paint));
        }
        let delete = if doomed { danger_button(t, &format!("tag-delete:{id}"), "Sure?", false).h(28.0).px(10.0) } else { small(format!("tag-delete:{id}"), "Delete", format!("Delete the tag {name}")) };
        line.child(chip)
            .child(text(uses).font(t.small).color(t.muted))
            .child(gap())
            .child(small(format!("tag-rename:{id}"), "Rename", format!("Rename the tag {name}")).on_press(move |s: &mut State| s.start_tag_rename(files, &rename)))
            .child(delete.label(format!("Delete the tag {name}")).on_press(move |s: &mut State| s.delete_tag(files, &doom)))
    };
    let head = |words: &str| el().px(8.0).pt(8.0).pb(4.0).child(caption(t, words, t.muted));
    let none = |line: &str| el().px(8.0).child(words(t, line, t.muted));
    let mut list = col().w_full().child(head("Tags of tasks"));
    if s.tags.is_empty() {
        list = list.child(none("No task has a tag yet."));
    }
    for g in &s.tags {
        list = list.child(line(false, &g.name, g.color, g.tasks));
    }
    list = list.child(head("Tags of files"));
    if s.media_tags.is_empty() {
        list = list.child(none("No file has a tag yet."));
    }
    for (name, count) in &s.media_tags {
        list = list.child(line(true, name, s.file_tag_color(name), *count));
    }
    Dialog::new("Tags", "flag", 600.0).about("Renaming a tag to the name of another one joins the two. Deleting takes the tag off every task or file; the tasks and files stay.")
        .open(t, |s: &mut State| s.prompt_cancel(), well(t, "tags-scroll", tall(t, 300.0, 200.0, 460.0), list), vec![gap(), close(t, "Close")])
}

/// The dialog that picks what the open task or block links to.
fn link(s: &State, t: &Theme) -> El {
    let draft: Option<&Draft> = s.tab.kind().and_then(|kind| s.draft(kind));
    let taken = |id: &str| draft.is_some_and(|d| d.id == id || d.links.iter().any(|l| l.id == id));
    let line = |key: String, kind: &str, art: &str, title: String| pick(t, key, format!("Link to {kind} {title}"), false).role("button")
        .child(sprite(art, 16.0, t.scale))
        .child(el().w(0.0).grow(1.0).min_w(0.0).child(text(title).font(t.body).color(t.text).truncate()))
        .child(text(kind.to_string()).font(t.small).color(t.muted));
    let mut list = col().w_full().gap(1.0);
    let mut any = false;
    if let Some(rel) = s.link_file_candidate().filter(|rel| !draft.is_some_and(|d| d.links.iter().any(|l| l.kind == Kind::File && Path::new(&l.title) == rel))) {
        let file = rel.clone();
        list = list.child(line("pick-file".to_string(), "file", "doc", rel.display().to_string()).on_press(move |s: &mut State| s.link_to(None, Some(file.clone()))));
        any = true;
    }
    let others = s.blocks.iter().map(|b| (&b.id, &b.title, "block", "block"))
        .chain(s.documents.iter().map(|d| (&d.id, &d.title, "document", "gdd")))
        .chain(s.tasks.iter().map(|x| (&x.id, &x.title, "task", "tasks")));
    for (id, title, kind, art) in others {
        if !taken(id) {
            let other = id.clone();
            list = list.child(line(format!("pick:{id}"), kind, art, title.clone()).on_press(move |s: &mut State| s.link_to(Some(other.clone()), None)));
            any = true;
        }
    }
    if !any {
        list = list.child(el().padding(8.0).child(words(t, "Nothing to link to yet. Add a task or a block, or open a file in Project Files.", t.muted)));
    }
    Dialog::new("Link to", "block", 600.0).about("To link a file, open it in Project Files first, then come back.")
        .open(t, |s: &mut State| s.prompt_cancel(), well(t, "pick-scroll", tall(t, 280.0, 200.0, 420.0), list), vec![close(t, "Cancel").autofocus()])
}

/// The pick of a design block to add to the open design document.
fn section(s: &State, t: &Theme) -> El {
    let mut list = col().w_full().gap(1.0);
    for block in &s.blocks {
        let id = block.id.clone();
        list = list.child(pick(t, format!("pick:{}", block.id), format!("Add the block {}", block.title), false).role("button")
            .child(sprite("block", 16.0, t.scale))
            .child(el().w(0.0).grow(1.0).min_w(0.0).child(text(block.title.clone()).font(t.body).color(t.text).truncate()))
            .children((!block.category.is_empty()).then(|| text(block.category.clone()).font(t.small).color(t.muted)))
            .children(super::view::status_tag(t, &block.status))
            .on_press(move |s: &mut State| s.add_section(&id)));
    }
    if s.blocks.is_empty() {
        list = list.child(el().padding(8.0).child(words(t, "No design blocks yet. Add them in Design Library first.", t.muted)));
    }
    Dialog::new("Add a section", "gdd", 600.0).about("The block is added at its newest version.")
        .open(t, |s: &mut State| s.prompt_cancel(), well(t, "pick-scroll", tall(t, 280.0, 200.0, 420.0), list), vec![close(t, "Cancel").autofocus()])
}

/// The stored versions of the open block: a list, the text of the picked one, and Restore.
fn history(s: &State, t: &Theme) -> El {
    let mut list = col().w_full().gap(1.0).role("listbox").label("Versions").focus_group();
    for (i, v) in s.versions.iter().enumerate() {
        // `2026-12-03T10:23:32Z` shown as `2026-12-03 10:23` (UTC).
        let when = v.created_at.get(..16).unwrap_or(&v.created_at).replace('T', " ");
        list = list.child(pick(t, format!("version:{}", v.version), format!("Version {}, {when} UTC", v.version), i == s.version_pick).role("option")
            .child(text(format!("v{}", v.version)).font(t.mono_small).color(t.title))
            .child(el().w(0.0).grow(1.0).min_w(0.0).child(text(when).font(t.body).color(t.text).truncate()))
            .children((i == 0).then(|| text("newest").font(t.small).color(t.muted)))
            .on_press(move |s: &mut State| s.pick_version(i)));
    }
    let picked = s.versions.get(s.version_pick);
    let mut body = col().w_full();
    match picked {
        Some(v) if !v.body_md.is_empty() => {
            for line in v.body_md.lines() {
                // An empty line still takes a row.
                body = body.child(row().w_full().min_h(22.0).items_center().child(words(t, line, t.ink)));
            }
        }
        _ => body = body.child(text("(empty)").font(t.body).color(t.ink_muted)),
    }
    let current = s.block_draft.as_ref().zip(picked).is_some_and(|(d, v)| d.title.text == v.title && d.body.text == v.body_md);
    let h = tall(t, 320.0, 200.0, 520.0);
    let shown = row().w_full().gap(14.0).items_start()
        .child(el().w(250.0).child(well(t, "version-scroll", h, list)))
        .child(col().w(0.0).grow(1.0).min_w(0.0).gap(8.0)
            .child(text(picked.map(|v| v.title.clone()).unwrap_or_default()).key("version-title").font(t.card).color(t.title).truncate())
            .child(paper(t, "version-body".to_string(), h - 30.0, body)));
    Dialog::new("Version history", "log", 900.0).about("Restore fills the editor. Nothing is saved until Save. Times are UTC.")
        .open(t, |s: &mut State| s.prompt_cancel(), shown, vec![close(t, "Close").autofocus(), gap(),
            when(!current, button(t, "version-restore", "Restore", true, false)).on_press(|s: &mut State| s.restore_version())])
}
