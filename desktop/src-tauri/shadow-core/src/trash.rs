//! The Trash: `.trash/` in the notes folder, never synced (plan C6 handles deletes
//! that must travel), purged after [`KEEP_DAYS`] days.
//!
//! Same layout as the Windows app: a deleted note or folder goes to
//! `.trash/<milliseconds>/<its name>`, with the folder it came from written in
//! `.trash/<milliseconds>/.from`, so it can go back where it was. Deleting a
//! folder moves the whole folder, notes and all, into one such slot.

use crate::names;
use crate::storage::{ensure_dirs, join, split, Error, Result, Storage};

pub const TRASH: &str = ".trash";
const FROM: &str = ".from";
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
        if s.list(&slot_path)?.iter().all(|e| e.name == FROM) {
            s.delete(&slot_path)?;
        }
    }
    Ok(path)
}

/// Deletes one trashed item for good.
pub fn delete_forever(s: &dyn Storage, id: &str) -> Result<()> {
    check_id(id)?;
    match id.split_once('/') {
        Some((slot, _)) => {
            s.delete(&join(TRASH, id))?;
            let slot_path = join(TRASH, slot);
            if s.list(&slot_path)?.iter().all(|e| e.name == FROM) {
                s.delete(&slot_path)?;
            }
        }
        None => s.delete(&join(TRASH, id))?,
    }
    Ok(())
}

/// Deletes everything in the Trash for good.
pub fn empty(s: &dyn Storage) -> Result<()> {
    match s.list(TRASH) {
        Ok(slots) => {
            for slot in slots {
                s.delete(&join(TRASH, &slot.name))?;
            }
            Ok(())
        }
        Err(Error::NotFound(_)) => Ok(()),
        Err(e) => Err(e),
    }
}
