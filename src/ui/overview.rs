//! The Overview tab: the project's banner, what to do next, what the game is, its screenshots
//! taking turns, and the numbers of the project.

use rune_kit::ScrollBar;
use rune::{Color, Curve, Easing, El, ImageFilter, ScrollSpec, SurfaceFit, Transition, col, el, row, spacer, text, text_input};

use super::icons::{self, icon};
use super::kit::{button, choice, divider, empty, icon_button};
use super::sprites::{self, sprite};
use super::theme::{Cut, Theme};
use super::view::{bars, path_key, share_bar};
use crate::app::{GamePage, Intent, State, Tab};
use crate::store::Kind;

/// The colours of the four statuses of a task, in their order.
pub fn status_colors(t: &Theme) -> [Color; 4] {
    [t.muted, t.info, t.warn, t.good]
}

/// `2026-12-10` as `Dec 10`, with the year when it is not this one.
pub fn short_date(date: &str, today: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut parts = date.split('-');
    let (Some(year), Some(month), Some(day)) = (parts.next(), parts.next().and_then(|m| m.parse::<usize>().ok()), parts.next().and_then(|d| d.parse::<u32>().ok())) else { return date.to_string() };
    let Some(month) = MONTHS.get(month.wrapping_sub(1)) else { return date.to_string() };
    if today.starts_with(year) { format!("{month} {day}") } else { format!("{month} {day}, {year}") }
}

/// A due date with its clock; late ones say so in words too.
pub fn due(t: &Theme, date: &str, today: &str, done: bool) -> El {
    let late = !done && date < today;
    let color = if late { t.danger } else { t.muted };
    row().gap(5.0).items_center().help(if late { format!("Overdue: {date}") } else { format!("Due {date}") })
        .child(icon(icons::CLOCK, (7.0, 7.0), 1.5, color))
        .child(text(format!("{}{}", short_date(date, today), if late { " late" } else { "" })).font(t.small).color(color))
}

/// A card of the page: its title, what stands at the right of it, its content.
fn card(t: &Theme, key: &str, title: &str, side: Option<El>, body: El) -> El {
    col().key(format!("game-{key}")).role("group").label(title.to_string()).w_full().px(18.0).pt(12.0).pb(16.0).gap(12.0).cut(t.panel, t.line_dim)
        .child(row().w_full().min_h(34.0).gap(10.0).items_center()
            .child(text(title.to_string()).font(t.card).color(t.title))
            .child(spacer())
            .children(side))
        .child(body)
}

fn rule(t: &Theme) -> El {
    el().w_full().h(1.0).fill(t.line_dim.alpha(0.6))
}

/// A word that leads somewhere.
fn link(t: &Theme, key: &str, label: &str) -> El {
    row().key(key.to_string()).role("link").label(label.to_string()).focusable(true).h(28.0).px(6.0).gap(8.0).items_center()
        .hover_fill(t.selected).focus_ring(2.0, 0.0, t.focus)
        .child(text(label.to_string()).font(t.strong).color(t.accent_hi))
        .child(icon(icons::CHEVRON_RIGHT, (3.0, 5.0), 1.5, t.accent_hi))
}

fn banner(s: &State, t: &Theme, page: &GamePage, width: f32) -> El {
    let name = s.root.as_ref().map(|r| r.name()).unwrap_or_default();
    let tall = if t.window.1 < 760.0 { 150.0 } else { 200.0 };
    let genre: Vec<&str> = page.saved.values[1].split([',', ';', '/', '\n']).map(str::trim).filter(|g| !g.is_empty()).take(4).collect();
    let words = if genre.is_empty() { page.saved.values[0].lines().next().unwrap_or_default().to_string() } else { genre.join("  /  ") };
    let shade = rune::color::hex("#0C0F28").unwrap_or(t.bg);
    let light = rune::color::hex("#F8F5E8").unwrap_or(t.text);
    // The name stands on its shadow, so it reads over any part of the sky.
    let title = el().child(text(name.clone()).a11y_hidden().font(t.display).color(shade).pin(Some(3.0), Some(3.0), None, None))
        .child(text(name).key("game-title").font(t.display).color(light));
    el().key("game-banner").w_full().h(tall).clip_rounded(0.0)
        .child(el().pin(Some(0.0), Some(0.0), None, None).child(sprites::banner(width, tall)))
        .child(col().pin(Some(28.0), Some(26.0), Some(70.0), None).gap(6.0)
            .child(title)
            .children((!words.is_empty()).then(|| row().child(el().px(8.0).py(3.0).fill(shade.alpha(0.55)).child(text(words).key("game-genre").font(t.body).color(light).truncate())))))
        .child(el().pin(None, Some(12.0), Some(12.0), None).child(icon_button(t, "game-edit", "Edit what the game is", icon(icons::PENCIL, (7.0, 7.0), 2.0, t.text), false)
            .on_press(|s: &mut State| s.brief_edit = true)))
}

fn next_up(s: &State, t: &Theme) -> El {
    let mut list = col().w_full();
    let upcoming = s.next_tasks(3);
    if upcoming.is_empty() {
        list = list.child(text("No open tasks.").key("game-next-none").font(t.body).color(t.muted));
    }
    for (i, task) in upcoming.iter().enumerate() {
        let (open, done) = (task.id.clone(), task.id.clone());
        let parent = task.parent.as_ref().and_then(|id| s.tasks.iter().find(|p| &p.id == id)).map(|p| p.title.clone());
        let mut about = row().gap(8.0).items_center().child(text(format!("#{}", task.number)).font(t.mono_small).color(t.muted));
        if let Some(parent) = parent.or_else(|| task.tags.first().cloned()) {
            about = about.child(text(parent).font(t.small).color(t.violet).truncate());
        }
        list = list.child(rule(t)).child(row().w_full().gap(10.0).items_center()
            .child(el().key(format!("game-done:{}", i + 1)).role("checkbox").label(format!("Mark {} done", task.title)).help("Mark done").focusable(true)
                .size(20.0, 20.0).cut(t.bg, t.line).hot(t).focus_ring(2.0, 2.0, t.focus)
                .on_press(move |s: &mut State| s.set_status(Kind::Task, &done, "done")))
            .child(row().key(format!("game-next:{}", i + 1)).role("button").label(format!("Open the task {}", task.title)).focusable(true)
                .grow(1.0).min_w(0.0).min_h(56.0).px(8.0).gap(12.0).items_center().hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
                .on_press_tx(move |s: &mut State, tx| {
                    s.set_tab(Tab::Tasks);
                    s.request(Intent::Record(Kind::Task, open.clone()), tx)
                })
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(task.title.clone()).font(t.strong).color(t.text).truncate())
                    .child(about))
                .children((task.priority >= 3).then(|| text("High").font(t.small).color(t.warn)))
                .children(task.due_date.as_deref().map(|d| due(t, d, &s.today, false)))));
    }
    let all = link(t, "game-tasks", "View tasks").on_press(|s: &mut State| s.set_tab(Tab::Tasks));
    card(t, "next", "Next up", Some(all), list)
}

/// What the game is: to be read, or with a field for each of its eight texts.
fn brief(s: &State, t: &Theme, page: &GamePage) -> El {
    let dirty = page.dirty();
    let editing = s.brief_edit || dirty;
    if !editing {
        let edit = icon_button(t, "brief-edit", "Edit the project brief", icon(icons::PENCIL, (7.0, 7.0), 2.0, t.text), false).on_press(|s: &mut State| s.brief_edit = true);
        let filled: Vec<(usize, &str)> = crate::game::FIELDS.iter().enumerate().filter(|(i, _)| !page.saved.values[*i].trim().is_empty()).map(|(i, f)| (i, f.1)).collect();
        if filled.is_empty() {
            return card(t, "brief", "Project brief", Some(edit), col().w_full().gap(12.0)
                .child(text("Nothing is written about the game yet. A pitch, a genre and a few lines about the story also help every AI tool here.").key("brief-empty").font(t.body).color(t.muted).w_full().wrap_anywhere())
                .child(row().child(button(t, "brief-write", "Write the brief", true, false).on_press(|s: &mut State| s.brief_edit = true))));
        }
        let mut lines = col().w_full().gap(10.0);
        for (i, label) in filled {
            let value = text(page.saved.values[i].trim().to_string()).key(format!("brief:{}", crate::game::FIELDS[i].0)).font(t.body).color(t.text).w_full().wrap_anywhere();
            lines = lines.child(if i == 0 { value } else {
                col().w_full().gap(10.0).child(rule(t)).child(row().w_full().gap(12.0).items_start()
                    .child(el().w(104.0).child(text(label.to_string()).font(t.strong).color(t.violet)))
                    .child(el().grow(1.0).w(0.0).min_w(0.0).child(value)))
            });
        }
        return card(t, "brief", "Project brief", Some(edit), lines);
    }
    let mut fields = col().key("game-fields").role("group").label("About the game").w_full().gap(12.0);
    for (i, (id, label, hint)) in crate::game::FIELDS.iter().enumerate() {
        let Some(edit) = page.fields.get(i) else { continue };
        let tall = matches!(*id, "story" | "core_loop" | "setting" | "art_style");
        fields = fields.child(col().w_full().gap(5.0)
            .child(text(label.to_string()).font(t.strong).color(t.text))
            .child(el().w_full().cut(t.bg, t.line_dim).padding(2.0).child(col().key(format!("game-field-scroll:{id}")).w_full().h(if tall { 110.0 } else { 56.0 }).px(10.0).py(6.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(text_input(edit, t.body).key(format!("game-field:{id}")).label(label.to_string()).color(t.text)
                    .placeholder(hint.to_string(), t.muted).w_full().caret(t.accent_hi, t.focus.alpha(0.35))
                    .on_edit(move |s: &mut State| &mut s.game_page.as_mut().expect("the page is open").fields[i]))
                .scroll_bar_styled(bars(t, false)))));
    }
    let tools = row().gap(8.0).items_center()
        .children(dirty.then(|| text("Unsaved").key("game-unsaved").font(t.small).color(t.warn)))
        .child(button(t, "game-revert", if dirty { "Revert" } else { "Close" }, false, false).help("Drop the unsaved edits of the description").on_press(|s: &mut State| s.revert_game()))
        .child(button(t, "game-save", "Save", true, false).disabled(!dirty).opacity(if dirty { 1.0 } else { 0.45 })
            .help("Save the description (Cmd+S)").on_press(|s: &mut State| { s.save_game(); }));
    card(t, "brief", "Project brief", Some(tools), fields)
}

/// Screenshots: three panels; every few seconds each one moves on to the next picture.
fn screenshots(s: &State, t: &Theme, page: &GamePage, scale: f32) -> El {
    let mut shots = row().key("game-shots").role("list").label("Screenshots").w_full().gap(10.0).animated_changes();
    if page.shots.is_empty() {
        shots = shots.child(text("No screenshots yet. Put pictures into the Screenshots folder of the project and they show here, taking turns.").key("game-shots-none").font(t.body).color(t.muted).w_full().wrap_anywhere());
    }
    for panel in 0..GamePage::PANELS {
        let Some(rel) = page.shot(panel) else { continue };
        let label = rel.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let open = rel.clone();
        let picture = match s.shot(rel, scale) {
            Some(image) => el().w_full().h_full().pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear),
            None => el().w_full().h_full().center().child(text("?").font(t.heading).color(t.muted)),
        };
        // The picture is keyed by its file, so a turn mounts the new one and unmounts the old
        // one: both are pinned over the panel and cross while one slides in and one fades out.
        let picture = el().key(path_key(&format!("game-shot:{panel}"), rel)).role("img").label(format!("Screenshot {label}"))
            .pin(Some(4.0), Some(4.0), Some(4.0), Some(4.0))
            .transition(Transition::offset(22.0, 0.0).combined(Transition::opacity()))
            .transition_motion(Curve::tween(0.6, Easing::EASE_OUT), Curve::tween(0.45, Easing::EASE_IN))
            .child(picture);
        shots = shots.child(el().key(format!("game-panel:{panel}")).role("button").label(format!("Open the screenshot {label}")).focusable(true)
            .grow(1.0).w(0.0).min_w(0.0).h(132.0).cut(t.bg, t.line_dim).hot(t).focus_ring(2.0, 2.0, t.focus)
            .on_press_tx(move |s: &mut State, tx| {
                s.set_tab(Tab::Files);
                s.selected = Some(open.clone());
                s.request(Intent::Open(open.clone()), tx);
            })
            .child(picture));
    }
    let note = (!page.shots.is_empty()).then(|| {
        let from = page.shots[0].parent().map(|p| p.display().to_string()).unwrap_or_default();
        text(format!("{} in {from}/", page.shots.len())).key("game-shots-note").font(t.small).color(t.muted)
    });
    card(t, "screens", "Screenshots", note, shots)
}

/// The project's numbers.
fn dashboard(s: &State, t: &Theme) -> [El; 3] {
    let quiet = |n: usize| if n == 0 { t.muted } else { t.text };
    let line = |key: &str, name: &str, value: String, color: Color| row().w_full().gap(12.0).items_center()
        .child(el().grow(1.0).min_w(0.0).child(text(name.to_string()).font(t.body).color(t.muted).truncate()))
        .child(text(value).key(format!("game-stat:{key}")).font(t.strong).color(color));
    let k = crate::stats::tracker(&s.tasks, &s.tags, &s.today);
    let colors = status_colors(t);
    let parts: Vec<(usize, Color)> = k.by_status.iter().enumerate().map(|(i, (_, n))| (*n, colors[i % colors.len()])).collect();
    let mut tasks = col().w_full().gap(8.0)
        .child(row().w_full().gap(8.0).items_end()
            .child(text(k.open.to_string()).key("game-stat:open").font(t.heading).color(t.text))
            .child(el().pb(5.0).child(text("open").font(t.body).color(t.violet)))
            .child(spacer())
            .child(el().pb(5.0).child(text(format!("{} in all", k.total)).font(t.body).color(t.muted))))
        .child(share_bar(t, &parts));
    for (i, (name, n)) in k.by_status.iter().enumerate() {
        tasks = tasks.child(row().w_full().gap(10.0).items_center()
            .child(el().size(12.0, 12.0).fill(colors[i % colors.len()]))
            .child(el().grow(1.0).min_w(0.0).child(text(name.to_string()).font(t.body).color(t.text)))
            .child(text(n.to_string()).font(t.strong).color(quiet(*n))));
    }
    let tasks = tasks.child(rule(t))
        .child(line("overdue", "Overdue", k.overdue.to_string(), if k.overdue == 0 { t.muted } else { t.danger }))
        .child(line("due-soon", "Due in 7 days", k.due_soon.to_string(), quiet(k.due_soon)))
        .child(line("done-7", "Done in 7 days", k.done_7_days.to_string(), quiet(k.done_7_days)));

    let unity = match &s.unity {
        Some(u) => {
            let fact = |key: &str, n: String, word: &str| row().gap(6.0).items_center()
                .child(text(n).key(format!("game-stat:{key}")).font(t.strong).color(t.text)).child(text(word.to_string()).font(t.body).color(t.muted));
            col().w_full().gap(10.0)
                .child(row().gap(10.0).items_center().child(sprite("unity", 24.0, t.scale)).child(text(u.version.clone()).key("game-stat:unity-version").font(t.mono).color(t.text)))
                .child(row().w_full().gap(12.0).flex_wrap().items_center()
                    .child(fact("unity-scenes", u.scenes.to_string(), "scenes")).child(divider(t.line_dim, 14.0))
                    .child(fact("unity-prefabs", u.prefabs.to_string(), "prefabs")).child(divider(t.line_dim, 14.0))
                    .child(fact("unity-scripts", u.scripts.to_string(), "scripts")))
                .child(text(format!("{} files in Assets, {}", u.assets, crate::stats::size(u.bytes))).key("game-stat:unity-assets").font(t.small).color(t.muted))
        }
        None => col().w_full().child(text("No Unity project in this folder.").font(t.body).color(t.muted)),
    };
    let tools = s.unity.as_ref().filter(|_| !s.game_dirs.is_empty()).map(|_| choice(t, "game-unity".to_string(), "Editor tools...", false).role("button")
        .help("Run a tool of the running Unity editor; each run is confirmed first").on_press(|s: &mut State| s.open_unity_editor()));

    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let month = crate::spend::summary(&s.spending, now.saturating_sub(30 * 24 * 3600));
    let (requests, results) = month.iter().fold((0, 0), |(a, b), l| (a + l.requests, b + l.results));
    let documents = s.documents.len();
    let work = col().w_full().gap(8.0)
        .child(line("blocks", "Design blocks", s.blocks.len().to_string(), quiet(s.blocks.len())))
        .child(line("documents", "Design documents", documents.to_string(), quiet(documents)))
        .child(line("inbox", "Waiting in the Inbox", s.proposals.len().to_string(), if s.proposals.is_empty() { t.muted } else { t.accent }))
        .child(line("generated", "Generated in 30 days", format!("{results} of {requests} requests"), quiet(requests as usize)));
    [card(t, "tasks", "Task progress", None, tasks), card(t, "unity", "Unity project", tools, unity), card(t, "work", "Design and concepts", None, work)]
}

fn game_panel(s: &State, t: &Theme, page: &GamePage, scale: f32) -> El {
    let width = super::shell::content_width(s, t) - 12.0;
    let left = [next_up(s, t), brief(s, t, page), screenshots(s, t, page, scale)];
    let right = dashboard(s, t);
    let columns = if width > 760.0 {
        row().w_full().gap(12.0).items_start()
            .child(col().grow(1.35).w(0.0).min_w(0.0).gap(12.0).children(left))
            .child(col().key("game-dashboard").role("group").label("Dashboard").grow(1.0).w(0.0).min_w(0.0).gap(12.0).children(right))
    } else {
        col().w_full().gap(12.0).children(left).child(col().key("game-dashboard").role("group").label("Dashboard").w_full().gap(12.0).children(right))
    };
    let body = col().w_full().pr(12.0).gap(12.0).child(banner(s, t, page, width)).child(columns);
    col().key("game-page").role("group").label("The game").grow(1.0).h_full().min_w(0.0)
        .child(col().key("game-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(body).scroll_bar_styled(bars(t, false)))
}

/// The Overview tab: the project's page, or the two ways to a project when none is open.
pub fn overview_panel(s: &State, t: &Theme, scale: f32) -> El {
    if let Some(page) = &s.game_page {
        return game_panel(s, t, page, scale);
    }
    let inner = col().w_full().grow(1.0).center().gap(16.0)
        .child(empty(t, "overview-none", "No project is open", "Open the folder of a game, or make a new, empty project.", false))
        .child(row().gap(12.0)
            .child(button(t, "overview-choose", "Open a folder", false, false).on_press_tx(|s: &mut State, tx| s.request(Intent::ChooseRoot, tx)))
            .child(button(t, "overview-new", "New project", true, false).on_press_tx(|s: &mut State, tx| s.request(Intent::NewProject, tx))));
    col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.panel, inner))
}
