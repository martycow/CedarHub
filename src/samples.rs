//! Sample records for the headless pictures of the newer sections. They are written into the
//! folder given on the command line when it has none, so point that at a scratch folder.

use rune::TextEdit;

use crate::app::{State, Tab, TaskView};
use crate::dialogue::View;
use crate::store::{Kind, Store};

/// A piece with its cells filled, played nowhere: `view` is shown.
pub fn music(s: &mut State, view: crate::studio::View) {
    use crate::music::{PATTERNS, Role};
    s.set_tab(Tab::Music);
    if s.music.list.is_empty() {
        s.music.name = TextEdit::new("The shore at night");
        s.add_piece();
        let song = s.music.song.clone();
        let named = |role: Role, n: usize| PATTERNS.iter().enumerate().filter(move |(_, p)| p.role == role).nth(n).map(|(i, _)| i);
        for (i, state) in song.states.iter().enumerate() {
            for part in &song.parts {
                // Calm has no drums, and danger no melody.
                if (i == 3 && part.role == Role::Drums) || (i == 1 && part.role == Role::Lead) { continue }
                s.pick_cell(part.id, state.id);
                if part.role == Role::Lead { s.clip_edit(|song, clip| clip.notes = song.idea(Role::Lead, state.id, 7 + i as u64)); } else if let Some(p) = named(part.role, i) { s.put_pattern(p); }
            }
        }
        let (lead, explore) = (song.parts[3].id, song.states[0].id);
        s.pick_cell(song.parts[1].id, explore);
        s.part_edit(|p| p.synth = true);
        s.pick_cell(lead, explore);
        if s.blocks.is_empty() {
            for title in ["Lighthouse", "Harbour", "Old chapel"] { s.create_record(Kind::Block, title); }
        }
        let places: Vec<String> = s.blocks.iter().filter(|b| b.category.eq_ignore_ascii_case("place")).map(|b| format!("place:{}", b.id)).collect();
        if let Some(piece) = s.music.open {
            for (target, state) in places.iter().zip([0, 3, 2]) { s.set_cue(target, Some((piece, song.states[state].id))); }
        }
    }
    s.set_music_view(view);
}

/// A milestone with tasks under it: some done, one blocked, one late.
pub fn milestones(s: &mut State) {
    if s.tasks.is_empty() {
        for title in ["Playable first night", "Lamp oil drains over time", "Gate collider follows the hinge", "Refill animation", "Flame shader"] {
            s.create_record(Kind::Task, title);
        }
    }
    let by = |s: &State, words: &str| s.tasks.iter().find(|t| t.title.contains(words)).map(|t| t.id.clone());
    let goal = s.tasks.iter().find(|t| t.milestone).map(|t| t.id.clone()).or_else(|| by(s, "Playable"));
    let Some(goal) = goal else { return };
    if let Some(store) = &s.store {
        let _ = store.set_milestone(&goal, true);
        for words in ["Lamp oil", "harbour", "Gate collider", "Refill", "Flame", "first radio", "Wind", "Sound of"] {
            if let Some(id) = by(s, words) {
                let _ = store.set_goal(&id, Some(&goal));
            }
        }
        if let Some(id) = by(s, "Refill") {
            let _ = store.set_blocked(&id, "Waits for the skeleton of the keeper");
        }
    }
    s.reload_records();
    s.open_record(Kind::Task, &goal);
    if let Some(d) = s.task_draft.as_mut().filter(|d| d.body.text.trim().is_empty()) {
        d.body = TextEdit::new("The first night can be played from dusk to dawn without help, and a new player understands that the lamp needs oil.");
    }
    s.save_record(Kind::Task);
    s.task_draft = None;
    s.set_tab(Tab::Tasks);
    s.set_task_view(TaskView::Milestones);
}

/// A task in focus, with time spent on it before.
pub fn focus(s: &mut State) {
    milestones(s);
    let Some(id) = s.tasks.iter().find(|t| t.title.contains("Lamp oil")).map(|t| t.id.clone()) else { return };
    if let Some(store) = &s.store && store.focus_on(&id).is_ok_and(|n| n == 0) && let Ok(round) = store.start_focus(&id, "Lamp oil drains over time") {
        let _ = store.keep_focus(round, 2 * 1500 + 640);
    }
    s.focus_on(&id);
    s.focus_toggle();
    if let Some(f) = &mut s.focus {
        f.passed = std::time::Duration::from_secs(497);
    }
}

fn fill(store: &Store) -> Result<(), crate::store::StoreError> {
    use crate::sheets::{PRESETS, Type};
    for at in [0, 1] {
        let (_, name, class, columns) = PRESETS[at];
        store.add_sheet(name, class, columns)?;
    }
    let items = store.sheets()?[0].id;
    let names = ["lamp_oil", "rusty_key", "storm_lantern", "dry_bread", "radio_valve", "signal_flare"];
    let words = ["Масло для лампы", "Ржавый ключ", "Штормовой фонарь", "Сухой хлеб", "Радиолампа", "Сигнальная ракета"];
    let columns = store.sheet_columns(items)?;
    for (i, name) in names.iter().enumerate() {
        let row = store.add_row(items, name, None)?;
        let mut first = true;
        for c in &columns {
            let value = match c.kind {
                Type::Local if first => { first = false; words[i].to_string() }
                Type::Local => ["Хватает на одну ночь.", "От двери в радиорубку.", "Не гаснет на ветру.", "Твёрдый, но съедобный.", "", "Видна с другого берега."][i].to_string(),
                Type::Text => String::new(),
                Type::Int => (5 + i * 15).to_string(),
                Type::Float => format!("{}", 0.5 + i as f64 * 0.25),
                Type::Bool => (i % 2 == 0).to_string(),
                Type::Choice => c.values().get([0, 1, 0, 2, 3, 0][i]).map(|v| v.to_string()).unwrap_or_default(),
                Type::Ref => String::new(),
                Type::File if i == 2 => "Art/shore-dusk.png".to_string(),
                Type::File => String::new(),
            };
            store.set_cell(row, c.id, &value)?;
        }
    }
    let talk = store.add_dialogue("The first radio call")?;
    let node = |parent: Option<i64>, choice: bool, who: &str, text: &str, needs: &str, does: &str| -> Result<i64, crate::store::StoreError> {
        let id = store.add_node(talk, parent, choice, who)?;
        let mut n = store.nodes(talk)?.into_iter().find(|n| n.id == id).expect("just made");
        (n.text, n.needs, n.does) = (text.into(), needs.into(), does.into());
        store.save_node(&n)?;
        Ok(id)
    };
    let hello = node(None, false, "Voice", "Tower, do you hear me? Your light went out.", "", "")?;
    let ask = node(Some(hello), false, "Voice", "Who is on watch tonight?", "", "")?;
    let honest = node(Some(ask), true, "", "The keeper. The oil ran out.", "", "trust += 1")?;
    let thanks = node(Some(honest), false, "Voice", "Then fill it before the boat turns. I will wait.", "", "boat_waits")?;
    node(Some(thanks), true, "", "I have {oil} cans left.", "oil >= 1", "oil -= 1")?;
    let lie = node(Some(ask), true, "", "The light is fine. Look again.", "", "trust -= 1")?;
    node(Some(lie), false, "Voice", "I have looked at it for twenty years.", "trust < 0", "")?;
    let again = node(Some(lie), false, "Voice", "Say that once more.", "", "")?;
    let silent = node(Some(ask), true, "", "Say nothing.", "", "")?;
    for from in [again, silent] {
        let mut n = store.nodes(talk)?.into_iter().find(|n| n.id == from).expect("just made");
        n.jump = Some(ask);
        store.save_node(&n)?;
    }
    store.add_dialogue("At the old pier")?;
    Ok(())
}

/// Two data tables and a dialogue.
fn tables(s: &mut State) {
    let empty = s.store.as_ref().is_none_or(|x| x.sheets().is_ok_and(|l| l.is_empty()));
    if empty {
        // The database is made by the first record.
        if s.store.is_none() {
            s.create_record(Kind::Task, "Lamp oil drains over time");
        }
        if let Some(Err(e)) = s.store.as_ref().map(fill) {
            eprintln!("samples: {e}");
        }
    }
}

pub fn data(s: &mut State) {
    tables(s);
    s.set_tab(Tab::Data);
    if let Some(id) = s.sheets.list.first().map(|x| x.id) {
        s.open_sheet(id);
    }
}

pub fn talk(s: &mut State, view: View) {
    tables(s);
    s.set_tab(Tab::Dialogues);
    if let Some(id) = s.talk.list.iter().find(|d| d.name.contains("radio")).map(|d| d.id) {
        s.open_talk(id);
    }
    s.set_talk_view(view);
    match view {
        View::Tree => if let Some(id) = s.talk.nodes.iter().find(|n| n.text.starts_with("The keeper")).map(|n| n.id) { s.pick_node(id) },
        View::Play => {
            s.play_var("oil", 2.0);
            if let Some(id) = s.talk.play.as_ref().and_then(|p| p.open.first()).map(|o| o.0) { s.play_choose(id) }
        }
        View::Graph => {}
    }
}

/// The texts of the samples, some of them translated.
pub fn texts(s: &mut State) {
    tables(s);
    s.set_tab(Tab::Texts);
    if s.texts.list.is_empty() {
        s.collect_texts();
        let known = [("Масло для лампы", "Lamp oil"), ("Ржавый ключ", "Rusty key"), ("Штормовой фонарь", "Storm lantern"), ("Сухой хлеб", "Dry bread"), ("Voice", "Голос"),
            ("Who is on watch tonight?", "Кто сегодня на вахте?"), ("Say nothing.", "Промолчать."), ("I have {oil} cans left.", "Осталось банок: {count}.")];
        for mut e in s.texts.list.clone() {
            for (a, b) in known {
                if e.ru == a { e.en = b.into() } else if e.en == a { e.ru = b.into() }
            }
            if let Some(store) = &s.store { let _ = store.save_text(&e); }
        }
        s.refresh_texts();
    }
    if let Some(id) = s.texts.list.iter().find(|e| e.en.contains("{oil}")).map(|e| e.id) {
        s.open_text(id);
    }
}

/// The Tools section with something in each tool.
pub fn tools(s: &mut State, tool: crate::bench::Tool) {
    use crate::bench::Tool;
    use rune::TextEdit;
    let old = "{\n  \"version\": 3,\n  \"items\": [\n    { \"id\": \"lamp\", \"price\": 12, \"burns\": 90 },\n    { \"id\": \"key\", \"price\": 5 },\n    { \"id\": \"rope\", \"price\": 8 }\n  ]\n}\n";
    let new = "{\n  \"version\": 4,\n  \"items\": [\n    { \"id\": \"key\", \"price\": 7 },\n    { \"id\": \"lamp\", \"price\": 12, \"burns\": 120, \"rare\": true },\n    { \"id\": \"map\", \"price\": 20 }\n  ]\n}\n";
    let b = &mut s.bench;
    b.data = TextEdit::new(new.replace("7 },", "7 }"));
    (b.left, b.right) = (TextEdit::new(old), TextEdit::new(new));
    (b.pattern, b.with) = (TextEdit::new(r"(?<item>\w+)\s*=\s*(\d+)"), TextEdit::new("${item}: $2"));
    b.tried = TextEdit::new("lamp = 12\nkey=7\nrope is sold out\nmap = 20\n");
    b.markdown = TextEdit::new("# Night watch\n\nThe lamp burns for **two** nights.\n\n- [x] Light the lamp\n- [ ] Walk the pier\n\n| Item | Price |\n|---|---|\n| Lamp | 12 |\n| Key | 7 |\n");
    (b.name, b.space) = (TextEdit::new("PlayerHealth"), TextEdit::new("Harbour.Player"));
    s.set_template(0);
    s.make_guids();
    s.bench.count = 10;
    s.make_guids();
    s.unity_logs = Vec::new;
    s.open_tool(tool);
    match tool {
        Tool::Log => {
            s.bench.log = Some(("Unity editor".to_string(), "Editor.log".into()));
            s.bench.entries = crate::tools::entries("Loading project\nAssets/Scripts/Lamp.cs(12,9): warning CS0414: The field 'Lamp.glow' is assigned but its value is never used\nNullReferenceException: Object reference not set to an instance of an object\n  at Gate.Open () [0x00012] in Assets/Scripts/Gate.cs:31\n  at Player.Use () [0x00040] in Assets/Scripts/Player.cs:88\nRefresh completed in 1.2 seconds\nAssets/Scripts/Gate.cs(31,5): error CS1002: ; expected\nAssets/Scripts/Gate.cs(31,5): error CS1002: ; expected\n");
            s.bench.levels = [true; 3];
            s.bench.entry = Some(2);
        }
        Tool::Sql => if let Some(root) = &s.root { 
            let path = root.path().join(".cedarhub/cedarhub.db");
            s.open_database(path);
            for _ in 0..200 { s.bench_poll(); if !s.bench.rows.rows.is_empty() { break; } std::thread::sleep(std::time::Duration::from_millis(10)); }
        },
        Tool::Colour | Tool::Gradient | Tool::Noise | Tool::Atlas | Tool::Sheet | Tool::Resize | Tool::Units | Tool::Vectors | Tool::Sounds | Tool::Rename => craft(s, tool),
        Tool::Git => if let Some(hash) = s.commits.get(1).map(|c| c.hash.clone()) {
            s.show_commit(Some(hash));
            if let Some(text) = s.bench.changes.iter().find(|c| c.path.ends_with(".md") || c.path.ends_with(".cs")).cloned() { s.open_change(text); }
        },
        Tool::Terminal | Tool::Http | Tool::Play | Tool::Shelf => workshop(s, tool),
        _ => {}
    }
}

/// The same for the tools that run something. The shell is a plain one with nothing of the
/// user's in it, and no request goes out.
fn workshop(s: &mut State, tool: crate::bench::Tool) {
    use crate::bench::Tool;
    use crate::macros::{Macro, Step};
    use crate::workshop::Pick;
    use rune::TextEdit;
    s.shelf.scripts = vec!["backup.sh".to_string(), "count words.js".to_string()];
    s.shelf.macros = vec![
        Macro { name: "Morning".to_string(), steps: vec![Step::Script("backup.sh".into()), Step::Tab(Tab::Tasks), Step::Act(crate::app::Act::Focus)] },
        Macro { name: "End of the day".to_string(), steps: vec![Step::Act(crate::app::Act::EndDay), Step::Tool(Tool::Git)] },
    ];
    match tool {
        Tool::Terminal => {
            let sh = |name: &str, line: &str| crate::term::Launch { name: name.into(), command: vec!["/bin/sh".into(), "-c".into(), line.into()], env: vec![("HISTFILE".into(), "/dev/null".into()), ("PS1".into(), "demo $ ".into())], ..Default::default() };
            s.start_term(sh("backup.sh", "exit 0"));
            s.start_term(sh("Shell", "echo 'demo $ git log --oneline'; git log --oneline --color=always -6; echo; echo 'demo $ ./build.sh'; printf '\\033[32m  ok\\033[0m  242 scripts compiled\\n\\033[33mwarn\\033[0m  Lamp.cs(12): \\033[4mglow\\033[0m is never used\\n\\033[1;31mfail\\033[0m  Gate.cs(31): ; expected\\n\\033[7m 1 of 242 \\033[0m \\033[38;5;141m####\\033[38;5;60m####\\033[0m\\n\\n'; exec /bin/sh -i"));
            for _ in 0..100 { if s.terms.now().is_some_and(|t| t.text().trim_end().ends_with('$')) { break; } std::thread::sleep(std::time::Duration::from_millis(20)); }
        }
        Tool::Http => {
            s.web.url = TextEdit::new("https://api.example.com/items?kind=lamp");
            s.web.headers = TextEdit::new("Accept: application/json\nAuthorization: Bearer ...\n");
            let reply = crate::http::Reply { status: 200, reason: "OK".into(), headers: vec![("content-type".into(), "application/json".into())], body: br#"{"items":[{"id":"lamp","price":12,"burns":90},{"id":"old-lamp","price":4,"burns":20}],"next":null}"#.to_vec(), cut: false, millis: 142 };
            (s.web.went, s.web.text, s.web.reply) = (s.web.url.text.clone(), reply.text(), Some(reply));
            s.web.kept = [("GET", "https://api.example.com/items"), ("POST", "https://api.example.com/scores")].map(|(m, u)| crate::http::Ask { method: m.into(), url: u.into(), headers: Vec::new(), body: String::new() }).to_vec();
        }
        Tool::Play => { s.play.source = TextEdit::new(crate::play::SAMPLES[0].1); s.play_run(); }
        _ => s.shelf.pick = Some(Pick::Macro("Morning".into())),
    }
}

/// The same for the tools that draw and count: they take files whose names fit, where there are any.
fn craft(s: &mut State, tool: crate::bench::Tool) {
    use crate::bench::Tool;
    use rune::TextEdit;
    let files = s.root.as_ref().map(|root| crate::find::scan(root).paths).unwrap_or_default();
    let named = |word: &str, end: &str| files.iter().filter(|f| { let f = f.to_string_lossy().to_lowercase(); f.contains(word) && f.ends_with(end) }).cloned().collect::<Vec<_>>();
    match tool {
        Tool::Colour => {
            for c in ["#F6B26B", "#A0466E", "#261C4A"] { s.bench.craft.keep(crate::numbers::hex(c).expect("a colour")); }
            if let Some(f) = named("art/", ".png").first() { s.tool_file(f); }
        }
        Tool::Gradient => s.craft_preset(crate::craft::GRADIENTS[1].1),
        Tool::Atlas => for f in named("sprites/icon", ".png") { s.tool_file(&f); },
        Tool::Sheet => if let Some(f) = named("sheet", ".png").first() {
            s.tool_file(f);
            (s.bench.craft.cut[0], s.bench.craft.frame) = (TextEdit::new("8"), 2);
        },
        Tool::Resize => for f in named("concept/", ".png") { s.tool_file(&f); },
        Tool::Sounds => for f in named("audio/", ".wav") { s.tool_file(&f); },
        Tool::Units => (s.bench.craft.amount, s.bench.craft.scale[0]) = (TextEdit::new("2.5"), TextEdit::new("16")),
        Tool::Rename => {
            if let Some(dir) = named("sprites/", ".png").first().and_then(|f| f.parent()) { s.names_in(dir); }
            let c = &mut s.bench.craft;
            (c.naming.case, c.rule[0], c.rule[1]) = (crate::tools::Case::Snake, TextEdit::new("icon "), TextEdit::new("ui "));
        }
        _ => {}
    }
    for _ in 0..300 {
        s.bench_poll();
        if s.bench.craft.drawn.is_some() || !matches!(tool, Tool::Noise | Tool::Atlas) { break; }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
