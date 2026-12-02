//! What the page does with the notes folder, whichever way the app reaches it.
//!
//! On the computer that is [`Vault`] (a folder on disk). On Android it is
//! [`crate::store::StoreFolder`]: the folder the person picked with the folder
//! picker, through shadow-core's `Storage` trait (SafStorage), since that folder has
//! no file path the app may use.

use crate::vault::{Entry, Hit, Result, Saved, Trashed};
use serde::Serialize;

/// What Home lists (see shadow-core `home`).
#[derive(Debug, Clone, Default, Serialize)]
pub struct Home {
    pub notes: Vec<shadow_core::home::Row>,
    pub folders: Vec<String>,
}

pub trait Folder: Send + Sync {
    /// Where the notes are, for the status bar.
    fn info(&self) -> String;
    fn tree(&self) -> Result<Vec<Entry>>;
    fn read_note(&self, rel: &str) -> Result<String>;
    fn note_modified(&self, rel: &str) -> Result<u64>;
    fn write_note(&self, rel: &str, content: &str, expected: Option<&str>) -> Result<Saved>;
    fn trash_copy(&self, rel: &str, content: &str) -> Result<()>;
    fn create_note(&self, folder: &str, title: &str) -> Result<String>;
    fn create_folder(&self, parent: &str, name: &str) -> Result<String>;
    fn rename(&self, rel: &str, new_name: &str) -> Result<String>;
    fn move_to(&self, rel: &str, folder: &str) -> Result<String>;
    fn search(&self, query: &str, limit: usize) -> Result<Vec<Hit>>;
    fn delete(&self, rel: &str) -> Result<()>;
    fn trash(&self) -> Result<Vec<Trashed>>;
    fn restore(&self, id: &str) -> Result<String>;
    fn delete_forever(&self, id: &str) -> Result<()>;
    fn empty_trash(&self) -> Result<()>;
    fn discard(&self, rel: &str) -> Result<bool>;
    /// Every note with a line of its text, and every folder.
    fn home(&self) -> Result<Home>;
}

#[cfg(not(target_os = "android"))]
mod on_disk {
    use super::*;
    use crate::vault::Vault;
    use shadow_core::home::Index;
    use shadow_core::storage::fs::FsStorage;
    use std::sync::Mutex;

    /// Home on the computer (the phone layout in a desktop window, `?mobile`): the
    /// same listing, its previews read straight away.
    static INDEX: Mutex<Option<Index>> = Mutex::new(None);

    impl Folder for Vault {
        fn info(&self) -> String {
            self.root().to_string_lossy().into_owned()
        }
        fn tree(&self) -> Result<Vec<Entry>> {
            Vault::tree(self)
        }
        fn read_note(&self, rel: &str) -> Result<String> {
            Vault::read_note(self, rel)
        }
        fn note_modified(&self, rel: &str) -> Result<u64> {
            Vault::note_modified(self, rel)
        }
        fn write_note(&self, rel: &str, content: &str, expected: Option<&str>) -> Result<Saved> {
            Vault::write_note(self, rel, content, expected)
        }
        fn trash_copy(&self, rel: &str, content: &str) -> Result<()> {
            Vault::trash_copy(self, rel, content)
        }
        fn create_note(&self, folder: &str, title: &str) -> Result<String> {
            Vault::create_note(self, folder, title)
        }
        fn create_folder(&self, parent: &str, name: &str) -> Result<String> {
            Vault::create_folder(self, parent, name)
        }
        fn rename(&self, rel: &str, new_name: &str) -> Result<String> {
            Vault::rename(self, rel, new_name)
        }
        fn move_to(&self, rel: &str, folder: &str) -> Result<String> {
            Vault::move_to(self, rel, folder)
        }
        fn search(&self, query: &str, limit: usize) -> Result<Vec<Hit>> {
            Vault::search(self, query, limit)
        }
        fn delete(&self, rel: &str) -> Result<()> {
            Vault::delete(self, rel)
        }
        fn trash(&self) -> Result<Vec<Trashed>> {
            Vault::trash(self)
        }
        fn restore(&self, id: &str) -> Result<String> {
            Vault::restore(self, id)
        }
        fn delete_forever(&self, id: &str) -> Result<()> {
            Vault::delete_forever(self, id)
        }
        fn empty_trash(&self) -> Result<()> {
            Vault::empty_trash(self)
        }
        fn discard(&self, rel: &str) -> Result<bool> {
            Vault::discard(self, rel)
        }
        fn home(&self) -> Result<Home> {
            let s = FsStorage::new(self.root()).map_err(|e| e.to_string())?;
            let mut guard = INDEX.lock().unwrap_or_else(|e| e.into_inner());
            let index = guard.get_or_insert_with(Index::default);
            let mut listing = index.scan(&s).map_err(|e| e.to_string())?;
            for row in listing.notes.iter_mut().filter(|r| r.preview.is_none()) {
                row.preview = index.fill(&s, row).ok();
            }
            Ok(Home { notes: listing.notes, folders: listing.folders })
        }
    }
}
