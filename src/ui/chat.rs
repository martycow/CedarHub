//! The AI chat beside any page: who is asked, the turns, and the field a message is typed in.

use std::path::Path;

use rune::{Align, El, Key, KeyEvent, ScrollSpec, Tx, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;

use super::icons::{self, icon};
use super::kit::{button, icon_button, toggle};
use super::read;
use super::shell;
use super::sprites::sprite;
use super::tasks::check;
use super::theme::{Cut, Theme};
use super::view::{bars, busy};
use crate::ai::Provider;
use crate::app::{Busy, State};
use crate::chat::TYPED;
use crate::context::{At, Source, Why};

/// The sources shown before "+N" is pressed.
const SHOWN: usize = 6;

/// The sources of a message or of an answer, each with a box that switches it off or on. What
/// belongs to the question stands before what always goes.
fn sources(s: &State, t: &Theme, turn: usize, list: &[Source]) -> El {
    let mut all: Vec<&Source> = list.iter().filter(|s| s.why != Why::Always).collect();
    all.extend(list.iter().filter(|s| s.why == Why::Always));
    let shown = if s.chat_context.open == Some(turn) || all.len() <= SHOWN + 1 { all.len() } else { SHOWN };
    let place = if turn == TYPED { "typed".to_string() } else { turn.to_string() };
    let mut out = row().key(format!("chat-sources:{place}")).role("list").label("What of the project goes along").w_full().gap(6.0).items_center().flex_wrap();
    for (n, source) in all.iter().take(shown).enumerate() {
        let on = !s.chat_context.off.contains(&source.at) || (turn == TYPED && !source.off);
        let (at, to) = (source.at.clone(), source.at.clone());
        let opens = source.at != At::List;
        let about = format!("{}, {}. {}", source.kind, source.why.words(), if opens { "Press to open it." } else { "" });
        let name = el().key(format!("chat-source-open:{place}:{n}")).role(if opens { "link" } else { "text" }).label(source.title.clone()).help(about).focusable(opens).h(22.0).max_w(170.0).center().focus_ring(2.0, 1.0, t.focus)
            .child(text(source.title.clone()).font(t.small).color(if on { t.text } else { t.muted }).truncate());
        let name = if opens { name.hot(t).on_press_tx(move |s: &mut State, tx| s.chat_open_source(&to, tx)) } else { name };
        out = out.child(row().role("listitem").h(26.0).pl(5.0).pr(8.0).gap(6.0).items_center().cut(if on { t.accent.alpha(0.12) } else { t.bar }, if on { t.accent.alpha(0.5) } else { t.line_dim })
            .child(check(t, format!("chat-source:{place}:{n}"), "", on, false).label(format!("Use {}", source.title)).size(14.0, 14.0)
                .help(if on { "Press to leave it out, now and in the next messages" } else { "Left out. Press to let it go along again" })
                .on_press(move |s: &mut State| s.chat_toggle_source(&at)))
            .child(name));
    }
    if shown < all.len() {
        out = out.child(el().key(format!("chat-sources-more:{place}")).role("button").label("Show every source").focusable(true).h(26.0).px(8.0).center().cut(t.bar, t.line_dim).hot(t).focus_ring(2.0, 0.0, t.focus)
            .child(text(format!("+{}", all.len() - shown)).font(t.small).color(t.text))
            .on_press(move |s: &mut State| s.chat_context.open = Some(turn)));
    }
    out
}

/// What can be named after the `@` that is being typed.
fn picks(s: &State, t: &Theme) -> Option<El> {
    let found = s.chat_picks();
    (!found.is_empty()).then(|| col().key("chat-picks").role("listbox").label("Name a thing of the project").w_full().padding(4.0).cut(t.panel, t.line)
        .children(found.into_iter().enumerate().map(|(n, (_, title, kind))| {
            let marked = n == s.chat_context.pick;
            row().key(format!("chat-pick:{n}")).role("option").label(format!("{title}, {kind}")).checked(marked).w_full().h(28.0).px(8.0).gap(8.0).items_center().fill(if marked { t.accent.alpha(0.2) } else { t.panel }).hot(t)
                .child(el().grow(1.0).min_w(0.0).child(text(title).font(t.body).color(t.text).truncate()))
                .child(text(kind).font(t.small).color(t.muted))
                .on_press_tx(move |s: &mut State, tx| { s.chat_take(n); tx.focus("chat-input", true); })
        })))
}

pub fn panel(s: &State, t: &Theme) -> El {
    let provider = s.settings.ai_provider;
    let head = row().w_full().min_h(50.0).pl(16.0).pr(10.0).gap(10.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.line_dim)
        .child(sprite("chat", 16.0, t.scale))
        .child(text("AI chat").font(t.card).color(t.title))
        .child(spacer())
        .child(icon_button(t, "chat-clear", "Forget this chat. It is kept nowhere else.", icon(icons::TRASH, (7.0, 8.0), 1.5, t.text), false).on_press(|s: &mut State| s.chat_clear()))
        .child(icon_button(t, "chat-hide", "Hide the chat; its turns stay until CedarHub closes", icons::art(icons::CROSS, 2.0, t.text), false).on_press(|s: &mut State| s.toggle_chat()));
    let model = s.settings.ai_models[provider.index()].clone();
    let to = match provider {
        Provider::OpenAi => "api.openai.com".to_string(),
        Provider::Claude => "api.anthropic.com".to_string(),
        Provider::ClaudeCode => "the claude command, then Anthropic".to_string(),
        Provider::Hermes => "a model on this computer".to_string(),
    };
    let goes = text(format!("Send goes to {} ({}{}). Change it in Settings.", provider.label(), to, if model.is_empty() { String::new() } else { format!(", {model}") }))
        .key("chat-destination").font(t.small).color(t.muted).w_full().wrap_anywhere();

    let mut turns = col().w_full().gap(12.0).px(14.0).py(14.0);
    if s.chat.is_empty() {
        turns = turns.child(col().w_full().pt(40.0).gap(12.0).items_center().child(sprite("chat", 48.0, t.scale))
            .child(el().max_w(300.0).child(text("Ask about anything in the project: CedarHub finds what the texts say about it and shows what goes along. Type @ to name a block or a file. The chat is kept only until CedarHub closes, and it cannot change the project.").font(t.body).color(t.muted).align(Align::Center).wrap_anywhere())));
    }
    for (i, turn) in s.chat.iter().enumerate() {
        let who = match (turn.user, turn.note.is_empty()) {
            (true, true) => "You".to_string(),
            (true, false) => format!("You, {}", turn.note),
            (false, _) => format!("AI ({})", turn.note),
        };
        let said = if turn.user { text(turn.text.clone()).font(t.body).color(t.text).w_full().wrap_anywhere() } else { read::page(s, t, &turn.text, Path::new("_")) };
        let bubble = col().px(12.0).py(9.0).min_w(0.0).child(said);
        turns = turns.child(col().key(format!("chat-turn:{i}")).w_full().gap(4.0)
            .child(text(who).font(t.small).color(t.muted).w_full().wrap_anywhere())
            .child(if turn.user { bubble.w_full().cut(t.selected, t.accent.alpha(0.5)) } else { bubble.w_full().cut(t.paper, t.edge) })
            .children((!turn.sources.is_empty()).then(|| col().w_full().pt(2.0).gap(4.0).child(text("Sources").font(t.small).color(t.muted)).child(sources(s, t, i, &turn.sources)))));
    }
    if s.chat_differs() {
        turns = turns.child(row().w_full().child(button(t, "chat-again", "Answer again", false, false).h(30.0).help("Ask the last message again with the sources as they are switched now; this answer is replaced").on_press(|s: &mut State| s.chat_again())));
    }
    if s.chat_waiting {
        turns = turns.child(busy(s, t, "chat-waiting", Busy::Chat, "Waiting for the reply", "", t.title));
    }
    if let Some(e) = &s.chat_error {
        turns = turns.child(el().w_full().px(12.0).py(9.0).cut(t.danger.alpha(0.1), t.danger).child(text(e.clone()).key("chat-error").font(t.body).color(t.danger).w_full().wrap_anywhere()));
    }

    let attachment = s.chat_attachment();
    let can_attach = attachment.is_some();
    let on = s.chat_attach && can_attach;
    let attach = row().grow(1.0).min_w(0.0).gap(8.0).items_center().opacity(if can_attach { 1.0 } else { 0.5 })
        .child(check(t, "chat-attach".to_string(), "", on, false).label("Attach what is open").focusable(can_attach).help("The text goes with this one message")
            .on_press(move |s: &mut State| if can_attach { s.chat_attach = !s.chat_attach }))
        .child(el().grow(1.0).min_w(0.0).child(text(match &attachment {
            Some((name, body)) => format!("Attach {name} ({} chars)", body.chars().count()),
            None => "Nothing open to attach".to_string(),
        }).key("chat-attach-label").font(t.body).color(if on { t.text } else { t.muted }).truncate()));
    let field = text_input(&s.chat_edit, t.body).key("chat-input").label("Message").color(t.ink).placeholder("Message (Cmd+Return sends, @ names a thing)".to_string(), t.ink_muted)
        .w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(|s: &mut State| &mut s.chat_edit)
        .on_input_change(|s: &mut State, _| s.chat_look())
        .on_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Enter && ev.mods.cmd {
                s.chat_send();
                return true;
            }
            false
        });
    let send = if s.chat_waiting {
        button(t, "chat-cancel", "Cancel", false, false).help("Stop waiting; the reply is dropped").on_press(|s: &mut State| s.chat_cancel())
    } else {
        button(t, "chat-send", "Send", true, false).help("Send the message to the AI provider (Cmd+Return)").on_press(|s: &mut State| s.chat_send())
    };
    let going: Vec<&Source> = s.chat_context.found.iter().filter(|s| !s.off).collect();
    let size: usize = going.iter().map(|s| s.text.chars().count()).sum();
    let look = row().w_full().gap(8.0).items_center()
        .child(toggle(t, "chat-context".to_string(), "Look in the project", s.settings.chat_context).help("Texts of the project that the message is about go along with it").on_press(|s: &mut State| s.toggle_chat_context()))
        .child(spacer())
        .children((!going.is_empty()).then(|| text(format!("{} texts, {size} chars", going.len())).key("chat-size").font(t.small).color(t.muted)));
    let along = (!s.chat_context.found.is_empty()).then(|| col().key("chat-along").w_full().max_h(128.0).scroll(ScrollSpec { stick_bottom: false }).child(sources(s, t, TYPED, &s.chat_context.found)).scroll_bar_styled(bars(t, false)));
    let foot = col().w_full().padding(14.0).gap(10.0).border_sides([1.0, 0.0, 0.0, 0.0], t.line_dim)
        .child(look)
        .children(along)
        .children(picks(s, t))
        .child(col().key("chat-input-scroll").w_full().h(92.0).px(10.0).py(8.0).cut(t.paper_inset, if t.dark_paper { t.line_dim } else { t.ink_muted })
            .scroll(ScrollSpec { stick_bottom: false }).child(field).scroll_bar_styled(bars(t, true)))
        .child(row().w_full().gap(10.0).items_center().child(attach).child(send))
        .child(goes);
    col().key("chat").role("group").label("AI chat").w(shell::CHAT).h_full().fill(t.panel).border_sides([0.0, 0.0, 0.0, 1.0], t.line_dim)
        .child(head)
        .child(col().key("chat-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: true }).child(turns).scroll_bar_styled(bars(t, false)))
        .child(foot)
}
