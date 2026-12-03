//! Search over every note's title and text (plan M6).
//!
//! Reading 2,000 notes through Android's folder picker takes seconds, so search
//! answers from a [`SearchIndex`]: each note's text as plain words, keyed by its
//! path, last-modified time and size, like Home's preview index. Before a search
//! the index is brought up to date against a fresh listing ([`SearchIndex::update`]):
//! notes that are new or changed (by the app, an agent, sync or anything else) are
//! read again, notes that are gone are forgotten, and a note that was only renamed
//! keeps its text without being read (same time and size under a new name).
//!
//! The index lives in app-private storage (the app saves [`SearchIndex::to_json`]),
//! never in the notes folder.

use crate::home::{plain, title_of, Row};
use crate::storage::{Error, Result, Storage};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Notes bigger than this are found by their title only (their text would mean
/// reading and keeping megabytes).
pub const TEXT_MAX_BYTES: u64 = 512 * 1024;
const SNIPPET_CHARS: usize = 120;
/// Characters shown before the first match in a snippet.
const LEAD_CHARS: usize = 32;
const VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Doc {
    m: i64,
    s: u64,
    /// The note's text as plain words, one line per non-empty line.
    t: String,
}

/// The text of every note, kept between launches.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SearchIndex {
    v: u32,
    notes: HashMap<String, Doc>,
}

/// One note that matches a search.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub path: String,
    pub title: String,
    /// The words around the first match in the text (or the note's first words
    /// when only the title matched), with "…" where it was cut.
    pub snippet: String,
    pub modified: i64,
    /// Every search word is in the title.
    pub in_title: bool,
}

/// What [`SearchIndex::update`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Updated {
    /// Notes read from storage (new or changed).
    pub read: usize,
    /// Notes whose text was carried over from their old name (renamed or moved).
    pub renamed: usize,
    /// Notes forgotten because they are gone.
    pub forgotten: usize,
}

impl Updated {
    pub fn changed(&self) -> bool {
        self.read + self.renamed + self.forgotten > 0
    }
}

impl SearchIndex {
    /// An index saved earlier; an empty one if it is missing, damaged or old.
    pub fn from_json(bytes: &[u8]) -> SearchIndex {
        match serde_json::from_slice::<SearchIndex>(bytes) {
            Ok(i) if i.v == VERSION => i,
            _ => SearchIndex::default(),
        }
    }

    pub fn to_json(&self) -> Vec<u8> {
        let mut out = self.clone();
        out.v = VERSION;
        serde_json::to_vec(&out).unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.notes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }

    /// True if the index holds `path` as it is in `row` (same time and size).
    pub fn knows(&self, row: &Row) -> bool {
        self.notes.get(&row.path).is_some_and(|d| d.m == row.modified && d.s == row.size)
    }

    /// Brings the index up to date with `rows` (every note, from a fresh listing):
    /// forgets notes that are gone, carries a renamed note's text over to its new
    /// name, and reads the notes that are new or changed.
    pub fn update(&mut self, s: &dyn Storage, rows: &[Row]) -> Result<Updated> {
        let mut out = self.settle(rows);
        let todo: Vec<&Row> = rows.iter().filter(|r| !self.knows(r)).collect();
        for row in todo {
            match read_text(s, row) {
                Ok(t) => {
                    self.remember(row, t);
                    out.read += 1;
                }
                // Deleted since the listing: the next update forgets it.
                Err(Error::NotFound(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    /// The part of [`SearchIndex::update`] that reads nothing: forgets notes that
    /// are gone and carries renamed notes over. Returns what it did; the rows it
    /// doesn't know yet are the ones [`SearchIndex::knows`] says no to.
    pub fn settle(&mut self, rows: &[Row]) -> Updated {
        let mut out = Updated::default();
        let present: HashSet<&str> = rows.iter().map(|r| r.path.as_str()).collect();
        let gone: Vec<String> = self.notes.keys().filter(|p| !present.contains(p.as_str())).cloned().collect();
        // A note under a new name with the same time and size as exactly one note
        // that went away is that note, renamed or moved (renames keep the time).
        let mut by_stamp: HashMap<(i64, u64), Vec<String>> = HashMap::new();
        for p in &gone {
            let d = &self.notes[p];
            by_stamp.entry((d.m, d.s)).or_default().push(p.clone());
        }
        let new: Vec<&Row> = rows.iter().filter(|r| !self.notes.contains_key(&r.path)).collect();
        let mut new_by_stamp: HashMap<(i64, u64), usize> = HashMap::new();
        for r in &new {
            *new_by_stamp.entry((r.modified, r.size)).or_default() += 1;
        }
        for r in new {
            let key = (r.modified, r.size);
            if new_by_stamp[&key] != 1 {
                continue;
            }
            if let Some(olds) = by_stamp.get(&key) {
                if olds.len() == 1 {
                    if let Some(doc) = self.notes.remove(&olds[0]) {
                        self.notes.insert(r.path.clone(), doc);
                        out.renamed += 1;
                    }
                }
            }
        }
        let before = self.notes.len();
        self.notes.retain(|p, _| present.contains(p.as_str()));
        out.forgotten = before - self.notes.len();
        out
    }

    /// Remembers a note's text (as read from storage, Markdown and all).
    pub fn remember(&mut self, row: &Row, raw: String) {
        self.notes.insert(row.path.clone(), Doc { m: row.modified, s: row.size, t: text_of(&raw) });
    }

    /// Forgets one note, so the next update reads it again.
    pub fn forget(&mut self, path: &str) {
        self.notes.remove(path);
    }

    /// The notes whose title or text holds every word of `query` (any case):
    /// title matches first, then the most recently changed. At most `limit`.
    pub fn query(&self, query: &str, limit: usize) -> Vec<Found> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut found = Vec::new();
        for (path, doc) in &self.notes {
            let title = title_of(path);
            let title_lc = title.to_lowercase();
            let in_title = words.iter().all(|w| title_lc.contains(w.as_str()));
            let text_lc = if in_title { String::new() } else { doc.t.to_lowercase() };
            if !in_title && !words.iter().all(|w| title_lc.contains(w.as_str()) || text_lc.contains(w.as_str())) {
                continue;
            }
            found.push(Found {
                snippet: snippet(body(&doc.t, &title), &words),
                path: path.clone(),
                title,
                modified: doc.m,
                in_title,
            });
        }
        found.sort_by(|a, b| {
            b.in_title
                .cmp(&a.in_title)
                .then_with(|| b.modified.cmp(&a.modified))
                .then_with(|| a.path.cmp(&b.path))
        });
        found.truncate(limit);
        found
    }
}

/// A note's text from storage (empty for one too big to keep).
pub fn read_text(s: &dyn Storage, row: &Row) -> Result<String> {
    if row.size > TEXT_MAX_BYTES {
        return Ok(String::new());
    }
    let bytes = s.read(&row.path)?;
    Ok(String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).into_owned())
}

/// A note's Markdown as plain words, a line for each line with words on it. Front
/// matter and code fences' markers are left out.
pub fn text_of(raw: &str) -> String {
    let mut lines = raw.lines().peekable();
    if lines.peek().map(|l| l.trim() == "---").unwrap_or(false) {
        lines.next();
        for l in lines.by_ref() {
            if l.trim() == "---" {
                break;
            }
        }
    }
    let mut out = String::new();
    for line in lines {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            continue;
        }
        let p = plain(t);
        if p.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&p);
    }
    out
}

/// The text without a first line that repeats the title (`# Groceries` in
/// Groceries.md), for snippets.
fn body<'a>(text: &'a str, title: &str) -> &'a str {
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    if norm(first) == norm(title) {
        rest
    } else {
        text
    }
}

/// Lowercase one character to one character (so positions stay the same).
fn lc(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// Where `word` (lowercase) first starts in `chars`, by character.
fn find(chars: &[char], word: &[char]) -> Option<usize> {
    if word.is_empty() || word.len() > chars.len() {
        return None;
    }
    (0..=chars.len() - word.len()).find(|&i| chars[i..i + word.len()].iter().zip(word).all(|(a, b)| lc(*a) == *b))
}

/// The words around the first match of any search word in `text` (lines joined
/// with " · "), or the text's start if none of them is in it.
pub fn snippet(text: &str, words: &[String]) -> String {
    let chars: Vec<char> = text.chars().map(|c| if c == '\n' { '·' } else { c }).collect();
    let words: Vec<Vec<char>> = words.iter().map(|w| w.chars().map(lc).collect()).collect();
    let at = words.iter().filter_map(|w| find(&chars, w)).min();
    let mut start = match at {
        Some(i) if i > LEAD_CHARS => i - LEAD_CHARS,
        _ => 0,
    };
    // Start on a word.
    if start > 0 {
        while start < at.unwrap_or(0) && !chars[start - 1].is_whitespace() {
            start += 1;
        }
    }
    let end = (start + SNIPPET_CHARS).min(chars.len());
    let mut out: String = chars[start..end].iter().collect();
    out = out.replace('·', " · ").split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        out.insert(0, '…');
    }
    if end < chars.len() {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::Index;
    use crate::storage::fs::FsStorage;

    fn folder() -> (tempfile::TempDir, FsStorage) {
        let dir = tempfile::tempdir().unwrap();
        let s = FsStorage::new(dir.path()).unwrap();
        (dir, s)
    }

    /// Every note, as a Home rescan lists it.
    fn rows(s: &FsStorage) -> Vec<Row> {
        Index::default().scan(s).unwrap().notes
    }

    fn paths(found: &[Found]) -> Vec<&str> {
        found.iter().map(|f| f.path.as_str()).collect()
    }

    fn sample() -> (tempfile::TempDir, FsStorage, SearchIndex) {
        let (d, s) = folder();
        s.create_dir("", "Work").unwrap();
        s.create_dir("", "Ideas").unwrap();
        s.create_file("Work", "Client call.md", b"Move **launch** to Friday. Hero copy needs another pass.\n").unwrap();
        s.create_file("Work", "Q1 plan.md", b"- the extension launch waits for the store review\n").unwrap();
        s.create_file("Ideas", "Launch checklist.md", b"Icon, screenshots, privacy policy, listing\n").unwrap();
        s.create_file("", "Groceries.md", b"- [ ] Milk\n- [ ] Eggs\n").unwrap();
        s.set_age("Work/Client call.md", 3600);
        s.set_age("Work/Q1 plan.md", 7200);
        s.set_age("Ideas/Launch checklist.md", 9000);
        s.set_age("Groceries.md", 60);
        let mut i = SearchIndex::default();
        let u = i.update(&s, &rows(&s)).unwrap();
        assert_eq!(u, Updated { read: 4, renamed: 0, forgotten: 0 });
        (d, s, i)
    }

    #[test]
    fn finds_titles_first_then_newest_text_matches_with_snippets() {
        let (_d, _s, i) = sample();
        let found = i.query("launch", 50);
        assert_eq!(paths(&found), ["Ideas/Launch checklist.md", "Work/Client call.md", "Work/Q1 plan.md"]);
        assert!(found[0].in_title && !found[1].in_title);
        assert_eq!(found[1].snippet, "Move launch to Friday. Hero copy needs another pass.");
        assert_eq!(found[2].snippet, "the extension launch waits for the store review");
        // Any case, every word, in the title or the text.
        assert_eq!(paths(&i.query("LAUNCH friday", 50)), ["Work/Client call.md"]);
        assert_eq!(paths(&i.query("milk eggs", 50)), ["Groceries.md"]);
        assert!(i.query("launch milk", 50).is_empty());
        assert!(i.query("   ", 50).is_empty());
        assert_eq!(i.query("e", 2).len(), 2);
    }

    #[test]
    fn snippets_start_near_the_match() {
        let text = format!("{} needle in the end", "word ".repeat(60));
        let s = snippet(&text, &["needle".into()]);
        assert!(s.starts_with('…') && s.contains("needle in the end"), "{s}");
        assert!(s.chars().count() <= SNIPPET_CHARS + 2);
        // No match in the text (the title matched): the start of the text.
        assert_eq!(snippet("First line\nSecond", &["zzz".into()]), "First line · Second");
        // A first line that repeats the title is left out.
        assert_eq!(snippet(body("Groceries\nMilk", "Groceries"), &["milk".into()]), "Milk");
        assert_eq!(snippet(body("Other\nMilk", "Groceries"), &["milk".into()]), "Other · Milk");
        // Non-ASCII text keeps its characters.
        assert_eq!(snippet("Grüße aus München", &["münchen".into()]), "Grüße aus München");
    }

    #[test]
    fn index_updates_after_an_external_change() {
        let (_d, s, mut i) = sample();
        // Another app (an agent, sync, a file manager) rewrites a note.
        s.write("Groceries.md", b"- [ ] Oat milk\n- [ ] Saffron\n").unwrap();
        s.set_age("Groceries.md", 1);
        // And adds one, and deletes one.
        s.create_file("Ideas", "Saffron rice.md", b"Soak the saffron first\n").unwrap();
        s.delete("Work/Q1 plan.md").unwrap();
        let u = i.update(&s, &rows(&s)).unwrap();
        assert_eq!(u, Updated { read: 2, renamed: 0, forgotten: 1 });
        assert_eq!(paths(&i.query("saffron", 50)), ["Ideas/Saffron rice.md", "Groceries.md"]);
        assert!(i.query("eggs", 50).is_empty(), "the old text is gone");
        assert_eq!(paths(&i.query("launch", 50)), ["Ideas/Launch checklist.md", "Work/Client call.md"]);
        // Nothing changed: nothing is read.
        assert_eq!(i.update(&s, &rows(&s)).unwrap(), Updated::default());
        // A change that keeps the size still counts (the time moved).
        s.write("Groceries.md", b"- [ ] Oat milk\n- [ ] Saffroo\n").unwrap();
        s.set_age("Groceries.md", 0);
        assert_eq!(i.update(&s, &rows(&s)).unwrap().read, 1);
        assert_eq!(paths(&i.query("saffroo", 50)), ["Groceries.md"]);
    }

    #[test]
    fn index_updates_after_a_rename() {
        let (_d, s, mut i) = sample();
        // A rename (the editor's title, or another app) and a move to another folder.
        s.rename("Work/Client call.md", "Ramme site call.md").unwrap();
        s.move_to("Groceries.md", "Ideas").unwrap();
        let u = i.update(&s, &rows(&s)).unwrap();
        assert_eq!(u, Updated { read: 0, renamed: 2, forgotten: 0 }, "renamed notes keep their text without a read");
        assert_eq!(paths(&i.query("friday", 50)), ["Work/Ramme site call.md"]);
        assert_eq!(paths(&i.query("ramme", 50)), ["Work/Ramme site call.md"], "found by its new title");
        assert!(i.query("client", 50).is_empty(), "not by its old one");
        assert_eq!(paths(&i.query("milk", 50)), ["Ideas/Groceries.md"]);
        assert_eq!(i.len(), 4);
    }

    #[test]
    fn a_rename_and_an_edit_at_once_is_read_again() {
        let (_d, s, mut i) = sample();
        s.rename("Groceries.md", "Shopping.md").unwrap();
        s.write("Shopping.md", b"Bread\n").unwrap();
        s.set_age("Shopping.md", 0);
        let u = i.update(&s, &rows(&s)).unwrap();
        assert_eq!((u.read, u.renamed, u.forgotten), (1, 0, 1));
        assert_eq!(paths(&i.query("bread", 50)), ["Shopping.md"]);
        assert!(i.query("milk", 50).is_empty());
    }

    #[test]
    fn survives_a_restart_and_reads_nothing_known() {
        let (_d, s, i) = sample();
        let mut again = SearchIndex::from_json(&i.to_json());
        assert_eq!(again.len(), 4);
        assert_eq!(again.update(&s, &rows(&s)).unwrap(), Updated::default());
        assert_eq!(paths(&again.query("eggs", 50)), ["Groceries.md"]);
        assert!(SearchIndex::from_json(b"not json").is_empty());
        assert!(SearchIndex::from_json(br#"{"v":99,"notes":{}}"#).is_empty());
    }

    #[test]
    fn markdown_and_front_matter_are_left_out_of_the_text() {
        assert_eq!(
            text_of("---\ntags: secret\n---\n# Title\n\n- [x] **Bold** [link](https://x.y)\n```\nlet a = 1;\n```\n"),
            "Title\nBold link\nlet a = 1;"
        );
        let (_d, s) = folder();
        s.create_file("", "Big.md", &vec![b'a'; (TEXT_MAX_BYTES + 1) as usize]).unwrap();
        let mut i = SearchIndex::default();
        i.update(&s, &rows(&s)).unwrap();
        assert_eq!(paths(&i.query("big", 50)), ["Big.md"], "a big note is found by its title");
        assert!(i.query("aaaa", 50).is_empty());
    }
}
