//! The Trash: `.trash/` in the notes folder, never synced (plan C6 handles deletes
//! that must travel), purged after [`KEEP_DAYS`] days.
//!
//! Same layout as the Windows app: a deleted note or folder goes to
//! `.trash/<milliseconds>/<its name>`, with the folder it came from written in
//! `.trash/<milliseconds>/.from`, so it can go back where it was. Deleting a
//! folder moves the whole folder, notes and all, into one such slot.

use crate::names;
use crate::storage::{ensure_dirs, join, split, Error, Result, Storage};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const TRASH: &str = ".trash";
const FROM: &str = ".from";
/// What this device cleared from its Trash lately (see [`Cleared`]), kept in the
/// Trash itself: a hidden file, never listed, synced or emptied.
pub const CLEARED: &str = ".cleared";
pub const KEEP_DAYS: i64 = 30;
const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trashed {
    /// Path inside `.trash`, used to restore or delete it.
    pub id: String,
    /// Where it was: `Work/Groceries.md`.
    pub original: String,
    pub is_dir: bool,
    pub deleted_ms: i64,
}

/// The time a trash slot was made, from its name (`1733142000123`, or the older
/// `1733142000123 name.md`).
fn slot_time(name: &str) -> Option<i64> {
    let digits: String = name.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() || !(digits.len() == name.len() || name[digits.len()..].starts_with(' ')) {
        return None;
    }
    digits.parse().ok()
}

/// Moves the note or folder at `path` to the Trash. Returns its trash id.
pub fn trash(s: &dyn Storage, path: &str, now_ms: i64) -> Result<String> {
    if path.is_empty() || path.split('/').any(|p| p.starts_with('.')) {
        return Err(Error::Invalid(format!(
            "can't move this to the Trash: {path}"
        )));
    }
    if s.stat(path)?.is_none() {
        return Err(Error::NotFound(path.to_string()));
    }
    ensure_dirs(s, TRASH)?;
    let mut stamp = now_ms;
    let slot = loop {
        let name = stamp.to_string();
        if s.stat(&join(TRASH, &name))?.is_none() {
            let got = s.create_dir(TRASH, &name)?;
            break join(TRASH, &got);
        }
        stamp += 1;
    };
    let (dir, name) = split(path);
    // Where it came from goes in first, so a crash never leaves a note in the
    // Trash that can't find its way back.
    s.create_file(&slot, FROM, dir.as_bytes())?;
    s.move_to(path, &slot)?;
    Ok(join(&slot[TRASH.len() + 1..], name))
}

/// Everything in the Trash, newest first.
pub fn list(s: &dyn Storage) -> Result<Vec<Trashed>> {
    let mut out = Vec::new();
    let slots = match s.list(TRASH) {
        Ok(l) => l,
        Err(Error::NotFound(_)) => return Ok(out),
        Err(e) => return Err(e),
    };
    for slot in slots {
        let Some(stamp) = slot_time(&slot.name) else {
            continue;
        };
        if slot.is_dir {
            let slot_path = join(TRASH, &slot.name);
            let from = s
                .read(&join(&slot_path, FROM))
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
                .unwrap_or_default();
            for item in s.list(&slot_path)? {
                if item.name == FROM {
                    continue;
                }
                out.push(Trashed {
                    id: join(&slot.name, &item.name),
                    original: join(from.trim(), &item.name),
                    is_dir: item.is_dir,
                    deleted_ms: stamp,
                });
            }
        } else if let Some((_, name)) = slot.name.split_once(' ') {
            // Older layout: `.trash/<millis> <name>`, from the top of the folder.
            out.push(Trashed {
                id: slot.name.clone(),
                original: name.to_string(),
                is_dir: false,
                deleted_ms: stamp,
            });
        }
    }
    out.sort_by(|a, b| b.deleted_ms.cmp(&a.deleted_ms).then(a.id.cmp(&b.id)));
    Ok(out)
}

/// Removes everything deleted more than [`KEEP_DAYS`] days before `now_ms`.
/// Returns how many trash slots went.
pub fn purge(s: &dyn Storage, now_ms: i64) -> Result<usize> {
    let slots = match s.list(TRASH) {
        Ok(l) => l,
        Err(Error::NotFound(_)) => return Ok(0),
        Err(e) => return Err(e),
    };
    let cutoff = now_ms - KEEP_DAYS * DAY_MS;
    let mut n = 0;
    for slot in slots {
        if slot_time(&slot.name).is_some_and(|t| t < cutoff) {
            s.delete(&join(TRASH, &slot.name))?;
            n += 1;
        }
    }
    Ok(n)
}

fn check_id(id: &str) -> Result<()> {
    crate::storage::check_path(id)?;
    let parts: Vec<&str> = id.split('/').collect();
    let ok = match parts.as_slice() {
        [slot, name] => slot_time(slot).is_some() && *name != FROM,
        [old] => slot_time(old).is_some() && old.contains(' '),
        _ => false,
    };
    if ok && !id.is_empty() {
        Ok(())
    } else {
        Err(Error::Invalid(format!("not a trash item: {id}")))
    }
}

/// Puts a trashed note or folder back where it was. If that name is taken by now
/// it comes back as `Name (2)`. Returns its path.
pub fn restore(s: &dyn Storage, id: &str) -> Result<String> {
    check_id(id)?;
    let item = list(s)?
        .into_iter()
        .find(|t| t.id == id)
        .ok_or_else(|| Error::NotFound(id.to_string()))?;
    // A paired device drops its Trash copy: the note comes back there by sync.
    note_cleared(s, &[id.to_string()], now_ms())?;
    let (dir, name) = split(&item.original);
    let dir =
        if crate::storage::check_path(dir).is_ok() && !dir.split('/').any(|p| p.starts_with('.')) {
            dir
        } else {
            ""
        };
    ensure_dirs(s, dir)?;
    let taken: Vec<String> = s.list(dir)?.into_iter().map(|e| e.name).collect();
    let (stem, ext) = match (item.is_dir, name.rfind('.')) {
        (false, Some(i)) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let target = names::unique_name(taken.iter().map(|t| t.as_str()), stem, ext);
    let mut at = join(TRASH, id);
    if target != split(&at).1 {
        let got = s.rename(&at, &target)?;
        at = join(split(&at).0, &got);
    }
    let path = s.move_to(&at, dir)?;
    // Drop the slot once nothing else is in it.
    if let Some((slot, _)) = id.split_once('/') {
        let slot_path = join(TRASH, slot);
        if s.list(&slot_path)?.iter().all(|e| e.name.starts_with('.')) {
            s.delete(&slot_path)?;
        }
    }
    Ok(path)
}

/// Deletes one trashed item for good, and notes it so paired devices drop their copy.
pub fn delete_forever(s: &dyn Storage, id: &str) -> Result<()> {
    check_id(id)?;
    note_cleared(s, &[id.to_string()], now_ms())?;
    remove_item(s, id)
}

/// Removes a trash item, and its slot once only hidden things (`.from`, the
/// Windows app's stashed attachments) are left in it.
fn remove_item(s: &dyn Storage, id: &str) -> Result<()> {
    match id.split_once('/') {
        Some((slot, _)) => {
            s.delete(&join(TRASH, id))?;
            let slot_path = join(TRASH, slot);
            if s.list(&slot_path)?.iter().all(|e| e.name.starts_with('.')) {
                s.delete(&slot_path)?;
            }
        }
        None => s.delete(&join(TRASH, id))?,
    }
    Ok(())
}

/// Deletes everything in the Trash for good, and notes it so paired devices empty
/// theirs of the same notes.
pub fn empty(s: &dyn Storage) -> Result<()> {
    let ids: Vec<String> = list(s)?.into_iter().map(|t| t.id).collect();
    note_cleared(s, &ids, now_ms())?;
    match s.list(TRASH) {
        Ok(slots) => {
            for slot in slots.iter().filter(|e| e.name != CLEARED) {
                s.delete(&join(TRASH, &slot.name))?;
            }
            Ok(())
        }
        Err(Error::NotFound(_)) => Ok(()),
        Err(e) => Err(e),
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ---- The Trash kept the same on paired devices (round 3) ----
//
// A delete travels by sync (the note lands in the other device's Trash), but the
// Trash itself is never synced. So when a note leaves the Trash on one device
// (Delete forever, Empty Trash, or Restore), that device notes what left: each
// note's old path and its exact content (sync's hash). Sync hands these notes to
// the other device, which removes the same notes from its own Trash, only where
// the content is exactly the same, so a version edited differently is never lost.
// They are kept for [`KEEP_DAYS`] days, as long as anything stays in a Trash.

/// A note (or folder) that left this device's Trash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cleared {
    /// Where it was before it was deleted: `Work/Groceries.md`, or `Work` for a folder.
    pub path: String,
    /// Its content's hash as sync computes it, or `dir` for a folder.
    pub hash: String,
    /// When it left the Trash (ms since 1970).
    pub ms: i64,
}

/// A trash item on another device counts as the same one if it was deleted before
/// (or within this long after, for clocks that differ) the note left this Trash.
const CLEAR_SLACK_MS: i64 = 10 * 60_000;
const MAX_CLEARED: usize = 5000;

/// What left this Trash in the last [`KEEP_DAYS`] days.
pub fn cleared(s: &dyn Storage, now_ms: i64) -> Vec<Cleared> {
    let all: Vec<Cleared> = s
        .read(&join(TRASH, CLEARED))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    all.into_iter()
        .filter(|c| c.ms >= now_ms - KEEP_DAYS * DAY_MS)
        .collect()
}

fn add_cleared(s: &dyn Storage, new: Vec<Cleared>, now_ms: i64) -> Result<()> {
    if new.is_empty() {
        return Ok(());
    }
    let mut by: HashMap<(String, String), i64> = HashMap::new();
    for c in cleared(s, now_ms).into_iter().chain(new) {
        let e = by.entry((c.path, c.hash)).or_insert(c.ms);
        *e = (*e).max(c.ms);
    }
    let mut all: Vec<Cleared> = by
        .into_iter()
        .map(|((path, hash), ms)| Cleared { path, hash, ms })
        .collect();
    all.sort_by(|a, b| b.ms.cmp(&a.ms).then(a.path.cmp(&b.path)));
    all.truncate(MAX_CLEARED);
    let data = serde_json::to_vec(&all).map_err(|e| Error::Invalid(e.to_string()))?;
    ensure_dirs(s, TRASH)?;
    let at = join(TRASH, CLEARED);
    if s.stat(&at)?.is_some() {
        s.write(&at, &data)
    } else {
        s.create_file(TRASH, CLEARED, &data).map(|_| ())
    }
}

/// Each note in a trash item (the item itself, or every note and folder in a
/// trashed folder), as [`Cleared`] records.
fn records_of(s: &dyn Storage, item: &Trashed, now_ms: i64) -> Result<Vec<Cleared>> {
    let at = join(TRASH, &item.id);
    let mut out = Vec::new();
    if !item.is_dir {
        let hash = crate::sync::files::hash(&s.read(&at)?);
        out.push(Cleared { path: item.original.clone(), hash, ms: now_ms });
        return Ok(out);
    }
    fn walk(s: &dyn Storage, at: &str, orig: &str, now_ms: i64, out: &mut Vec<Cleared>) -> Result<()> {
        out.push(Cleared { path: orig.to_string(), hash: crate::sync::files::DIR.into(), ms: now_ms });
        for e in s.list(at)? {
            if e.name.starts_with('.') {
                continue;
            }
            let (p, o) = (join(at, &e.name), join(orig, &e.name));
            if e.is_dir {
                walk(s, &p, &o, now_ms, out)?;
            } else {
                let hash = crate::sync::files::hash(&s.read(&p)?);
                out.push(Cleared { path: o, hash, ms: now_ms });
            }
        }
        Ok(())
    }
    walk(s, &at, &item.original, now_ms, &mut out)?;
    Ok(out)
}

/// Notes that the trash items `ids` are leaving the Trash (call it before they go).
/// The Windows app, which removes its trash items itself, calls this too.
pub fn note_cleared(s: &dyn Storage, ids: &[String], now_ms: i64) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let mut new = Vec::new();
    for item in list(s)?.into_iter().filter(|t| ids.contains(&t.id)) {
        // An item that can't be read is just not passed on; it still goes.
        if let Ok(r) = records_of(s, &item, now_ms) {
            new.extend(r);
        }
    }
    add_cleared(s, new, now_ms)
}

/// Removes from this Trash every item another device cleared from its own (`theirs`):
/// same old path, same content, deleted here before it left there. A folder goes
/// only if everything in it matches. They are noted as cleared here too, so a third
/// device hears of them as well. Returns how many items went.
pub fn apply_cleared(s: &dyn Storage, theirs: &[Cleared], now_ms: i64) -> Result<usize> {
    if theirs.is_empty() {
        return Ok(0);
    }
    let mut by: HashMap<(&str, &str), i64> = HashMap::new();
    for c in theirs {
        let e = by.entry((c.path.as_str(), c.hash.as_str())).or_insert(c.ms);
        *e = (*e).max(c.ms);
    }
    let dir = crate::sync::files::DIR;
    let mut gone = Vec::new();
    let mut n = 0;
    for item in list(s)? {
        let under = |p: &str| p == item.original || p.strip_prefix(item.original.as_str()).is_some_and(|r| r.starts_with('/'));
        if split(&item.id).1.starts_with('.') || !theirs.iter().any(|c| under(&c.path)) {
            continue;
        }
        let Ok(mine) = records_of(s, &item, now_ms) else { continue };
        let fits = |r: &Cleared| {
            by.get(&(r.path.as_str(), r.hash.as_str()))
                .is_some_and(|ms| item.deleted_ms <= ms + CLEAR_SLACK_MS)
        };
        // Every note must match. The folders around them needn't: sync removes an
        // emptied folder without a Trash copy, so the other device may have deleted
        // this folder's notes one by one. An empty folder matches a cleared folder.
        let notes: Vec<&Cleared> = mine.iter().filter(|r| r.hash != dir).collect();
        let same = if notes.is_empty() { fits(&mine[0]) } else { notes.iter().all(|r| fits(r)) };
        if same && remove_item(s, &item.id).is_ok() {
            gone.extend(mine);
            n += 1;
        }
    }
    add_cleared(s, gone, now_ms)?;
    Ok(n)
}

#[cfg(test)]
mod cleared_tests {
    use super::*;
    use crate::storage::fs::FsStorage;

    #[test]
    fn what_leaves_the_trash_is_noted_and_the_note_is_never_listed_or_emptied() {
        let d = tempfile::tempdir().unwrap();
        let s = FsStorage::new(d.path()).unwrap();
        s.create_file("", "a.md", b"one").unwrap();
        s.create_dir("", "Work").unwrap();
        s.create_file("Work", "b.md", b"bee").unwrap();
        trash(&s, "a.md", 1_000).unwrap();
        trash(&s, "Work", 2_000).unwrap();
        let now = now_ms();
        let a = list(&s).unwrap().into_iter().find(|t| t.original == "a.md").unwrap();
        delete_forever(&s, &a.id).unwrap();
        let c = cleared(&s, now);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].path.as_str(), c[0].hash.clone()), ("a.md", crate::sync::files::hash(b"one")));
        empty(&s).unwrap();
        let mut paths: Vec<String> = cleared(&s, now).into_iter().map(|c| format!("{} {}", c.path, c.hash.len())).collect();
        paths.sort();
        assert_eq!(paths, ["Work 3", "Work/b.md 32", "a.md 32"]);
        assert!(list(&s).unwrap().is_empty());
        assert_eq!(purge(&s, now + 400 * DAY_MS).unwrap(), 0, "the note isn't a trash slot");
        // Older than the Trash keeps anything: forgotten.
        assert!(cleared(&s, now + (KEEP_DAYS + 1) * DAY_MS).is_empty());
    }

    #[test]
    fn applying_needs_the_same_path_the_same_content_and_an_earlier_delete() {
        let d = tempfile::tempdir().unwrap();
        let s = FsStorage::new(d.path()).unwrap();
        for (n, t) in [("a.md", "one"), ("b.md", "bee"), ("c.md", "sea")] {
            s.create_file("", n, t.as_bytes()).unwrap();
        }
        let now = now_ms();
        trash(&s, "a.md", now - 60_000).unwrap();
        trash(&s, "b.md", now - 60_000).unwrap();
        // Deleted here well after the other device cleared its copy: a new delete, kept.
        trash(&s, "c.md", now).unwrap();
        let h = |t: &str| crate::sync::files::hash(t.as_bytes());
        let theirs = vec![
            Cleared { path: "a.md".into(), hash: h("one"), ms: now - 30_000 },
            Cleared { path: "b.md".into(), hash: h("other text"), ms: now - 30_000 },
            Cleared { path: "c.md".into(), hash: h("sea"), ms: now - 3_600_000 },
        ];
        assert_eq!(apply_cleared(&s, &theirs, now).unwrap(), 1);
        let left: Vec<String> = list(&s).unwrap().into_iter().map(|t| t.original).collect();
        assert_eq!(left.len(), 2);
        assert!(!left.contains(&"a.md".to_string()));
        // Noted here too, for a third device.
        assert!(cleared(&s, now).iter().any(|c| c.path == "a.md"));
    }
}
