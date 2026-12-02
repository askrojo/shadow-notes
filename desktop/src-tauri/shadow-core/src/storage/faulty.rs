//! A storage that "crashes" after a set number of changes, for testing that an
//! interrupted save or recovery never loses a note.
//!
//! The change that crashes is torn: a file being created or written gets only the
//! first half of its bytes. After the crash every call fails, like a dead process.

use super::{Entry, Error, Result, Storage};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub struct Faulty<'a> {
    inner: &'a dyn Storage,
    left: AtomicUsize,
    dead: AtomicBool,
}

impl<'a> Faulty<'a> {
    /// Lets `changes` changes through, then crashes on the next one.
    pub fn new(inner: &'a dyn Storage, changes: usize) -> Self {
        Faulty {
            inner,
            left: AtomicUsize::new(changes),
            dead: AtomicBool::new(false),
        }
    }

    pub fn crashed(&self) -> bool {
        self.dead.load(Ordering::SeqCst)
    }

    fn alive(&self) -> Result<()> {
        if self.crashed() {
            Err(Error::Io("crashed".into()))
        } else {
            Ok(())
        }
    }

    /// Ok(true) to go ahead, Ok(false) if this is the change that crashes.
    fn change(&self) -> Result<bool> {
        self.alive()?;
        if self.left.load(Ordering::SeqCst) == 0 {
            self.dead.store(true, Ordering::SeqCst);
            return Ok(false);
        }
        self.left.fetch_sub(1, Ordering::SeqCst);
        Ok(true)
    }
}

fn crash<T>() -> Result<T> {
    Err(Error::Io("crashed".into()))
}

impl Storage for Faulty<'_> {
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.alive()?;
        self.inner.list(dir)
    }
    fn stat(&self, path: &str) -> Result<Option<Entry>> {
        self.alive()?;
        self.inner.stat(path)
    }
    fn read(&self, path: &str) -> Result<Vec<u8>> {
        self.alive()?;
        self.inner.read(path)
    }
    fn create_file(&self, dir: &str, name: &str, data: &[u8]) -> Result<String> {
        if self.change()? {
            return self.inner.create_file(dir, name, data);
        }
        let _ = self.inner.create_file(dir, name, &data[..data.len() / 2]);
        crash()
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        if self.change()? {
            return self.inner.write(path, data);
        }
        let _ = self.inner.write(path, &data[..data.len() / 2]);
        crash()
    }
    fn create_dir(&self, dir: &str, name: &str) -> Result<String> {
        if self.change()? {
            self.inner.create_dir(dir, name)
        } else {
            crash()
        }
    }
    fn rename(&self, path: &str, new_name: &str) -> Result<String> {
        if self.change()? {
            self.inner.rename(path, new_name)
        } else {
            crash()
        }
    }
    fn move_to(&self, path: &str, new_dir: &str) -> Result<String> {
        if self.change()? {
            self.inner.move_to(path, new_dir)
        } else {
            crash()
        }
    }
    fn delete(&self, path: &str) -> Result<()> {
        if self.change()? {
            self.inner.delete(path)
        } else {
            crash()
        }
    }
}
