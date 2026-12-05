//! The notes folder as sync sees it: every file in it (notes and attachments), by
//! path and content hash, and every folder in it (empty ones too), and the few
//! ways sync changes it. A folder is listed as its path with a `/` at the end
//! (`Work/`) and the hash [`DIR`], so it is created, kept and deleted on the
//! other device like a file, whether or not it holds any notes. All of it goes through
//! the [`Storage`] trait, so it works the same on the computer and on the phone's
//! picked folder.
//!
//! Every change is made only if the file still holds what sync last saw, so a note
//! being typed or an agent's edit is never overwritten; sync just tries again next
//! time. The check and the change happen under the folder's lock, the one the
//! app's own saves take.

use super::plan::Hashes;
use crate::storage::{ensure_dirs, join, split, Error, Storage};
use crate::{names, trash, write};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub type Result<T> = std::result::Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Files bigger than this are left out of sync (the attachment limit).
pub const MAX_FILE: u64 = 200 * 1024 * 1024;
/// Folders sync never looks into (besides hidden ones: `.trash`, `.shadow-tmp`, `.git`).
pub const SKIPPED_FOLDERS: [&str; 1] = ["node_modules"];
/// The hash a folder has in the manifest.
pub const DIR: &str = "dir";
/// Files that don't stop a folder from counting as empty (and go with it).
const JUNK: [&str; 3] = ["desktop.ini", "thumbs.db", ".ds_store"];

/// Whether a manifest path is a folder (`Work/`, `Work/Clients/`).
pub fn is_dir(path: &str) -> bool {
    path.ends_with('/')
}

/// The notes folder sync works on: its storage, and the lock the app's saves take.
#[derive(Clone)]
pub struct Folder {
    pub storage: Arc<dyn Storage>,
    pub lock: Arc<Mutex<()>>,
    /// Which folder this is (its path, or the picked folder's tree URI). When it
    /// changes, what sync remembered about the old one no longer applies.
    pub key: String,
}

impl Folder {
    pub fn new(storage: Arc<dyn Storage>, lock: Arc<Mutex<()>>) -> Self {
        Self { storage, lock, key: String::new() }
    }

    pub fn keyed(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }

    fn s(&self) -> &dyn Storage {
        self.storage.as_ref()
    }

    fn locked<T>(&self, f: impl FnOnce() -> T) -> T {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        f()
    }
}

pub fn hash(bytes: &[u8]) -> String {
    use blake2::{Blake2s256, Digest};
    super::state::hex(&Blake2s256::digest(bytes)[..16])
}

/// Hashes of files already read, by path, kept while the size and time match.
#[derive(Default)]
pub struct HashCache(Mutex<HashMap<String, (u64, i64, String)>>);

impl HashCache {
    pub fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
}

/// Hidden things, temporary files and folders sync leaves alone. `.trash/` and
/// `.shadow-tmp/` are hidden, so they never sync (plan invariant: deletes travel as
/// tombstones instead).
pub fn skipped(name: &str, is_dir: bool) -> bool {
    name.starts_with('.')
        || (is_dir && SKIPPED_FOLDERS.iter().any(|s| s.eq_ignore_ascii_case(name)))
        || (!is_dir && (name.starts_with("~$") || name.ends_with(".tmp") || name.ends_with(".shadow-tmp") || name.eq_ignore_ascii_case("desktop.ini") || name.eq_ignore_ascii_case("thumbs.db")))
}

pub fn is_note(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".md")
}

/// Every file in the notes folder that sync carries, with its hash, and every
/// folder, as `Work/` with the hash [`DIR`].
pub fn manifest(f: &Folder, cache: &HashCache) -> Result<Hashes> {
    let mut out = Hashes::new();
    let mut seen = HashMap::new();
    let mut dirs = Vec::new();
    let known = std::mem::take(&mut *cache.0.lock().unwrap());
    walk(f.s(), "", &mut dirs, &mut |rel, size, mtime| {
        let h = match known.get(rel).filter(|(s, m, _)| *s == size && *m == mtime) {
            Some((_, _, h)) => h.clone(),
            None => match f.s().read(rel) {
                Ok(bytes) => hash(&bytes),
                Err(_) => return,
            },
        };
        seen.insert(rel.to_string(), (size, mtime, h.clone()));
        out.insert(rel.to_string(), h);
    })?;
    *cache.0.lock().unwrap() = seen;
    for d in dirs {
        out.insert(format!("{d}/"), DIR.to_string());
    }
    Ok(out)
}

fn walk(s: &dyn Storage, dir: &str, dirs: &mut Vec<String>, f: &mut dyn FnMut(&str, u64, i64)) -> Result<()> {
    for e in s.list(dir).map_err(err)? {
        if skipped(&e.name, e.is_dir) {
            continue;
        }
        let child = join(dir, &e.name);
        if e.is_dir {
            // Listed only if it can be read, so a folder sync can't look into is
            // never taken for an empty one.
            if walk(s, &child, dirs, f).is_ok() {
                dirs.push(child);
            }
        } else if e.size <= MAX_FILE {
            f(&child, e.size, e.modified_ms);
        }
    }
    Ok(())
}

/// A path another device sent, checked: inside the notes folder, nothing hidden,
/// every part a name Windows and Android can both hold (plan C5).
pub fn checked(rel: &str) -> Result<()> {
    let rel = rel.strip_suffix('/').unwrap_or(rel);
    crate::storage::check_path(rel).map_err(err)?;
    if rel.is_empty() {
        return Err("not a path sync can use: (empty)".into());
    }
    for part in rel.split('/') {
        if skipped(part, false) || names::check_name(part).is_err() {
            return Err(format!("not a path sync can use: {rel}"));
        }
    }
    Ok(())
}

fn current(s: &dyn Storage, rel: &str) -> Result<Option<String>> {
    match s.stat(rel).map_err(err)? {
        None => Ok(None),
        Some(e) if e.is_dir => Ok(Some(String::new())),
        Some(_) => match s.read(rel) {
            Ok(bytes) => Ok(Some(hash(&bytes))),
            Err(Error::NotFound(_)) => Ok(None),
            Err(e) => Err(err(e)),
        },
    }
}

/// The file's bytes, if it still has hash `expect`. A folder that is still there
/// reads as no bytes.
pub fn read(f: &Folder, rel: &str, expect: &str) -> Result<Option<Vec<u8>>> {
    checked(rel)?;
    if let Some(d) = rel.strip_suffix('/') {
        let there = matches!(f.s().stat(d).map_err(err)?, Some(e) if e.is_dir);
        return Ok((there && expect == DIR).then(Vec::new));
    }
    match f.s().read(rel) {
        Ok(bytes) if hash(&bytes) == expect => Ok(Some(bytes)),
        Ok(_) | Err(Error::NotFound(_)) => Ok(None),
        Err(e) => Err(err(e)),
    }
}

/// Writes `bytes` to `rel` if it still has hash `expect` (None: if it doesn't exist).
/// False when it changed in the meantime. Saved as plan C1 says, so a crash midway
/// loses nothing.
pub fn write(f: &Folder, rel: &str, bytes: &[u8], expect: Option<&str>) -> Result<bool> {
    checked(rel)?;
    if let Some(d) = rel.strip_suffix('/') {
        // A folder: made, with any folders above it, if it isn't there yet.
        return f.locked(|| ensure_dirs(f.s(), d).map(|_| true).map_err(err));
    }
    f.locked(|| {
        if current(f.s(), rel)?.as_deref() != expect {
            return Ok(false);
        }
        write::save(f.s(), rel, bytes).map_err(err)?;
        Ok(true)
    })
}

/// Moves `rel` to the trash if it still has hash `expect`. Gone already counts as done.
/// A folder goes only once it is empty (its notes went first, each to the trash);
/// one that still holds something stays, and false.
pub fn trash(f: &Folder, rel: &str, expect: &str, now_ms: i64) -> Result<bool> {
    checked(rel)?;
    if let Some(d) = rel.strip_suffix('/') {
        return f.locked(|| remove_empty_dir(f.s(), d));
    }
    f.locked(|| match current(f.s(), rel)? {
        None => Ok(true),
        Some(h) if h == expect => trash::trash(f.s(), rel, now_ms).map(|_| true).map_err(err),
        Some(_) => Ok(false),
    })
}

/// What left this device's Trash lately, for the other device (see [`trash::Cleared`]).
pub fn cleared(f: &Folder, now_ms: i64) -> Vec<trash::Cleared> {
    f.locked(|| trash::cleared(f.s(), now_ms))
}

/// Removes from this Trash what the other device cleared from its own. Returns how many items went.
pub fn apply_cleared(f: &Folder, theirs: &[trash::Cleared], now_ms: i64) -> Result<usize> {
    if theirs.is_empty() {
        return Ok(0);
    }
    f.locked(|| trash::apply_cleared(f.s(), theirs, now_ms)).map_err(err)
}

fn remove_empty_dir(s: &dyn Storage, dir: &str) -> Result<bool> {
    match s.stat(dir).map_err(err)? {
        None => return Ok(true),
        Some(e) if !e.is_dir => return Ok(false),
        Some(_) => {}
    }
    let empty = s.list(dir).map_err(err)?.iter().all(|e| !e.is_dir && JUNK.iter().any(|j| e.name.eq_ignore_ascii_case(j)));
    if !empty {
        return Ok(false);
    }
    s.delete(dir).map_err(err)?;
    Ok(true)
}

/// Renames (or moves) `from` to `to` if `from` still has hash `expect` and nothing
/// is at `to`. False otherwise, and nothing changed.
pub fn rename(f: &Folder, from: &str, to: &str, expect: &str) -> Result<bool> {
    checked(from)?;
    checked(to)?;
    if is_dir(from) || is_dir(to) {
        return Err(format!("folders aren't renamed by sync: {from}"));
    }
    f.locked(|| -> Result<bool> {
        let s = f.s();
        if current(s, from)?.as_deref() != Some(expect) {
            return Ok(false);
        }
        if s.stat(to).map_err(err)?.is_some() && !names::same_name(from, to) {
            return Ok(false);
        }
        let (from_dir, _) = split(from);
        let (to_dir, to_name) = split(to);
        let mut at = from.to_string();
        if from_dir != to_dir {
            ensure_dirs(s, to_dir).map_err(err)?;
            // Moved under its old name first; if that name is taken there, under the new one.
            at = match s.move_to(&at, to_dir) {
                Ok(p) => p,
                Err(Error::Exists(_)) => return Ok(false),
                Err(e) => return Err(err(e)),
            };
        }
        if split(&at).1 != to_name {
            let got = s.rename(&at, to_name).map_err(err)?;
            if got != to_name {
                // The storage picked another name ("Note (1).md"): close enough, and
                // the next sync sees the difference as a rename of its own.
                return Ok(true);
            }
        }
        Ok(true)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::fs::FsStorage;

    fn folder(dir: &std::path::Path) -> Folder {
        Folder::new(Arc::new(FsStorage::new(dir).unwrap()), Arc::default())
    }

    /// Writes a file as another program would.
    fn put(f: &Folder, rel: &str, text: &str) {
        let (dir, name) = split(rel);
        ensure_dirs(f.s(), dir).unwrap();
        if f.s().stat(rel).unwrap().is_some() {
            f.s().write(rel, text.as_bytes()).unwrap();
        } else {
            f.s().create_file(dir, name, text.as_bytes()).unwrap();
        }
    }

    fn text(f: &Folder, rel: &str) -> String {
        String::from_utf8(f.s().read(rel).unwrap()).unwrap()
    }

    #[test]
    fn manifest_skips_hidden_and_temporary_files() {
        let dir = tempfile::tempdir().unwrap();
        let f = folder(dir.path());
        put(&f, "Inbox/a.md", "hi");
        put(&f, ".git/x", "x");
        put(&f, ".trash/1733142000123/old.md", "x");
        put(&f, ".shadow-tmp/1/a.md", "x");
        put(&f, "Inbox/.a.md.1.shadow-tmp", "x");
        put(&f, "node_modules/p/i.js", "x");
        let cache = HashCache::default();
        let m = manifest(&f, &cache).unwrap();
        let keys: Vec<_> = m.keys().cloned().collect();
        assert_eq!(keys, vec!["Inbox/", "Inbox/a.md"]);
        assert_eq!(m["Inbox/"], DIR);
        assert_eq!(m["Inbox/a.md"], hash(b"hi"));
        // The second time comes from the cache, and still notices a change.
        put(&f, "Inbox/a.md", "hello");
        assert_eq!(manifest(&f, &cache).unwrap()["Inbox/a.md"], hash(b"hello"));
    }

    #[test]
    fn writes_only_over_what_it_expects() {
        let dir = tempfile::tempdir().unwrap();
        let f = folder(dir.path());
        assert!(write(&f, "Notes/n.md", b"one", None).unwrap());
        assert!(!write(&f, "Notes/n.md", b"two", None).unwrap());
        assert!(!write(&f, "Notes/n.md", b"two", Some(&hash(b"other"))).unwrap());
        assert!(write(&f, "Notes/n.md", b"two", Some(&hash(b"one"))).unwrap());
        assert_eq!(text(&f, "Notes/n.md"), "two");
        assert!(!trash(&f, "Notes/n.md", &hash(b"one"), 1).unwrap());
        assert!(trash(&f, "Notes/n.md", &hash(b"two"), 1).unwrap());
        // The note is in the trash; the emptied folder stays (its delete travels on its own).
        assert!(f.s().stat("Notes").unwrap().is_some());
        assert_eq!(trash::list(f.s()).unwrap().len(), 1);
    }

    #[test]
    fn renames_only_what_it_expects() {
        let dir = tempfile::tempdir().unwrap();
        let f = folder(dir.path());
        write(&f, "Old/Plan.md", b"one", None).unwrap();
        assert!(!rename(&f, "Old/Plan.md", "Work/Launch.md", &hash(b"two")).unwrap());
        assert!(rename(&f, "Old/Plan.md", "Work/Launch.md", &hash(b"one")).unwrap());
        assert_eq!(text(&f, "Work/Launch.md"), "one");
        assert!(f.s().stat("Old").unwrap().is_some());
        // Never over another file.
        write(&f, "Work/Other.md", b"x", None).unwrap();
        assert!(!rename(&f, "Work/Launch.md", "Work/Other.md", &hash(b"one")).unwrap());
    }

    #[test]
    fn folders_are_listed_made_and_removed_when_empty() {
        let dir = tempfile::tempdir().unwrap();
        let f = folder(dir.path());
        ensure_dirs(f.s(), "Ideas/Later").unwrap();
        ensure_dirs(f.s(), ".git/objects").unwrap();
        put(&f, "Work/a.md", "a");
        let m = manifest(&f, &HashCache::default()).unwrap();
        let keys: Vec<_> = m.keys().cloned().collect();
        assert_eq!(keys, vec!["Ideas/", "Ideas/Later/", "Work/", "Work/a.md"]);
        // Read as no bytes, made with the folders above it.
        assert_eq!(read(&f, "Ideas/", DIR).unwrap(), Some(vec![]));
        assert_eq!(read(&f, "Gone/", DIR).unwrap(), None);
        assert!(write(&f, "Plans/2027/", b"", None).unwrap());
        assert!(f.s().stat("Plans/2027").unwrap().unwrap().is_dir);
        assert!(write(&f, "Plans/2027/", b"", Some(DIR)).unwrap());
        // Removed only when empty (junk files aside); gone already counts as done.
        assert!(!trash(&f, "Work/", DIR, 1).unwrap());
        assert!(f.s().stat("Work").unwrap().is_some());
        assert!(!trash(&f, "Ideas/", DIR, 1).unwrap());
        assert!(trash(&f, "Ideas/Later/", DIR, 1).unwrap());
        put(&f, "Ideas/desktop.ini", "x");
        assert!(trash(&f, "Ideas/", DIR, 1).unwrap());
        assert!(f.s().stat("Ideas").unwrap().is_none());
        assert!(trash(&f, "Ideas/", DIR, 1).unwrap());
        assert!(checked("Work/").is_ok());
        assert!(checked("/").is_err());
        assert!(checked(".git/").is_err());
    }

    #[test]
    fn refuses_paths_from_outside() {
        for bad in ["../x.md", "/etc/passwd", ".trash/x.md", "a/.git/config", "C:/x.md", "a\\b.md", "", "a//b.md", "CON.md", "a:b.md"] {
            assert!(checked(bad).is_err(), "{bad}");
        }
        assert!(checked("Ideas/Plan (conflict · Pixel 7a · 2026-12-02 10.24).md").is_ok());
    }
}
