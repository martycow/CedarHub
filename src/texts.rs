//! Localization: the texts of the game in Russian and English, what is missing or out of date,
//! AI translation that the user reads first, and CSV that Unity Localization takes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use rune::{FileDialogOptions, TextEdit, Tx};
use rusqlite::params;
use serde_json::json;

use crate::ai::{self, Ask, Mode};
use crate::app::{AiJob, AiStage, Notice, Prompt, State};
use crate::sheets::taken;
use crate::store::{Store, StoreError};

type Result<T> = std::result::Result<T, StoreError>;

/// The most texts one AI request translates.
pub const MAX_ASKED: usize = 80;
/// The biggest CSV file read.
const MAX_CSV: u64 = 8 * 1024 * 1024;
/// How many lines of the table are drawn at first, and added by More.
pub const PAGE: usize = 100;

/// One text of the game.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    /// What the game asks for it by.
    pub name: String,
    pub ru: String,
    pub en: String,
    pub note: String,
    /// `ru` or `en`: that text is older than the other one.
    pub stale: String,
}

impl Entry {
    pub fn text(&self, lang: Lang) -> &str {
        if lang == Lang::Ru { &self.ru } else { &self.en }
    }
    /// The first thing wrong with it, if any.
    pub fn trouble(&self) -> Option<Only> {
        if self.ru.trim().is_empty() {
            Some(Only::NoRu)
        } else if self.en.trim().is_empty() {
            Some(Only::NoEn)
        } else if marks(&self.ru) != marks(&self.en) {
            Some(Only::Marks)
        } else if !self.stale.is_empty() {
            Some(Only::Stale)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    pub fn id(self) -> &'static str {
        if self == Lang::Ru { "ru" } else { "en" }
    }
    pub fn other(self) -> Lang {
        if self == Lang::Ru { Lang::En } else { Lang::Ru }
    }
    /// The language a text is written in, by its letters.
    pub fn of(text: &str) -> Lang {
        let (mut ru, mut en) = (0, 0);
        for c in text.chars() {
            match c {
                '\u{0400}'..='\u{04ff}' => ru += 1,
                'a'..='z' | 'A'..='Z' => en += 1,
                _ => {}
            }
        }
        if ru > 0 && ru * 3 >= en { Lang::Ru } else { Lang::En }
    }
}

/// Which texts are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Only {
    #[default]
    All,
    NoRu,
    NoEn,
    Stale,
    Marks,
}

impl Only {
    pub const ALL: [(Only, &'static str, &'static str); 5] = [
        (Only::All, "all", "All"), (Only::NoRu, "no-ru", "No Russian"), (Only::NoEn, "no-en", "No English"), (Only::Stale, "stale", "Out of date"), (Only::Marks, "marks", "Marks differ"),
    ];
    pub fn fits(self, e: &Entry) -> bool {
        match self {
            Only::All => true,
            Only::NoRu => e.ru.trim().is_empty(),
            Only::NoEn => e.en.trim().is_empty(),
            Only::Stale => !e.stale.is_empty(),
            Only::Marks => !e.ru.trim().is_empty() && !e.en.trim().is_empty() && marks(&e.ru) != marks(&e.en),
        }
    }
}

/// What a translation has to keep as it is: `{name}`, `<b>`, `%d`, in any order.
pub fn marks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let end = match chars[i] {
            '{' => Some('}'),
            // A tag starts with a letter or a slash: `a < b` is no tag.
            '<' if chars.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic() || *c == '/') => Some('>'),
            '%' if chars.get(i + 1).is_some_and(|c| matches!(c, 'd' | 's' | 'f')) && !chars.get(i + 2).is_some_and(|c| c.is_alphabetic()) => {
                out.push(chars[i..i + 2].iter().collect());
                i += 2;
                continue;
            }
            _ => None,
        };
        if let Some(len) = end.and_then(|end| chars[i..].iter().position(|c| *c == end)) {
            out.push(chars[i..=i + len].iter().collect());
            i += len;
        }
        i += 1;
    }
    out.sort();
    out
}

/// A row of a CSV file that is to come in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Incoming {
    pub name: String,
    /// `None` when the file has no such column.
    pub ru: Option<String>,
    pub en: Option<String>,
    pub note: Option<String>,
}

#[derive(Default)]
pub struct Desk {
    pub list: Vec<Entry>,
    pub only: Only,
    pub query: TextEdit,
    pub name: TextEdit,
    /// The open text, and its fields: key, Russian, English, note.
    pub open: Option<i64>,
    pub fields: [TextEdit; 4],
    /// How many lines of the list are drawn.
    pub shown: usize,
    /// Keys the dialogues and the tables use whose text is not here, or is another one.
    pub uncollected: Vec<(String, String, String)>,
    /// What a CSV file holds, until it is taken or let go.
    pub incoming: Vec<Incoming>,
}

impl Desk {
    pub fn entry(&self) -> Option<&Entry> {
        self.list.iter().find(|e| Some(e.id) == self.open)
    }
    pub fn found(&self) -> Vec<&Entry> {
        let words = crate::find::words(&self.query.text);
        self.list.iter().filter(|e| self.only.fits(e)).filter(|e| words.is_empty() || {
            let all = format!("{} {} {} {}", e.name, e.ru, e.en, e.note).to_lowercase();
            words.iter().all(|w| all.contains(w.as_str()))
        }).collect()
    }
    pub fn dirty(&self) -> bool {
        self.entry().is_some_and(|e| [&e.name, &e.ru, &e.en, &e.note].into_iter().zip(&self.fields).any(|(a, b)| *a != b.text))
    }
}

/// The key of a text: no spaces, so it can stand in code.
pub fn check_key(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 200 || name.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, ',' | '"')) {
        return Err(StoreError::Invalid("A key is 1 to 200 characters without spaces, commas and quotes".to_string()));
    }
    Ok(name)
}

impl Store {
    pub fn texts(&self) -> Result<Vec<Entry>> {
        let mut q = self.conn.prepare("SELECT id, name, ru, en, note, stale FROM string ORDER BY name")?;
        let rows = q.query_map([], |r| Ok(Entry { id: r.get(0)?, name: r.get(1)?, ru: r.get(2)?, en: r.get(3)?, note: r.get(4)?, stale: r.get(5)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn add_text(&self, name: &str) -> Result<i64> {
        self.conn.execute("INSERT INTO string (name) VALUES (?1)", params![check_key(name)?]).map_err(|e| taken(e, "A text with this key exists already"))?;
        Ok(self.conn.last_insert_rowid())
    }
    /// Writes a text. When one language changes and the other does not, the other is out of
    /// date from now on.
    pub fn save_text(&self, e: &Entry) -> Result<()> {
        let was = self.texts()?.into_iter().find(|w| w.id == e.id).unwrap_or_default();
        let (ru, en) = (was.ru != e.ru, was.en != e.en);
        let stale = match (ru, en) {
            (true, true) => "",
            (true, false) if was.stale == "ru" => "",
            (false, true) if was.stale == "en" => "",
            (true, false) => "en",
            (false, true) => "ru",
            (false, false) => e.stale.as_str(),
        };
        // An empty text is missing, not old; and where one is missing, the other is the source.
        let stale = if e.ru.trim().is_empty() || e.en.trim().is_empty() || was.ru.trim().is_empty() || was.en.trim().is_empty() { "" } else { stale };
        self.conn.execute("UPDATE string SET name = ?2, ru = ?3, en = ?4, note = ?5, stale = ?6 WHERE id = ?1", params![e.id, check_key(&e.name)?, e.ru, e.en, e.note, stale]).map_err(|e| taken(e, "A text with this key exists already"))?;
        Ok(())
    }
    pub fn delete_text(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM string WHERE id = ?1", params![id])?;
        Ok(())
    }
    /// Puts texts of dialogues and tables in: new keys are made, and a known key gets the new
    /// text in the language it is written in. Returns how many changed.
    pub fn collect_texts(&self, found: &[(String, String, String)]) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let mut known: BTreeMap<String, Entry> = self.texts()?.into_iter().map(|e| (e.name.clone(), e)).collect();
        let mut count = 0;
        for (key, text, note) in found {
            let mut entry = match known.remove(key) {
                Some(e) => e,
                None => Entry { id: self.add_text(key)?, name: key.clone(), note: note.clone(), ..Entry::default() },
            };
            if entry.text(Lang::of(text)) != text {
                if Lang::of(text) == Lang::Ru { entry.ru = text.clone() } else { entry.en = text.clone() }
                self.save_text(&entry)?;
                count += 1;
            }
        }
        tx.commit()?;
        Ok(count)
    }
    /// Takes the rows of a CSV file: new keys, and texts the file has. An empty cell changes
    /// nothing. With `replace` off only empty texts are filled.
    pub fn take_texts(&self, rows: &[Incoming], replace: bool) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let mut known: BTreeMap<String, Entry> = self.texts()?.into_iter().map(|e| (e.name.clone(), e)).collect();
        let mut count = 0;
        for row in rows {
            let mut entry = match known.remove(&row.name) {
                Some(e) => e,
                None => Entry { id: self.add_text(&row.name)?, name: row.name.clone(), ..Entry::default() },
            };
            let was = entry.clone();
            for (have, new) in [(&mut entry.ru, &row.ru), (&mut entry.en, &row.en), (&mut entry.note, &row.note)] {
                if let Some(new) = new.as_ref().filter(|n| !n.is_empty() && (replace || have.is_empty())) {
                    *have = new.clone();
                }
            }
            if entry != was {
                self.save_text(&entry)?;
                count += 1;
            }
            known.insert(entry.name.clone(), entry);
        }
        tx.commit()?;
        Ok(count)
    }
}

/// How many texts of a CSV file are new, and how many differ from what is here.
pub fn compare(rows: &[Incoming], list: &[Entry]) -> (usize, usize, usize) {
    let (mut new, mut fill, mut differ) = (0, 0, 0);
    for row in rows {
        match list.iter().find(|e| e.name == row.name) {
            None => new += 1,
            Some(e) => {
                let sides = [(&e.ru, &row.ru), (&e.en, &row.en), (&e.note, &row.note)];
                let text = |n: &Option<String>| n.clone().filter(|n| !n.is_empty());
                if sides.iter().any(|(have, n)| text(n).is_some_and(|n| !have.is_empty() && **have != n)) {
                    differ += 1;
                } else if sides.iter().any(|(have, n)| text(n).is_some() && have.is_empty()) {
                    fill += 1;
                }
            }
        }
    }
    (new, fill, differ)
}

/// The rows of a CSV text: fields by commas, quotes around a field that holds one.
pub fn csv(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // A spreadsheet set to Russian writes semicolons.
    let first = text.lines().next().unwrap_or_default();
    let comma = if first.matches(';').count() > first.matches(',').count() { ';' } else { ',' };
    let (mut rows, mut row, mut field, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => { field.push('"'); chars.next(); }
            '"' if quoted => quoted = false,
            '"' if field.is_empty() => quoted = true,
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            c if c == comma && !quoted => row.push(std::mem::take(&mut field)),
            c => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows.retain(|r| r.iter().any(|f| !f.is_empty()));
    rows
}

fn csv_field(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r', ';']) || text.starts_with(' ') || text.ends_with(' ') { format!("\"{}\"", text.replace('"', "\"\"")) } else { text.to_string() }
}

/// The texts as Unity Localization's CSV: its default column names, keys without ids.
pub fn csv_file(list: &[Entry]) -> String {
    let mut out = String::from("Key,Shared Comments,English(en),Russian(ru)\n");
    for e in list {
        out.push_str(&[&e.name, &e.note, &e.en, &e.ru].map(|f| csv_field(f)).join(","));
        out.push('\n');
    }
    out
}

/// The texts as JSON, for a game without the Localization package.
pub fn json_file(list: &[Entry]) -> String {
    let texts: Vec<_> = list.iter().map(|e| json!({ "key": e.name, "ru": e.ru, "en": e.en })).collect();
    format!("{}\n", serde_json::to_string_pretty(&json!({ "texts": texts })).unwrap_or_default())
}

/// Reads the rows of a CSV file by its head: `Key`, and a column per language.
pub fn incoming(text: &str) -> std::result::Result<Vec<Incoming>, String> {
    let rows = csv(text);
    let head: Vec<String> = rows.first().map(|r| r.iter().map(|f| f.trim().to_lowercase()).collect()).unwrap_or_default();
    let find = |names: &[&str]| head.iter().position(|h| names.contains(&h.as_str()));
    let key = find(&["key", "id", "ключ"]).ok_or("The file has no Key column in its first line")?;
    let ru = find(&["russian(ru)", "russian (ru)", "russian", "ru", "русский"]);
    let en = find(&["english(en)", "english (en)", "english", "en", "английский"]);
    let note = find(&["shared comments", "comment", "comments", "note", "notes"]);
    if ru.is_none() && en.is_none() {
        return Err("The file has no Russian or English column".to_string());
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (i, row) in rows.iter().enumerate().skip(1) {
        let at = |c: Option<usize>| c.map(|c| row.get(c).cloned().unwrap_or_default());
        let name = row.get(key).map(|k| k.trim().to_string()).unwrap_or_default();
        check_key(&name).map_err(|e| format!("Line {}: {e}", i + 1))?;
        if !seen.insert(name.clone()) {
            return Err(format!("Line {}: the key {name} stands there twice", i + 1));
        }
        out.push(Incoming { name, ru: at(ru), en: at(en), note: at(note) });
    }
    Ok(out)
}

/// A text on one line of an AI request, and back.
fn packed(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n")
}
fn unpacked(text: &str) -> String {
    let (mut out, mut chars) = (String::new(), text.chars());
    while let Some(c) = chars.next() {
        match (c, c == '\\') {
            (_, true) => match chars.next() { Some('n') => out.push('\n'), Some(other) => out.push(other), None => out.push('\\') },
            _ => out.push(c),
        }
    }
    out
}

/// The lines `key = text` of a request or a reply.
pub fn pairs(text: &str) -> Vec<(String, String)> {
    text.lines().filter(|l| !l.starts_with("# ")).filter_map(|l| l.split_once(" = ")).map(|(k, v)| (k.trim().trim_start_matches("- ").trim_matches('`').to_string(), unpacked(v.trim()))).filter(|(k, v)| !k.is_empty() && !v.is_empty()).collect()
}

impl State {
    /// Reads the texts anew; the fields of the open one stay as typed.
    pub fn refresh_texts(&mut self) {
        let found = self.sheet_texts().into_iter().chain(self.talk_texts());
        let found: Vec<_> = found.collect();
        self.texts.list = self.store.as_ref().and_then(|s| s.texts().ok()).unwrap_or_default();
        self.texts.shown = self.texts.shown.max(PAGE);
        let list = &self.texts.list;
        self.texts.uncollected = found.into_iter().filter(|(key, text, _)| list.iter().find(|e| e.name == *key).is_none_or(|e| e.text(Lang::of(text)) != text)).collect();
        if self.texts.entry().is_none() {
            self.texts.open = None;
        }
    }

    /// Opens a text. What was typed into the one before is kept first.
    pub fn open_text(&mut self, id: i64) {
        if self.texts.dirty() && !self.save_text() {
            return;
        }
        self.armed.clear();
        self.texts.open = Some(id);
        if let Some(e) = self.texts.entry().cloned() {
            self.texts.fields = [&e.name, &e.ru, &e.en, &e.note].map(|f| TextEdit::new(f.as_str()));
        }
    }

    /// Closes the open text, keeping what was typed.
    pub fn close_text(&mut self) {
        if !self.texts.dirty() || self.save_text() {
            self.texts.open = None;
        }
    }

    pub fn save_text(&mut self) -> bool {
        let Some(mut e) = self.texts.entry().cloned() else { return true };
        let [name, ru, en, note] = self.texts.fields.each_ref().map(|f| f.text.clone());
        (e.name, e.ru, e.en, e.note) = (name.trim().to_string(), ru, en, note);
        let done = self.db(|store| store.save_text(&e)).is_some();
        if done {
            self.texts.fields[0] = TextEdit::new(&e.name);
            self.refresh_texts();
        }
        done
    }

    /// Says that the older text is right as it is.
    pub fn text_checked(&mut self) {
        if !self.save_text() {
            return;
        }
        let Some(mut e) = self.texts.entry().cloned() else { return };
        e.stale.clear();
        self.db(|store| store.save_text(&e));
        self.refresh_texts();
    }

    pub fn add_text(&mut self) {
        let name = self.texts.name.text.clone();
        if let Some(id) = self.db(|store| store.add_text(&name)) {
            self.texts.name = TextEdit::new("");
            (self.texts.only, self.texts.query) = (Only::All, TextEdit::new(""));
            self.refresh_texts();
            self.open_text(id);
        }
    }

    pub fn delete_text(&mut self) {
        let Some(id) = self.texts.open.take() else { return };
        self.db(|store| store.delete_text(id));
        self.refresh_texts();
    }

    /// Takes the texts of the dialogues and the tables that are not here yet.
    pub fn collect_texts(&mut self) {
        if self.texts.dirty() && !self.save_text() {
            return;
        }
        let found = self.texts.uncollected.clone();
        let Some(count) = self.db(|store| store.collect_texts(&found)) else { return };
        self.refresh_texts();
        if let Some(id) = self.texts.open {
            self.texts.open = None;
            self.open_text(id);
        }
        self.notice = Some(Notice::Info(format!("Taken from dialogues and tables: {count}")));
    }

    /// The texts that wait for a translation into `lang`: without one, or with an old one.
    pub fn to_translate(&self, lang: Lang) -> Vec<&Entry> {
        self.texts.list.iter().filter(|e| !e.text(lang.other()).trim().is_empty() && (e.text(lang).trim().is_empty() || e.stale == lang.id())).collect()
    }

    /// Opens the confirmation of an AI translation into `lang`. Nothing is sent before Send.
    pub fn ask_translate(&mut self, lang: Lang) {
        if self.prompt.is_some() || (self.texts.dirty() && !self.save_text()) {
            return;
        }
        let all = self.to_translate(lang);
        let mut text = String::new();
        let mut count = 0;
        for e in all.iter().take(MAX_ASKED) {
            let mut lines = String::new();
            if !e.note.trim().is_empty() {
                lines.push_str(&format!("# {}\n", e.note.trim().replace('\n', " ")));
            }
            lines.push_str(&format!("{} = {}\n", e.name, packed(e.text(lang.other()))));
            if (text.len() + lines.len()) as u64 > ai::MAX_CONTEXT_BYTES {
                break;
            }
            text.push_str(&lines);
            count += 1;
        }
        if count == 0 {
            self.notice = Some(Notice::Info("Every text has this language already".to_string()));
            return;
        }
        let rest = all.len() - count;
        let subject = format!("texts of the game, {count}{}", if rest > 0 { format!(" ({rest} more wait for the next request)") } else { String::new() });
        let provider = self.settings.ai_provider;
        let into = if lang == Lang::Ru { ai::Edit::Russian } else { ai::Edit::English };
        let ask = Ask { provider, model: self.settings.ai_models[provider.index()].clone(), lm_url: self.settings.lm_studio_url.clone(), mode: Mode::Strings(into), text, images: Vec::new() };
        self.ai_job = Some(AiJob { preview: TextEdit::new(ask.preview()), ask, stage: AiStage::Confirm, subject, result: TextEdit::new(""), target: String::new(), span: None });
        self.prompt = Some(Prompt::Ai);
    }

    /// Puts the translations the user has read into the table: only keys that were sent, and
    /// only where the source is still the text that was sent.
    pub(crate) fn take_translation(&mut self, lang: Lang, sent: &str, reply: &str) {
        let sent: BTreeMap<String, String> = pairs(sent).into_iter().collect();
        let (mut done, mut left) = (0, 0);
        for (key, text) in pairs(reply) {
            let entry = self.texts.list.iter().find(|e| e.name == key).cloned();
            match (sent.get(&key), entry) {
                (Some(source), Some(mut e)) if e.text(lang.other()).trim() == source.trim() => {
                    let same = e.text(lang) == text;
                    if lang == Lang::Ru { e.ru = text } else { e.en = text }
                    if same {
                        e.stale.clear();
                    }
                    if self.db(|store| store.save_text(&e)).is_none() {
                        break;
                    }
                    done += 1;
                }
                _ => left += 1,
            }
        }
        self.refresh_texts();
        if let Some(id) = self.texts.open {
            self.texts.open = None;
            self.open_text(id);
        }
        if done > 0 || left > 0 {
            self.notice = Some(Notice::Info(format!("Translations put in: {done}{}", if left > 0 { format!("; lines passed over: {left} (an unknown key, or a source that changed meanwhile)") } else { String::new() })));
        } else {
            self.error("The reply holds no lines `key = text`. Nothing was changed.");
        }
    }

    /// Shows the file dialog for a CSV file.
    pub fn ask_csv(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Take texts from a CSV file".into(), directory: self.root.as_ref().map(|r| r.path().to_path_buf()), ..Default::default() };
        tx.open_file(options, |s: &mut State, result, _| match result {
            Ok(Some(path)) => s.csv_path(&path),
            Ok(None) => {}
            Err(e) => s.error(format!("Cannot show the file dialog: {e}")),
        });
    }

    /// Reads a CSV file and shows what it would change.
    pub fn csv_path(&mut self, path: &std::path::Path) {
        if self.prompt.is_some() {
            return;
        }
        let read = match std::fs::metadata(path) {
            Ok(m) if m.len() > MAX_CSV => Err("The file is over 8 MB".to_string()),
            _ => std::fs::read_to_string(path).map_err(|e| format!("Cannot read {}: {e}", path.display())),
        };
        match read.and_then(|text| incoming(&text)) {
            Ok(rows) if rows.is_empty() => self.error("The file has no texts under its first line"),
            Ok(rows) => {
                self.texts.incoming = rows;
                self.prompt = Some(Prompt::Texts);
            }
            Err(e) => self.error(e),
        }
    }

    pub fn take_csv(&mut self, replace: bool) {
        if self.prompt != Some(Prompt::Texts) || (self.texts.dirty() && !self.save_text()) {
            return;
        }
        self.prompt = None;
        let rows = std::mem::take(&mut self.texts.incoming);
        let Some(count) = self.db(|store| store.take_texts(&rows, replace)) else { return };
        self.refresh_texts();
        if let Some(id) = self.texts.open {
            self.texts.open = None;
            self.open_text(id);
        }
        self.notice = Some(Notice::Info(format!("Taken from the file: {count}")));
    }

    pub fn export_texts(&mut self) {
        if self.texts.dirty() && !self.save_text() {
            return;
        }
        let (dir, unity) = self.export_dir("Localization", "localization");
        let missing = self.texts.list.iter().filter(|e| e.ru.trim().is_empty() || e.en.trim().is_empty()).count();
        let mut about = format!("{} texts: a CSV file for Unity's Localization package (String Table Collection, Import, CSV (Merge)) and the same as JSON.", self.texts.list.len());
        if missing > 0 {
            about.push_str(&format!(" {missing} of them lack a language."));
        }
        let files: Vec<(PathBuf, String)> = vec![(dir.join("CedarHub texts.csv"), csv_file(&self.texts.list)), (dir.join("CedarHub texts.json"), json_file(&self.texts.list))];
        if !self.texts.list.is_empty() {
            self.ask_export(about, unity, files);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_found_in_any_order() {
        assert_eq!(marks("Take {count} of <b>{item}</b>, 5 < 6, %d%"), marks("<b>{item}</b>: {count}, %d"));
        assert_ne!(marks("Hello {name}"), marks("Привет {имя}"));
        assert!(marks("a { b, 100% sure").is_empty());
    }

    #[test]
    fn a_changed_source_makes_the_other_text_old() {
        let s = Store::in_memory().unwrap();
        let id = s.add_text("menu.start").unwrap();
        assert!(s.add_text("menu.start").is_err() && s.add_text("menu start").is_err());
        let get = || s.texts().unwrap().remove(0);
        let save = |ru: &str, en: &str| s.save_text(&Entry { id, name: "menu.start".into(), ru: ru.into(), en: en.into(), ..get() }).unwrap();
        save("Начать", "");
        assert_eq!((get().stale.as_str(), get().trouble()), ("", Some(Only::NoEn)));
        save("Начать", "Start");
        assert_eq!(get().trouble(), None);
        save("Начать смену", "Start");
        assert_eq!((get().stale.as_str(), get().trouble()), ("en", Some(Only::Stale)));
        save("Начать смену", "Start the shift");
        assert_eq!(get().stale, "");
        // The text of a dialogue changed: the language it is written in follows.
        assert_eq!(s.collect_texts(&[("menu.start".into(), "Начать ночь".into(), String::new()), ("gate.1".into(), "Who is there?".into(), "Guard".into())]).unwrap(), 2);
        let all = s.texts().unwrap();
        assert_eq!((all[0].en.as_str(), all[0].note.as_str(), all[1].stale.as_str()), ("Who is there?", "Guard", "en"));
    }

    #[test]
    fn csv_goes_out_and_comes_back() {
        let list = vec![
            Entry { id: 1, name: "a".into(), ru: "Раз, \"два\"\nтри".into(), en: "One".into(), note: "Counting".into(), stale: String::new() },
            Entry { id: 2, name: "b".into(), ru: String::new(), en: "Two".into(), ..Entry::default() },
        ];
        let text = csv_file(&list);
        assert!(text.starts_with("Key,Shared Comments,English(en),Russian(ru)\na,Counting,One,\"Раз, \"\"два\"\"\nтри\"\n"), "{text}");
        let back = incoming(&text).unwrap();
        assert_eq!((back[0].ru.as_deref(), back[1].en.as_deref()), (Some("Раз, \"два\"\nтри"), Some("Two")));
        assert_eq!(incoming("\u{feff}key;ru\nx;да, нет\n").unwrap()[0], Incoming { name: "x".into(), ru: Some("да, нет".into()), en: None, note: None });
        assert!(incoming("name,ru\na,b\n").is_err());
        let s = Store::in_memory().unwrap();
        s.take_texts(&back, false).unwrap();
        let again = [Incoming { name: "a".into(), ru: Some("Четыре".into()), en: Some(String::new()), note: None }, Incoming { name: "b".into(), ru: Some("Два".into()), en: None, note: None }, Incoming { name: "c".into(), ..Incoming::default() }];
        assert_eq!(compare(&again, &s.texts().unwrap()), (1, 1, 1));
        s.take_texts(&again, false).unwrap();
        let all = s.texts().unwrap();
        assert_eq!((all[0].ru.as_str(), all[0].en.as_str(), all[1].ru.as_str()), ("Раз, \"два\"\nтри", "One", "Два"));
        s.take_texts(&again, true).unwrap();
        assert_eq!(s.texts().unwrap()[0].ru, "Четыре");
    }

    #[test]
    fn lines_of_a_translation_keep_their_breaks() {
        let text = format!("# Guard\ngate.1 = {}\n", packed("Stop!\nC:\\new"));
        assert_eq!(text.lines().count(), 2);
        assert_eq!(pairs(&text), [("gate.1".to_string(), "Stop!\nC:\\new".to_string())]);
        assert_eq!(pairs("Here you are:\n- `a` = Да\nb =\n"), [("a".to_string(), "Да".to_string())]);
    }
}
