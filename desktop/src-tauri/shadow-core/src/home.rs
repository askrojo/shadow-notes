//! What Home lists: every note with its folder, when it changed and a line of its
//! text, plus every folder (for the chips and the drawer).
//!
//! Android has no file watcher for a picked folder (plan W1), so Home rescans on
//! start, on resume and after the app's own changes. A rescan lists folders only
//! (one query per folder on Android) and never reads a note it has seen before:
//! the [`Index`] keeps each note's preview line keyed by its path, last-modified
//! time and size, so only new or changed notes are read again, and that happens
//! after the list is on screen ([`Index::stale`], [`Index::fill`]).
//!
//! The index lives in app-private storage (the app saves [`Index::to_json`]), never
//! in the notes folder.

use crate::storage::{join, Error, Result, Storage};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Notes bigger than this get no preview line (it would mean reading megabytes).
pub const PREVIEW_MAX_BYTES: u64 = 512 * 1024;
const PREVIEW_CHARS: usize = 140;
const VERSION: u32 = 1;

/// Folders that hold no notes but can hold thousands of files.
const SKIPPED: [&str; 1] = ["node_modules"];

/// One note on Home.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub path: String,
    pub modified: i64,
    pub size: u64,
    /// A line of its text; None until the note has been read.
    pub preview: Option<String>,
}

/// Everything Home shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Listing {
    pub notes: Vec<Row>,
    /// Every folder, parents before children (`Work`, `Work/Clients`).
    pub folders: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Cached {
    m: i64,
    s: u64,
    p: String,
}

/// Preview lines, kept between launches.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Index {
    v: u32,
    notes: HashMap<String, Cached>,
    /// The folders the last scan found, and whether there was one: with them the
    /// index can show the last Home at once on a cold start ([`Index::snapshot`]).
    #[serde(default)]
    folders: Vec<String>,
    #[serde(default)]
    scanned: bool,
    /// Something a saved copy doesn't have yet: a note gone, folders changed, a
    /// preview remembered ([`Index::take_changed`]). Not saved itself.
    #[serde(skip)]
    changed: bool,
}

/// True for the files Home lists: `.md`, any case.
pub fn is_note(name: &str) -> bool {
    name.len() > 3 && name[name.len() - 3..].eq_ignore_ascii_case(".md")
}

impl Index {
    /// An index saved earlier; an empty one if it is missing, damaged or old.
    pub fn from_json(bytes: &[u8]) -> Index {
        match serde_json::from_slice::<Index>(bytes) {
            Ok(i) if i.v == VERSION => i,
            _ => Index::default(),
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

    /// Lists the notes folder and fills in the previews the index already knows.
    /// Forgets notes that are gone. Reads no note.
    pub fn scan(&mut self, s: &dyn Storage) -> Result<Listing> {
        let mut out = Listing::default();
        walk(s, "", &mut out)?;
        for row in &mut out.notes {
            if let Some(c) = self.notes.get(&row.path) {
                if c.m == row.modified && c.s == row.size {
                    row.preview = Some(c.p.clone());
                }
            }
        }
        let present: std::collections::HashSet<&str> =
            out.notes.iter().map(|r| r.path.as_str()).collect();
        let before = self.notes.len();
        self.notes.retain(|p, _| present.contains(p.as_str()));
        if self.notes.len() != before || self.folders != out.folders || !self.scanned {
            self.changed = true;
        }
        self.folders = out.folders.clone();
        self.scanned = true;
        Ok(out)
    }

    /// Home as the last scan left it, every row with its preview, without touching
    /// storage; None before the first scan. A cold start shows this while it rescans.
    /// Notes whose preview was never read are missing until that rescan.
    pub fn snapshot(&self) -> Option<Listing> {
        if !self.scanned {
            return None;
        }
        let mut notes: Vec<Row> = self
            .notes
            .iter()
            .map(|(path, c)| Row { path: path.clone(), modified: c.m, size: c.s, preview: Some(c.p.clone()) })
            .collect();
        notes.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
        Some(Listing { notes, folders: self.folders.clone() })
    }

    /// True when `fresh` (a scan) shows what `shown` (a snapshot) did: the same
    /// folders and the same notes, each unchanged and with its preview.
    pub fn same(shown: &Listing, fresh: &Listing) -> bool {
        let key = |l: &Listing| {
            let mut v: Vec<(String, i64, u64)> = l.notes.iter().map(|r| (r.path.clone(), r.modified, r.size)).collect();
            v.sort();
            v
        };
        shown.folders == fresh.folders && fresh.notes.iter().all(|r| r.preview.is_some()) && key(shown) == key(fresh)
    }

    /// The rows of `listing` without a preview, newest first (the ones on screen first).
    pub fn stale(listing: &Listing) -> Vec<Row> {
        let mut v: Vec<Row> = listing
            .notes
            .iter()
            .filter(|r| r.preview.is_none())
            .cloned()
            .collect();
        v.sort_by(|a, b| b.modified.cmp(&a.modified));
        v
    }

    /// Reads one note and remembers its preview. Returns the preview.
    pub fn fill(&mut self, s: &dyn Storage, row: &Row) -> Result<String> {
        let p = read_preview(s, row)?;
        self.remember(row, p.clone());
        Ok(p)
    }

    /// True once if the index changed since the last call: save it then, or the next
    /// cold start shows a Home that has moved on (a deleted note still at the top).
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Remembers a preview read elsewhere (without holding the index while reading).
    pub fn remember(&mut self, row: &Row, preview: String) {
        self.changed = true;
        self.notes.insert(
            row.path.clone(),
            Cached {
                m: row.modified,
                s: row.size,
                p: preview,
            },
        );
    }

    /// Forgets one note, so its next scan reads it again (the app just changed it).
    pub fn forget(&mut self, path: &str) {
        self.changed |= self.notes.remove(path).is_some();
    }
}

/// The preview line of the note `row`, read from storage.
pub fn read_preview(s: &dyn Storage, row: &Row) -> Result<String> {
    if row.size > PREVIEW_MAX_BYTES {
        return Ok(String::new());
    }
    let bytes = s.read(&row.path)?;
    let text = String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes));
    Ok(preview(&text, &title_of(&row.path)))
}

fn walk(s: &dyn Storage, dir: &str, out: &mut Listing) -> Result<()> {
    let entries = match s.list(dir) {
        Ok(e) => e,
        // A folder removed while it was being listed.
        Err(Error::NotFound(_)) if !dir.is_empty() => return Ok(()),
        Err(e) => return Err(e),
    };
    let mut dirs = Vec::new();
    for e in entries {
        if e.name.starts_with('.') {
            continue;
        }
        let path = join(dir, &e.name);
        if e.is_dir {
            if !SKIPPED.contains(&e.name.as_str()) {
                dirs.push(path);
            }
        } else if is_note(&e.name) {
            out.notes.push(Row {
                path,
                modified: e.modified_ms,
                size: e.size,
                preview: None,
            });
        }
    }
    dirs.sort_by_key(|d| d.to_lowercase());
    for d in dirs {
        out.folders.push(d.clone());
        walk(s, &d, out)?;
    }
    Ok(())
}

/// `Work/Groceries.md` -> `Groceries`.
pub fn title_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    if is_note(name) {
        name[..name.len() - 3].to_string()
    } else {
        name.to_string()
    }
}

/// A line of a note's text for its row on Home: the first words after the title,
/// with Markdown marks taken out. Front matter and a heading that repeats the
/// title are skipped.
pub fn preview(text: &str, title: &str) -> String {
    let mut lines = text.lines().peekable();
    // Front matter.
    if lines.peek().map(|l| l.trim() == "---").unwrap_or(false) {
        lines.next();
        for l in lines.by_ref() {
            if l.trim() == "---" {
                break;
            }
        }
    }
    let mut out = String::new();
    let mut first = true;
    let mut fence = false;
    for raw in lines {
        let line = raw.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            fence = !fence;
            continue;
        }
        if line.is_empty() || fence {
            continue;
        }
        let clean = plain(line);
        if clean.is_empty() {
            continue;
        }
        if first && line.starts_with('#') && same_words(&clean, title) {
            first = false;
            continue;
        }
        first = false;
        if !out.is_empty() {
            out.push_str(if out.ends_with(['.', '!', '?', ':', ';']) { " " } else { ", " });
        }
        out.push_str(&clean);
        if out.chars().count() >= PREVIEW_CHARS {
            break;
        }
    }
    if out.chars().count() > PREVIEW_CHARS {
        out = out.chars().take(PREVIEW_CHARS).collect::<String>().trim_end().to_string();
        out.push('…');
    }
    out
}

fn same_words(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    norm(a) == norm(b)
}

/// One line of Markdown as plain words.
pub fn plain(line: &str) -> String {
    let mut s = line;
    // Block marks: headings, quotes, list bullets and numbers, task boxes.
    loop {
        let t = s.trim_start();
        let next = t
            .strip_prefix(|c| c == '#' || c == '>')
            .or_else(|| t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("+ ")))
            .or_else(|| t.strip_prefix("[ ]").or_else(|| t.strip_prefix("[x]")).or_else(|| t.strip_prefix("[X]")))
            .or_else(|| {
                let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
                if digits > 0 {
                    t[digits..].strip_prefix(". ").or_else(|| t[digits..].strip_prefix(") "))
                } else {
                    None
                }
            });
        match next {
            Some(n) => s = n,
            None => {
                s = t;
                break;
            }
        }
    }
    if s.starts_with("---") && s.chars().all(|c| c == '-' || c == ' ') {
        return String::new();
    }
    if s.starts_with('|') {
        // A table row: its cells.
        return s
            .split('|')
            .map(str::trim)
            .filter(|c| !c.is_empty() && !c.chars().all(|ch| ch == '-' || ch == ':'))
            .collect::<Vec<_>>()
            .join(" · ");
    }
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // ![alt](src): pictures are left out. [text](url): the text stays.
        if (c == '!' && chars.get(i + 1) == Some(&'[')) || c == '[' {
            let start = if c == '!' { i + 1 } else { i };
            if let Some(close) = chars[start..].iter().position(|&x| x == ']').map(|p| p + start) {
                if chars.get(close + 1) == Some(&'(') {
                    if let Some(end) = chars[close..].iter().position(|&x| x == ')').map(|p| p + close) {
                        if c == '[' {
                            out.extend(&chars[start + 1..close]);
                        }
                        i = end + 1;
                        continue;
                    }
                }
                if chars.get(start + 1) == Some(&'[') {
                    // [[wikilink]]
                    if let Some(end) = chars[start..].windows(2).position(|w| w == [']', ']']) {
                        let inner: String = chars[start + 2..start + end].iter().collect();
                        out.push_str(inner.split('|').next_back().unwrap_or(&inner));
                        i = start + end + 2;
                        continue;
                    }
                }
            }
        }
        if matches!(c, '*' | '_' | '`' | '~') {
            i += 1;
            continue;
        }
        // ==highlight==
        if c == '=' && chars.get(i + 1) == Some(&'=') {
            i += 2;
            continue;
        }
        if c == '<' {
            // HTML tags.
            if let Some(end) = chars[i..].iter().position(|&x| x == '>') {
                if chars.get(i + 1).is_some_and(|n| n.is_ascii_alphabetic() || *n == '/') {
                    i += end + 1;
                    continue;
                }
            }
        }
        out.push(c);
        i += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::fs::FsStorage;

    fn folder() -> (tempfile::TempDir, FsStorage) {
        let dir = tempfile::tempdir().unwrap();
        let s = FsStorage::new(dir.path()).unwrap();
        (dir, s)
    }

    #[test]
    fn previews_skip_the_title_and_markdown() {
        assert_eq!(preview("# Groceries\n\n- [ ] Milk\n- [x] Eggs\n- coffee", "Groceries"), "Milk, Eggs, coffee");
        assert_eq!(
            preview("---\ntags: a\n---\n## Notes\nSee [the site](https://x.y) and **bold** `code`.", "Other"),
            "Notes, See the site and bold code."
        );
        assert_eq!(preview("![pic](assets/a.png)\nAfter the picture", "T"), "After the picture");
        assert_eq!(preview("Links to [[Work/Plan|the plan]]", "T"), "Links to the plan");
        assert_eq!(preview("A ==marked== word, https://youtube.com/watch?v=x", "T"), "A marked word, https://youtube.com/watch?v=x");
        assert_eq!(preview("", "T"), "");
        let long = "word ".repeat(100);
        let p = preview(&long, "T");
        assert!(p.ends_with('…') && p.chars().count() <= PREVIEW_CHARS + 1, "{p}");
    }

    #[test]
    fn scan_lists_notes_and_folders_without_hidden_ones() {
        let (_d, s) = folder();
        s.create_dir("", "Work").unwrap();
        s.create_dir("Work", "Clients").unwrap();
        s.create_dir("", ".trash").unwrap();
        s.create_dir("", ".shadow-tmp").unwrap();
        s.create_dir("", "node_modules").unwrap();
        s.create_file("", "a.md", b"# a\nhello").unwrap();
        s.create_file("Work", "b.MD", b"x").unwrap();
        s.create_file("Work/Clients", "c.md", b"y").unwrap();
        s.create_file("", "pic.png", b"png").unwrap();
        s.create_file(".trash", "old.md", b"z").unwrap();
        s.create_file("node_modules", "readme.md", b"z").unwrap();
        let mut index = Index::default();
        let l = index.scan(&s).unwrap();
        let mut paths: Vec<&str> = l.notes.iter().map(|r| r.path.as_str()).collect();
        paths.sort();
        assert_eq!(paths, ["Work/Clients/c.md", "Work/b.MD", "a.md"]);
        assert_eq!(l.folders, ["Work", "Work/Clients"]);
        assert!(l.notes.iter().all(|r| r.preview.is_none()));
    }

    #[test]
    fn a_scan_that_finds_a_note_gone_says_the_saved_index_is_out_of_date() {
        let (_d, s) = folder();
        s.create_file("", "a.md", b"a").unwrap();
        s.create_file("", "b.md", b"b").unwrap();
        let mut index = Index::default();
        let l = index.scan(&s).unwrap();
        assert!(index.take_changed(), "the first scan");
        for row in &l.notes {
            index.fill(&s, row).unwrap();
        }
        assert!(index.take_changed(), "previews read");
        index.scan(&s).unwrap();
        assert!(!index.take_changed(), "nothing new");
        // Saved and loaded again: nothing to save yet.
        let mut again = Index::from_json(&index.to_json());
        again.scan(&s).unwrap();
        assert!(!again.take_changed());
        // A note deleted (here, by sync or an agent): the copy on disk still lists it.
        s.delete("b.md").unwrap();
        let l = again.scan(&s).unwrap();
        assert_eq!(l.notes.len(), 1);
        assert!(again.take_changed(), "b.md gone");
        assert!(!again.take_changed(), "only once");
        assert_eq!(Index::from_json(&again.to_json()).snapshot().unwrap().notes.len(), 1);
        // A folder made.
        s.create_dir("", "Work").unwrap();
        again.scan(&s).unwrap();
        assert!(again.take_changed(), "folders changed");
    }

    #[test]
    fn snapshot_shows_the_last_home_and_survives_a_restart() {
        let (_d, s) = folder();
        s.create_dir("", "Work").unwrap();
        s.create_file("", "a.md", b"# a\nhello").unwrap();
        s.create_file("Work", "b.md", b"world").unwrap();
        let mut index = Index::default();
        assert!(index.snapshot().is_none());
        let l = index.scan(&s).unwrap();
        for r in Index::stale(&l) {
            index.fill(&s, &r).unwrap();
        }
        let again = Index::from_json(&index.to_json());
        let snap = again.snapshot().unwrap();
        assert_eq!(snap.folders, ["Work"]);
        assert_eq!(snap.notes.len(), 2);
        assert!(snap.notes.iter().all(|r| r.preview.is_some()));
        let mut fresh_index = again.clone();
        let fresh = fresh_index.scan(&s).unwrap();
        assert!(Index::same(&snap, &fresh));
        s.create_file("", "c.md", b"new").unwrap();
        let fresh = fresh_index.scan(&s).unwrap();
        assert!(!Index::same(&snap, &fresh));
    }

    /// Counts reads, to show a rescan reads only what changed.
    struct Counting<'a> {
        inner: &'a FsStorage,
        reads: std::sync::atomic::AtomicUsize,
    }
    impl Storage for Counting<'_> {
        fn list(&self, dir: &str) -> Result<Vec<crate::Entry>> {
            self.inner.list(dir)
        }
        fn stat(&self, path: &str) -> Result<Option<crate::Entry>> {
            self.inner.stat(path)
        }
        fn read(&self, path: &str) -> Result<Vec<u8>> {
            self.reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.inner.read(path)
        }
        fn create_file(&self, dir: &str, name: &str, data: &[u8]) -> Result<String> {
            self.inner.create_file(dir, name, data)
        }
        fn write(&self, path: &str, data: &[u8]) -> Result<()> {
            self.inner.write(path, data)
        }
        fn create_dir(&self, dir: &str, name: &str) -> Result<String> {
            self.inner.create_dir(dir, name)
        }
        fn rename(&self, path: &str, new_name: &str) -> Result<String> {
            self.inner.rename(path, new_name)
        }
        fn move_to(&self, path: &str, new_dir: &str) -> Result<String> {
            self.inner.move_to(path, new_dir)
        }
        fn delete(&self, path: &str) -> Result<()> {
            self.inner.delete(path)
        }
    }

    #[test]
    fn rescans_are_incremental_and_the_index_survives_a_restart() {
        let (_d, fs) = folder();
        for i in 0..20 {
            fs.create_file("", &format!("n{i}.md"), format!("text {i}").as_bytes()).unwrap();
        }
        let s = Counting { inner: &fs, reads: Default::default() };
        let reads = || s.reads.load(std::sync::atomic::Ordering::Relaxed);
        let mut index = Index::default();
        let l = index.scan(&s).unwrap();
        assert_eq!(reads(), 0, "a scan reads no note");
        for r in Index::stale(&l) {
            index.fill(&s, &r).unwrap();
        }
        assert_eq!(reads(), 20);

        // A restart: the saved index gives every preview without reading.
        let mut index = Index::from_json(&index.to_json());
        let l = index.scan(&s).unwrap();
        assert!(l.notes.iter().all(|r| r.preview.is_some()));
        assert!(Index::stale(&l).is_empty());
        assert_eq!(reads(), 20);

        // One note changes (another size), one goes, one comes: only the two are read.
        fs.write("n3.md", b"changed text, longer").unwrap();
        fs.delete("n4.md").unwrap();
        fs.create_file("", "new.md", b"fresh").unwrap();
        let l = index.scan(&s).unwrap();
        let stale: Vec<String> = Index::stale(&l).into_iter().map(|r| r.path).collect();
        let mut sorted = stale.clone();
        sorted.sort();
        assert_eq!(sorted, ["n3.md", "new.md"]);
        assert_eq!(index.len(), 19, "the deleted note is forgotten");
        for r in Index::stale(&l) {
            index.fill(&s, &r).unwrap();
        }
        assert_eq!(reads(), 22);
    }

    #[test]
    fn a_damaged_index_starts_empty() {
        assert!(Index::from_json(b"not json").is_empty());
        assert!(Index::from_json(b"{\"v\":99,\"notes\":{}}").is_empty());
    }

    #[test]
    fn titles() {
        assert_eq!(title_of("Work/Groceries.md"), "Groceries");
        assert_eq!(title_of("a.MD"), "a");
    }
}
