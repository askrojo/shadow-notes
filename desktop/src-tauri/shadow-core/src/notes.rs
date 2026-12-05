//! The notes folder as the app uses it, over any [`Storage`].
//!
//! [`Notes::open`] is the only way in, and it runs crash recovery and the Trash
//! purge first (plan invariant 2: recovery runs before any listing).

use crate::names::{self, NOTE_EXT};
use crate::storage::{check_path, join, split, Entry, Error, Result, Storage};
use crate::time::Stamp;
use crate::trash::{self, Trashed};
use crate::write;

pub struct Notes<S: Storage> {
    storage: S,
}

/// What [`Notes::open`] did before handing the folder over.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Startup {
    /// Notes whose interrupted save was finished.
    pub recovered: Vec<String>,
    /// Trash slots removed for being older than 30 days.
    pub purged: usize,
}

fn visible(path: &str) -> Result<()> {
    check_path(path)?;
    if path.split('/').any(|p| p.starts_with('.')) {
        return Err(Error::Invalid(format!("not in the notes: {path}")));
    }
    Ok(())
}

impl<S: Storage> Notes<S> {
    pub fn open(storage: S, now: Stamp) -> Result<(Self, Startup)> {
        let recovered = write::recover(&storage)?;
        let purged = trash::purge(&storage, now.ms)?;
        Ok((Notes { storage }, Startup { recovered, purged }))
    }

    pub fn storage(&self) -> &S {
        &self.storage
    }

    /// Notes and folders in `dir`, without hidden ones (`.trash`, `.shadow-tmp`, ...).
    pub fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        visible(dir)?;
        Ok(self
            .storage
            .list(dir)?
            .into_iter()
            .filter(|e| !e.name.starts_with('.'))
            .collect())
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        visible(path)?;
        self.storage.read(path)
    }

    /// A new note in `dir`, its file name made from `title`. Returns its path.
    pub fn create_note(&self, dir: &str, title: &str, text: &[u8], now: Stamp) -> Result<String> {
        visible(dir)?;
        let taken = self.names_in(dir)?;
        let stem = names::stem_for_title(title, NOTE_EXT, now);
        let name = names::unique_name(taken.iter().map(|t| t.as_str()), &stem, NOTE_EXT);
        let path = join(dir, &name);
        write::save(&self.storage, &path, text)?;
        Ok(path)
    }

    /// Saves a note's text (plan C1).
    pub fn save(&self, path: &str, text: &[u8]) -> Result<()> {
        visible(path)?;
        write::save(&self.storage, path, text)
    }

    /// Gives a note the file name for a new title. Returns its new path (the same
    /// one if the name doesn't change).
    pub fn rename_note(&self, path: &str, title: &str, now: Stamp) -> Result<String> {
        visible(path)?;
        let (dir, old) = split(path);
        let stem = names::stem_for_title(title, NOTE_EXT, now);
        // Its own name doesn't count as taken: "groceries" -> "Groceries" is fine.
        let taken: Vec<String> = self
            .names_in(dir)?
            .into_iter()
            .filter(|n| !names::same_name(n, old))
            .collect();
        let name = names::unique_name(taken.iter().map(|t| t.as_str()), &stem, NOTE_EXT);
        if name == old {
            return Ok(path.to_string());
        }
        let got = self.storage.rename(path, &name)?;
        Ok(join(dir, &got))
    }

    /// A new folder in `dir`. Returns its path.
    pub fn create_folder(&self, dir: &str, name: &str) -> Result<String> {
        visible(dir)?;
        names::check_name(name)?;
        if self
            .names_in(dir)?
            .iter()
            .any(|n| names::same_name(n, name))
        {
            return Err(Error::Exists(join(dir, name)));
        }
        let got = self.storage.create_dir(dir, name)?;
        Ok(join(dir, &got))
    }

    /// Moves a note to the Trash. Returns its trash id.
    pub fn delete_note(&self, path: &str, now: Stamp) -> Result<String> {
        visible(path)?;
        trash::trash(&self.storage, path, now.ms)
    }

    /// Moves a folder, with every note in it, to the Trash. Returns its trash id.
    pub fn delete_folder(&self, path: &str, now: Stamp) -> Result<String> {
        visible(path)?;
        if crate::names::is_inbox(path) {
            return Err(Error::Invalid(crate::names::INBOX_STAYS.into()));
        }
        match self.storage.stat(path)? {
            Some(e) if e.is_dir => trash::trash(&self.storage, path, now.ms),
            Some(_) => Err(Error::Invalid(format!("{path} is not a folder"))),
            None => Err(Error::NotFound(path.to_string())),
        }
    }

    pub fn trash(&self) -> Result<Vec<Trashed>> {
        trash::list(&self.storage)
    }

    pub fn restore(&self, id: &str) -> Result<String> {
        trash::restore(&self.storage, id)
    }

    pub fn delete_forever(&self, id: &str) -> Result<()> {
        trash::delete_forever(&self.storage, id)
    }

    pub fn empty_trash(&self) -> Result<()> {
        trash::empty(&self.storage)
    }

    fn names_in(&self, dir: &str) -> Result<Vec<String>> {
        match self.storage.list(dir) {
            Ok(l) => Ok(l.into_iter().map(|e| e.name).collect()),
            Err(Error::NotFound(_)) => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }
}
