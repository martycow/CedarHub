//! What generation cost: one line per paid request, kept next to `settings.toml`
//! (`spending.tsv`). Only what a provider itself reports is counted as an amount; CedarHub
//! holds no price list, so it never turns a request into money on its own. No UI.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const FILE: &str = "spending.tsv";
/// The log is read up to this size; older lines beyond it are not counted.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// One paid request.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Seconds since 1970.
    pub at: u64,
    pub provider: String,
    /// `image`, `sound` or `model`.
    pub kind: String,
    /// How many pictures, sounds or models were asked for.
    pub results: u32,
    /// What the provider said the request cost, in `unit`; `None` when it said nothing.
    pub amount: Option<f64>,
    pub unit: String,
}

impl Entry {
    pub fn now(provider: &str, kind: &str, results: u32, amount: Option<f64>, unit: &str) -> Entry {
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Entry { at, provider: provider.to_string(), kind: kind.to_string(), results, amount: amount.filter(|a| a.is_finite() && *a >= 0.0), unit: unit.to_string() }
    }

    fn line(&self) -> String {
        let clean = |s: &str| s.chars().filter(|c| !c.is_control()).collect::<String>();
        format!("{}\t{}\t{}\t{}\t{}\t{}\n", self.at, clean(&self.provider), clean(&self.kind), self.results, self.amount.map_or(String::new(), |a| a.to_string()), clean(&self.unit))
    }

    fn parse(line: &str) -> Option<Entry> {
        let mut parts = line.split('\t');
        let entry = Entry {
            at: parts.next()?.parse().ok()?,
            provider: parts.next().filter(|p| !p.is_empty())?.to_string(),
            kind: parts.next()?.to_string(),
            results: parts.next()?.parse().ok()?,
            amount: parts.next().and_then(|a| a.parse::<f64>().ok()).filter(|a| a.is_finite() && *a >= 0.0),
            unit: parts.next().unwrap_or_default().to_string(),
        };
        Some(entry)
    }
}

/// The log of this machine's user: next to the settings file.
pub fn default_path() -> Option<PathBuf> {
    Some(crate::settings::default_path()?.parent()?.join(FILE))
}

/// Adds `entry` to the log at `path`. Lines are only ever added.
pub fn append(path: &Path, entry: &Entry) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(entry.line().as_bytes())
}

/// Adds `entry` to the user's log. A log that cannot be written loses the line, never the
/// generation: the result matters more than its bookkeeping.
pub fn record(entry: Entry) {
    if let Some(path) = default_path() {
        let _ = append(&path, &entry);
    }
}

/// The entries of the log at `path`; a missing file gives none and a broken line is passed over.
pub fn load(path: &Path) -> Vec<Entry> {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_FILE_BYTES => {}
        _ => return Vec::new(),
    }
    fs::read_to_string(path).unwrap_or_default().lines().filter_map(Entry::parse).collect()
}

/// What went to one provider.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub provider: String,
    pub requests: u32,
    pub results: u32,
    /// The sum of what the provider reported, in `unit`.
    pub amount: f64,
    pub unit: String,
    /// How many of the requests came with a reported cost.
    pub reported: u32,
}

impl Line {
    /// The amount in words: what was reported, and how much of the count it covers.
    pub fn cost(&self) -> String {
        let amount = if self.amount.fract() == 0.0 { format!("{}", self.amount as u64) } else { format!("{:.2}", self.amount) };
        match (self.reported, self.reported == self.requests) {
            (0, _) => "cost not reported by the provider".to_string(),
            (_, true) => format!("{amount} {} (reported)", self.unit),
            (n, false) => format!("{amount} {} (reported for {n} of {} requests)", self.unit, self.requests),
        }
    }
}

/// The entries from `since` on, summed per provider, in the order the providers first appear.
pub fn summary(entries: &[Entry], since: u64) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for entry in entries.iter().filter(|e| e.at >= since) {
        let index = lines.iter().position(|l| l.provider == entry.provider).unwrap_or_else(|| {
            lines.push(Line { provider: entry.provider.clone(), requests: 0, results: 0, amount: 0.0, unit: entry.unit.clone(), reported: 0 });
            lines.len() - 1
        });
        let line = &mut lines[index];
        line.requests += 1;
        line.results += entry.results;
        if let Some(amount) = entry.amount {
            line.amount += amount;
            line.reported += 1;
            if line.unit.is_empty() {
                line.unit = entry.unit.clone();
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_only_grows_and_sums_what_the_providers_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config").join(FILE);
        assert!(load(&path).is_empty());
        let entry = |at, provider: &str, results, amount: Option<f64>, unit: &str| Entry { at, provider: provider.to_string(), kind: "image".to_string(), results, amount, unit: unit.to_string() };
        for e in [entry(100, "Leonardo", 4, Some(24.0), "credits"), entry(200, "Leonardo", 1, None, "credits"), entry(300, "OpenAI Images", 1, Some(1234.0), "tokens"), entry(400, "ElevenLabs", 1, None, "credits")] {
            append(&path, &e).unwrap();
        }
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"broken line\n\tx\n").unwrap();
        let entries = load(&path);
        assert_eq!(entries.len(), 4);
        let all = summary(&entries, 0);
        assert_eq!(all.iter().map(|l| (l.provider.as_str(), l.requests, l.results, l.cost())).collect::<Vec<_>>(), vec![
            ("Leonardo", 2, 5, "24 credits (reported for 1 of 2 requests)".to_string()),
            ("OpenAI Images", 1, 1, "1234 tokens (reported)".to_string()),
            ("ElevenLabs", 1, 1, "cost not reported by the provider".to_string()),
        ]);
        assert_eq!(summary(&entries, 250).len(), 2);
        // A tab or a line break in a name cannot break the log.
        assert_eq!(Entry::parse(entry(1, "A\tB\n", 1, Some(f64::NAN), "u").line().trim_end_matches('\n')).map(|e| (e.provider, e.amount)), Some(("AB".to_string(), None)));
    }
}
