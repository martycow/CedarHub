//! The Statistics tab: the tracker, the design texts, the money and the files in numbers. It
//! only reads.

use rune::{Color, El, ScrollSpec, col, el, row, spacer, text};
use rune_kit::ScrollBar;

use super::kit::{button, empty, segment, segments, tag_chip};
use super::overview::status_colors;
use super::shell;
use super::sprites::sprite;
use super::theme::{Cut, Theme};
use super::view::{bars, share_bar, status_color};
use crate::app::{Intent, State, Tab};
use crate::document::Export;
use crate::store::BLOCK_STATUSES;
use crate::{stats, store};

pub fn head(s: &State, t: &Theme) -> Vec<El> {
    let as_of = if s.today.is_empty() { "As of the last refresh".to_string() } else { format!("As of {}", s.today) };
    let mut views = segments(t, "What Stats shows").key("stats-views");
    for (on, id, name) in [(false, "numbers", "Numbers"), (true, "check", "Check")] {
        views = views.child(segment(t, &format!("stats-view:{id}"), name, s.check.shown == on).on_press(move |s: &mut State| s.show_check(on)));
    }
    if s.check.shown {
        return vec![views, button(t, "check-again", "Check again", false, false).help("Look through the project again").on_press(|s: &mut State| s.check_start())];
    }
    vec![
        views,
        text(as_of).font(t.body).color(t.muted).help("Hidden entries (names starting with a dot) and links are not counted."),
        button(t, "stats-refresh", "Refresh", false, false).help("Read the records and count the files again").on_press(|s: &mut State| s.refresh_stats()),
    ]
}

/// One line of a card: a name and its number.
fn stat(t: &Theme, key: &str, name: &str, value: String, color: Color) -> El {
    row().w_full().gap(10.0).items_center()
        .child(el().grow(1.0).min_w(0.0).child(text(name.to_string()).font(t.body).color(t.muted).truncate()))
        .child(text(value).key(format!("stat:{key}")).font(t.strong).color(color))
}

fn rule(t: &Theme) -> El {
    el().w_full().py(3.0).child(el().w_full().h(1.0).fill(t.line_dim.alpha(0.6)))
}

/// One of the large numbers at the top of the page.
fn tile(t: &Theme, key: &str, art: &str, name: &str, value: String, about: String) -> El {
    row().role("group").label(name.to_string()).px(16.0).py(12.0).gap(14.0).items_center().cut(t.panel, t.line_dim)
        .child(sprite(art, 32.0, t.scale))
        .child(col().grow(1.0).min_w(0.0).gap(2.0)
            .child(text(name.to_string()).font(t.small).color(t.muted).truncate())
            .child(text(value).key(format!("stat:{key}")).font(t.display).color(t.title).truncate())
            .child(text(about).font(t.small).color(t.muted).truncate()))
}

/// A card of the page. `rows` tells about how tall it is, to keep the columns even.
struct Card {
    el: El,
    rows: usize,
}

fn card(t: &Theme, key: &str, title: &str, lines: Vec<El>) -> Card {
    let rows = lines.len() + 2;
    let el = col().key(format!("stats-{key}")).role("group").label(title.to_string()).w_full().px(16.0).pt(12.0).pb(14.0).gap(10.0).cut(t.panel, t.line_dim)
        .child(text(title.to_string()).font(t.card).color(t.title))
        .child(col().w_full().gap(6.0).children(lines));
    Card { el, rows }
}

/// The cards in `count` columns: each goes under the shortest one.
fn columns(count: usize, cards: Vec<Card>) -> El {
    let mut stacks: Vec<(usize, Vec<El>)> = (0..count.max(1)).map(|_| (0, Vec::new())).collect();
    for card in cards {
        let low = (0..stacks.len()).min_by_key(|&i| stacks[i].0).unwrap_or(0);
        stacks[low].0 += card.rows;
        stacks[low].1.push(card.el);
    }
    row().w_full().gap(12.0).items_start().children(stacks.into_iter().map(|(_, cards)| col().w(0.0).grow(1.0).min_w(0.0).gap(12.0).children(cards)))
}

/// What generation cost, per provider, for the last 30 days and in all.
fn spending(s: &State, t: &Theme) -> Vec<El> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if s.spending.is_empty() {
        return vec![text("Nothing generated through a paid provider yet. Requests are counted from this version on.").key("spending-none").font(t.body).color(t.muted).w_full().wrap_anywhere()];
    }
    let mut out = Vec::new();
    for (key, title, since) in [("month", "Last 30 days", now.saturating_sub(30 * 24 * 3600)), ("all", "All time", 0)] {
        out.push(text(title).font(t.strong).color(t.muted));
        let lines = crate::spend::summary(&s.spending, since);
        if lines.is_empty() {
            out.push(text("Nothing.").font(t.body).color(t.muted));
        }
        for line in lines {
            out.push(row().key(format!("spending:{key}:{}", line.provider)).w_full().gap(12.0).items_start()
                .child(el().w(0.0).grow(2.0).min_w(0.0).child(text(line.provider.clone()).font(t.strong).color(t.text).truncate()))
                .child(el().w(0.0).grow(3.0).min_w(0.0).child(text(format!("{} requests, {} results", line.requests, line.results)).font(t.body).color(t.text).w_full().wrap_anywhere()))
                .child(el().w(0.0).grow(3.0).min_w(0.0).child(text(line.cost()).font(t.body).color(if line.reported == 0 { t.muted } else { t.accent_hi }).w_full().wrap_anywhere())));
        }
    }
    out.push(text("Only what a provider itself reports is counted: Leonardo names API credits, OpenAI names tokens, and a provider that names nothing is counted by requests only. CedarHub holds no price list, so nothing here is turned into money; the provider's own billing page has the money.")
        .key("spending-note").font(t.small).color(t.muted).w_full().wrap_anywhere());
    out
}

pub fn page(s: &State, t: &Theme) -> El {
    if s.root.is_none() {
        let inner = col().w_full().grow(1.0).center().child(empty(t, "stats-none", "No project yet", "Choose a project folder first.", false));
        return col().grow(1.0).h_full().min_w(0.0).child(t.frame(t.line_dim, t.panel, inner));
    }
    if s.check.shown {
        return super::check::page(s, t);
    }
    let quiet = |n: usize| if n == 0 { t.muted } else { t.text };
    let alarm = |n: usize| if n == 0 { t.muted } else { t.danger };
    let warn = |n: usize| if n == 0 { t.muted } else { t.warn };
    let count = |key: &str, name: &str, n: usize, color: Color| stat(t, key, name, n.to_string(), color);
    let legend = |key: String, name: &str, value: String, color: Color, ink: Color| row().w_full().gap(8.0).items_center()
        .child(el().size(10.0, 10.0).fill(color))
        .child(el().grow(1.0).min_w(0.0).child(text(name.to_string()).font(t.body).color(t.muted).truncate()))
        .child(text(value).key(format!("stat:{key}")).font(t.strong).color(ink));

    let k = stats::tracker(&s.tasks, &s.tags, &s.today);
    let b = stats::blocks(&s.blocks);
    let f = s.files.clone().unwrap_or_default();

    let colors = status_colors(t);
    let parts: Vec<(usize, Color)> = k.by_status.iter().enumerate().map(|(i, (_, n))| (*n, colors[i % colors.len()])).collect();
    let mut lines = vec![share_bar(t, &parts)];
    lines.extend(k.by_status.iter().enumerate().map(|(i, (name, n))| legend(format!("status-{}", store::TASK_STATUSES[i].0), name, n.to_string(), colors[i % colors.len()], quiet(*n))));
    lines.extend([rule(t), count("overdue", "Overdue", k.overdue, alarm(k.overdue)), count("due-soon", "Due in 7 days", k.due_soon, quiet(k.due_soon)),
        count("high", "High priority, open", k.high_priority, quiet(k.high_priority)), count("no-date", "Open, no due date", k.no_due_date, quiet(k.no_due_date))]);
    let tracker = card(t, "tracker", "Tasks", lines);

    let mut lines = vec![count("done-7", "Done in 7 days", k.done_7_days, quiet(k.done_7_days)), count("done-30", "Done in 30 days", k.done_30_days, quiet(k.done_30_days)),
        count("created-7", "Created in 7 days", k.created_7_days, quiet(k.created_7_days))];
    if let Some((title, day)) = &k.oldest_open {
        lines.extend([rule(t), text("Oldest open task").font(t.small).color(t.muted), text(format!("{title} (since {day})")).key("stat:oldest").font(t.body).color(t.text).w_full().wrap_anywhere()]);
    }
    let pace = card(t, "pace", "Pace", lines);

    let mut lines = Vec::new();
    if k.by_tag.is_empty() {
        lines.push(text("No tags yet.").font(t.body).color(t.muted));
    }
    for (name, color, open, all) in &k.by_tag {
        lines.push(row().w_full().gap(10.0).items_center().child(tag_chip(t, name, *color)).child(spacer())
            .child(text(format!("{open} open / {all}")).key(format!("stat:tag-{name}")).font(t.body).color(quiet(*all))));
    }
    lines.push(count("untagged", "Without a tag", k.untagged, quiet(k.untagged)));
    let tags = card(t, "tags", "Tags", lines);

    let parts: Vec<(usize, Color)> = BLOCK_STATUSES.iter().zip(b.by_status).map(|((status, _), n)| (n, status_color(t, status))).collect();
    let mut lines = vec![share_bar(t, &parts)];
    lines.extend(BLOCK_STATUSES.iter().zip(&parts).map(|((status, name), (n, color))| legend(format!("blocks-{status}"), name, n.to_string(), *color, quiet(*n))));
    lines.extend([rule(t),
        count("blocks", "Blocks", b.total, quiet(b.total)), stat(t, "versions", "Versions stored", b.versions.to_string(), quiet(b.versions as usize)), count("blocks-empty", "Empty blocks", b.empty, warn(b.empty))]);
    if let Some((title, n)) = &b.most_revised {
        lines.push(text(format!("Most revised: {title} (v{n})")).font(t.small).color(t.muted).w_full().wrap_anywhere());
    }
    let blocks = card(t, "blocks", "Design blocks", lines);

    let stale = s.documents.iter().filter(|d| d.stale).count();
    let exports = |state: Export| s.documents.iter().filter(|d| s.export_state(&d.id) == state).count();
    let (current, behind, edited, missing, never) = (exports(Export::Current), exports(Export::Behind), exports(Export::Edited), exports(Export::Missing), exports(Export::Never));
    let documents = card(t, "documents", "GDD and Inbox", vec![
        count("documents", "GDD documents", s.documents.len(), quiet(s.documents.len())), count("stale", "With stale sections", stale, warn(stale)), rule(t),
        count("export-current", "Exports current", current, quiet(current)), count("export-behind", "Exports behind", behind, warn(behind)),
        count("export-edited", "Export file edited", edited, warn(edited)), count("export-missing", "Export file gone", missing, warn(missing)), count("export-never", "Never exported", never, quiet(never)),
        rule(t), count("proposals", "Proposals waiting", s.proposals.len(), warn(s.proposals.len())),
    ]);

    let kinds: Vec<(usize, Color)> = f.kinds.iter().enumerate().map(|(i, (_, _, bytes))| ((*bytes / 1024).max(1) as usize, t.tags[i % t.tags.len()])).collect();
    let mut lines = vec![share_bar(t, &kinds)];
    lines.extend(f.kinds.iter().enumerate().map(|(i, (name, n, bytes))| legend(format!("kind-{name}"), name, format!("{n} / {}", stats::size(*bytes)), t.tags[i % t.tags.len()], t.text)));
    lines.push(stat(t, "empty-files", "Empty files", f.empty.to_string(), warn(f.empty as usize)));
    if f.partial {
        lines.push(text(format!("The project has more than {} entries; the numbers cover the first ones.", stats::MAX_ENTRIES)).font(t.body).color(t.warn).w_full().wrap_anywhere());
    }
    let files = card(t, "files", "Files and assets", lines);

    let mut lines = Vec::new();
    if f.heaviest.is_empty() {
        lines.push(text("No files yet.").font(t.body).color(t.muted));
    }
    for (i, (rel, bytes)) in f.heaviest.iter().enumerate() {
        let (open, name) = (rel.clone(), rel.to_string_lossy().into_owned());
        lines.push(row().key(format!("heavy:{i}")).role("button").label(format!("Open {name}")).help(name.clone()).focusable(true)
            .w_full().h(30.0).px(6.0).gap(10.0).items_center().hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(el().grow(1.0).min_w(0.0).child(text(name).font(t.body).color(t.text).truncate_head()))
            .child(text(stats::size(*bytes)).font(t.strong).color(if i == 0 { t.accent_hi } else { t.muted }))
            .on_press_tx(move |s: &mut State, tx| {
                s.set_tab(Tab::Files);
                s.selected = Some(open.clone());
                s.request(Intent::Open(open.clone()), tx);
            }));
    }
    if let Some((folder, bytes)) = &f.largest_folder {
        lines.extend([rule(t), stat(t, "largest-folder", &format!("Largest folder: {}", folder.to_string_lossy()), stats::size(*bytes), t.text)]);
    }
    let heavy = card(t, "heavy", "Heaviest files", lines);

    let mut cards = vec![tracker, pace, blocks, documents, tags];
    // The Unity project, when the folder holds one.
    if let Some(u) = &s.unity {
        let at = if u.dir.as_os_str().is_empty() { "the project folder".to_string() } else { u.dir.to_string_lossy().into_owned() };
        let n = |key: &str, name: &str, v: u64| stat(t, key, name, v.to_string(), if v == 0 { t.muted } else { t.text });
        let mut lines = vec![
            stat(t, "unity-version", "Editor", u.version.clone(), t.text), stat(t, "unity-folder", "Folder", at, t.text), rule(t),
            n("unity-scenes", "Scenes", u.scenes), n("unity-prefabs", "Prefabs", u.prefabs), n("unity-scripts", "Scripts", u.scripts),
            n("unity-materials", "Materials", u.materials), n("unity-shaders", "Shaders", u.shaders), n("unity-animations", "Animations", u.animations),
            rule(t), stat(t, "unity-assets", "Files in Assets", format!("{} / {}", u.assets, stats::size(u.bytes)), t.text)];
        if u.partial {
            lines.push(text(format!("Assets has more than {} entries; the numbers cover the first ones.", crate::unity::MAX_ENTRIES)).font(t.body).color(t.warn).w_full().wrap_anywhere());
        }
        cards.push(card(t, "unity", "Unity project (read only)", lines));
        let mut lines = vec![text("Build scenes").font(t.small).color(t.muted)];
        if u.build_scenes.is_empty() {
            lines.push(text("None in the build list.").font(t.body).color(t.muted));
        }
        lines.extend(u.build_scenes.iter().enumerate().map(|(i, scene)| text(format!("{i}  {scene}")).font(t.body).color(t.text).w_full().truncate()));
        lines.extend([rule(t), n("unity-packages", "Packages", u.packages.len() as u64)]);
        lines.extend(u.packages.iter().map(|(name, version)| row().w_full().gap(8.0).items_center()
            .child(el().grow(1.0).min_w(0.0).child(text(name.trim_start_matches("com.unity.").to_string()).font(t.body).color(t.muted).truncate()))
            .child(text(version.clone()).font(t.mono_small).color(t.text))));
        cards.push(card(t, "unity-lists", "Unity build and packages", lines));
    }
    cards.extend([files, heavy]);

    let room = shell::content_width(s, t);
    let tiles = [
        tile(t, "open", "tasks", "Open tasks", k.open.to_string(), format!("of {} in all", k.total)),
        tile(t, "words", "gdd", "Words of design", b.words.to_string(), format!("in {} blocks", b.total)),
        tile(t, "bytes", "files", "Size of the project", stats::size(f.bytes), format!("in {} files, {} folders", f.files, f.folders)),
        tile(t, "generations", "concepts", "Generation requests", s.spending.len().to_string(), "to paid providers".to_string()),
    ];
    let per = if room >= 900.0 { 4 } else { 2 };
    let mut tiles = tiles.into_iter().map(|tile| tile.w(0.0).grow(1.0).min_w(0.0));
    let mut top = col().w_full().gap(12.0);
    for _ in 0..4 / per {
        top = top.child(row().w_full().gap(12.0).children(tiles.by_ref().take(per)));
    }
    let count = if room >= 1400.0 { 4 } else if room >= 860.0 { 3 } else { 2 };
    let grid = col().w_full().gap(12.0).pr(10.0).pb(12.0).child(top).child(columns(count, cards)).child(card(t, "spending", "Generation spending", spending(s, t)).el);
    col().key("stats").grow(1.0).h_full().min_w(0.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(grid).scroll_bar_styled(bars(t, false))
}
