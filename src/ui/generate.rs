//! AI Concepts: what can be generated, the form that asks for it, its result, and the files
//! that were kept.

use rune::{Color, El, ImageFilter, ScrollSpec, SurfaceFit, TextEdit, col, el, row, spacer, text, text_input};
use rune_kit::ScrollBar;

use super::dialog::{Dialog, cross, gap};
use super::icons::{self, icon};
use super::kit::{ai_button, boxed_input, button, caption, choice, empty, icon_button, in_box, small_button, tag, toggle};
use super::record::line;
use super::shell;
use super::sprites::sprite;
use super::theme::{Cut, Theme};
use super::view::{bars, busy, path_key};
use crate::app::{Busy, GENERATED_THUMB, GenJob, GenStage, Source, State};
use crate::find::Ref;
use crate::generate::{IMAGE_SIZES, Via, What};
use crate::leonardo;
use crate::store::Kind;

const KINDS: [(What, &str, &str, &str, &str); 4] = [
    (What::Image, "image", "AI image", "Concept art", "media"),
    (What::Model, "model", "AI 3D", "Blender MCP", "cube"),
    (What::Sound, "sound", "AI sound", "ElevenLabs", "sound"),
    (What::Music, "music", "AI music", "ElevenLabs", "note"),
];

/// The colour of the box of a field on a dark or a light skin.
fn box_line(t: &Theme) -> Color {
    if t.dark_paper { t.line_dim } else { t.ink_muted }
}

/// A part of the form: its name, a word beside it, what is in it.
fn part(t: &Theme, title: &str, side: Option<El>, inner: El) -> El {
    col().w_full().px(14.0).pt(10.0).pb(14.0).gap(10.0).cut(t.bg, t.line_dim)
        .child(row().w_full().min_h(26.0).gap(10.0).items_center().child(text(title.to_string()).font(t.card).color(t.title)).child(spacer()).children(side))
        .child(inner)
}

/// What can be generated, and the files kept before.
pub fn list(s: &State, t: &Theme, scale: f32) -> El {
    let start = |&(what, id, name, about, art): &(What, &'static str, &'static str, &'static str, &'static str)| {
        let on = s.gen_job.as_ref().is_some_and(|j| j.what == what);
        row().key(format!("gen-start:{id}")).role("radio").label(format!("{name}. {about}")).checked(on).focusable(true)
            .help("Opens the form. Nothing is sent before Send, and the result is saved only if you keep it.")
            .w(0.0).grow(1.0).min_w(0.0).h(50.0).px(8.0).gap(7.0).items_center().cut(if on { t.selected } else { t.bar }, if on { t.accent } else { t.line_dim }).hot(t).focus_ring(2.0, 2.0, t.focus)
            .child(sprite(art, 24.0, t.scale))
            .child(col().grow(1.0).min_w(0.0)
                .child(text(name).font(t.strong).color(t.text).truncate())
                .child(text(about).font(t.small).color(t.muted).truncate()))
            .on_press(move |s: &mut State| s.ask_generate(what))
    };
    let starts = col().key("gen-kinds").role("radiogroup").label("What to generate").w_full().gap(8.0)
        .child(row().w_full().gap(8.0).children(KINDS[..2].iter().map(start)))
        .child(row().w_full().gap(8.0).children(KINDS[2..].iter().map(start)));
    let dir = crate::workspace::slashed(&s.gen_dir());
    let mut list = col().key("generated").role("list").label("Generated files").w_full().gap(1.0).padding(8.0);
    if s.generated.is_empty() {
        list = list.child(empty(t, "generated-none", "Nothing kept yet", &format!("Results you save appear here, in {dir}/."), false));
    }
    // Files of one prompt stand under its words, said once; a row then says what differs:
    // the number, the format, the size and when it was saved.
    let open = s.asset.as_ref().filter(|_| s.media_view).map(|a| a.rel.clone());
    let mut series = String::new();
    for (at, item) in s.generated.iter().enumerate().take(s.generated_shown) {
        let rel = item.rel.clone();
        let (words, number) = crate::media::series(&item.name);
        if at == 0 || words != series {
            let count = s.generated.iter().filter(|i| crate::media::series(&i.name).0 == words).count();
            list = list.child(row().key(format!("generated-series:{words}")).role("heading").label(format!("{words}, {count} files")).w_full().px(8.0).pt(if at == 0 { 0.0 } else { 10.0 }).pb(4.0).gap(8.0)
                .child(el().grow(1.0).min_w(0.0).child(text(words.clone()).font(t.strong).color(t.text).w_full().wrap_anywhere().max_lines(2)))
                .child(text(count.to_string()).font(t.mono_small).color(t.muted)));
            series = words;
        }
        let on = open.as_deref() == Some(item.rel.as_path());
        let model = (item.kind == crate::media::Kind::Model).then(|| super::media::model_face(s, &item.rel, el().size(GENERATED_THUMB, GENERATED_THUMB).center().fill(t.bar), GENERATED_THUMB, &s.turn_row, scale)).flatten();
        let picture = match (item.kind == crate::media::Kind::Image).then(|| s.thumb(&item.rel, scale)).flatten() {
            _ if model.is_some() => el().children(model),
            Some(image) => el().size(44.0, 44.0).fill(t.bar).pixels_fit(image.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear),
            None => el().size(44.0, 44.0).center().fill(t.bar).child(sprite(match item.kind { crate::media::Kind::Model => "cube", crate::media::Kind::Sound => "note", crate::media::Kind::Video => "film", _ => "media" }, 24.0, t.scale)),
        };
        let picture = el().child(picture).children(super::kit::stars(t, s.stars(&item.rel)));
        let format = item.name.rsplit_once('.').map_or(String::new(), |(_, ext)| ext.to_uppercase());
        let what = format!("No. {}, {format}, {}", number.unwrap_or(1), crate::stats::size(item.bytes));
        let when = s.generated_when.get(at).cloned().unwrap_or_default();
        list = list.child(line(t, on, row().key(path_key("generated", &item.rel)).role("button").label(format!("{}, {}", item.name, item.kind.label())).help(item.name.clone()).focusable(true).checked(on)
            .w_full().h(52.0).px(8.0).gap(10.0).items_center().focus_ring(2.0, -2.0, t.focus)
            .child(picture)
            .child(col().grow(1.0).min_w(0.0).gap(2.0)
                .child(text(what).font(t.body).color(t.text).truncate())
                .child(text(when).font(t.small).color(t.muted).truncate()))
            .on_press_tx(move |s: &mut State, tx| s.open_media(&rel, tx))));
    }
    if s.generated.len() > s.generated_shown {
        list = list.child(row().w_full().pt(6.0).child(button(t, "generated-more", &format!("More ({} left)", s.generated.len() - s.generated_shown), false, false)
            .on_press(|s: &mut State| s.generated_shown += crate::app::MEDIA_PAGE)));
    }
    let saved = row().w_full().px(14.0).py(8.0).gap(8.0).items_center().border_sides([1.0, 0.0, 1.0, 0.0], t.line_dim)
        .child(caption(t, "Saved in", t.muted))
        .child(el().grow(1.0).min_w(0.0).child(text(format!("{dir}/")).key("generated-dir").font(t.body).color(t.text).truncate_head()))
        .child(icon_button(t, "generated-folder", "Pick the project folder new results are saved into", sprite("files", 16.0, t.scale), false).h(28.0).on_press(|s: &mut State| s.ask_gen_dir()));
    let inner = col().w_full().grow(1.0).min_h(0.0)
        .child(col().w_full().padding(14.0).child(starts))
        .child(saved)
        .child(col().key("generated-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)));
    col().key("tree-panel").w(s.settings.tree_width as f32).h_full().child(t.frame(t.line_dim, t.panel, inner))
}

/// The form of a generation, its wait and its result; or a kept file.
pub fn panel(s: &State, t: &Theme) -> El {
    // A saved file is looked at here, next to the list, until Close.
    if let (true, Some(asset)) = (s.media_view, &s.asset) {
        return super::media::asset_panel(s, asset, t);
    }
    let frame = |inner: El| col().grow(1.0).min_w(0.0).h_full().child(t.frame(t.line_dim, t.panel, inner));
    let Some(job) = &s.gen_job else {
        let said = |key: &str, words: &str, color: Color| el().w_full().max_w(560.0).child(text(words.to_string()).key(key.to_string()).font(t.body).color(color).w_full().align(rune::Align::Center).wrap_anywhere());
        let inner = col().w_full().grow(1.0)
            .child(col().w_full().grow(1.0).center().padding(22.0).gap(12.0)
                .child(sprite("concepts", 64.0, t.scale))
                .child(text("Nothing is being generated").key("gen-empty").font(t.heading).color(t.title))
                .child(said("gen-purpose", "For concepts and for checking prototypes only. Nothing made here belongs in the final game: its assets are made by people.", t.accent_hi))
                .child(said("gen-about", "Pick what to generate at the left, write the prompt (or have AI write one from your blocks and reference pictures) and press Send; only then does anything leave this computer. The result becomes a file only when you save it.", t.muted)))
            .child(shell::treeline(t));
        return frame(inner);
    };
    let request = job.request(&s.settings.blender_mcp);
    let (_, _, title, _, art) = KINDS.iter().find(|k| k.0 == job.what).copied().unwrap_or(KINDS[0]);
    let editing = matches!(job.stage, GenStage::Edit | GenStage::Failed(_));
    let head = row().w_full().min_h(56.0).px(16.0).py(8.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.line_dim)
        .child(sprite(art, 24.0, t.scale))
        .child(col().grow(1.0).min_w(0.0).gap(2.0)
            .child(row().gap(12.0).items_center().child(text(title).key("gen-title").font(t.card).color(t.title))
                .child(el().min_w(0.0).child(text(format!("{}, {}", request.provider(), request.model())).key("gen-provider").font(t.body).color(t.text).truncate())))
            .child(text(format!("Goes to {}", request.destination())).key("gen-destination").font(t.small).color(t.muted).truncate()))
        .children(editing.then(|| icon_button(t, "gen-cancel", "Put the form away; what was typed is dropped", icons::art(icons::CROSS, 2.0, t.text), false).on_press(|s: &mut State| s.gen_cancel())));
    frame(col().w_full().grow(1.0).min_h(0.0).child(head).child(match &job.stage {
        GenStage::Edit | GenStage::Failed(_) => form(s, t, job, &request),
        GenStage::Waiting => waiting(s, t, job, &request),
        _ => result(s, t, job, &request),
    }))
}

/// One setting: its name at the left, the choices at the right.
fn group(t: &Theme, name: &str, choices: El) -> El {
    row().w_full().gap(10.0).items_start()
        .child(el().w(82.0).pt(6.0).child(text(name.to_string()).font(t.body).color(t.muted)))
        .child(choices.grow(1.0).min_w(0.0))
}

fn choices(key: &str, label: &str) -> El {
    row().key(key.to_string()).role("radiogroup").label(label.to_string()).gap(6.0).items_center().flex_wrap()
}

/// Where a picture comes from, how the game draws, and what the model is told.
fn image_settings(t: &Theme, job: &GenJob, request: &crate::generate::Request) -> El {
    let pick = |key: String, label: &str, picked: bool| choice(t, key, label, picked);
    let mut sources = choices("gen-via", "Where the picture comes from");
    for source in Via::ALL {
        sources = sources.child(pick(format!("gen-via:{}", source.id()), source.label(), job.via == source).on_press(move |s: &mut State| s.gen_via(source)));
    }
    let mut out = col().w_full().gap(10.0).child(group(t, "Source", sources));
    match job.via {
        Via::OpenAi => {
            let mut sizes = choices("gen-sizes", "Size");
            for (i, size) in IMAGE_SIZES.iter().enumerate() {
                sizes = sizes.child(pick(format!("gen-size:{size}"), size, i == job.size).on_press(move |s: &mut State| s.gen_set(|j| j.size = i)));
            }
            out = out.child(group(t, "Size", sizes));
        }
        Via::Leonardo => {
            let picked = &job.leonardo;
            let model = picked.model();
            let mut models = choices("gen-models", "Model");
            for (i, m) in leonardo::MODELS.iter().enumerate() {
                models = models.child(pick(format!("gen-model:{}", m.id), m.label, i == picked.model).on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.set_model(i))));
            }
            out = out.child(group(t, "Model", models));
            let mut sizes = choices("gen-sizes", "Size");
            let own = picked.custom.is_some();
            let (least, most, step) = leonardo::OWN_SIZE;
            if model.fixed_sizes() {
                // Three sizes per ratio: the ratio is picked first, then how large.
                let scales = leonardo::SCALES.len();
                let (ratio, scale) = (picked.size / scales, picked.size % scales);
                let mut ratios = choices("gen-ratios", "Ratio");
                for (i, name) in model.ratios.iter().enumerate() {
                    ratios = ratios.child(pick(format!("gen-ratio:{name}"), name, i == ratio).on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.size = i * scales + scale)));
                }
                out = out.child(group(t, "Ratio", ratios));
                for (i, name) in leonardo::SCALES.iter().enumerate() {
                    let at = ratio * scales + i;
                    let (w, h) = model.sizes[at];
                    sizes = sizes.child(pick(format!("gen-size:{w}x{h}"), &format!("{name} {w}x{h}"), i == scale).on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.size = at)));
                }
            } else {
                for (i, (w, h)) in model.sizes.iter().enumerate() {
                    sizes = sizes.child(pick(format!("gen-size:{w}x{h}"), &format!("{w}x{h}"), !own && i == picked.size)
                        .on_press(move |s: &mut State| s.gen_set(|j| (j.leonardo.size, j.leonardo.custom) = (i, None))));
                }
                sizes = sizes.child(pick("gen-size:custom".to_string(), "Custom", own)
                    .help(format!("A size of your own: each side from {least} to {most}, in steps of {step}."))
                    .on_press(|s: &mut State| s.gen_custom_size()));
            }
            out = out.child(group(t, "Size", sizes));
            if own {
                let (w, h) = request.leonardo.dimensions();
                let side = |edit: &TextEdit, key: &str, label: &str| boxed_input(t, edit, key, label, "px");
                let sides = row().w_full().gap(8.0).items_center().flex_wrap()
                    .child(in_box(t, side(&job.width, "gen-width", "Width in pixels").on_edit(|s: &mut State| &mut s.gen_job.as_mut().expect("the form is open").width)).w(88.0))
                    .child(text("x").font(t.body).color(t.muted))
                    .child(in_box(t, side(&job.height, "gen-height", "Height in pixels").on_edit(|s: &mut State| &mut s.gen_job.as_mut().expect("the form is open").height)).w(88.0));
                let sent = text(format!("Goes as {w}x{h}. This model takes sides from {least} to {most} in steps of {step}, the longer one at most three times the shorter.")).key("gen-size-sent").font(t.small).color(t.muted).w_full().wrap_anywhere();
                out = out.child(group(t, "Own size", col().w_full().gap(6.0).child(sides).child(sent)));
            }
            // "Default" leaves a setting out of the request, so the model uses its own.
            if !model.levels.is_empty() {
                let mut levels = choices("gen-levels", "Quality").child(pick("gen-level:default".to_string(), "Default", picked.level.is_none()).on_press(|s: &mut State| s.gen_set(|j| j.leonardo.level = None)));
                for (i, level) in model.levels.iter().enumerate() {
                    levels = levels.child(pick(format!("gen-level:{level}"), &capital(level), picked.level == Some(i)).on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.level = Some(i))));
                }
                out = out.child(group(t, "Quality", levels));
            }
            let mut plans = choices("gen-complexities", "Complexity").child(pick("gen-complexity:default".to_string(), "Default", picked.complexity.is_none()).on_press(|s: &mut State| s.gen_set(|j| j.leonardo.complexity = None)));
            for (i, complexity) in leonardo::COMPLEXITY.iter().enumerate() {
                plans = plans.child(pick(format!("gen-complexity:{complexity}"), &capital(complexity), picked.complexity == Some(i))
                    .help("How much the model plans the picture before it draws. Higher takes longer.")
                    .on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.complexity = Some(i))));
            }
            out = out.child(group(t, "Planning", plans));
            let mut counts = choices("gen-counts", "How many pictures");
            for (i, count) in leonardo::COUNTS.iter().enumerate() {
                counts = counts.child(pick(format!("gen-count:{count}"), &count.to_string(), i == picked.count).on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.count = i)));
            }
            out = out.child(group(t, "Pictures", counts));
            let (rewrite, clear) = (picked.enhance, picked.transparency);
            out = out.child(group(t, "Also", row().w_full().gap(16.0).items_center().flex_wrap()
                .child(toggle(t, "gen-enhance".to_string(), "Rewrite my prompt", rewrite)
                    .help("On lets Leonardo rewrite your prompt before it draws. Off sends it as written.")
                    .on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.enhance = !rewrite)))
                .child(toggle(t, "gen-transparency".to_string(), "Transparent background", clear)
                    .help("On asks for the subject on a transparent background.")
                    .on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.transparency = !clear)))));
            if !model.styles.is_empty() {
                let mut styles = choices("gen-styles", "Style").child(pick("gen-style:default".to_string(), "Default", picked.style.is_none()).on_press(|s: &mut State| s.gen_set(|j| j.leonardo.style = None)));
                for i in model.styles.iter().copied() {
                    let name = leonardo::STYLES[i].0;
                    styles = styles.child(pick(format!("gen-style:{name}"), name, picked.style == Some(i)).on_press(move |s: &mut State| s.gen_set(|j| j.leonardo.style = Some(i))));
                }
                out = out.child(group(t, "Style", styles));
            }
        }
    }
    out
}

fn capital(word: &str) -> String {
    let word = word.replace('_', " ").to_lowercase();
    let mut letters = word.chars();
    letters.next().map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
}

/// The game's style: its words go after every prompt, so concepts look alike.
fn style_part(s: &State, t: &Theme, job: &GenJob) -> El {
    let picked = s.game_style().map(|style| style.name.clone());
    let mut styles = choices("gen-game-styles", "Game style").child(choice(t, "gen-game-style:none".to_string(), "None", picked.is_none()).on_press(|s: &mut State| s.pick_style("")));
    for style in &s.styles {
        let name = style.name.clone();
        styles = styles.child(choice(t, format!("gen-game-style:{}", style.name), &style.name, picked.as_deref() == Some(style.name.as_str()))
            .help(format!("{} ({})", style.text, style.model))
            .on_press(move |s: &mut State| s.pick_style(&name)));
    }
    let words = boxed_input(t, &job.style_text, "gen-style-text", "Style words: they go after your prompt on Send", "style words, added after every prompt")
        .on_edit(|s: &mut State| &mut s.gen_job.as_mut().expect("the form is open").style_text);
    let name = boxed_input(t, &job.style_name, "gen-style-name", "Name for a new style", "name of a new style")
        .on_edit(|s: &mut State| &mut s.gen_job.as_mut().expect("the form is open").style_name);
    let mut keep = row().w_full().gap(8.0).items_center()
        .child(in_box(t, name).w(0.0).grow(1.0))
        .child(small_button(t, "gen-style-save".to_string(), "Save style", "Keeps the style words and the Leonardo model with its settings as a new style. A style is never replaced.")
            .on_press(|s: &mut State| s.save_style()));
    if picked.is_some() {
        keep = keep.child(small_button(t, "gen-style-delete".to_string(), if s.style_delete_armed { "Really delete?" } else { "Delete style" }, "Deletes the picked style. Pictures made with it stay.")
            .on_press(|s: &mut State| s.delete_style()));
    }
    part(t, "Game style", None, col().w_full().gap(8.0).child(styles).child(in_box(t, words).w_full()).child(keep))
}

/// The form: what to show and the settings at the left, the prompt and Send at the right, or
/// all of it in one column where the window is narrow. Send is always in sight.
fn form(s: &State, t: &Theme, job: &GenJob, request: &crate::generate::Request) -> El {
    let said = |words: &str| text(words.to_string()).font(t.body).color(t.muted).w_full().wrap_anywhere();
    let settings = match job.what {
        What::Image => image_settings(t, job, request),
        What::Model => said("One object per request: describe a single thing, in English. Blender must be open with the MCP add-on started."),
        What::Sound | What::Music => {
            let mut lengths = choices("gen-lengths", "Length");
            for (i, seconds) in job.what.lengths().iter().enumerate() {
                let label = if *seconds == 0 { "Auto".to_string() } else if *seconds >= 60 { format!("{} min", seconds / 60) } else { format!("{seconds} s") };
                lengths = lengths.child(choice(t, format!("gen-seconds:{seconds}"), &label, i == job.seconds).on_press(move |s: &mut State| s.gen_set(|j| j.seconds = i)));
            }
            let mut out = col().w_full().gap(10.0).child(group(t, "Length", lengths));
            if job.what == What::Music {
                let on = job.instrumental;
                out = out.child(group(t, "Voice", row().child(toggle(t, "gen-instrumental".to_string(), "Instrumental: no voice", on)
                        .help("On asks for music without a voice. Off lets the model sing when the prompt asks for it.")
                        .on_press(move |s: &mut State| s.gen_set(|j| j.instrumental = !on)))))
                    .child(said("Say the genre, mood, tempo, instruments and where it plays in the game. Do not name artists or songs: the service refuses such prompts. ElevenLabs may ask for a paid plan for music."));
            }
            out
        }
    };
    let left = col().key("gen-options").w_full().gap(12.0)
        .children((job.what == What::Image).then(|| prompt_writer(s, t, job)))
        .child(part(t, "Settings", None, settings))
        .children((job.what == What::Image).then(|| style_part(s, t, job)));

    let hint = if job.what == What::Image { "Describe the picture, or let Write prompt do it." } else { "Describe it. Only this text is sent." };
    let field = col().key("gen-prompt-scroll").w_full().px(12.0).py(10.0).cut(t.paper_inset, box_line(t))
        .scroll(ScrollSpec { stick_bottom: false })
        .child(text_input(&job.prompt, t.body).key("gen-prompt").label("What to generate").color(t.ink)
            .placeholder(hint.to_string(), t.ink_muted).w_full()
            .caret(t.accent_hi, t.focus.alpha(0.45))
            .on_edit(|s: &mut State| &mut s.gen_job.as_mut().expect("the form is open").prompt))
        .scroll_bar_styled(bars(t, true));
    let room = shell::content_width(s, t) - s.settings.tree_width as f32 - 12.0;
    let narrow = room < 720.0;
    let words = job.prompt.text.split_whitespace().count();
    let variation = job.parent.as_ref().map(|parent| row().key("gen-parent").w_full().pl(10.0).gap(8.0).items_center().cut(t.accent.alpha(0.12), t.accent)
        .child(caption(t, "Variation of", t.accent_hi))
        .child(text(crate::workspace::slashed(parent)).font(t.body).color(t.text).w(0.0).grow(1.0).min_w(0.0).truncate_head())
        .child(cross(t, "gen-parent-drop".to_string(), "Not a variation: an ordinary generation").on_press(|s: &mut State| s.drop_variation())));
    let failed = match &job.stage {
        GenStage::Failed(e) => Some(col().w_full().max_h(150.0).px(12.0).py(9.0).cut(t.danger.alpha(0.1), t.danger).scroll(ScrollSpec { stick_bottom: false })
            .child(text(e.clone()).key("gen-error").font(t.body).color(t.danger).w_full().wrap_anywhere())),
        _ => None,
    };
    let prompt = col().w_full().gap(8.0)
        .child(row().w_full().h(26.0).gap(10.0).items_center().child(text("Prompt").font(t.card).color(t.title)).child(spacer()).child(text(format!("{words} words")).font(t.small).color(t.muted)));
    let send = button(t, "gen-send", if failed.is_some() { "Try again" } else { "Send" }, true, false).h(38.0).min_w(150.0).help("Sends the prompt with these settings. It costs money on the provider's account.").on_press(|s: &mut State| s.gen_send());
    let note = text(if narrow { "Concepts only. Nothing is sent before Send; Send costs money." } else { "Concepts and prototypes only. Nothing is sent before Send. Send costs money on the provider's account. Do not ask for a copy of someone else's work." })
        .key("gen-before").font(t.small).color(t.muted).w_full().wrap_anywhere();
    let scroller = |inner: El| col().key("gen-options-scroll").min_w(0.0).scroll(ScrollSpec { stick_bottom: false }).child(inner).scroll_bar_styled(bars(t, false));
    
    if narrow {
        let right = prompt.children(variation).child(field.h(132.0)).children(failed);
        col().key("gen-form").role("group").label("Generate media").w_full().grow(1.0).min_h(0.0)
            .child(scroller(col().w_full().padding(14.0).gap(14.0).child(right).child(left)).w_full().grow(1.0).min_h(0.0))
            .child(row().w_full().px(14.0).py(10.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], t.line_dim).child(el().grow(1.0).min_w(0.0).child(note)).child(send))
    } else {
        // What to show and the settings scroll at the left; the prompt and Send stay in sight.
        let right = prompt.children(variation).child(field.grow(1.0).min_h(66.0)).children(failed).child(note).child(send.w_full());
        row().key("gen-form").role("group").label("Generate media").w_full().grow(1.0).min_h(0.0)
            .child(scroller(el().w_full().padding(14.0).child(left)).w(0.0).grow(1.0).h_full())
            .child(right.w((room * 0.42).clamp(300.0, 560.0)).h_full().padding(14.0).border_sides([0.0, 0.0, 0.0, 1.0], t.line_dim))
    }
}

/// The prompt as it was sent.
fn said(t: &Theme, name: &str, words: String) -> El {
    col().w_full().gap(6.0).child(caption(t, name, t.muted)).child(text(words).font(t.body).color(t.text).w_full().wrap_anywhere())
}

fn scrolled(t: &Theme, inner: El) -> El {
    col().key("gen-scroll").role("group").label("Generate media").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(inner).scroll_bar_styled(bars(t, false))
}

fn waiting(s: &State, t: &Theme, job: &GenJob, request: &crate::generate::Request) -> El {
    let leonardo = job.what == What::Image && job.via == Via::Leonardo;
    scrolled(t, col().w_full().max_w(760.0).padding(22.0).gap(18.0)
        .child(col().w_full().px(18.0).py(18.0).cut(t.bg, t.line_dim)
            .child(busy(s, t, "gen-waiting", Busy::Generate, &format!("Sent to {}. Waiting for the result.", request.provider()), &crate::generate::progress(), t.title)))
        .child(said(t, "Prompt", request.prompt.clone()))
        .children(leonardo.then(|| said(t, "Settings", request.leonardo.summary())))
        .child(row().child(button(t, "gen-cancel", "Cancel", false, false).help("Stop waiting; the prompt is kept").on_press(|s: &mut State| s.gen_cancel()))))
}

/// What came back: looked at first, kept only by a press.
fn result(s: &State, t: &Theme, job: &GenJob, request: &crate::generate::Request) -> El {
    let shown = job.results.get(job.shown);
    let bytes = shown.map_or(0, |r| r.bytes.len() as u64);
    let tall = (t.window.1 - 400.0).clamp(200.0, 620.0);
    let view = match shown.and_then(|r| r.image.as_ref()) {
        Some((image, size)) => {
            let room = shell::content_width(s, t) - s.settings.tree_width as f32 - 80.0;
            let shape = size[0] as f32 / size[1].max(1) as f32;
            let wide = (tall * shape).min(room);
            col().key("gen-picture").w_full().padding(10.0).center().cut(t.bar, t.line_dim)
                .child(el().role("img").label("The generated picture").w(wide).h(wide / shape).pixels_fit(image.pixels(), SurfaceFit::Fit))
        }
        None => row().key("gen-sound").w_full().padding(22.0).gap(16.0).items_center().cut(t.bar, t.line_dim)
            .child(sprite(if job.what == What::Model { "cube" } else { "note" }, 48.0, t.scale))
            .child(el().grow(1.0).min_w(0.0).child(text(match job.what {
                What::Model => format!("{} of GLB arrived; the model is also in the Blender scene. Save it to see it in the viewer.", crate::stats::size(bytes)),
                _ => format!("{} of MP3 arrived. Save it to hear it in the player.", crate::stats::size(bytes)),
            }).font(t.body).color(t.text).w_full().wrap_anywhere())),
    };
    let several = job.results.len() > 1;
    let size = shown.and_then(|r| r.image.as_ref()).map(|(_, size)| text(format!("{}x{}, {}", size[0], size[1], crate::stats::size(bytes))).font(t.body).color(t.muted));
    let mut under = row().w_full().gap(10.0).items_center();
    if several {
        let mut shots = choices("gen-results", "Which picture is shown");
        for i in 0..job.results.len() {
            shots = shots.child(choice(t, format!("gen-result:{}", i + 1), &(i + 1).to_string(), i == job.shown).min_w(32.0).on_press(move |s: &mut State| s.gen_show(i)));
        }
        under = under.child(shots);
    }
    let note = format!("AI-generated: a concept, not an asset of the final game. Save writes a new file into {}/; nothing is replaced.", crate::workspace::slashed(&s.gen_dir()));
    let foot = row().w_full().px(16.0).py(10.0).gap(10.0).items_center().flex_wrap().border_sides([1.0, 0.0, 0.0, 0.0], t.line_dim)
        .child(button(t, "gen-cancel", "Discard", false, false).help("Keeps nothing; the prompt stays in the form").on_press(|s: &mut State| s.gen_cancel()))
        .child(button(t, "gen-dir", "Folder...", false, false).help("Where results are saved").on_press(|s: &mut State| s.ask_gen_dir()))
        .child(spacer())
        .children(several.then(|| button(t, "gen-keep-all", &format!("Save all {}", job.results.len()), false, false).on_press_tx(|s: &mut State, tx| s.gen_keep(true, tx))))
        .child(button(t, "gen-keep", if several { "Save this one" } else { "Save to project" }, true, false).on_press_tx(|s: &mut State, tx| s.gen_keep(false, tx)));
    col().w_full().grow(1.0).min_h(0.0)
        .child(scrolled(t, col().w_full().padding(16.0).gap(12.0).child(view)
            .child(under.children(size))
            .child(said(t, "Prompt", request.prompt.clone()))
            .child(text(note).key("gen-note").font(t.small).color(t.accent_hi).w_full().wrap_anywhere())))
        .child(foot)
}

/// The prompt writer of the picture form: a brief of a few words, parts of the project,
/// reference pictures and the kind of picture. Write prompt goes through the AI dialog.
fn prompt_writer(s: &State, t: &Theme, job: &GenJob) -> El {
    let brief = col().key("gen-brief-scroll").w_full().h(58.0).px(10.0).py(8.0).cut(t.paper_inset, box_line(t))
        .scroll(ScrollSpec { stick_bottom: false })
        .child(text_input(&job.brief, t.body).key("gen-brief").label("In a few words, what you want".to_string()).color(t.ink)
            .placeholder("In a few words: what should be in the picture?".to_string(), t.ink_muted).w_full()
            .caret(t.accent_hi, t.focus.alpha(0.45))
            .on_edit(|s: &mut State| &mut s.gen_job.as_mut().expect("the form is open").brief))
        .scroll_bar_styled(bars(t, true));
    let chip = |key: String, label: String, help: String| row().key(key).role("listitem").label(label).help(help).items_center().cut(t.selected, t.accent.alpha(0.6));
    // What the project says about it.
    let mut sources = row().key("gen-sources").role("list").label("Taken from the project").w_full().gap(6.0).items_center().flex_wrap();
    let mut taken = 0;
    for (i, source) in s.gen_sources.iter().enumerate() {
        let Some((name, kind)) = s.source_name(source) else { continue };
        taken += 1;
        let drop = source.clone();
        sources = sources.child(chip(format!("gen-source:{}", i + 1), format!("{name}, {kind}"), format!("{name} ({kind})")).h(32.0).pl(10.0).gap(4.0).max_w(220.0)
            .child(el().min_w(0.0).child(text(name.clone()).font(t.body).color(t.text).truncate()))
            .child(super::kit::tiny_button(t, format!("gen-source-drop:{}", i + 1), &format!("Leave out {name}"), icons::art(icons::CROSS, 1.5, t.muted)).on_press(move |s: &mut State| s.toggle_source(&drop))));
    }
    let add = |key: &str, label: &str, help: &str| small_button(t, key.to_string(), label, help);
    sources = sources.child(add("gen-source-add", "+ From project", "Pick blocks, design documents, tasks, text files or the game's description: the picture is made from what they say.").on_press(|s: &mut State| s.ask_sources()));
    let mut refs = row().key("gen-refs").role("list").label("Reference pictures").w_full().gap(6.0).items_center().flex_wrap();
    for (i, r) in job.refs.iter().enumerate() {
        refs = refs.child(chip(format!("gen-ref:{}", i + 1), r.name.clone(), format!("{} ({})", r.name, crate::stats::size(r.bytes))).h(48.0).px(3.0)
            .child(el().child(el().size(56.0, 42.0).fill(t.bar).pixels_fit(r.thumb.pixels(), SurfaceFit::Fit).image_filter(ImageFilter::Linear)).children(r.rel.as_ref().and_then(|rel| super::kit::stars(t, s.stars(rel)))))
            .child(super::kit::tiny_button(t, format!("gen-ref-drop:{}", i + 1), &format!("Remove the reference {}", r.name), icons::art(icons::CROSS, 1.5, t.muted)).on_press(move |s: &mut State| s.gen_drop_ref(i))));
    }
    if job.refs.len() < leonardo::MAX_REFS {
        refs = refs
            .child(add("gen-ref-add", "+ Reference", "Pick reference pictures among the pictures of the project.").on_press(|s: &mut State| s.gen_pick_refs()))
            .child(add("gen-ref-disk", "From disk...", "Pick reference pictures anywhere on this computer (PNG, JPEG, WebP or GIF). They are only read; a large one is made smaller in memory.").on_press_tx(|s: &mut State, tx| s.gen_ask_ref(tx)));
    }
    // Where the references go is said as soon as there is one.
    let note = (!job.refs.is_empty()).then(|| {
        let most = crate::ai::MAX_PICTURES;
        let writer = if s.settings.ai_provider == crate::ai::Provider::ClaudeCode { "the prompt writer gets none".to_string() } else if job.refs.len() > most { format!("the first {most} go with Write prompt") } else { "they go with Write prompt".to_string() };
        let model = if job.via == Via::Leonardo { "all go to Leonardo with Send" } else { "OpenAI gets none with Send" };
        text(format!("References: {writer}, {model}.")).key("gen-refs-note").font(t.small).color(t.accent_hi).w_full().wrap_anywhere()
    });
    let mut shots = choices("gen-shots", "Kind of picture").w_full();
    for (i, (id, name, about)) in crate::generate::SHOTS.iter().enumerate() {
        shots = shots.child(choice(t, format!("gen-shot:{id}"), name, i == job.shot).help(format!("The writer is asked for {about}.")).on_press(move |s: &mut State| s.gen_set(|j| j.shot = i)));
    }
    let provider = s.settings.ai_provider.label();
    let mut foot = row().w_full().gap(8.0).items_center().flex_wrap().child(spacer());
    if taken > 0 {
        foot = foot.child(add("gen-sources-put", "Put text in", "Puts what the picked parts of the project say into the prompt, shortened, without AI. Undo takes it back.").h(34.0).on_press(|s: &mut State| s.put_sources()));
    }
    let foot = foot.child(ai_button(t, "gen-write", "Write prompt", "Ask the AI provider of Settings to write a prompt for the picked model from the brief, what is picked from the project and the references. You see what is sent and confirm first; the reply only fills the prompt field.")
        .on_press(|s: &mut State| s.ask_prompt()));
    part(t, "What to show", Some(text(format!("prompt written by {provider}")).font(t.small).color(t.muted)), col().key("gen-writer").role("group").label("Prompt writer").w_full().gap(10.0)
        .child(brief).child(sources).child(refs).children(note).child(shots).children(cast_row(s, t, job)).child(foot))
}

/// The cards the brief or the prompt names, each a switch, and what they do.
fn cast_row(s: &State, t: &Theme, job: &GenJob) -> Option<El> {
    let cast = s.gen_cast();
    if cast.is_empty() {
        return None;
    }
    let mut chips = row().key("gen-cards").role("list").label("Cards named").w_full().gap(14.0).items_center().flex_wrap()
        .child(text("Cards").font(t.body).color(t.muted));
    for (card, on) in &cast {
        let id = card.id.clone();
        let pictures = if card.refs.is_empty() { String::new() } else { format!(", {} pic", card.refs.len()) };
        let help = if card.text.is_empty() { format!("The card {} has no description yet. Press to switch it {}.", card.name, if *on { "off" } else { "on" }) } else { format!("{} This goes to the prompt writer, and after the prompt on Send unless a written prompt has it. Press to switch the card {}.", card.line(), if *on { "off" } else { "on" }) };
        chips = chips.child(toggle(t, format!("gen-card:{}", card.name), &format!("{}{pictures}", card.name), *on).label(format!("Card {}: {}", card.name, if *on { "on" } else { "off" })).help(help)
            .on_press(move |s: &mut State| s.gen_toggle_card(&id)));
    }
    let on: Vec<&crate::cards::Card> = cast.iter().filter(|(_, on)| *on).map(|(card, _)| *card).collect();
    let pictures: usize = on.iter().map(|c| c.refs.len()).sum();
    let note = if on.is_empty() {
        "No card is on: the names go as they are written.".to_string()
    } else {
        let words = "Described in the prompt for you.";
        match (pictures, job.via) {
            (0, _) => words.to_string(),
            (_, Via::Leonardo) => format!("{words} Up to {} of {pictures} card picture(s) go to Leonardo as references.", leonardo::MAX_REFS),
            _ => format!("{words} Card pictures go only to Leonardo: they stay here."),
        }
    };
    Some(col().w_full().gap(4.0).child(chips).child(text(note).key("gen-cards-note").font(t.small).color(t.muted).w_full().wrap_anywhere()))
}

/// The picker of the parts of the project a picture is made from.
pub fn sources_dialog(s: &State, t: &Theme) -> El {
    const SHOWN: usize = 80;
    let found = s.source_choices();
    let mut list = col().key("sources").role("listbox").label("Parts of the project").w_full().gap(1.0).padding(6.0);
    let mut heading = String::new();
    for source in found.iter().take(SHOWN) {
        let Some((name, _)) = s.source_name(source) else { continue };
        let block = match source {
            Source::Item(Ref::Record(Kind::Block, id)) => s.blocks.iter().find(|b| b.id == *id),
            _ => None,
        };
        let group = match (source, block) {
            (Source::Game, _) => "Overview".to_string(),
            (_, Some(b)) if b.category.trim().is_empty() => "Blocks".to_string(),
            (_, Some(b)) => format!("Blocks: {}", b.category.trim()),
            (Source::Item(Ref::Document(_)), _) => "Design documents".to_string(),
            (Source::Item(Ref::File(_)), _) => "Text files".to_string(),
            _ => "Tasks".to_string(),
        };
        if group != heading {
            list = list.child(el().px(8.0).pt(8.0).pb(2.0).child(caption(t, &group, t.muted)));
            heading = group;
        }
        let on = s.gen_sources.contains(source);
        let card = block.and_then(|b| s.cards.iter().find(|c| c.id == b.id));
        let extra = match card {
            Some(card) if !card.refs.is_empty() => Some(format!("card, {} pic", card.refs.len())),
            Some(_) => Some("card".to_string()),
            None => None,
        };
        let pick = source.clone();
        list = list.child(row().key(format!("source:{name}")).role("option").label(name.clone()).focusable(true).checked(on)
            .w_full().h(32.0).px(8.0).gap(10.0).items_center().fill(if on { t.selected } else { t.selected.alpha(0.0) }).hover_fill(t.selected).focus_ring(2.0, -2.0, t.focus)
            .child(el().size(16.0, 16.0).center().cut(if on { t.accent } else { t.bg }, if on { t.accent } else { t.line }).children(on.then(|| icon(icons::TICK, (7.0, 5.0), 1.5, super::kit::on_accent(t)))))
            .child(text(name.clone()).font(t.body).color(t.text).w(0.0).grow(1.0).min_w(0.0).truncate())
            .children(extra.map(|e| tag(t, &e, t.violet)))
            .on_press(move |s: &mut State| s.toggle_source(&pick)));
    }
    if found.is_empty() {
        list = list.child(text("Nothing with a text goes by these words.").key("sources-none").font(t.body).color(t.muted).w_full().wrap_anywhere());
    }
    if found.len() > SHOWN {
        list = list.child(el().px(8.0).child(text(format!("{} more: type a word to narrow the list.", found.len() - SHOWN)).font(t.body).color(t.muted)));
    }
    let search = boxed_input(t, &s.source_query, "source-search", "Narrow the list by words", "search by name, category or kind").autofocus()
        .on_edit(|s: &mut State| &mut s.source_query);
    let body = col().w_full().gap(10.0)
        .child(in_box(t, search).w_full())
        .child(col().key("sources-scroll").w_full().h((t.window.1 - 350.0).clamp(180.0, 520.0)).cut(t.bg, t.line_dim).scroll(ScrollSpec { stick_bottom: false }).child(list).scroll_bar_styled(bars(t, false)));
    Dialog::new("From the project", "block", 704.0).held()
        .about("What you tick tells the picture what it is about. Nothing is sent from here: Write prompt shows the whole text before it goes.")
        .open(t, |s: &mut State| s.prompt_cancel(), body, vec![
            text(format!("{} picked", s.gen_sources.len())).key("sources-count").font(t.body).color(t.muted), gap(),
            button(t, "prompt-cancel", "Done", true, false).on_press(|s: &mut State| s.prompt_cancel())])
}
