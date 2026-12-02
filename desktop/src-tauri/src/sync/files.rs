//! The notes folder as sync sees it: every file in it (notes and attachments),
//! by path and content hash, and the few ways sync changes it. Every change is
//! made only if the file still holds what sync last saw, so a note being typed
//! or an agent's edit is never overwritten; sync just tries again next time.

use super::plan::Hashes;
use crate::vault::{self, Vault};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

pub type Result<T> = std::result::Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Files bigger than this are left out of sync.
pub const MAX_FILE: u64 = crate::attachments::MAX_ATTACHMENT_BYTES as u64;

pub fn hash(bytes: &[u8]) -> String {
    use blake2::{Blake2s256, Digest};
    super::store::hex(&Blake2s256::digest(bytes)[..16])
}

/// Hashes of files already read, by path, kept while the size and time match.
#[derive(Default)]
pub struct HashCache(Mutex<HashMap<String, (u64, u128, String)>>);

fn skipped(name: &str, is_dir: bool) -> bool {
    name.starts_with('.')
        || (is_dir && vault::SKIPPED_FOLDERS.iter().any(|s| s.eq_ignore_ascii_case(name)))
        || (!is_dir && (name.starts_with("~$") || name.ends_with(".tmp") || name.ends_with(".shadow-tmp") || name.eq_ignore_ascii_case("desktop.ini") || name.eq_ignore_ascii_case("thumbs.db")))
}

pub fn is_note(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".md")
}

/// Every file in the notes folder that sync carries, with its hash.
pub fn manifest(v: &Vault, cache: &HashCache) -> Result<Hashes> {
    let mut out = Hashes::new();
    let mut seen = HashMap::new();
    walk(v.root(), "", &mut |rel, path, meta| {
        let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
        let size = meta.len();
        let known = cache.0.lock().unwrap().get(rel).filter(|(s, m, _)| *s == size && *m == mtime).map(|(_, _, h)| h.clone());
        let h = match known {
            Some(h) => h,
            None => match fs::read(path) {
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

fn walk(dir: &Path, rel: &str, f: &mut dyn FnMut(&str, &Path, &fs::Metadata)) -> Result<()> {
    let entries = fs::read_dir(dir).map_err(err)?;
    for e in entries.flatten() {
        let Ok(meta) = fs::symlink_metadata(e.path()) else { continue };
        // Links are never followed: they could lead outside the notes folder.
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if skipped(&name, meta.is_dir()) {
            continue;
        }
        let child = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        if meta.is_dir() {
            let _ = walk(&e.path(), &child, f);
        } else if meta.is_file() && meta.len() <= MAX_FILE {
            f(&child, &e.path(), &meta);
        }
    }
    Ok(())
}

/// A path another device sent, checked: inside the notes folder, nothing hidden,
/// no names Windows or Android can't hold.
pub fn checked(v: &Vault, rel: &str) -> Result<std::path::PathBuf> {
    if rel.is_empty() || rel.contains('\\') || rel.split('/').any(|p| p.is_empty() || skipped(p, false) || p.chars().any(|c| "<>:\"|?*".contains(c) || c < ' ')) {
        return Err(format!("not a path sync can use: {rel}"));
    }
    v.resolve(rel)
}

/// The file's bytes, if it still has hash `expect`.
pub fn read(v: &Vault, rel: &str, expect: &str) -> Result<Option<Vec<u8>>> {
    let path = checked(v, rel)?;
    match fs::read(&path) {
        Ok(bytes) if hash(&bytes) == expect => Ok(Some(bytes)),
        Ok(_) => Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(err(e)),
    }
}

fn current(path: &Path) -> Result<Option<String>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(hash(&bytes))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(err(e)),
    }
}

/// Writes `bytes` to `rel` if it still has hash `expect` (None: if it doesn't exist).
/// False when it changed in the meantime.
pub fn write(v: &Vault, rel: &str, bytes: &[u8], expect: Option<&str>) -> Result<bool> {
    let path = checked(v, rel)?;
    v.locked(|| {
        if current(&path)?.as_deref() != expect {
            return Ok(false);
        }
        vault::write_atomic(&path, bytes)?;
        Ok(true)
    })
}

/// Moves `rel` to the trash if it still has hash `expect`. Gone already counts as done.
pub fn trash(v: &Vault, rel: &str, expect: &str) -> Result<bool> {
    let path = checked(v, rel)?;
    let done = v.locked(|| match current(&path)? {
        None => Ok(true),
        Some(h) if h == expect => v.delete(rel).map(|_| true),
        Some(_) => Ok(false),
    })?;
    if done {
        remove_empty_parents(v, rel);
    }
    Ok(done)
}

/// A folder emptied by sync goes too (the other device deleted it), except Inbox.
fn remove_empty_parents(v: &Vault, rel: &str) {
    let mut dir = rel;
    while let Some((parent, _)) = dir.rsplit_once('/') {
        if parent.eq_ignore_ascii_case(vault::INBOX) {
            return;
        }
        let Ok(path) = v.resolve(parent) else { return };
        if fs::remove_dir(&path).is_err() {
            return;
        }
        dir = parent;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_skips_hidden_and_temporary_files() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path()).unwrap();
        fs::write(dir.path().join("Inbox/a.md"), "hi").unwrap();
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        fs::write(dir.path().join(".git/x"), "x").unwrap();
        fs::write(dir.path().join("Inbox/.a.md.1.shadow-tmp"), "x").unwrap();
        fs::create_dir_all(dir.path().join("node_modules/p")).unwrap();
        fs::write(dir.path().join("node_modules/p/i.js"), "x").unwrap();
        let cache = HashCache::default();
        let m = manifest(&v, &cache).unwrap();
        let keys: Vec<_> = m.keys().cloned().collect();
        assert_eq!(keys, vec!["AGENTS.md", "CLAUDE.md", "Inbox/a.md"]);
        assert_eq!(m["Inbox/a.md"], hash(b"hi"));
        // The second time comes from the cache, and still notices a change.
        fs::write(dir.path().join("Inbox/a.md"), "hello").unwrap();
        assert_eq!(manifest(&v, &cache).unwrap()["Inbox/a.md"], hash(b"hello"));
    }

    #[test]
    fn writes_only_over_what_it_expects() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path()).unwrap();
        assert!(write(&v, "Notes/n.md", b"one", None).unwrap());
        assert!(!write(&v, "Notes/n.md", b"two", None).unwrap());
        assert!(!write(&v, "Notes/n.md", b"two", Some(&hash(b"other"))).unwrap());
        assert!(write(&v, "Notes/n.md", b"two", Some(&hash(b"one"))).unwrap());
        assert_eq!(fs::read_to_string(dir.path().join("Notes/n.md")).unwrap(), "two");
        assert!(!trash(&v, "Notes/n.md", &hash(b"one")).unwrap());
        assert!(trash(&v, "Notes/n.md", &hash(b"two")).unwrap());
        // The emptied folder went too, and the note is in the trash.
        assert!(!dir.path().join("Notes").exists());
        assert_eq!(v.trash().unwrap().len(), 1);
    }

    #[test]
    fn refuses_paths_from_outside() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path()).unwrap();
        for bad in ["../x.md", "/etc/passwd", ".trash/x.md", "a/.git/config", "C:/x.md", "a\\b.md", "", "a//b.md"] {
            assert!(checked(&v, bad).is_err(), "{bad}");
        }
        assert!(checked(&v, "Ideas/Plan (conflict, Pixel 8).md").is_ok());
    }
}
