//! What the page does with the notes folder, whichever way the app reaches it.
//!
//! On the computer that is [`Vault`] (a folder on disk). On Android it is
//! [`crate::store::StoreFolder`]: the folder the person picked with the folder
//! picker, through shadow-core's `Storage` trait (SafStorage), since that folder has
//! no file path the app may use.

use crate::attachments::Found;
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
    /// Copies a file into `Attachments/<year>-<month>/`; its path in the notes folder.
    fn save_attachment(&self, name: &str, bytes: &[u8]) -> Result<String>;
    /// The file the note at `note` links to as `target` (as written in it), if there.
    fn find_attachment(&self, note: &str, target: &str) -> Result<Option<Found>>;
    /// A file's bytes, for showing pictures in notes (shadow://, plan C7). Not in
    /// hidden folders (Trash, saves in flight).
    fn read_file(&self, rel: &str) -> Result<Vec<u8>>;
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
        fn save_attachment(&self, name: &str, bytes: &[u8]) -> Result<String> {
            crate::attachments::save(self, name, bytes)
        }
        fn find_attachment(&self, note: &str, target: &str) -> Result<Option<Found>> {
            crate::attachments::find(self, note, target)
        }
        fn read_file(&self, rel: &str) -> Result<Vec<u8>> {
            let path = self.resolve(rel)?;
            std::fs::read(path).map_err(|e| e.to_string())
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

/// A folder still being opened on a thread of its own, so the window (and the
/// page's saved first screen) need not wait for it: every call waits until it is
/// open, then goes to it. On Android, opening the picked folder takes a few hundred
/// milliseconds of storage calls (plan C1 recovery among them).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct Later {
    cell: std::sync::Mutex<Option<std::result::Result<std::sync::Arc<dyn Folder>, String>>>,
    ready: std::sync::Condvar,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl Later {
    /// Opens the folder with `open` on a new thread.
    pub fn open<F>(open: F) -> std::sync::Arc<Later>
    where
        F: FnOnce() -> std::result::Result<std::sync::Arc<dyn Folder>, String> + Send + 'static,
    {
        let later = std::sync::Arc::new(Later { cell: std::sync::Mutex::new(None), ready: std::sync::Condvar::new() });
        later.start(open);
        later
    }

    /// Opens another folder in place of this one (Settings › Change folder on the
    /// phone): calls from now on wait for it, then go to it.
    pub fn reopen<F>(self: &std::sync::Arc<Self>, open: F)
    where
        F: FnOnce() -> std::result::Result<std::sync::Arc<dyn Folder>, String> + Send + 'static,
    {
        *self.cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.start(open);
    }

    fn start<F>(self: &std::sync::Arc<Self>, open: F)
    where
        F: FnOnce() -> std::result::Result<std::sync::Arc<dyn Folder>, String> + Send + 'static,
    {
        let me = self.clone();
        let spawned = std::thread::Builder::new().name("shadow-open".into()).spawn(move || {
            let opened = open();
            *me.cell.lock().unwrap_or_else(|e| e.into_inner()) = Some(opened);
            me.ready.notify_all();
        });
        if let Err(e) = spawned {
            *self.cell.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err(format!("could not open the notes folder: {e}")));
        }
    }

    fn get(&self) -> std::result::Result<std::sync::Arc<dyn Folder>, String> {
        let mut g = self.cell.lock().unwrap_or_else(|e| e.into_inner());
        while g.is_none() {
            g = self.ready.wait(g).unwrap_or_else(|e| e.into_inner());
        }
        g.clone().expect("set above")
    }
}

impl Folder for Later {
    fn info(&self) -> String {
        self.get().map(|f| f.info()).unwrap_or_default()
    }
    fn tree(&self) -> Result<Vec<Entry>> {
        self.get()?.tree()
    }
    fn read_note(&self, rel: &str) -> Result<String> {
        self.get()?.read_note(rel)
    }
    fn note_modified(&self, rel: &str) -> Result<u64> {
        self.get()?.note_modified(rel)
    }
    fn write_note(&self, rel: &str, content: &str, expected: Option<&str>) -> Result<Saved> {
        self.get()?.write_note(rel, content, expected)
    }
    fn trash_copy(&self, rel: &str, content: &str) -> Result<()> {
        self.get()?.trash_copy(rel, content)
    }
    fn create_note(&self, folder: &str, title: &str) -> Result<String> {
        self.get()?.create_note(folder, title)
    }
    fn create_folder(&self, parent: &str, name: &str) -> Result<String> {
        self.get()?.create_folder(parent, name)
    }
    fn rename(&self, rel: &str, new_name: &str) -> Result<String> {
        self.get()?.rename(rel, new_name)
    }
    fn move_to(&self, rel: &str, folder: &str) -> Result<String> {
        self.get()?.move_to(rel, folder)
    }
    fn search(&self, query: &str, limit: usize) -> Result<Vec<Hit>> {
        self.get()?.search(query, limit)
    }
    fn delete(&self, rel: &str) -> Result<()> {
        self.get()?.delete(rel)
    }
    fn trash(&self) -> Result<Vec<Trashed>> {
        self.get()?.trash()
    }
    fn restore(&self, id: &str) -> Result<String> {
        self.get()?.restore(id)
    }
    fn delete_forever(&self, id: &str) -> Result<()> {
        self.get()?.delete_forever(id)
    }
    fn empty_trash(&self) -> Result<()> {
        self.get()?.empty_trash()
    }
    fn discard(&self, rel: &str) -> Result<bool> {
        self.get()?.discard(rel)
    }
    fn home(&self) -> Result<Home> {
        self.get()?.home()
    }
    fn save_attachment(&self, name: &str, bytes: &[u8]) -> Result<String> {
        self.get()?.save_attachment(name, bytes)
    }
    fn find_attachment(&self, note: &str, target: &str) -> Result<Option<Found>> {
        self.get()?.find_attachment(note, target)
    }
    fn read_file(&self, rel: &str) -> Result<Vec<u8>> {
        self.get()?.read_file(rel)
    }
}

#[cfg(test)]
mod later_tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn calls_wait_for_the_folder_and_errors_carry_over() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        let later = Later::open(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            let s = Arc::new(shadow_core::storage::fs::FsStorage::new(&root).map_err(|e| e.to_string())?);
            Ok(Arc::new(crate::store::StoreFolder::open(s, "t".into(), None, Box::new(|| {}))?) as Arc<dyn Folder>)
        });
        let p = later.create_note("", "Hello").unwrap();
        assert_eq!(later.home().unwrap().notes.len(), 1);
        assert!(p.ends_with(".md"));
        let failed = Later::open(|| Err("no folder".to_string()));
        assert_eq!(failed.home().unwrap_err(), "no folder");
        // Another folder in its place: calls go to the new one.
        let other = tempfile::tempdir().unwrap();
        let root2 = other.path().to_path_buf();
        later.reopen(move || {
            let s = Arc::new(shadow_core::storage::fs::FsStorage::new(&root2).map_err(|e| e.to_string())?);
            Ok(Arc::new(crate::store::StoreFolder::open(s, "other".into(), None, Box::new(|| {}))?) as Arc<dyn Folder>)
        });
        assert_eq!(later.info(), "other");
        assert!(later.home().unwrap().notes.is_empty());
    }
}
