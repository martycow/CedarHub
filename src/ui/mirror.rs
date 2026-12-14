//! The dialog that writes design blocks as Markdown files into the project.

use rune::{El, col, el, row, text};

use super::dialog::{Dialog, close, gap, well, when, words};
use super::kit::{button, caption, small_button, toggle};
use super::theme::Theme;
use crate::app::State;
use crate::mirror::{Fate, Row};
use crate::workspace::slashed;

fn line(s: &State, t: &Theme, r: &Row) -> El {
    let name = slashed(r.path.strip_prefix(&s.mirror.plan.dir).unwrap_or(&r.path));
    let over = s.mirror.over.contains(&r.path);
    let (said, color) = match r.fate {
        Fate::Edited if s.mirror_waits(r) => ("edited, waits in the Inbox", t.warn),
        Fate::Edited => ("edited in the repository", t.danger),
        Fate::Taken => ("another file has this name", t.danger),
        Fate::New => ("new", t.good),
        Fate::Update if over => ("the edit is replaced", t.danger),
        Fate::Update => ("updated", t.info),
        Fate::Gone => ("to the Trash", t.warn),
        Fate::Same => ("no change", t.muted),
    };
    let mut out = row().w_full().min_h(30.0).px(6.0).gap(10.0).items_center()
        .child(el().grow(1.0).w(0.0).min_w(0.0).child(text(name.clone()).font(t.body).color(t.text).truncate_head()))
        .child(text(said).font(t.small).color(color));
    if r.fate == Fate::Edited {
        if !s.mirror_waits(r) && s.blocks.iter().any(|b| b.id == r.id) {
            let path = r.path.clone();
            out = out.child(small_button(t, format!("mirror-take:{name}"), "To the Inbox", &format!("Put the edit of {name} into the Inbox")).on_press(move |s: &mut State| s.mirror_take(&path)));
        }
        let path = r.path.clone();
        out = out.child(small_button(t, format!("mirror-over:{name}"), "Replace it", &format!("Replace the edit of {name} with the text of the block")).on_press(move |s: &mut State| s.mirror_over(&path)));
    } else if over {
        let path = r.path.clone();
        out = out.child(small_button(t, format!("mirror-over:{name}"), "Keep the edit", &format!("Keep the edit of {name}")).on_press(move |s: &mut State| s.mirror_over(&path)));
    }
    out
}

pub fn dialog(s: &State, t: &Theme) -> El {
    let plan = &s.mirror.plan;
    let mut groups = row().w_full().flex_wrap().gap(16.0).items_center();
    for g in &plan.groups {
        let name = g.name.clone();
        groups = groups.child(toggle(t, format!("mirror-group:{}", g.name), &format!("{} ({})", g.name, g.full), g.on).on_press(move |s: &mut State| s.mirror_group(&name)));
    }
    let bare: usize = plan.groups.iter().filter(|g| g.on).map(|g| g.bare).sum();
    let mut body = col().w_full().gap(12.0).child(caption(t, "Categories", t.muted)).child(groups);
    body = body.child(well(t, "mirror-files", (t.window.1 - 520.0).clamp(110.0, 340.0), col().role("list").label("Files").w_full().gap(2.0).children(plan.rows.iter().map(|r| line(s, t, r)))));
    if bare > 0 {
        body = body.child(words(t, format!("{bare} blocks hold only headings. They get no file; the page README.md names them."), t.muted).key("mirror-bare"));
    }
    if plan.count(Fate::Edited) > 0 {
        body = body.child(words(t, "Edited files stay as they are until the edit is in the Inbox and applied, or replaced.", t.warn).key("mirror-edited"));
    }
    if !plan.changes() {
        body = body.child(words(t, "There is nothing to write.", t.muted).key("mirror-same"));
    }
    let about = format!("One file for each block goes into {}, so git and agents that see only the repository can read them. Whoever can read the repository can read these files. CedarHub does not commit them.", slashed(&plan.dir));
    let go = button(t, "mirror-write", "Write", true, false).on_press(|s: &mut State| s.mirror_write());
    Dialog::new("Blocks as Markdown files", "blocks", 760.0).about(about).held()
        .open(t, |s: &mut State| s.prompt_cancel(), body, vec![close(t, if plan.changes() { "Cancel" } else { "Close" }).autofocus(), gap(), when(plan.changes(), go)])
}
