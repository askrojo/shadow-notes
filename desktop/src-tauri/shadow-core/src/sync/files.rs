//! The notes folder as sync sees it: every file in it (notes and attachments), by
//! path and content hash, and the few ways sync changes it. All of it goes through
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
/// The folder an emptied folder is never removed for (the share sheet's home).
const INBOX: &str = "Inbox";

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

/// Every file in the notes folder that sync carries, with its hash.
pub fn manifest(f: &Folder, cache: &HashCache) -> Result<Hashes> {
    let mut out = Hashes::new();
    let mut seen = HashMap::new();
    let known = std::mem::take(&mut *cache.0.lock().unwrap());
    walk(f.s(), "", &mut |rel, size, mtime| {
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
    Ok(out)
}

fn walk(s: &dyn Storage, dir: &str, f: &mut dyn FnMut(&str, u64, i64)) -> Result<()> {
    for e in s.list(dir).map_err(err)? {
        if skipped(&e.name, e.is_dir) {
            continue;
        }
        let child = join(dir, &e.name);
        if e.is_dir {
            let _ = walk(s, &child, f);
        } else if e.size <= MAX_FILE {
            f(&child, e.size, e.modified_ms);
        }
    }
    Ok(())
}

/// A path another device sent, checked: inside the notes folder, nothing hidden,
/// every part a name Windows and Android can both hold (plan C5).
pub fn checked(rel: &str) -> Result<()> {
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

/// The file's bytes, if it still has hash `expect`.
pub fn read(f: &Folder, rel: &str, expect: &str) -> Result<Option<Vec<u8>>> {
    checked(rel)?;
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
    f.locked(|| {
        if current(f.s(), rel)?.as_deref() != expect {
            return Ok(false);
        }
        write::save(f.s(), rel, bytes).map_err(err)?;
        Ok(true)
    })
}

/// Moves `rel` to the trash if it still has hash `expect`. Gone already counts as done.
pub fn trash(f: &Folder, rel: &str, expect: &str, now_ms: i64) -> Result<bool> {
    checked(rel)?;
    let done = f.locked(|| match current(f.s(), rel)? {
        None => Ok(true),
        Some(h) if h == expect => trash::trash(f.s(), rel, now_ms).map(|_| true).map_err(err),
        Some(_) => Ok(false),
    })?;
    if done {
        remove_empty_parents(f.s(), rel);
    }
    Ok(done)
}

/// Renames (or moves) `from` to `to` if `from` still has hash `expect` and nothing
/// is at `to`. False otherwise, and nothing changed.
pub fn rename(f: &Folder, from: &str, to: &str, expect: &str) -> Result<bool> {
    checked(from)?;
    checked(to)?;
    let done = f.locked(|| -> Result<bool> {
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
    })?;
    if done && split(from).0 != split(to).0 {
        remove_empty_parents(f.s(), from);
    }
    Ok(done)
}

/// A folder emptied by sync goes too (the other device deleted or moved it), except Inbox.
fn remove_empty_parents(s: &dyn Storage, rel: &str) {
    let mut dir = rel;
    while let Some((parent, _)) = dir.rsplit_once('/') {
        if parent.eq_ignore_ascii_case(INBOX) {
            return;
        }
        match s.list(parent) {
            Ok(l) if l.is_empty() => {
                if s.delete(parent).is_err() {
                    return;
                }
            }
            _ => return,
        }
        dir = parent;
    }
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
        assert_eq!(keys, vec!["Inbox/a.md"]);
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
        // The emptied folder went too, and the note is in the trash.
        assert!(f.s().stat("Notes").unwrap().is_none());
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
        assert!(f.s().stat("Old").unwrap().is_none());
        // Never over another file.
        write(&f, "Work/Other.md", b"x", None).unwrap();
        assert!(!rename(&f, "Work/Launch.md", "Work/Other.md", &hash(b"one")).unwrap());
    }

    #[test]
    fn refuses_paths_from_outside() {
        for bad in ["../x.md", "/etc/passwd", ".trash/x.md", "a/.git/config", "C:/x.md", "a\\b.md", "", "a//b.md", "CON.md", "a:b.md"] {
            assert!(checked(bad).is_err(), "{bad}");
        }
        assert!(checked("Ideas/Plan (conflict · Pixel 7a · 2026-12-02 10.24).md").is_ok());
    }
}
