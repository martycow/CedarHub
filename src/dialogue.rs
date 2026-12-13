//! Dialogues: a tree of lines and choices with conditions and effects, checks, a way to play
//! it through, and JSON for the game.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use rune::TextEdit;
use rusqlite::params;
use serde_json::json;

use crate::app::{Notice, State};
use crate::sheets::taken;
use crate::store::{Store, StoreError};

type Result<T> = std::result::Result<T, StoreError>;

/// The most nodes of one dialogue, and how deep they stand.
pub const MAX_NODES: usize = 1000;
/// How many lines come one after another before a dialogue counts as going round.
const ROUND: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialogue {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Node {
    pub id: i64,
    pub parent: Option<i64>,
    /// An answer of the player; else a line somebody says.
    pub choice: bool,
    pub speaker: String,
    pub text: String,
    /// When it may come, as typed; see [`tests_of`].
    pub needs: String,
    /// What it changes, as typed; see [`changes_of`].
    pub does: String,
    /// The node that follows in place of the ones under it.
    pub jump: Option<i64>,
}

impl Node {
    /// The key of its text in Localization. It stays when the dialogue is renamed.
    pub fn key(&self) -> String {
        format!("dialogue.{}", self.id)
    }
}

/// One comparison of a condition, or one change of a variable.
#[derive(Clone, Debug, PartialEq)]
pub struct Term {
    pub name: String,
    pub op: &'static str,
    pub value: f64,
}

fn name_of(text: &str) -> std::result::Result<String, String> {
    let name = text.trim();
    if !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.')) && !name.starts_with(|c: char| c.is_numeric()) {
        Ok(name.to_string())
    } else if name.is_empty() {
        Err("a name is missing".to_string())
    } else {
        Err(format!("\"{name}\" is not a name: use letters, digits, _ and ."))
    }
}

fn value_of(text: &str) -> std::result::Result<f64, String> {
    match text.trim() {
        "true" | "yes" => Ok(1.0),
        "false" | "no" => Ok(0.0),
        other => other.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("\"{other}\" is not a number, true or false")),
    }
}

/// A condition: `has_key && trust >= 2 || !met_guard`. The groups by `||`, each of which holds
/// when all its tests do. An empty text has no groups: always.
pub fn tests_of(text: &str) -> std::result::Result<Vec<Vec<Term>>, String> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    if text.contains(['(', ')']) {
        return Err("no brackets here: && binds first, then ||".to_string());
    }
    text.split("||").map(|group| group.split("&&").map(|test| {
        let test = test.trim();
        // The longer signs first, so `>=` is not read as `>`.
        for op in ["==", "!=", ">=", "<=", ">", "<"] {
            if let Some((name, value)) = test.split_once(op) {
                return Ok(Term { name: name_of(name)?, op, value: value_of(value)? });
            }
        }
        if test.contains('=') {
            return Err("write == to compare".to_string());
        }
        match test.strip_prefix('!') {
            Some(name) => Ok(Term { name: name_of(name)?, op: "==", value: 0.0 }),
            None => Ok(Term { name: name_of(test)?, op: "!=", value: 0.0 }),
        }
    }).collect()).collect()
}

/// Effects: `trust += 1, has_key, !angry, gold = 5`.
pub fn changes_of(text: &str) -> std::result::Result<Vec<Term>, String> {
    text.split([',', ';', '\n']).map(str::trim).filter(|c| !c.is_empty()).map(|change| {
        for op in ["+=", "-="] {
            if let Some((name, value)) = change.split_once(op) {
                return Ok(Term { name: name_of(name)?, op, value: value_of(value)? });
            }
        }
        if let Some((name, value)) = change.split_once('=') {
            return Ok(Term { name: name_of(name)?, op: "=", value: value_of(value.trim_start_matches('='))? });
        }
        match change.strip_prefix('!') {
            Some(name) => Ok(Term { name: name_of(name)?, op: "=", value: 0.0 }),
            None => Ok(Term { name: name_of(change)?, op: "=", value: 1.0 }),
        }
    }).collect()
}

/// Whether a condition holds. One that cannot be read never does.
pub fn holds(needs: &str, vars: &BTreeMap<String, f64>) -> bool {
    let Ok(groups) = tests_of(needs) else { return false };
    groups.is_empty() || groups.iter().any(|all| all.iter().all(|t| {
        let value = vars.get(&t.name).copied().unwrap_or(0.0);
        match t.op {
            "==" => value == t.value,
            "!=" => value != t.value,
            ">=" => value >= t.value,
            "<=" => value <= t.value,
            ">" => value > t.value,
            _ => value < t.value,
        }
    }))
}

fn apply(does: &str, vars: &mut BTreeMap<String, f64>) {
    for t in changes_of(does).unwrap_or_default() {
        let value = vars.entry(t.name).or_default();
        *value = match t.op { "+=" => *value + t.value, "-=" => *value - t.value, _ => t.value };
    }
}

/// The nodes under `parent`, in order.
pub fn under(nodes: &[Node], parent: Option<i64>) -> impl Iterator<Item = &Node> {
    nodes.iter().filter(move |n| n.parent == parent)
}

/// What can follow a node: the node it leads to, else the ones under it.
pub fn next<'a>(nodes: &'a [Node], node: &Node) -> Vec<&'a Node> {
    match node.jump {
        Some(to) => nodes.iter().filter(|n| n.id == to).collect(),
        None => under(nodes, Some(node.id)).collect(),
    }
}

/// The nodes from the top down, each with how far it stands in: one step where the way parts
/// and after an answer, none where one line simply follows another.
pub fn tree(nodes: &[Node]) -> Vec<(&Node, usize)> {
    fn walk<'a>(nodes: &'a [Node], parent: Option<i64>, depth: usize, out: &mut Vec<(&'a Node, usize)>) {
        for n in under(nodes, parent) {
            out.push((n, depth));
            let part = n.choice || under(nodes, Some(n.id)).nth(1).is_some() || under(nodes, Some(n.id)).any(|c| c.choice);
            walk(nodes, Some(n.id), depth + usize::from(part), out);
        }
    }
    let mut out = Vec::new();
    walk(nodes, None, 0, &mut out);
    out
}

/// What is wrong in a dialogue: the node, and the words for it. `set` holds the variables
/// something in the project's dialogues sets.
pub fn check(nodes: &[Node], set: &BTreeSet<String>) -> Vec<(i64, String)> {
    let mut out = Vec::new();
    for (n, _) in tree(nodes) {
        if n.text.trim().is_empty() {
            out.push((n.id, "has no text".to_string()));
        }
        match tests_of(&n.needs) {
            Err(e) => out.push((n.id, format!("its condition cannot be read: {e}"))),
            Ok(groups) => {
                let names: BTreeSet<_> = groups.iter().flatten().map(|t| &t.name).filter(|name| !set.contains(*name)).collect();
                out.extend(names.into_iter().map(|name| (n.id, format!("asks for {name}, which no dialogue sets; the game has to"))));
            }
        }
        if let Err(e) = changes_of(&n.does) {
            out.push((n.id, format!("its effect cannot be read: {e}")));
        }
        if n.jump.is_some() && under(nodes, Some(n.id)).next().is_some() {
            out.push((n.id, "leads elsewhere, so what stands under it never comes".to_string()));
        }
        // A line that always comes hides everything after it.
        let mut before = under(nodes, n.parent).take_while(|b| b.id != n.id);
        if let Some(first) = before.find(|b| !b.choice && b.needs.trim().is_empty()) {
            out.push((n.id, format!("never comes: the line \"{}\" before it has no condition", short(&first.text))));
        }
    }
    // A way round with no choice on it never ends.
    for (n, _) in tree(nodes) {
        let (mut at, mut seen) = (n, HashSet::new());
        while !at.choice && seen.insert(at.id) {
            let follow = next(nodes, at);
            match follow.first() {
                Some(one) if !one.choice && one.needs.trim().is_empty() => at = one,
                _ => break,
            }
            if at.id == n.id {
                out.push((n.id, "goes round for ever: no choice on the way".to_string()));
                break;
            }
        }
    }
    out
}

/// The first words of a text.
pub fn short(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    if line.chars().count() > 40 { format!("{}...", line.chars().take(38).collect::<String>().trim_end()) } else { line.to_string() }
}

/// The dialogue as a Mermaid flowchart.
pub fn diagram(nodes: &[Node]) -> String {
    let clean = |text: &str| short(text).replace('"', "'").replace(['[', ']', '{', '}', '|', '<', '>', '#', ';'], " ");
    let mut out = String::from("flowchart TD\n    start([Start])\n");
    for (n, _) in tree(nodes) {
        let text = if n.text.trim().is_empty() { "...".to_string() } else { clean(&n.text) };
        out.push_str(&if n.choice { format!("    n{}([\"{text}\"])\n", n.id) } else if n.speaker.is_empty() { format!("    n{}[\"{text}\"]\n", n.id) } else { format!("    n{}[\"{}: {text}\"]\n", n.id, clean(&n.speaker)) });
    }
    let arrow = |from: String, to: &Node| if to.needs.trim().is_empty() { format!("    {from} --> n{}\n", to.id) } else { format!("    {from} -->|\"{}\"| n{}\n", to.needs.trim().replace('"', "'").replace("||", "or").replace("&&", "and"), to.id) };
    for n in under(nodes, None) {
        out.push_str(&arrow("start".to_string(), n));
    }
    for (n, _) in tree(nodes) {
        for to in next(nodes, n) {
            out.push_str(&arrow(format!("n{}", n.id), to));
        }
    }
    out
}

/// The dialogue as JSON for the game.
pub fn file(name: &str, nodes: &[Node]) -> std::result::Result<String, String> {
    let ids = |list: Vec<&Node>| list.iter().map(|n| format!("n{}", n.id)).collect::<Vec<_>>();
    let term = |t: &Term| json!({ "name": t.name, "op": t.op, "value": t.value });
    let mut all = Vec::new();
    for (n, _) in tree(nodes) {
        let bad = |e: String| format!("{name}, \"{}\": {e}", short(&n.text));
        let needs: Vec<_> = tests_of(&n.needs).map_err(bad)?.iter().map(|group| json!({ "all": group.iter().map(term).collect::<Vec<_>>() })).collect();
        let does: Vec<_> = changes_of(&n.does).map_err(bad)?.iter().map(term).collect();
        all.push(json!({ "id": format!("n{}", n.id), "kind": if n.choice { "choice" } else { "line" }, "speaker": n.speaker, "text": n.text, "key": n.key(), "needs": needs, "does": does, "next": ids(next(nodes, n)) }));
    }
    let start = ids(under(nodes, None).collect());
    Ok(format!("{}\n", serde_json::to_string_pretty(&json!({ "name": name, "start": start, "nodes": all })).unwrap_or_default()))
}

/// A dialogue being played: what was said, the answers open now, the variables.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Play {
    /// Speaker, text, and whether it was the player's answer.
    pub said: Vec<(String, String, bool)>,
    /// The answers: node, and whether its condition holds.
    pub open: Vec<(i64, bool)>,
    pub vars: BTreeMap<String, f64>,
    /// It goes round without an end.
    pub round: bool,
}

impl Play {
    pub fn new(nodes: &[Node], vars: BTreeMap<String, f64>) -> Play {
        let mut play = Play { vars, ..Play::default() };
        play.enter(nodes, under(nodes, None).collect());
        play
    }
    pub fn choose(&mut self, nodes: &[Node], id: i64) {
        let Some(node) = nodes.iter().find(|n| n.id == id).filter(|_| self.open.contains(&(id, true))) else { return };
        self.said.push((String::new(), node.text.clone(), true));
        apply(&node.does, &mut self.vars);
        self.enter(nodes, next(nodes, node));
    }
    /// Says line after line until the player has to answer, or nothing follows.
    fn enter<'a>(&mut self, nodes: &'a [Node], mut follow: Vec<&'a Node>) {
        self.open.clear();
        for _ in 0..ROUND {
            let Some(first) = follow.iter().find(|n| holds(&n.needs, &self.vars)) else { return };
            if first.choice {
                self.open = follow.iter().filter(|n| n.choice).map(|n| (n.id, holds(&n.needs, &self.vars))).collect();
                return;
            }
            self.said.push((first.speaker.clone(), first.text.clone(), false));
            apply(&first.does, &mut self.vars);
            follow = next(nodes, first);
        }
        self.round = true;
    }
}

/// How the open dialogue is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Tree,
    Graph,
    Play,
}

#[derive(Default)]
pub struct Desk {
    pub list: Vec<Dialogue>,
    pub open: Option<i64>,
    pub nodes: Vec<Node>,
    pub issues: Vec<(i64, String)>,
    /// The speakers of every dialogue, to pick from.
    pub speakers: Vec<String>,
    pub node: Option<i64>,
    /// The fields of the open node: speaker, text, condition, effect.
    pub fields: [TextEdit; 4],
    pub name: TextEdit,
    pub rename: Option<TextEdit>,
    pub view: View,
    pub play: Option<Play>,
    /// The variables a played dialogue starts with.
    pub vars: BTreeMap<String, f64>,
    /// Whether the next press on a node makes it the one the open node leads to.
    pub jumping: bool,
}

impl Desk {
    pub fn dialogue(&self) -> Option<&Dialogue> {
        self.list.iter().find(|d| Some(d.id) == self.open)
    }
    pub fn picked(&self) -> Option<&Node> {
        self.nodes.iter().find(|n| Some(n.id) == self.node)
    }
}

impl Store {
    pub fn dialogues(&self) -> Result<Vec<Dialogue>> {
        let mut q = self.conn.prepare("SELECT id, name FROM dialogue ORDER BY lower(name), id")?;
        let rows = q.query_map([], |r| Ok(Dialogue { id: r.get(0)?, name: r.get(1)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn add_dialogue(&self, name: &str) -> Result<i64> {
        self.conn.execute("INSERT INTO dialogue (name) VALUES (?1)", params![dialogue_name(name)?]).map_err(|e| taken(e, "A dialogue with this name exists already"))?;
        Ok(self.conn.last_insert_rowid())
    }
    pub fn rename_dialogue(&self, id: i64, name: &str) -> Result<()> {
        self.conn.execute("UPDATE dialogue SET name = ?2 WHERE id = ?1", params![id, dialogue_name(name)?]).map_err(|e| taken(e, "A dialogue with this name exists already"))?;
        Ok(())
    }
    pub fn delete_dialogue(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM dialogue WHERE id = ?1", params![id])?;
        Ok(())
    }
    pub fn nodes(&self, dialogue: i64) -> Result<Vec<Node>> {
        let mut q = self.conn.prepare("SELECT id, parent_id, kind, speaker, text, needs, does, jump FROM dialogue_node WHERE dialogue_id = ?1 ORDER BY position, id")?;
        let rows = q.query_map([dialogue], |r| Ok(Node { id: r.get(0)?, parent: r.get(1)?, choice: r.get::<_, String>(2)? == "choice", speaker: r.get(3)?, text: r.get(4)?, needs: r.get(5)?, does: r.get(6)?, jump: r.get(7)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    /// Adds a node at the end of the ones under `parent`.
    pub fn add_node(&self, dialogue: i64, parent: Option<i64>, choice: bool, speaker: &str) -> Result<i64> {
        let count: i64 = self.conn.query_row("SELECT count(*) FROM dialogue_node WHERE dialogue_id = ?1", [dialogue], |r| r.get(0))?;
        if count as usize >= MAX_NODES {
            return Err(StoreError::Invalid(format!("A dialogue holds {MAX_NODES} lines at most")));
        }
        self.conn.execute("INSERT INTO dialogue_node (dialogue_id, parent_id, position, kind, speaker) VALUES (?1, ?2, (SELECT coalesce(max(position), -1) + 1 FROM dialogue_node WHERE dialogue_id = ?1), ?3, ?4)",
            params![dialogue, parent, if choice { "choice" } else { "line" }, speaker])?;
        Ok(self.conn.last_insert_rowid())
    }
    pub fn save_node(&self, n: &Node) -> Result<()> {
        self.conn.execute("UPDATE dialogue_node SET parent_id = ?2, kind = ?3, speaker = ?4, text = ?5, needs = ?6, does = ?7, jump = ?8 WHERE id = ?1",
            params![n.id, n.parent, if n.choice { "choice" } else { "line" }, n.speaker, n.text, n.needs, n.does, n.jump])?;
        Ok(())
    }
    /// Deletes a node with everything under it.
    pub fn delete_node(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM dialogue_node WHERE id = ?1", params![id])?;
        Ok(())
    }
    /// Puts the nodes into the order given.
    pub fn order_nodes(&self, order: &[i64]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for (i, id) in order.iter().enumerate() {
            self.conn.execute("UPDATE dialogue_node SET position = ?2 WHERE id = ?1", params![id, i as i64])?;
        }
        tx.commit()?;
        Ok(())
    }
}

fn dialogue_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(|c| !(c.is_alphanumeric() || matches!(c, ' ' | '_' | '-'))) {
        return Err(StoreError::Invalid("A dialogue's name is 1 to 60 letters, digits, spaces, - and _".to_string()));
    }
    Ok(name)
}

const RUNNER: &str = include_str!("../assets/unity/CedarHubDialogue.cs");

impl State {
    fn all_nodes(&self) -> Vec<(Dialogue, Vec<Node>)> {
        let Some(store) = &self.store else { return Vec::new() };
        store.dialogues().unwrap_or_default().into_iter().map(|d| { let nodes = store.nodes(d.id).unwrap_or_default(); (d, nodes) }).collect()
    }

    /// Reads the dialogues anew.
    pub fn refresh_talk(&mut self) {
        let all = self.all_nodes();
        let desk = &mut self.talk;
        desk.list = all.iter().map(|(d, _)| d.clone()).collect();
        if desk.dialogue().is_none() {
            desk.open = desk.list.first().map(|d| d.id);
        }
        let mut set = BTreeSet::new();
        let mut speakers = BTreeSet::new();
        for (_, nodes) in &all {
            for n in nodes {
                set.extend(changes_of(&n.does).unwrap_or_default().into_iter().map(|t| t.name));
                if !n.speaker.trim().is_empty() {
                    speakers.insert(n.speaker.trim().to_string());
                }
            }
        }
        desk.speakers = speakers.into_iter().collect();
        desk.nodes = all.into_iter().find(|(d, _)| Some(d.id) == desk.open).map(|(_, n)| n).unwrap_or_default();
        desk.issues = check(&desk.nodes, &set);
        if desk.picked().is_none() {
            (desk.node, desk.jumping) = (None, false);
        }
    }

    pub fn open_talk(&mut self, id: i64) {
        self.keep_node();
        self.armed.clear();
        let desk = &mut self.talk;
        (desk.open, desk.node, desk.rename, desk.play, desk.jumping) = (Some(id), None, None, None, false);
        desk.vars.clear();
        self.refresh_talk();
        if self.talk.view == View::Play {
            self.play_talk();
        }
    }

    pub fn add_talk(&mut self) {
        let name = self.talk.name.text.clone();
        let Some(id) = self.db(|store| store.add_dialogue(&name)) else { return };
        self.talk.name = TextEdit::new("");
        self.open_talk(id);
        self.talk.view = View::Tree;
        self.add_node(false, false);
    }

    pub fn rename_talk(&mut self) {
        let (Some(id), Some(name)) = (self.talk.open, self.talk.rename.as_ref().map(|e| e.text.clone())) else { return };
        if self.db(|store| store.rename_dialogue(id, &name)).is_some() {
            self.talk.rename = None;
            self.refresh_talk();
        }
    }

    pub fn delete_talk(&mut self) {
        let Some(id) = self.talk.open.take() else { return };
        self.talk.node = None;
        self.db(|store| store.delete_dialogue(id));
        self.refresh_talk();
    }

    /// Opens a node; while a jump is being set, makes it the one the open node leads to.
    pub fn pick_node(&mut self, id: i64) {
        self.keep_node();
        self.armed.clear();
        if std::mem::take(&mut self.talk.jumping) {
            return self.set_jump(Some(id));
        }
        self.talk.node = Some(id);
        if let Some(n) = self.talk.picked().cloned() {
            self.talk.fields = [&n.speaker, &n.text, &n.needs, &n.does].map(|f| TextEdit::new(f.as_str()));
        }
    }

    /// Writes what was typed into the fields of the open node.
    pub fn keep_node(&mut self) {
        let Some(mut n) = self.talk.picked().cloned() else { return };
        let [speaker, text, needs, does] = self.talk.fields.each_ref().map(|f| f.text.clone());
        if [&speaker, &text, &needs, &does] == [&n.speaker, &n.text, &n.needs, &n.does] {
            return;
        }
        (n.speaker, n.text, n.needs, n.does) = (speaker, text, needs, does);
        self.db(|store| store.save_node(&n));
        self.refresh_talk();
    }

    /// Adds a line or a choice: under the open node, or beside it.
    pub fn add_node(&mut self, choice: bool, beside: bool) {
        self.keep_node();
        let Some(dialogue) = self.talk.open else { return };
        let here = self.talk.picked().cloned();
        let parent = match &here {
            Some(n) if beside => n.parent,
            Some(n) => Some(n.id),
            None => None,
        };
        // What follows a node that leads elsewhere would never come.
        if !beside && here.as_ref().is_some_and(|n| n.jump.is_some()) {
            return self.error("This one leads to another place. Take \"Leads to\" off first, or add beside it.");
        }
        // The speaker nearest above goes on.
        let speaker = if choice { String::new() } else {
            let mut up = here.as_ref();
            let mut speaker = String::new();
            while let Some(n) = up {
                if !n.choice && !n.speaker.is_empty() {
                    speaker = n.speaker.clone();
                    break;
                }
                up = n.parent.and_then(|p| self.talk.nodes.iter().find(|x| x.id == p));
            }
            speaker
        };
        let Some(id) = self.db(|store| store.add_node(dialogue, parent, choice, &speaker)) else { return };
        self.refresh_talk();
        if let Some(n) = here.filter(|_| beside) {
            self.put_node(id, n.parent, Some(n.id));
        }
        self.pick_node(id);
    }

    /// Puts a node under `parent`, after the node `after` or at the end.
    fn put_node(&mut self, id: i64, parent: Option<i64>, after: Option<i64>) {
        let Some(mut n) = self.talk.nodes.iter().find(|n| n.id == id).cloned() else { return };
        n.parent = parent;
        let mut order: Vec<i64> = self.talk.nodes.iter().map(|n| n.id).filter(|x| *x != id).collect();
        let at = after.and_then(|a| order.iter().position(|x| *x == a)).map_or(order.len(), |at| at + 1);
        order.insert(at, id);
        self.db(|store| store.save_node(&n).and_then(|()| store.order_nodes(&order)));
        self.refresh_talk();
    }

    /// Moves the open node among the ones beside it.
    pub fn move_node(&mut self, by: i32) {
        self.keep_node();
        let Some(n) = self.talk.picked().cloned() else { return };
        let beside: Vec<i64> = under(&self.talk.nodes, n.parent).map(|x| x.id).collect();
        let at = beside.iter().position(|x| *x == n.id).unwrap_or(0) as i32 + by;
        let Some(other) = usize::try_from(at).ok().and_then(|at| beside.get(at)).copied() else { return };
        let mut order: Vec<i64> = self.talk.nodes.iter().map(|n| n.id).collect();
        let (a, b) = (order.iter().position(|x| *x == n.id), order.iter().position(|x| *x == other));
        if let (Some(a), Some(b)) = (a, b) {
            order.swap(a, b);
            self.db(|store| store.order_nodes(&order));
            self.refresh_talk();
        }
    }

    /// Puts the open node under the one before it (`deeper`), or beside the one it is under.
    pub fn shift_node(&mut self, deeper: bool) {
        self.keep_node();
        let Some(n) = self.talk.picked().cloned() else { return };
        if deeper {
            let before = under(&self.talk.nodes, n.parent).take_while(|x| x.id != n.id).last().map(|x| x.id);
            if let Some(before) = before {
                self.put_node(n.id, Some(before), None);
            }
        } else if let Some(parent) = n.parent.and_then(|p| self.talk.nodes.iter().find(|x| x.id == p)).cloned() {
            self.put_node(n.id, parent.parent, Some(parent.id));
        }
    }

    pub fn set_jump(&mut self, to: Option<i64>) {
        self.keep_node();
        self.talk.jumping = false;
        let Some(mut n) = self.talk.picked().cloned() else { return };
        if to == Some(n.id) {
            return self.error("It cannot lead to itself");
        }
        n.jump = to;
        self.db(|store| store.save_node(&n));
        self.refresh_talk();
    }

    /// Makes a line of the open choice, or a choice of the open line.
    pub fn turn_node(&mut self, choice: bool) {
        self.keep_node();
        let Some(mut n) = self.talk.picked().cloned() else { return };
        n.choice = choice;
        self.db(|store| store.save_node(&n));
        self.refresh_talk();
    }

    pub fn delete_node(&mut self) {
        let Some(n) = self.talk.picked().cloned() else { return };
        self.db(|store| store.delete_node(n.id));
        self.talk.node = None;
        self.refresh_talk();
        if let Some(parent) = n.parent {
            self.pick_node(parent);
        }
    }

    pub fn set_talk_view(&mut self, view: View) {
        self.keep_node();
        self.talk.view = view;
        if view == View::Play {
            self.play_talk();
        }
    }

    /// Starts the dialogue from its top with the variables set.
    pub fn play_talk(&mut self) {
        self.talk.play = Some(Play::new(&self.talk.nodes, self.talk.vars.clone()));
    }

    pub fn play_choose(&mut self, id: i64) {
        if let Some(play) = &mut self.talk.play {
            play.choose(&self.talk.nodes, id);
        }
    }

    /// Changes a variable the played dialogue starts with, and starts it anew.
    pub fn play_var(&mut self, name: &str, value: f64) {
        self.talk.vars.insert(name.to_string(), value);
        self.play_talk();
    }

    /// The variables the open dialogue asks for or sets.
    pub fn talk_vars(&self) -> Vec<String> {
        let names: BTreeSet<String> = self.talk.nodes.iter().flat_map(|n| tests_of(&n.needs).unwrap_or_default().into_iter().flatten().chain(changes_of(&n.does).unwrap_or_default())).map(|t| t.name).collect();
        names.into_iter().collect()
    }

    /// The texts of every dialogue: key, text, who says it where.
    pub(crate) fn talk_texts(&self) -> Vec<(String, String, String)> {
        self.all_nodes().into_iter().flat_map(|(d, nodes)| nodes.into_iter().filter(|n| !n.text.trim().is_empty()).map(move |n| {
            let who = if n.choice { "an answer of the player".to_string() } else if n.speaker.is_empty() { "a line".to_string() } else { n.speaker.clone() };
            (n.key(), n.text.clone(), format!("{}: {who}", d.name))
        })).collect()
    }

    /// Shows the files an export of every dialogue would write.
    pub fn export_talk(&mut self) {
        self.keep_node();
        let (dir, unity) = self.export_dir("Dialogues", "dialogues");
        let mut files = Vec::new();
        for (d, nodes) in self.all_nodes() {
            match file(&d.name, &nodes) {
                Ok(text) => files.push((dir.join(format!("{}.json", d.name)), text)),
                Err(e) => return self.error(format!("{e}. Nothing was written.")),
            }
        }
        if files.is_empty() {
            return;
        }
        let count = files.len();
        files.push((dir.join("CedarHubDialogue.cs"), RUNNER.to_string()));
        self.ask_export(format!("Dialogues: {count}, each as JSON, and a script that reads and walks through them."), unity, files);
        let waits = if self.texts.list.is_empty() { self.talk_texts().len() } else { 0 };
        if waits > 0 {
            self.notice = Some(Notice::Info(format!("Texts of the dialogues that Localization does not have yet: {waits}")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: i64, parent: Option<i64>, choice: bool, text: &str, needs: &str, does: &str) -> Node {
        Node { id, parent, choice, text: text.into(), needs: needs.into(), does: does.into(), ..Node::default() }
    }

    #[test]
    fn conditions_and_effects_are_read() {
        assert_eq!(tests_of(" ").unwrap(), Vec::<Vec<Term>>::new());
        let groups = tests_of("has_key && trust >= 2 || !met").unwrap();
        assert_eq!((groups.len(), groups[0].len(), groups[0][1].op, groups[1][0].value), (2, 2, ">=", 0.0));
        for bad in ["trust = 2", "a &&", "(a)", "a b", "x > much"] {
            assert!(tests_of(bad).is_err(), "{bad}");
        }
        let vars: BTreeMap<_, _> = [("trust".to_string(), 2.0)].into();
        assert!(holds("trust >= 2", &vars) && holds("!met", &vars) && !holds("trust > 2 || met", &vars) && !holds("((", &vars));
        let changes = changes_of("trust += 1, has_key; !angry\ngold = 5").unwrap();
        assert_eq!(changes.iter().map(|c| (c.op, c.value)).collect::<Vec<_>>(), [("+=", 1.0), ("=", 1.0), ("=", 0.0), ("=", 5.0)]);
        assert!(changes_of("trust +").is_err());
    }

    /// A guard who lets in whoever has the key, and asks again when told a lie.
    fn gate() -> Vec<Node> {
        vec![
            node(1, None, false, "Back again?", "met", ""),
            node(2, None, false, "Who is there?", "", "met"),
            node(3, Some(2), true, "Open up", "has_key", "trust += 1"),
            node(4, Some(2), true, "Nobody", "", ""),
            node(5, Some(3), false, "Come in", "", ""),
            Node { jump: Some(2), ..node(6, Some(4), false, "Very funny", "", "") },
        ]
    }

    #[test]
    fn a_dialogue_plays_by_its_conditions() {
        let nodes = gate();
        let mut play = Play::new(&nodes, BTreeMap::new());
        assert_eq!((play.said.len(), play.open.clone()), (1, vec![(3, false), (4, true)]));
        play.choose(&nodes, 3);
        assert_eq!(play.said.len(), 1, "an answer whose condition fails cannot be given");
        play.choose(&nodes, 4);
        assert_eq!(play.said.iter().map(|s| s.1.as_str()).collect::<Vec<_>>(), ["Who is there?", "Nobody", "Very funny", "Who is there?"]);
        let mut play = Play::new(&nodes, [("met".to_string(), 1.0)].into());
        assert_eq!((play.said[0].1.as_str(), play.open.is_empty()), ("Back again?", true));
        play = Play::new(&nodes, [("has_key".to_string(), 1.0)].into());
        play.choose(&nodes, 3);
        assert_eq!((play.vars["trust"], play.said.last().unwrap().1.as_str(), play.open.is_empty()), (1.0, "Come in", true));
    }

    #[test]
    fn what_is_wrong_is_named() {
        let mut nodes = gate();
        let set: BTreeSet<_> = ["met".to_string()].into();
        assert_eq!(check(&nodes, &set), [(3, "asks for has_key, which no dialogue sets; the game has to".to_string())]);
        nodes.push(node(7, None, false, "", "", ""));
        nodes.push(Node { jump: Some(8), ..node(9, Some(8), false, "b", "", "") });
        nodes.push(node(8, Some(5), false, "a", "x = 1", ""));
        let words: Vec<_> = check(&nodes, &set).into_iter().map(|(id, w)| format!("{id} {w}")).collect();
        for part in ["7 has no text", "7 never comes", "8 its condition cannot be read"] {
            assert!(words.iter().any(|w| w.starts_with(part)), "{part}: {words:?}");
        }
        nodes.last_mut().unwrap().needs.clear();
        assert!(check(&nodes, &set).iter().any(|(id, w)| *id == 8 && w.starts_with("goes round")));
        let play = Play::new(&[Node { jump: Some(2), ..node(1, None, false, "a", "", "") }, Node { jump: Some(1), ..node(2, Some(1), false, "b", "", "") }], BTreeMap::new());
        assert!(play.round);
    }

    #[test]
    fn the_file_names_what_follows() {
        let text = file("Gate", &gate()).unwrap();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["start"], json!(["n1", "n2"]));
        let of = |id: &str| json["nodes"].as_array().unwrap().iter().find(|n| n["id"] == id).unwrap().clone();
        assert_eq!((of("n2")["next"].clone(), of("n6")["next"].clone(), of("n3")["needs"].clone()), (json!(["n3", "n4"]), json!(["n2"]), json!([{ "all": [{ "name": "has_key", "op": "!=", "value": 0.0 }] }])));
        assert!(file("Gate", &[node(1, None, false, "a", "((", "")]).is_err());
        assert!(diagram(&gate()).contains("n4 --> n6") && diagram(&gate()).contains("n2 -->|\"has_key\"| n3"));
    }
}
