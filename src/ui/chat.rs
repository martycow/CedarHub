//! The AI chat beside any page: who is asked, the turns, and the field a message is typed in.

use std::path::Path;

use rune::{Align, El, Key, KeyEvent, ScrollSpec, Tx, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;

use super::icons::{self, icon};
use super::kit::{button, icon_button};
use super::read;
use super::shell;
use super::sprites::sprite;
use super::tasks::check;
use super::theme::{Cut, Theme};
use super::view::{bars, busy};
use crate::ai::Provider;
use crate::app::{Busy, State};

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
        Provider::LmStudio => "LM Studio on this computer".to_string(),
    };
    let goes = text(format!("Send goes to {} ({}{}). Change it in Settings.", provider.label(), to, if model.is_empty() { String::new() } else { format!(", {model}") }))
        .key("chat-destination").font(t.small).color(t.muted).w_full().wrap_anywhere();

    let mut turns = col().w_full().gap(12.0).px(14.0).py(14.0);
    if s.chat.is_empty() {
        turns = turns.child(col().w_full().pt(40.0).gap(12.0).items_center().child(sprite("chat", 48.0, t.scale))
            .child(el().max_w(300.0).child(text("Ask about the design, a task or the open text. The chat is kept only until CedarHub closes, and it cannot change the project.").font(t.body).color(t.muted).align(Align::Center).wrap_anywhere())));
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
            .child(if turn.user { bubble.w_full().cut(t.selected, t.accent.alpha(0.5)) } else { bubble.w_full().cut(t.paper, t.edge) }));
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
    let field = text_input(&s.chat_edit, t.body).key("chat-input").label("Message").color(t.ink).placeholder("Message (Cmd+Return sends)".to_string(), t.ink_muted)
        .w_full().caret(t.accent_hi, t.focus.alpha(0.45))
        .on_edit(|s: &mut State| &mut s.chat_edit)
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
    let foot = col().w_full().padding(14.0).gap(10.0).border_sides([1.0, 0.0, 0.0, 0.0], t.line_dim)
        .child(col().key("chat-input-scroll").w_full().h(92.0).px(10.0).py(8.0).cut(t.paper_inset, if t.dark_paper { t.line_dim } else { t.ink_muted })
            .scroll(ScrollSpec { stick_bottom: false }).child(field).scroll_bar_styled(bars(t, true)))
        .child(row().w_full().gap(10.0).items_center().child(attach).child(send))
        .child(goes);
    col().key("chat").role("group").label("AI chat").w(shell::CHAT).h_full().fill(t.panel).border_sides([0.0, 0.0, 0.0, 1.0], t.line_dim)
        .child(head)
        .child(col().key("chat-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: true }).child(turns).scroll_bar_styled(bars(t, false)))
        .child(foot)
}
