//! Settings: six sections, one in view at a time, each setting a line with its name and what
//! it does at the left and its control at the right.

use rune::{Color, El, ScrollSpec, TextEdit, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;

use super::dialog::{pick, scrim, well, words};
use super::kit::*;
use super::sprites::sprite;
use super::theme::{CUSTOM, Cut, FAMILY, NAMES, READ_FAMILY, SKINS, Theme, issues, parse_palette, valid_hex};
use super::view::{bars, busy};
use crate::ai::{KeyState, Provider};
use crate::app::{Busy, FontUse, MediaKey, ModelsState, SettingsPage, State, UpdateState};
use crate::settings::{H1_STEPS, H2_STEPS, Limits, SIZE_STEP, Smoothing, TREE_WIDTH};

fn glyph(page: SettingsPage) -> &'static str {
    match page {
        SettingsPage::Appearance => "media",
        SettingsPage::Editor => "doc",
        SettingsPage::Ai => "chat",
        SettingsPage::Generation => "concepts",
        SettingsPage::Mcp => "code",
        SettingsPage::Data => "files",
        SettingsPage::Updates => "flag",
    }
}

/// The settings dialog. It keeps one size whatever the section holds; a long one scrolls.
pub fn dialog(s: &State, t: &Theme) -> El {
    let page = s.settings_page;
    let narrow = t.window.0 < 1000.0;
    let mut tabs = if narrow { row().flex_wrap().gap(6.0) } else { col().gap(2.0) }
        .key("settings-pages").role("tablist").label("Sections of the settings").focus_group().w_full();
    for p in SettingsPage::ALL {
        let on = p == page;
        let tab = if narrow {
            row().h(34.0).px(10.0).gap(8.0).items_center().cut(if on { t.selected } else { t.bar }, if on { t.accent } else { t.line_dim }).hot(t).focus_ring(2.0, 2.0, t.focus)
        } else {
            pick(t, String::new(), String::new(), on).h(38.0)
        };
        tabs = tabs.child(tab.key(format!("settings-page:{}", p.id())).role("tab").label(p.title().0).checked(on).focusable(true)
            .child(sprite(glyph(p), 16.0, t.scale))
            .child(text(p.title().0).font(if on { t.strong } else { t.body }).color(if on { t.text } else { t.muted }))
            .on_press(move |s: &mut State| s.settings_page = p));
    }
    let content = match page {
        SettingsPage::Appearance => appearance(s, t),
        SettingsPage::Editor => editor(s, t),
        SettingsPage::Ai => ai(s, t),
        SettingsPage::Generation => generation(s, t),
        SettingsPage::Mcp => mcp(s, t),
        SettingsPage::Data => data(s, t),
        SettingsPage::Updates => updates(s, t),
    };
    let version = text(format!("CedarHub {}", crate::VERSION)).key("settings-version").font(t.small).color(t.muted);
    let (name, about) = page.title();
    let body = col().w(0.0).grow(1.0).min_w(0.0).h_full()
        .child(col().w_full().px(20.0).pt(14.0).pb(10.0).gap(4.0)
            .child(text(name).font(t.card).color(t.title))
            .child(words(t, about, t.muted).key("settings-about")))
        .child(col().key("settings-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
            .child(col().key(format!("settings-{}", page.id())).role("group").label(name).w_full().px(20.0).pb(16.0).child(content))
            .scroll_bar_styled(bars(t, false)));
    let head = row().w_full().px(20.0).py(14.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.line_dim)
        .child(sprite("settings", 24.0, t.scale))
        .child(text("Settings").font(t.heading).color(t.title)).child(spacer()).child(version)
        .child(button(t, "settings-close", "Close", true, false).autofocus().on_press(|s: &mut State| s.close_settings()));
    let main = if narrow {
        col().w_full().grow(1.0).min_h(0.0).child(el().w_full().px(20.0).pt(12.0).child(tabs)).child(body.w_full().h(0.0))
    } else {
        row().w_full().grow(1.0).min_h(0.0).child(col().w(210.0).h_full().padding(10.0).fill(t.bar).child(tabs)).child(body)
    };
    let dialog = col().key("settings-dialog").role("dialog").label("Settings").w(1080.0).max_w(t.window.0 - 44.0)
        .h((t.window.1 - 60.0).clamp(400.0, 780.0))
        .modal(true, |s: &mut State| s.close_settings())
        .child(col().w_full().h_full().cut(t.panel, t.line).padding(t.dot()).child(head).child(main));
    scrim(t).key("settings-scrim").center().child(dialog)
}

/// One setting. In a narrow window the control goes under the words.
fn setting(t: &Theme, name: &str, about: &str, control: El) -> El {
    let narrow = t.window.0 < 900.0;
    let said = col().gap(3.0)
        .child(text(name.to_string()).font(t.strong).color(t.text).w_full().wrap_anywhere())
        .children((!about.is_empty()).then(|| text(about.to_string()).font(t.small).color(t.muted).w_full().wrap_anywhere()));
    let line = if narrow { col().gap(8.0).child(said.w_full()).child(control.w_full()) } else { row().gap(24.0).items_start().child(said.w(270.0)).child(col().w(0.0).grow(1.0).min_w(0.0).child(control)) };
    line.w_full().py(14.0).border_sides([1.0, 0.0, 0.0, 0.0], t.line_dim)
}

/// A setting that is on or off.
fn switch(t: &Theme, key: &str, name: &str, on: bool) -> El {
    toggle(t, key.to_string(), if on { "On" } else { "Off" }, on).label(name.to_string())
}

fn stepper(t: &Theme, id: &str, label: &str, steps: u16, limits: Limits, level: u8) -> El {
    let side = |key: String, sign: &str, name: String, on: bool, delta: i32| {
        small_button(t, key, sign, &name).disabled(!on).opacity(if on { 1.0 } else { 0.45 })
            .on_press(move |s: &mut State| s.step_heading(level, delta))
    };
    row().gap(8.0).items_center()
        .child(side(format!("{id}-dec"), "-", format!("Smaller {label}"), steps > limits.min, -1))
        .child(el().w(76.0).center().child(text(format!("{} pt", steps as f32 * SIZE_STEP)).key(format!("{id}-size")).font(t.mono).color(t.text)))
        .child(side(format!("{id}-inc"), "+", format!("Larger {label}"), steps < limits.max, 1))
}

/// The typefaces shown at most; typing narrows the list to the rest.
const FACES_SHOWN: usize = 60;

/// A typeface: the one in use with a sample, and, while it is picked, the list to pick from:
/// the two of CedarHub first, then those installed on this computer, each in its own letters.
fn font_setting(s: &State, t: &Theme, what: FontUse, name: &str, about: &str) -> El {
    let id = match what { FontUse::Window => "ui", FontUse::Text => "text" };
    let open = s.font_pick == Some(what);
    let now = if s.font(what).is_empty() { READ_FAMILY } else { s.font(what) };
    let used = match what { FontUse::Window => t.body, FontUse::Text => t.read };
    let mut out = col().w_full().gap(10.0)
        .child(row().w_full().gap(12.0).items_center()
            .child(button(t, &format!("font:{id}"), if open { "Close the list" } else { "Change..." }, false, false).label(format!("{name}: {now}")).expanded(open).on_press(move |s: &mut State| s.pick_font(what)))
            .child(text(now.to_string()).key(format!("font-now:{id}")).font(t.strong).color(t.text))
            .children((now != READ_FAMILY).then(|| small_button(t, format!("font-reset:{id}"), "Reset", "Back to Inter").on_press_tx(move |s: &mut State, tx| s.set_font(what, "", tx)))))
        .child(text("The lamp burns oil until 06:45. Лампа горит до рассвета: ёж, щука, фонарь.").font(used).color(t.muted).w_full().wrap_anywhere());
    if !open {
        return setting(t, name, about, out);
    }
    let find = text_input(&s.font_find, t.body).key("font-find").label("Find a font").color(t.ink).placeholder("Find a font...", t.ink_muted)
        .single_line().w_full().caret(t.accent_hi, t.focus.alpha(0.45)).on_edit(|s: &mut State| &mut s.font_find).autofocus();
    let words = s.font_find.text.trim().to_lowercase();
    let own = [(READ_FAMILY, true, "comes with CedarHub"), (FAMILY, true, "comes with CedarHub, pixels")];
    let installed = s.faces.iter().flatten().filter(|f| own.iter().all(|(name, ..)| *name != f.name)).map(|f| (f.name.as_str(), f.cyrillic, ""));
    let found: Vec<(&str, bool, &str)> = own.into_iter().chain(installed).filter(|(name, ..)| words.split_whitespace().all(|w| name.to_lowercase().contains(w))).collect();
    let mut list = col().key("font-list").role("listbox").label(name.to_string()).focus_group().w_full().padding(4.0).gap(1.0);
    for (face, cyrillic, note) in found.iter().take(FACES_SHOWN) {
        let (on, pick) = (*face == now, face.to_string());
        let own_letters = rune::TextStyle { family: rune::Family::Named(crate::fonts::lasting(face)), ..t.body };
        list = list.child(row().key(format!("font-pick:{face}")).role("option").label(face.to_string()).checked(on).focusable(true)
            .w_full().h(34.0).px(10.0).gap(10.0).items_center().fill(if on { t.selected } else { t.bar }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(el().size(10.0, 10.0).center().children(on.then(|| el().size(8.0, 8.0).fill(t.accent))))
            .child(el().grow(1.0).min_w(0.0).child(text(face.to_string()).font(own_letters).color(t.text).truncate()))
            .child(text(if *cyrillic { note.to_string() } else { "no Cyrillic".to_string() }).font(t.small).color(if *cyrillic { t.muted } else { t.warn }))
            .on_press_tx(move |s: &mut State, tx| s.set_font(what, &pick, tx)));
    }
    let said = match &s.faces {
        None => "Reading the fonts of this computer...".to_string(),
        Some(_) if found.is_empty() => "No font goes by that.".to_string(),
        Some(_) if found.len() > FACES_SHOWN => format!("{} more: type a part of the name.", found.len() - FACES_SHOWN),
        Some(_) => "A font without Cyrillic shows Russian letters in Inter.".to_string(),
    };
    out = out.child(in_box(t, find).w_full())
        .child(col().key("font-scroll").w_full().h(260.0).cut(t.bar, t.line_dim).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)))
        .child(text(said).key("font-said").font(t.small).color(t.muted).w_full().wrap_anywhere());
    setting(t, name, about, out)
}

fn editor(s: &State, t: &Theme) -> El {
    col().w_full()
        .child(font_setting(s, t, FontUse::Text, "Font of the text", "What is written in the editor and read in its preview. Titles, code and tables keep the pixel font."))
        .child(setting(t, "Text wrap", "Off lets long lines run on, and the editor scrolls sideways.",
            row().child(switch(t, "wrap", "Text wrap", s.settings.text_wrap).on_press(|s: &mut State| s.toggle_wrap()))))
        .child(setting(t, "Heading 1 size", "Lines that start with #.", stepper(t, "h1", "Heading 1 size", s.settings.h1_steps, H1_STEPS, 1)))
        .child(setting(t, "Heading 2 size", "Lines that start with ##.", stepper(t, "h2", "Heading 2 size", s.settings.h2_steps, H2_STEPS, 2)))
}

/// A skin to pick, drawn in its own colours: a small window with its frame, text and accent.
fn skin_card(t: &Theme, look: &Theme, key: String, label: &str, on: bool) -> El {
    let bar = |w: f32, color: Color| el().size(w, 4.0).fill(color);
    col().key(key).role("radio").label(label.to_string()).checked(on).focusable(true).w(118.0).padding(5.0).gap(6.0)
        .cut(if on { t.selected } else { t.bar }, if on { t.accent } else { t.line_dim }).hot(t).focus_ring(2.0, 2.0, t.focus)
        .child(row().w_full().h(46.0).a11y_hidden().fill(look.bg)
            .child(col().w(26.0).h_full().padding(5.0).gap(4.0).fill(look.bar).child(bar(16.0, look.accent_hi)).child(bar(12.0, look.muted)).child(bar(14.0, look.muted)))
            .child(col().grow(1.0).h_full().padding(6.0).gap(4.0)
                .child(bar(34.0, look.title))
                .child(col().w_full().grow(1.0).padding(4.0).gap(3.0).fill(look.paper).child(bar(40.0, look.ink)).child(bar(24.0, look.ink_muted)))))
        .child(row().w_full().px(3.0).pb(2.0).gap(6.0).items_center().child(text(label.to_string()).font(if on { t.strong } else { t.body }).color(t.text)).child(spacer())
            .children(on.then(|| super::icons::icon(super::icons::TICK, (7.0, 5.0), 1.5, t.accent))))
}

fn appearance(s: &State, t: &Theme) -> El {
    let custom = s.skin_is_custom();
    let mut skins = row().key("skins").role("radiogroup").label("Skin").focus_group().w_full().gap(8.0).flex_wrap();
    for skin in &SKINS {
        let on = !custom && super::theme::skin(&s.settings.skin).id == skin.id;
        let id = skin.id;
        skins = skins.child(skin_card(t, &Theme::new(t.scale, id), format!("skin:{id}"), skin.label, on).on_press(move |s: &mut State| s.set_skin(id)));
    }
    // The one skin the user makes: it shows its colours once it exists.
    let made = parse_palette(&s.settings.skin_custom).is_some();
    let look = if made || custom { Theme::of(t.scale, CUSTOM, &s.palette_live()) } else { Theme::of(t.scale, &s.settings.skin, "") };
    skins = skins.child(skin_card(t, &look, "skin:custom".to_string(), "Custom", custom).label("Custom: your own colours")
        .help("Your own skin. The first press copies the skin in use; then every colour can be changed.")
        .opacity(if made || custom { 1.0 } else { 0.7 }).on_press(|s: &mut State| s.set_skin(CUSTOM)));
    let mut modes = segments(t, "Font smoothing").key("smoothing");
    for mode in Smoothing::ALL {
        modes = modes.child(segment(t, &format!("smoothing:{}", mode.id()), mode.label(), s.settings.font_smoothing == mode)
            .on_press_tx(move |s: &mut State, tx| s.set_smoothing(mode, tx)));
    }
    let mut out = col().w_full().child(setting(t, "Skin", "Only the colours change. Custom is your own, made from the skin in use.", skins));
    if custom && s.palette_edits.len() == 22 {
        out = out.child(el().w_full().pb(14.0).child(palette(s, t)));
    }
    out.child(font_setting(s, t, FontUse::Window, "Font of the window", "Labels, lists, buttons and dialogs. Titles, code and numbers keep the pixel font."))
        .child(setting(t, "Font smoothing", "How the edges of letters are drawn. Off keeps the pixel letters sharp.", row().child(modes)))
        .child(setting(t, "List width", "Drag the grip beside a list to change it.",
            text(format!("{} pt ({} to {})", s.settings.tree_width, TREE_WIDTH.min, TREE_WIDTH.max)).font(t.body).color(t.text)))
}

/// The palette of the user's skin: a field per colour. A valid colour shows at once.
fn palette(s: &State, t: &Theme) -> El {
    let live = s.palette_live();
    let colors = parse_palette(&live);
    let mut cells = row().key("palette").role("group").label("Colours of your skin").w_full().gap(8.0).flex_wrap();
    for (i, name) in NAMES.iter().enumerate() {
        let typed = valid_hex(&s.palette_edits[i].text);
        let swatch = match typed.as_deref().and_then(rune::color::hex) {
            Some(color) => el().size(24.0, 24.0).cut(color, t.line),
            None => el().size(24.0, 24.0).center().cut(t.bar, t.danger).child(text("?").font(t.small).color(t.danger)),
        };
        cells = cells.child(row().w(250.0).gap(8.0).items_center()
            .child(swatch.a11y_hidden())
            .child(el().w(0.0).grow(1.0).min_w(0.0).child(text(*name).font(t.body).color(t.text).truncate()))
            .child(in_box(t, boxed_input(t, &s.palette_edits[i], &format!("palette:{i}"), &format!("{name}, as #RRGGBB"), "#RRGGBB")
                .on_edit(move |s: &mut State| &mut s.palette_edits[i])
                .on_submit(|s: &mut State, _| s.palette_keep())).w(96.0)));
    }
    let mut copies = row().key("palette-copies").w_full().gap(6.0).items_center().flex_wrap().child(text("Start again from").font(t.body).color(t.muted));
    for skin in &SKINS {
        let (id, armed) = (skin.id, s.palette_armed == Some(skin.id));
        let label = if armed { format!("Press again: replace with {}", skin.label) } else { skin.label.to_string() };
        copies = copies.child(small_button(t, format!("palette-copy:{id}"), &label, &format!("Replace your colours with those of {}. Takes two presses.", skin.label)).h(28.0)
            .on_press(move |s: &mut State| s.palette_copy(id)));
    }
    let weak = colors.as_ref().map(|c| issues(&c.each_ref().map(String::as_str))).unwrap_or_default();
    let body = col().key("palette-card").w_full().px(14.0).py(12.0).gap(12.0).cut(t.bg, t.line_dim)
        .child(words(t, "Type a colour as #RRGGBB. A valid colour shows at once; Return, another skin or closing Settings keeps it.", t.muted))
        .child(cells)
        .child(copies);
    if weak.is_empty() {
        return body;
    }
    let more = if weak.len() > 4 { format!(" and {} more", weak.len() - 4) } else { String::new() };
    body.child(words(t, format!("Hard to read: {}{more}.", weak.iter().take(4).cloned().collect::<Vec<_>>().join("; ")), t.danger).key("palette-weak"))
}

/// A key: whether one is stored, a field for a new one, Save and Remove.
fn key_field(t: &Theme, id: &str, state: &KeyState, field: El, save: impl Fn(&mut State) + 'static, remove: impl Fn(&mut State) + 'static) -> El {
    let (said, color) = match state {
        KeyState::Stored => (format!("Stored in {}", crate::paths::KEY_STORE_SHORT), t.good),
        KeyState::Missing => ("None stored".to_string(), t.warn),
        KeyState::Failed(e) => (e.clone(), t.danger),
        KeyState::Checking | KeyState::Unknown => ("Checking".to_string(), t.muted),
    };
    col().w_full().gap(8.0)
        .child(row().w_full().gap(8.0).items_center()
            .child(in_box(t, field).w(0.0).grow(1.0))
            .child(button(t, &format!("{id}-save"), "Save key", false, false).on_press(save))
            .child(button(t, &format!("{id}-remove"), "Remove", false, false).on_press(remove)))
        .child(row().w_full().gap(8.0).items_center().child(el().size(8.0, 8.0).fill(color))
            .child(text(said).key(format!("{id}-state")).font(t.small).color(color).w(0.0).grow(1.0).wrap_anywhere()))
}

/// The AI provider: which one, its address or key, its model.
fn ai(s: &State, t: &Theme) -> El {
    let provider = s.settings.ai_provider;
    let mut providers = row().key("ai-provider").role("radiogroup").label("AI provider").focus_group().w_full().gap(6.0).flex_wrap();
    for p in Provider::ALL {
        providers = providers.child(choice(t, format!("provider:{}", p.id()), p.label(), provider == p).h(32.0).px(14.0).on_press(move |s: &mut State| s.set_provider(p)));
    }
    let model_hint = match (provider.default_model(), provider) {
        ("", Provider::ClaudeCode) => "the CLI default",
        ("", _) => "the first model Hermes lists",
        (model, _) => model,
    };
    let note = if provider.service().is_some() {
        format!("The key is kept in {}, never in a file. Text is sent only after you confirm it.", crate::paths::KEY_STORE)
    } else if provider == Provider::ClaudeCode {
        "Uses the claude command installed on this computer and its own sign-in. It runs without tools.".to_string()
    } else {
        "A local model that Hermes Agent runs, such as Qwen4 35B-A3B: the text stays on this computer. Hermes must be open with its local runtime on; its address and key are read from its own folder for each request and kept nowhere else. The first answer takes longer, while the model loads.".to_string()
    };
    let small = |key: &str, line: String, color: Color| text(line).key(key.to_string()).font(t.small).color(color).w_full().wrap_anywhere();
    let mut out = col().w_full()
        .child(setting(t, "Provider", "One answers at a time.", col().w_full().gap(8.0).child(providers).child(small("ai-note", note, t.muted))));
    let mut models = col().w_full().gap(8.0);
    let mut field = row().w_full().gap(8.0).items_center()
        .child(in_box(t, boxed_input(t, &s.model_edit, "ai-model", "Model", model_hint).on_edit(|s: &mut State| &mut s.model_edit)).w(0.0).grow(1.0));
    // The claude command cannot be asked for its models; it takes these names for the latest ones.
    let fixed: Vec<String> = crate::ai::CLAUDE_CODE_MODELS.iter().map(|m| m.to_string()).collect();
    let list = if provider.lists_models() { &s.model_lists[provider.index()] } else { &fixed };
    let (state, color) = match &s.models_state {
        _ if !provider.lists_models() => ("The names the claude command takes for its latest models; press one, or type a full model name.".to_string(), t.muted),
        ModelsState::Loading => ("Asking the provider".to_string(), t.muted),
        ModelsState::Failed(e) => (e.clone(), t.danger),
        ModelsState::Idle if list.is_empty() && provider == Provider::Hermes => ("Not checked yet".to_string(), t.muted),
        ModelsState::Idle if list.is_empty() => ("Not loaded yet".to_string(), t.muted),
        ModelsState::Idle if provider == Provider::Hermes => (format!("Connected. {} listed; press one to use it", list.len()), t.good),
        ModelsState::Idle => (format!("{} listed; press one to use it", list.len()), t.muted),
    };
    if provider.lists_models() {
        field = field.child(button(t, "ai-models-load", if provider == Provider::Hermes { "Check connection" } else if list.is_empty() { "Load models" } else { "Refresh" }, false, false)
            .help("Ask the provider which models it offers. Only the key goes with the request, no project text.")
            .on_press(|s: &mut State| s.load_models()));
    }
    models = models.child(field).child(small("ai-models-state", state, color));
    if !list.is_empty() {
        let current = s.model_edit.text.trim();
        let mut rows = col().w_full().gap(1.0).role("listbox").label("Models").focus_group();
        for id in list {
            let (on, take) = (id == current, id.clone());
            rows = rows.child(pick(t, format!("ai-model-pick:{id}"), id.clone(), on).role("option").min_h(28.0)
                .child(text(id.clone()).font(t.body).color(if on { t.text } else { t.muted }).truncate())
                .on_press(move |s: &mut State| s.pick_model(&take)));
        }
        models = models.child(well(t, "ai-models", 190.0, rows));
    }
    if provider.service().is_some() {
        let field = boxed_input(t, &s.key_edit, "ai-key", "New API key", "paste a new key").secure()
            .on_edit(|s: &mut State| &mut s.key_edit)
            .on_submit(|s: &mut State, _| s.save_key());
        out = out.child(setting(t, "API key", "From the provider's own site. A new one replaces the old.", key_field(t, "ai-key", &s.key_state, field, |s: &mut State| s.save_key(), |s: &mut State| s.remove_key())));
    }
    out.child(setting(t, "Model", "Empty takes the default shown in the field.", models))
}

/// The keys of the media providers and the commands of the Blender and Unity servers.
fn generation(s: &State, t: &Theme) -> El {
    let mut out = col().w_full();
    for key in MediaKey::ALL {
        let slot = &s.media_keys[key.index()];
        let field = boxed_input(t, &slot.edit, key.id(), &format!("New: {}", key.title()), "paste a new key").secure()
            .on_edit(move |s: &mut State| &mut s.media_keys[key.index()].edit)
            .on_submit(move |s: &mut State, _| s.save_media_key(key));
        out = out.child(setting(t, key.title(), key.about(), key_field(t, key.id(), &slot.state, field, move |s: &mut State| s.save_media_key(key), move |s: &mut State| s.remove_media_key(key))));
    }
    let command = |edit: &TextEdit, key: &str, name: &str, hint: &str| boxed_input(t, edit, key, name, hint);
    out
        .child(setting(t, "Blender MCP server", "The command that starts it. 3D models are made by the Blender add-on, which holds its own sign-in.",
            in_box(t, command(&s.blender_mcp_edit, "blender-mcp", "Blender MCP server command", crate::blender::MCP_COMMAND).on_edit(|s: &mut State| &mut s.blender_mcp_edit)).w_full()))
        .child(setting(t, "Previews of 3D models", if s.blender.is_some() { "Blender draws a picture of every model once, in the background and without a window. The pictures are kept outside the project." } else { "Needs Blender, which was not found on this computer." },
            row().child(switch(t, "model-previews", "Previews of 3D models by Blender", s.settings.model_previews).on_press(|s: &mut State| s.toggle_model_previews()))))
        .child(setting(t, "Models turn on their tiles", "In Media and in the list of generated files. Blender draws the views of one turn, about three seconds of its work per model, once.",
            row().child(switch(t, "model-turn", "Models turn on their tiles", s.settings.model_turn).on_press(|s: &mut State| s.toggle_model_turn()))))
        .child(setting(t, "Unity MCP relay", "The command that starts it. Empty takes the relay Unity installed.",
            in_box(t, command(&s.unity_mcp_edit, "unity-mcp", "Unity MCP relay command", "the relay Unity installed (~/.unity/relay)").on_edit(|s: &mut State| &mut s.unity_mcp_edit)).w_full()))
        .child(text(format!("OpenAI pictures use the key of the AI provider section. Keys are kept in {}, and a prompt is sent only when you press Send.", crate::paths::KEY_STORE)).font(t.small).color(t.muted).w_full().wrap_anywhere().pt(14.0))
}

/// The MCP server other programs start (`cedarhub --mcp`). The server reads these choices from
/// the settings file at every request.
fn mcp(s: &State, t: &Theme) -> El {
    let (on, propose) = (s.settings.mcp, s.settings.mcp_proposals);
    let note = |line: &str| text(line.to_string()).font(t.small).color(t.muted).w_full().wrap_anywhere();
    let hidden = s.settings.mcp_hidden();
    let tools = crate::mcp::tool_names();
    let group = |key: &str, read: bool| {
        let mut list = row().key(key.to_string()).role("group").label(if read { "Tools that only read" } else { "Tools that propose or ask" }).w_full().flex_wrap();
        for (name, _) in tools.iter().filter(|(_, r)| *r == read) {
            let shown = !hidden.contains(name);
            let pick = name.clone();
            list = list.child(el().w(190.0).child(toggle(t, format!("mcp-tool:{name}"), name, shown).label(format!("The tool {name}")).on_press(move |s: &mut State| s.toggle_mcp_tool(&pick))));
        }
        list
    };
    let both = |control: El, line: El| col().w_full().gap(4.0).child(row().child(control)).child(line);
    let out = col().w_full()
        .child(setting(t, "Server", "An AI client starts it itself; nothing listens on the network.", both(
            switch(t, "mcp-toggle", "MCP server", on).on_press(|s: &mut State| s.toggle_mcp()),
            note(if on { "A client that starts the server gets the tools switched on below." } else { "A client that starts the server gets no tools, and every call is refused." }).key("mcp-state"))))
        .child(setting(t, "Proposals", "Tasks, blocks and notes an AI client suggests.", both(
            switch(t, "mcp-proposals", "Proposals through MCP", propose).on_press(|s: &mut State| s.toggle_mcp_proposals()),
            note(if propose { "A client may leave proposals for the Inbox. Nothing is done before you apply one there." } else { "Read-only, unless the client starts the server with --allow-proposals." }))))
        .child(setting(t, &format!("Tools that only read ({})", tools.iter().filter(|(_, r)| *r).count()), "A client asks for the list when it connects: reconnect it after a change.", group("mcp-tools-read", true)))
        .child(setting(t, &format!("Tools that propose ({})", tools.iter().filter(|(_, r)| !*r).count()), "They work only while proposals are allowed.", group("mcp-tools-write", false)));
    let connect = match (s.mcp_command(), s.mcp_config()) {
        (Some(command), Some(config)) => {
            let line = command.clone();
            col().w_full().gap(8.0)
                .child(el().w_full().px(10.0).py(8.0).cut(t.bg, t.line_dim).child(text(command).key("mcp-command").font(t.mono_small).color(t.text).w_full().wrap_anywhere()))
                .child(row().w_full().gap(8.0).flex_wrap()
                    .child(button(t, "mcp-copy-command", if s.mcp_copied == 1 { "Copied" } else { "Copy command" }, false, false).on_press_tx(move |s: &mut State, tx| { tx.copy(line.clone()); s.mcp_copied = 1; }))
                    .child(button(t, "mcp-copy-config", if s.mcp_copied == 2 { "Copied" } else { "Copy JSON config" }, false, false).on_press_tx(move |s: &mut State, tx| { tx.copy(config.clone()); s.mcp_copied = 2; })))
        }
        _ => note("Choose a project folder to see the command a client starts the server with."),
    };
    out.child(setting(t, "Connect a client", "The command, or the entry of its settings file, for this project.", connect))
}

/// The version, looking for newer ones, and the repository they come from.
/// The copies of the project database, and text an earlier run left unsaved.
fn data(s: &State, t: &Theme) -> El {
    let Some(root) = &s.root else {
        return words(t, "Open a project to see its data.", t.muted).key("data-none");
    };
    let kept = crate::store::Store::path(root);
    let place = s.copies_place().map(|p| p.display().to_string()).unwrap_or_default();
    let mut out = col().w_full()
        .child(setting(t, "Database", "Tasks, blocks, documents, boards, dialogues, tables, texts and music of this project are in this one file.",
            words(t, if s.store.is_some() { kept.display().to_string() } else { "None yet: it is made with the first task or block.".to_string() }, t.text).key("data-file")));
    if !s.safety.found.is_empty() {
        let n = s.safety.found.len();
        out = out.child(setting(t, "Unsaved text", "Typed before CedarHub stopped without closing.",
            row().child(button(t, "data-unsaved", &if n == 1 { "Look at 1 text...".to_string() } else { format!("Look at {n} texts...") }, true, false).on_press(|s: &mut State| s.ask_recover()))));
    }
    let busy = s.safety.working();
    let now = col().w_full().gap(8.0)
        .child(row().gap(12.0).items_center()
            .child(button(t, "backup-now", if busy { "Copying..." } else { "Back up now" }, true, false).disabled(busy || s.store.is_none()).opacity(if s.store.is_none() { 0.45 } else { 1.0 }).on_press(|s: &mut State| s.backup_now())))
        .child(words(t, format!("In {place}"), t.muted).key("backup-place"));
    out = out.child(setting(t, "Copies", "Made by itself when the data changed, at most every four hours, and before every upgrade and restore. Old ones thin out: one a day for two weeks, then one a week for half a year.", now));
    if s.safety.copies.is_empty() {
        return out.child(words(t, "No copies yet.", t.muted).key("backup-none").py(14.0));
    }
    let mut list = col().key("backup-list").role("list").label("Copies of the database").w_full();
    for c in &s.safety.copies {
        let (path, name) = (c.backup.path.clone(), c.backup.path.file_name().unwrap_or_default().to_string_lossy().into_owned());
        let (said, color) = match &c.holds { Ok(holds) => (holds.clone(), t.muted), Err(e) => (e.clone(), t.danger) };
        list = list.child(row().key(format!("backup:{name}")).role("listitem").w_full().gap(14.0).py(8.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], t.line_dim)
            .child(el().w(176.0).child(text(c.when.clone()).font(t.mono).color(t.text)))
            .child(col().w(0.0).grow(1.0).min_w(0.0).gap(2.0)
                .child(text(c.backup.why.label()).font(t.body).color(t.text))
                .child(text(format!("{said} - {}", crate::stats::size(c.backup.bytes))).font(t.small).color(color).w_full().wrap_anywhere()))
            .children(c.holds.is_ok().then(|| small_button(t, format!("backup-restore:{name}"), "Restore...", &format!("Restore the copy of {}", c.when)).on_press(move |s: &mut State| s.ask_restore(&path)))));
    }
    out.child(list)
}

fn updates(s: &State, t: &Theme) -> El {
    let repo = match &s.update_repo {
        Ok(repo) => words(t, repo.display().to_string(), t.text).key("update-repo"),
        Err(e) => words(t, e.clone(), t.danger).key("update-repo-missing"),
    };
    let mut out = col().w_full()
        .child(setting(t, "Installed", "The version and the commit of this build.", text(format!("CedarHub {}", crate::VERSION)).font(t.body).color(t.text)))
        .child(setting(t, "Newer versions", "Looking only counts new commits. Installing asks first.", update_row(s, t)));
    if s.update_dest.is_some() {
        out = out.child(setting(t, "Look at start", "Counts the new commits once when CedarHub starts.",
            row().child(switch(t, "update-auto", "Look for updates when CedarHub starts", s.settings.update_check).on_press(|s: &mut State| s.toggle_update_check()))));
    }
    out.child(setting(t, "Repository", "Updates are built from this folder. When it is moved, CedarHub looks for it in the usual places; if it is somewhere else, choose it here.",
        col().w_full().gap(8.0).child(repo)
            .child(row().child(button(t, "update-repo-choose", "Choose repository...", false, false).on_press_tx(|s: &mut State, tx| s.ask_update_repo(tx))))))
}

/// Looking for new commits and updating the installed app.
fn update_row(s: &State, t: &Theme) -> El {
    let installed = s.update_dest.is_some();
    let said = |line: String, color: Color| words(t, line, color).key("update-state");
    let working = |line: &str| busy(s, t, "update-busy", Busy::Update, line, "", t.title);
    let check = || button(t, "update-check", "Check for updates", false, false)
        .help("Fetches the commits of the repository named below and counts the new ones. Nothing is built or installed.")
        .on_press(|s: &mut State| s.check_update());
    let mut presses = row().gap(8.0).flex_wrap();
    let state = match &s.update {
        UpdateState::Idle => { presses = presses.child(check()); said("Not looked for yet.".to_string(), t.muted) }
        UpdateState::Checking => working("Looking for new commits."),
        UpdateState::UpToDate => { presses = presses.child(check()); said("This is the newest build.".to_string(), t.good) }
        UpdateState::Found(found) => {
            presses = presses.child(check()).children(installed.then(|| button(t, "update-install", "Update...", true, false).help("Asks first, then takes the new commits, builds and replaces the installed app.").on_press(|s: &mut State| s.ask_update())));
            let more = if found.behind as usize > found.subjects.len() { " ..." } else { "" };
            said(format!("{} new commit(s): {}{more}", found.behind, found.subjects.join("; ")), t.text)
        }
        UpdateState::Installing => working("Taking the new commits, building and installing. A release build takes a few minutes."),
        UpdateState::Installed(lines) => said(format!("Updated. Quit CedarHub and open it again to use the new build (MCP clients too). {lines}"), t.accent_hi),
        UpdateState::Failed(e) => { presses = presses.child(check()); said(e.clone(), t.danger) }
    };
    let aside = (!installed && s.update != UpdateState::Checking).then(|| text("This CedarHub runs from the repository, not as an installed app, so there is nothing to replace: take new commits with git pull.").key("update-not-installed").font(t.small).color(t.muted).w_full().wrap_anywhere());
    col().key("update-row").w_full().gap(8.0).child(state).child(presses).children(aside)
}
