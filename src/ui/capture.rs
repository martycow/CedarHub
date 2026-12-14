//! The dialog of quick capture.

use rune::{El, col, row, text, text_input};

use super::dialog::{Dialog, close, gap, words};
use super::kit::{button, choice, in_box, toggle};
use super::theme::Theme;
use crate::app::State;
use crate::capture::What;

pub fn dialog(s: &State, t: &Theme) -> El {
    let c = &s.capture;
    let mut kinds = row().role("radiogroup").label("What it is").focus_group().gap(6.0).items_center().flex_wrap();
    for what in What::ALL {
        kinds = kinds.child(choice(t, format!("capture:{}", what.id()), what.label(), c.what == what).on_press_tx(move |s: &mut State, tx| {
            s.capture.what = what;
            tx.focus("capture-text", false);
        }));
    }
    let field = text_input(&c.text, t.read).key("capture-text").label(c.what.label()).color(t.ink).placeholder(c.what.hint().to_string(), t.ink_muted)
        .w_full().min_h(120.0).caret(t.accent_hi, t.focus.alpha(0.45)).autofocus().on_edit(|s: &mut State| &mut s.capture.text);
    let body = col().w_full().gap(12.0).child(kinds).child(in_box(t, field).w_full())
        .children(c.error.as_ref().map(|e| words(t, e.clone(), t.danger).key("capture-error").role("alert")))
        .child(words(t, c.what.place(), t.muted).key("capture-place"))
        .children(s.capture_about().map(|(_, title)| row().w_full().child(toggle(t, "capture-tie".to_string(), &format!("Link to {title}"), c.tie).max_w(560.0).on_press(|s: &mut State| s.capture.tie = !s.capture.tie))));
    Dialog::new("Quick note", "concepts", 640.0).held().open(t, |s: &mut State| s.prompt_cancel(), body, vec![
        close(t, "Cancel").help("What is typed stays here until CedarHub closes"), gap(),
        text("Cmd+Return keeps it").font(t.small).color(t.muted),
        button(t, "capture-open", "Keep and open", false, false).on_press_tx(|s: &mut State, tx| s.capture_keep(true, tx)),
        button(t, "capture-keep", "Keep", true, false).on_press_tx(|s: &mut State, tx| s.capture_keep(false, tx)),
    ])
}
