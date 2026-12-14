//! What stands around every screen: the top bar, the sidebar, the head of a page.

use rune::{Align, Cursor, Drag, El, Key, KeyEvent, Phase, SurfaceFit, Tx, col, el, row, spacer, text};

use rune_kit::ScrollBar;

use super::icons::{self, icon};
use super::kit::{Item, caption, keycap, menu};
use super::sprites::{self, sprite};
use super::theme::{Cut, Theme};
use super::view::bars;
use crate::app::{Busy, Intent, State, Tab};

const ICONS: u16 = 60;
const MIN_LABELS: u16 = 190;
const DEFAULT_WIDTH: u16 = 220;
const MAX_WIDTH: u16 = 420;
/// The width of the chat panel.
pub const CHAT: f32 = 400.0;
/// A window narrower than this starts with the sidebar folded.
const ROOMY: f32 = 1180.0;

/// The picture of a section.
pub fn glyph(tab: Tab) -> &'static str {
    match tab {
        Tab::Overview => "overview",
        Tab::Tasks => "tasks",
        Tab::Inbox => "inbox",
        Tab::Files => "files",
        Tab::Blocks => "blocks",
        Tab::Boards => "boards",
        Tab::Maps => "maps",
        Tab::Resources => "resource",
        Tab::Documents => "gdd",
        Tab::Dialogues => "dialogues",
        Tab::Data => "data",
        Tab::Texts => "texts",
        Tab::Music => "music",
        Tab::Media => "media",
        Tab::Log => "log",
        Tab::Stats => "stats",
        Tab::Tools => "tools",
        Tab::Generate => "concepts",
    }
}

fn fit_width(width: f32, window: f32) -> u16 {
    // Keep enough room for the page, even when restoring a wide sidebar on a laptop.
    let limit = (window - 720.0).clamp(MIN_LABELS as f32, MAX_WIDTH as f32);
    if width < ((ICONS + MIN_LABELS) / 2) as f32 { ICONS }
    else { width.round().clamp(MIN_LABELS as f32, limit) as u16 }
}

fn sidebar_width(s: &State, window: f32) -> u16 {
    let default = if window < ROOMY { ICONS } else { DEFAULT_WIDTH };
    fit_width(s.sidebar_drag.or(s.settings.sidebar_width).unwrap_or(default) as f32, window)
}

fn resize_handle(t: &Theme) -> El {
    let window = t.window.0;
    el().key("sidebar-resize").role("separator").label("Resize sidebar")
        .help("Drag or use Left and Right to resize. Drag left for icons only.")
        .focusable(true).focus_ring(2.0, -2.0, t.focus).cursor(Cursor::ResizeColumn)
        .w(10.0).pin(None, Some(0.0), Some(0.0), Some(0.0)).center().hover_fill(t.selected)
        .child(col().gap(4.0).a11y_hidden().children((0..3).map(|_| el().size(4.0, 4.0).fill(t.line_dim))))
        .on_drag(move |s: &mut State, d: &mut Drag, _: &mut Tx| match d.phase {
            Phase::Down => d.data = sidebar_width(s, window) as f32,
            Phase::Move => s.sidebar_drag = Some(fit_width(d.data + d.dx, window)),
            Phase::Up => {
                if let Some(width) = s.sidebar_drag.take().filter(|_| !d.cancelled()) {
                    s.settings.sidebar_width = Some(width);
                    s.persist_settings();
                }
            }
        })
        .on_key(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let width = sidebar_width(s, window);
            let next = match ev.key {
                Key::Left if width <= MIN_LABELS => ICONS,
                Key::Left => (width - 16).max(MIN_LABELS),
                Key::Right if width == ICONS => DEFAULT_WIDTH,
                Key::Right => width + 16,
                _ => return false,
            };
            s.settings.sidebar_width = Some(fit_width(next as f32, window));
            s.persist_settings();
            true
        })
}

/// `inset` is what the macOS window buttons cover at the left of the bar (0 elsewhere).
pub fn top_bar(s: &State, t: &Theme, inset: f32) -> El {
    let narrow = t.window.0 < 1100.0;
    // New commits found: the way to the update is in sight from every screen.
    let update = match &s.update {
        crate::app::UpdateState::Found(found) => Some(row().key("update-chip").role("button").label(format!("Update: {} new commit(s)", found.behind)).focusable(true)
            .help("A newer CedarHub is in the repository. Opens Settings, where the update is started.")
            .h(32.0).px(12.0).gap(8.0).items_center().cut(t.selected, t.accent).hot(t).focus_ring(2.0, 2.0, t.focus)
            .child(el().size(7.0, 7.0).fill(t.accent))
            .child(text("Update").font(t.strong).color(t.text))
            .on_press(|s: &mut State| {
                s.settings_page = crate::app::SettingsPage::Updates;
                s.open_settings();
            })),
        _ => None,
    };
    // A control of the bar: a picture and, where there is room, a word.
    let tool = |key: &'static str, art: &str, label: &str, about: &str, on: bool| {
        row().key(key).role("button").label(label.to_string()).help(about.to_string()).focusable(true)
            .h(34.0).px(9.0).gap(8.0).items_center().cut(if on { t.selected } else { t.bar }, if on { t.accent } else { t.line_dim }).hot(t)
            .focus_ring(2.0, 2.0, t.focus)
            .child(sprite(art, 16.0, t.scale))
            .children((!narrow).then(|| text(label.to_string()).font(t.body).color(t.text)))
    };
    let unity = (!s.game_dirs.is_empty()).then(|| tool("unity-editor", "unity", "Unity", "Run a tool of the running Unity editor through its MCP relay. Each run is confirmed first.", false)
        .on_press(|s: &mut State| s.open_unity_editor()));
    let chat = tool("chat-toggle", "chat", "AI chat", if s.settings.chat_open { "Hide the AI chat" } else { "Show the AI chat beside the work" }, s.settings.chat_open)
        .checked(s.settings.chat_open).on_press(|s: &mut State| s.toggle_chat());
    let note = tool("capture-open-dialog", "concepts", "Note", "Keep an idea, a task, a bug or a decision before it is gone (Cmd+J)", false).on_press(|s: &mut State| s.ask_capture());
    let keys = if cfg!(target_os = "macos") { "Cmd K" } else { "Ctrl K" };
    let search = row().key("palette-open").role("button").label("Search and commands").help("Find a file, a task, a block, a tag or a command (Cmd+K)").focusable(true)
        .w_full().max_w(440.0).h(34.0).px(12.0).gap(10.0).items_center().cut(t.bg, t.line_dim).hot(t).focus_ring(2.0, 2.0, t.focus)
        .child(icon(icons::SEARCH, (8.0, 8.0), 1.5, t.muted))
        .child(el().grow(1.0).min_w(0.0).child(text("Search project...").font(t.body).color(t.muted).truncate()))
        .child(keycap(t, keys))
        .on_press(|s: &mut State| s.ask_palette(false));

    // The search stands in the middle of the window; the logo starts after the window buttons.
    row().key("top-bar").w_full().h(50.0).pl((inset + 14.0).max(16.0)).pr(16.0).gap(14.0).items_center().fill(t.bar)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.bar_line)
        .window_drag()
        .child(row().key("logo").gap(10.0).items_center().grow(1.0).w(0.0)
            .child(el().key("logo-icon").child(icons::logo(if t.scale >= 2.0 { 1.5 } else { 1.0 })))
            .child(text("CedarHub").font(t.heading).color(t.title)))
        .child(row().w((t.window.0 * 0.32).clamp(220.0, 440.0)).child(search))
        .child(row().grow(1.0).w(0.0).gap(8.0).items_center().justify_end()
            .children(working(s, t))
            .children(super::focus::chip(s, t))
            .children(update)
            .children(unity)
            .children(s.root.is_some().then_some(note))
            .child(chat))
}

/// The sign of work in the background: a few cells that move, named by its tooltip.
fn working(s: &State, t: &Theme) -> Option<El> {
    let running = Busy::ALL.iter().filter_map(|b| s.busy(*b)).max()?;
    let cells = (0..4).map(|i| el().size(5.0, 5.0).fill(if s.busy_frame % 4 == i { t.accent_hi } else { t.line_dim }));
    Some(row().key("working").role("status").label("Work in the background").help(format!("Work in the background for {running} s; the line at the bottom names it")).h(32.0).px(8.0).gap(3.0).items_center().children(cells))
}

/// The sections of the project at the left of the window, the project itself at their top.
pub fn sidebar(s: &State, t: &Theme, scale: f32) -> El {
    let width = sidebar_width(s, t.window.0);
    let folded = width == ICONS;
    let mut list = col().key("tabs").role("tablist").label("Sections").focus_group().w_full().gap(2.0);
    for (i, tab) in Tab::ALL.into_iter().enumerate() {
        let name = match tab {
            Tab::Overview => "Project",
            Tab::Blocks => "Game Design",
            Tab::Dialogues => "Production",
            Tab::Tools => "Development",
            _ => {
                list = list.child(section(s, t, tab, folded));
                continue;
            }
        };
        list = list.child(if folded {
            if i == 0 { el().h(2.0) } else { el().w_full().px(12.0).py(if t.window.1 < 740.0 { 2.0 } else { 6.0 }).child(el().w_full().h(1.0).fill(t.bar_line)) }
        } else {
            row().w_full().px(12.0).pt(if i == 0 { 4.0 } else if t.window.1 < 740.0 { 6.0 } else { 12.0 }).pb(if t.window.1 < 740.0 { 2.0 } else { 4.0 })
                .gap(10.0).items_center().child(caption(t, name, t.muted))
                .child(el().grow(1.0).h(1.0).fill(t.bar_line))
        });
        list = list.child(section(s, t, tab, folded));
    }
    let settings = line(t, "settings", "settings", "Settings", s.settings_open, folded).role("button")
        .on_press(|s: &mut State| s.open_settings());
    col().key("sidebar").w(width as f32).h_full().fill(t.bar).px(8.0).pt(10.0).pb(8.0).gap(6.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.bar_line)
        .child(project_card(s, t, folded, scale))
        .child(col().key("sidebar-scroll").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)))
        .child(settings)
        .child(resize_handle(t))
}

/// One line of the sidebar.
fn line(t: &Theme, key: &str, art: &str, name: &str, on: bool, folded: bool) -> El {
    // In a low window the lines stand closer, so as many sections as can be stay in sight.
    let lines = Tab::ALL.len();
    let h = ((t.window.1 - if folded { 226.0 } else { 310.0 }) / lines as f32 - 2.0).floor().clamp(26.0, 36.0);
    let clear = t.bar.alpha(0.0);
    let mut item = row().key(key.to_string()).label(name.to_string()).focusable(true).w_full().h(h).gap(9.0).items_center()
        .cut(if on { t.selected } else { clear }, if on { t.line_dim } else { clear })
        .hover_fill(if on { t.selected } else { t.panel }).focus_ring(2.0, -2.0, t.focus)
        .px(if folded { 4.0 } else { 8.0 })
        .child(el().w(if folded { 34.0 } else { 30.0 }).h(h).center()
            .child(sprite(art, if h >= 32.0 { 24.0 } else { 21.0 }, t.scale)));
    if folded {
        item = item.help(name.to_string());
    } else {
        item = item.child(el().grow(1.0).min_w(0.0).child(text(name.to_string()).font(t.strong).color(if on { t.focus } else { t.text }).truncate()))
            .children(on.then(|| icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 2.0, t.focus)));
    }
    item
}

fn section(s: &State, t: &Theme, tab: Tab, folded: bool) -> El {
    let on = tab == s.tab;
    let mut item = line(t, &format!("tab:{}", tab.id()), glyph(tab), tab.label(), on, folded).role("tab").checked(on)
        .on_press(move |s: &mut State| s.set_tab(tab));
    if tab == Tab::Generate {
        item = item.help("AI pictures, sounds, music and models for concepts and prototypes only, not for the final game");
    }
    // Waiting proposals are counted on the line, so they are seen from any section.
    if tab == Tab::Inbox && !s.proposals.is_empty() {
        let count = el().min_w(20.0).h(20.0).px(5.0).center().cut(t.accent, t.accent)
            .child(text(s.proposals.len().to_string()).key("inbox-count").font(t.mono_small).color(super::kit::on_accent(t)));
        item = item.child(if folded { count.pin(Some(28.0), Some(0.0), None, None) } else { count });
    }
    item
}

/// The project: its picture and its name. A press opens the list of the last projects.
fn project_card(s: &State, t: &Theme, folded: bool, scale: f32) -> El {
    let name = s.root.as_ref().map(|r| r.name());
    let words = name.clone().unwrap_or_else(|| "No project".to_string());
    let side = if folded { 40.0 } else { 44.0 };
    let cover = s.cover().and_then(|rel| s.thumb(rel, scale));
    let picture = match cover {
        Some(image) => el().size(side - 6.0, side - 6.0).clip_rounded(0.0).pixels_fit(image.pixels(), SurfaceFit::Fill).image_filter(rune::ImageFilter::Linear),
        None => el().size(side - 6.0, side - 6.0).center().child(sprite("overview", 32.0, t.scale)),
    };
    let picture = el().size(side, side).center().cut(t.bg, t.line_dim).child(picture);
    let open = s.menu.as_deref() == Some("project");
    let card = row().key("menu:project").role("button").label(format!("Project: {words}")).help("The last projects, another folder, a new project").expanded(open).focusable(true)
        .gap(10.0).items_center().hover_fill(t.panel).focus_ring(2.0, 0.0, t.focus)
        .child(picture)
        .on_press(|s: &mut State| s.toggle_menu("project"));
    if folded {
        return row().w_full().child(card);
    }
    let card = card.grow(1.0).min_w(0.0).h(48.0).pr(6.0)
        .child(el().grow(1.0).min_w(0.0).child(text(words).key("project").font(t.strong).color(t.text).truncate()))
        .child(icon(icons::CHEVRON_DOWN, (5.0, 3.0), 1.5, t.muted));
    row().w_full().pb(4.0).items_center()
        .child(card)
}

/// The menu of the project card.
pub fn project_menu(s: &State, t: &Theme) -> El {
    let mut items = Vec::new();
    let here = s.root.as_ref().map(|r| r.path().to_path_buf());
    let recent: Vec<_> = s.settings.recent.iter().filter(|p| Some(p.as_path()) != here.as_deref()).cloned().collect();
    if !recent.is_empty() {
        items.push(Item::head("Last projects"));
    }
    for (i, path) in recent.into_iter().enumerate() {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let place = path.parent().and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy().into_owned();
        items.push(Item::new(format!("project-recent:{i}"), name, move |s, tx| s.request(Intent::OpenRoot(path.clone()), tx)).note(place));
    }
    items.push(Item::head("Project"));
    items.push(Item::new("project-open", "Open a folder...", |s, tx| s.request(Intent::ChooseRoot, tx)).note(if cfg!(target_os = "macos") { "Cmd O" } else { "Ctrl O" }));
    items.push(Item::new("project-new", "New project...", |s, tx| s.request(Intent::NewProject, tx)));
    menu(t, "project", "Project", Align::Start, items)
}

/// The head of a page: its picture and name, then what can be done here.
pub fn page_head(t: &Theme, tab: Tab, title: &str, actions: Vec<El>) -> El {
    row().key("page-head").w_full().min_h(52.0).px(16.0).py(8.0).gap(12.0).items_center()
        .child(sprite(glyph(tab), 24.0, t.scale))
        .child(text(title.to_string()).key("page-title").font(t.heading).color(t.title))
        .child(spacer())
        .children(actions)
}

/// The strip of forest at the foot of a calm page.
pub fn treeline(t: &Theme) -> El {
    el().w_full().h(60.0).clip_rounded(0.0).a11y_hidden().child(sprites::treeline(t.window.0, t.ridge_rgb[1], t.ridge_rgb[0]))
}

fn room(s: &State, t: &Theme) -> f32 {
    t.window.0 - sidebar_width(s, t.window.0) as f32 - 24.0
}

/// Whether the chat lies over the page: a window too narrow for both keeps the page whole.
pub fn chat_over(s: &State, t: &Theme) -> bool {
    room(s, t) - CHAT < 700.0
}

/// The width a page has: the window without the sidebar, the chat and the margins.
pub fn content_width(s: &State, t: &Theme) -> f32 {
    room(s, t) - if s.settings.chat_open && !chat_over(s, t) { CHAT } else { 0.0 }
}
