//! Design documents: assembling selected design blocks into one Markdown text.
//!
//! This is *source-only* assembly (docs/PLAN.md): the text is exactly what the blocks say, in
//! the chosen order. Nothing is written or reworded here. Each section starts with a comment
//! naming the block and the block version it came from, so a document can be traced back.

use crate::store::Section;

/// The folder in the project that exported documents go to.
pub const EXPORT_DIR: &str = "documents";

/// The trace comment that precedes a section.
pub fn trace(section: &Section) -> String {
    format!("<!-- cedarhub:block {} v{} -->", section.block_id, section.version)
}

/// `body` with every ATX heading outside fenced code moved `by` levels down (at most to 6),
/// so block headings sit under the section heading.
fn demote(body: &str, by: usize) -> String {
    let mut fence: Option<(char, usize)> = None;
    body.lines()
        .map(|line| {
            let trimmed = line.trim_start();
            let mark = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'));
            let run = mark.map_or(0, |c| trimmed.chars().take_while(|x| *x == c).count());
            match (fence, mark) {
                (Some((c, n)), Some(m)) if m == c && run >= n && trimmed[run..].trim().is_empty() => fence = None,
                (Some(_), _) => {}
                (None, Some(m)) if run >= 3 => fence = Some((m, run)),
                (None, _) => {
                    let hashes = line.bytes().take_while(|b| *b == b'#').count();
                    if (1..=6).contains(&hashes) && (line.len() == hashes || line.as_bytes()[hashes] == b' ') {
                        return format!("{}{}", "#".repeat((hashes + by).min(6)), &line[hashes..]);
                    }
                }
            }
            line.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The document as Markdown: the title, then each section as a trace comment, the block title
/// as a second-level heading and the block text with its headings moved under it.
pub fn assemble(title: &str, sections: &[Section]) -> String {
    let mut out = format!("# {}\n", title.trim());
    for section in sections {
        out.push_str(&format!("\n{}\n## {}\n", trace(section), section.title.trim()));
        let body = demote(section.body_md.trim_matches('\n'), 2);
        if !body.trim().is_empty() {
            out.push_str(&format!("\n{}\n", body.trim_end()));
        }
    }
    out
}

/// A short stable fingerprint of a text (FNV-1a, 64 bit), to tell whether an exported file
/// still holds what was written. Not a security hash.
pub fn fingerprint(text: &str) -> String {
    fingerprint_of(text.as_bytes())
}

/// The same of a file that is not text.
pub fn fingerprint_of(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        h = (h ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// How the last exported file of a document relates to the document now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Export {
    /// Never exported.
    Never,
    /// The file holds what the document assembles to now.
    Current,
    /// The document has changed since the export (a block, the order or the title).
    Behind,
    /// The file was changed after the export, outside CedarHub's Export.
    Edited,
    /// The file is gone.
    Missing,
}

impl Export {
    /// A short tag for lists; `None` when there is nothing to say.
    pub fn tag(self) -> Option<&'static str> {
        match self {
            Export::Never | Export::Current => None,
            Export::Behind => Some("export old"),
            Export::Edited => Some("file edited"),
            Export::Missing => Some("file gone"),
        }
    }
}

/// Compares the exported file with the document: `exported` is the fingerprint stored at the
/// export, `on_disk` the file's text now (`None` when it cannot be read), `now` what the
/// document assembles to.
pub fn export_state(exported: Option<&str>, on_disk: Option<&str>, now: &str) -> Export {
    match (exported, on_disk) {
        (None, _) => Export::Never,
        (Some(_), None) => Export::Missing,
        (Some(hash), Some(disk)) if fingerprint(disk) != hash => Export::Edited,
        (Some(hash), Some(_)) if fingerprint(now) != hash => Export::Behind,
        _ => Export::Current,
    }
}

/// A file name for the exported document: the title with the characters a file name cannot
/// hold replaced, and `.md`.
pub fn file_name(title: &str) -> String {
    let clean: String = title.trim().chars().map(|c| if matches!(c, '/' | '\\' | ':' | '\0') || c.is_control() { '-' } else { c }).collect();
    let clean = clean.trim_start_matches('.').trim();
    let clean: String = clean.chars().take(120).collect();
    format!("{}.md", if clean.is_empty() { "Document" } else { &clean })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_is_current_behind_edited_or_missing() {
        let hash = fingerprint("# Game\n");
        assert_eq!(hash, fingerprint("# Game\n"));
        assert_ne!(hash, fingerprint("# Game\n\n"));
        assert_eq!(export_state(None, Some("x"), "x"), Export::Never);
        assert_eq!(export_state(Some(&hash), Some("# Game\n"), "# Game\n"), Export::Current);
        assert_eq!(export_state(Some(&hash), Some("# Game\n"), "# Game 2\n"), Export::Behind);
        assert_eq!(export_state(Some(&hash), Some("# Mine\n"), "# Game\n"), Export::Edited);
        assert_eq!(export_state(Some(&hash), None, "# Game\n"), Export::Missing);
        assert_eq!((Export::Behind.tag(), Export::Current.tag()), (Some("export old"), None));
    }

    fn section(id: &str, version: i64, title: &str, body: &str) -> Section {
        Section { block_id: id.to_string(), version, latest: version, title: title.to_string(), body_md: body.to_string() }
    }

    #[test]
    fn assembles_sections_with_traces_and_demoted_headings() {
        let sections = [section("a1", 3, "Controls", "# Movement\n\nWASD\n\n```\n# not a heading\n```\n##### Deep\n"), section("b2", 1, "Empty", "")];
        assert_eq!(
            assemble(" GDD ", &sections),
            "# GDD\n\n<!-- cedarhub:block a1 v3 -->\n## Controls\n\n### Movement\n\nWASD\n\n```\n# not a heading\n```\n###### Deep\n\n<!-- cedarhub:block b2 v1 -->\n## Empty\n"
        );
        assert_eq!(assemble("Only", &[]), "# Only\n");
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_name("Game: design / v2"), "Game- design - v2.md");
        assert_eq!(file_name("  ..hidden "), "hidden.md");
        assert_eq!(file_name("/"), "-.md");
        assert_eq!(file_name(" "), "Document.md");
    }
}
