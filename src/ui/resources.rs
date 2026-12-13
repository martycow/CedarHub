//! The Resources page: what the player finds and spends, and where each thing is used.

use rune::{El, ImageFilter, ScrollSpec, SurfaceFit, col, el, row, spacer, text};
use rune_kit::ScrollBar;

use super::kit::{boxed_input, button, caption, choice, empty, in_box, new_button, stars, tag};
use super::shell;
use super::sprites::sprite;
use super::theme::{Cut, Theme};
use super::view::bars;
use crate::app::{Intent, State};
use crate::resources::{about, type_of};
use crate::store::{BLOCK_STATUSES, Block, Kind};

pub fn head(s: &State, t: &Theme) -> Vec<El> {
    let field = boxed_input(t, &s.stock.name, "resource-new", "New resource", "New resource")
        .on_edit(|s: &mut State| &mut s.stock.name)
        .on_submit(|s: &mut State, _| s.add_resource());
    vec![
        in_box(t, field).w(if t.window.0 < 1100.0 { 180.0 } else { 260.0 }),
        new_button(t, "resource-add", "New resource").on_press_tx(|s: &mut State, tx| if s.stock.name.text.trim().is_empty() { tx.focus("resource-new", true) } else { s.add_resource() }),
    ]
}

pub fn page(s: &State, t: &Theme) -> El {
    let all = s.resources().len();
    let mut list = col().key("resources").role("list").label("Resources of the game").w_full().gap(14.0).pb(16.0).pr(12.0);
    if all == 0 {
        let about = if s.root.is_some() { "Ore, wood, oil, coins: what the player finds, carries and spends. A resource is made once here and put on world maps wherever it is found. Its text is a design block of the category Resource." } else { "Choose a project folder first." };
        list = list.child(empty(t, "resources-none", "No resources yet", about, false));
    } else {
        let search = boxed_input(t, &s.stock.query, "resource-search", "Find a resource by its name or text", "Find resource").on_edit(|s: &mut State| &mut s.stock.query);
        let mut line = row().w_full().gap(6.0).items_center().flex_wrap().child(in_box(t, search).w(240.0));
        let types = s.resource_types();
        if !types.is_empty() {
            line = line.child(choice(t, "resource-type:all".to_string(), "All", s.stock.kind.is_none()).on_press(|s: &mut State| s.stock.kind = None));
        }
        for kind in types {
            let pick = kind.clone();
            line = line.child(choice(t, format!("resource-type:{kind}"), &kind, s.stock.kind.as_ref() == Some(&kind)).on_press(move |s: &mut State| s.stock.kind = Some(pick.clone())));
        }
        list = list.child(line);
        let shown = s.shown_resources();
        if shown.is_empty() {
            list = list.child(empty(t, "resources-nothing", "Nothing found", "No resource has these words and this type.", false));
        }
        // As many cards in a row as fit; the last row is filled up, so that all are as wide.
        let across = ((shell::content_width(s, t) - 36.0) / 330.0).floor().max(1.0) as usize;
        for cards in shown.chunks(across) {
            list = list.child(row().w_full().gap(12.0).items_stretch().children(cards.iter().map(|b| card(s, t, b)))
                .children((cards.len()..across).map(|_| el().grow(1.0).w(0.0).min_w(0.0).padding(12.0))));
        }
    }
    col().key("resources-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false))
}

fn card(s: &State, t: &Theme, block: &Block) -> El {
    let (id, open, pick) = (block.id.clone(), block.id.clone(), block.id.clone());
    let frame = el().key(format!("resource-picture:{id}")).role("button").label(format!("Picture of {}", block.title)).help("Pick a picture of the project for this resource").focusable(true)
        .size(72.0, 72.0).center().cut(t.bar, t.line_dim).hot(t).focus_ring(2.0, 2.0, t.focus).on_press(move |s: &mut State| s.ask_resource_picture(&pick));
    let picture = s.block_picture(&id).and_then(|rel| s.thumb(rel, t.scale).map(|image| (rel, image)));
    let frame = match picture {
        Some((rel, image)) => frame.child(el().size(68.0, 68.0).pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear)).children(stars(t, s.stars(rel))),
        None => frame.child(sprite("resource", 48.0, t.scale)),
    };
    let status = BLOCK_STATUSES.iter().find(|(value, _)| *value == block.status).map_or("", |(_, name)| *name);
    let words = about(&block.body_md);
    let name = col().key(format!("resource:{id}")).role("button").label(format!("Open {}", block.title)).help("Open its text in Blocks").focusable(true).grow(1.0).w(0.0).min_w(0.0).gap(4.0).focus_ring(2.0, 2.0, t.focus)
        .child(text(block.title.clone()).font(t.heading).color(t.title).w_full().wrap_anywhere().max_lines(2))
        .child(row().gap(6.0).items_center().flex_wrap().children(type_of(&block.body_md).map(|kind| tag(t, &kind, t.paper_violet))).child(text(status).font(t.small).color(t.muted)))
        .child(text(if words.is_empty() { "No description yet".to_string() } else { words }).font(t.body).color(t.muted).w_full().wrap_anywhere().max_lines(3))
        .on_press_tx(move |s: &mut State, tx| {
            s.set_tab(crate::app::Tab::Blocks);
            s.request(Intent::Record(Kind::Block, open.clone()), tx);
        });
    let uses: Vec<_> = s.stock.uses.iter().filter(|u| u.block == id).cloned().collect();
    let named = s.resource_named(&id);
    let mut used = row().key(format!("resource-uses:{id}")).role("list").label("Where it is used").w_full().gap(6.0).items_center().flex_wrap();
    for (n, at) in uses.iter().enumerate() {
        let go = at.clone();
        used = used.child(choice(t, format!("resource-use:{id}:{n}"), &if at.count > 1 { format!("{} x{}", at.title, at.count) } else { at.title.clone() }, false).role("link").max_w(220.0).help("Open the map where it is").on_press(move |s: &mut State| s.open_use(&go)));
    }
    for (n, from) in named.iter().take(6).enumerate() {
        let (Some(title), go) = (s.ref_title(from), from.clone()) else { continue };
        used = used.child(choice(t, format!("resource-named:{id}:{n}"), &format!("[[ ]] {title}"), false).role("link").max_w(220.0).help("Open the text that names it").on_press_tx(move |s: &mut State, tx| s.go(&go, tx)));
    }
    if uses.is_empty() && named.is_empty() {
        used = used.child(text("Nowhere yet").key(format!("resource-unused:{id}")).font(t.small).color(t.muted));
    }
    col().key(format!("resource-card:{id}")).role("listitem").label(block.title.clone()).grow(1.0).w(0.0).min_w(0.0).padding(12.0).gap(10.0).cut(t.panel, t.line_dim)
        .child(row().w_full().gap(12.0).items_start().child(frame).child(name))
        .child(spacer())
        .child(row().w_full().gap(8.0).items_center().child(caption(t, "Used in", t.muted)).child(spacer()).child({
            let put = id.clone();
            button(t, &format!("resource-put:{id}"), "+ Map", false, false).h(28.0).px(10.0).help("Put it on the world map opened last").on_press(move |s: &mut State| s.resource_to_map(&put))
        }))
        .child(used)
}
