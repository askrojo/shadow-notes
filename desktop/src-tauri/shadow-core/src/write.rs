//! Saving a note so that a crash at any moment loses nothing (plan C1).
//!
//! Android's folder access has no "rename over an existing file", so a save can't
//! be one atomic step. Instead:
//!
//! 1. The new text goes into a fresh folder `.shadow-tmp/<id>/`, already under the
//!    note's final name.
//! 2. `.shadow-tmp/<id>/.target` is written: the note's path and an end mark. Until
//!    it is complete the save hasn't happened, and the original is untouched.
//! 3. The original is deleted.
//! 4. The new file is moved into the note's folder (one move, so no second step can
//!    leave a temporary name behind).
//! 5. `.shadow-tmp/<id>/` is removed.
//!
//! [`recover`] runs at every start, before anything is listed:
//! - no complete `.target`: the save never happened; the temp folder goes;
//! - the new file is still there and the original is missing: finish the move;
//! - both are there: keep the original, discard the temp file;
//! - the new file is gone (it was moved): only the cleanup was left.
//!
//! (The plan writes the temp file as `.shadow-tmp/<id>.md`. On Android that would
//! need a move and then a rename, and a crash between them would leave `<id>.md`
//! in the person's folder, so the temp file carries its final name in its own
//! folder instead.)

use crate::names;
use crate::storage::{ensure_dirs, join, split, Entry, Error, Result, Storage};
use std::sync::atomic::{AtomicU64, Ordering};

pub const TMP: &str = ".shadow-tmp";
const TARGET: &str = ".target";
const END: &str = "\nshadow-save-complete\n";

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn fresh_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}-{}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

/// Saves `data` as the note at `path` (creating it, and its folders, if needed).
pub fn save(s: &dyn Storage, path: &str, data: &[u8]) -> Result<()> {
    let (dir, name) = split(path);
    names::check_name(name)?;
    crate::storage::check_path(path)?;
    if path.split('/').any(|p| p.starts_with('.')) {
        return Err(Error::Invalid(format!("not a note path: {path}")));
    }
    if let Some(e) = s.stat(path)? {
        if e.is_dir {
            return Err(Error::Exists(path.to_string()));
        }
    }
    ensure_dirs(s, TMP)?;
    let slot = join(TMP, &s.create_dir(TMP, &fresh_id())?);

    // 1. The new text, under its final name.
    let got = s.create_file(&slot, name, data)?;
    if got != name {
        let _ = s.delete(&slot);
        return Err(Error::Io(format!(
            "could not write a temporary copy of {path}"
        )));
    }
    // 2. The commit mark.
    s.create_file(&slot, TARGET, format!("{path}{END}").as_bytes())?;
    // 3. The original goes.
    if s.stat(path)?.is_some() {
        s.delete(path)?;
    }
    // 4. The new file moves into place.
    ensure_dirs(s, dir)?;
    s.move_to(&join(&slot, name), dir)?;
    // 5. Cleanup.
    s.delete(&slot)?;
    Ok(())
}

/// What a `.target` file says, if it is complete.
fn read_target(s: &dyn Storage, slot: &str) -> Option<String> {
    let bytes = s.read(&join(slot, TARGET)).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let path = text.strip_suffix(END)?;
    crate::storage::check_path(path).ok()?;
    (!path.is_empty()).then(|| path.to_string())
}

/// Finishes or undoes every save that was interrupted. Returns the paths of notes
/// whose save was finished here.
pub fn recover(s: &dyn Storage) -> Result<Vec<String>> {
    let mut finished = Vec::new();
    let slots: Vec<Entry> = match s.list(TMP) {
        Ok(l) => l,
        Err(Error::NotFound(_)) => return Ok(finished),
        Err(e) => return Err(e),
    };
    for slot in slots {
        let slot_path = join(TMP, &slot.name);
        if !slot.is_dir {
            s.delete(&slot_path)?;
            continue;
        }
        if let Some(path) = read_target(s, &slot_path) {
            let (dir, name) = split(&path);
            let temp = join(&slot_path, name);
            let temp_there = s.stat(&temp)?.map(|e| !e.is_dir).unwrap_or(false);
            if temp_there && s.stat(&path)?.is_none() {
                ensure_dirs(s, dir)?;
                s.move_to(&temp, dir)?;
                finished.push(path);
            }
        }
        s.delete(&slot_path)?;
    }
    Ok(finished)
}
