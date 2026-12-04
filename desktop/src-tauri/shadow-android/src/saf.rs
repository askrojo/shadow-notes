//! `SafStorage`: the notes folder the person picked, through the Storage Access
//! Framework. Folder operations go to Kotlin (`SafBridge`, `DocumentsContract`);
//! file contents move through a file descriptor Kotlin opens and hands over
//! (`ParcelFileDescriptor.detachFd`), so the bytes never cross JNI.
//!
//! Writes open the file in "wt" mode, never "w": on some providers "w" does not
//! truncate, and a shorter save would leave the end of the old text behind.

use crate::bridge::call;
use crate::full_path;
use shadow_core::storage::{check_path, join, Entry};
use shadow_core::{Error, Result, Storage};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::FromRawFd;

/// A folder inside the picked tree: `base` is `""` for the tree itself, or a path
/// inside it (the contract suite gives each case its own folder).
#[derive(Clone)]
pub struct SafStorage {
    tree: String,
    base: String,
}

impl SafStorage {
    /// `tree` is the tree URI the picker returned (and the app holds a persisted
    /// grant for); `base` a folder inside it that already exists.
    pub fn new(tree: &str, base: &str) -> Result<SafStorage> {
        check_path(base)?;
        if !crate::bridge::ready() {
            return Err(Error::Io(
                "the Android storage bridge was not started".into(),
            ));
        }
        let s = SafStorage {
            tree: tree.to_string(),
            base: base.to_string(),
        };
        match s.stat_full(base)? {
            Some(e) if e.is_dir => Ok(s),
            _ => Err(Error::NotFound(base.to_string())),
        }
    }

    fn full(&self, path: &str) -> Result<String> {
        check_path(path)?;
        Ok(full_path(&self.base, path))
    }

    fn stat_full(&self, full: &str) -> Result<Option<Entry>> {
        let v = call("stat", &[&self.tree, full])?;
        if v.is_null() {
            Ok(None)
        } else {
            entry(&v).map(Some)
        }
    }

    /// A file descriptor for `path`, mode "r" or "wt".
    fn open(&self, path: &str, mode: &str) -> Result<File> {
        let full = self.full(path)?;
        let fd = call("open", &[&self.tree, &full, mode])?
            .as_i64()
            .ok_or_else(|| Error::Io(format!("no file descriptor for {path}")))?;
        if fd < 0 || fd > i32::MAX as i64 {
            return Err(Error::Io(format!("bad file descriptor for {path}")));
        }
        // SAFETY: Kotlin detached this descriptor for us; nothing else owns or closes it.
        Ok(unsafe { File::from_raw_fd(fd as i32) })
    }
}

fn check_name(name: &str) -> Result<()> {
    if name.is_empty() || name.contains('/') {
        return Err(Error::Invalid(format!("not a name: {name:?}")));
    }
    check_path(name)
}

fn entry(v: &serde_json::Value) -> Result<Entry> {
    let name = v
        .get("name")
        .and_then(|n| n.as_str())
        .ok_or_else(|| Error::Io("entry without a name".into()))?;
    Ok(Entry {
        name: name.to_string(),
        is_dir: v.get("dir").and_then(|d| d.as_bool()).unwrap_or(false),
        size: v.get("size").and_then(|d| d.as_u64()).unwrap_or(0),
        modified_ms: v.get("modified").and_then(|d| d.as_i64()).unwrap_or(0),
    })
}

fn name_of(v: serde_json::Value) -> Result<String> {
    v.as_str()
        .map(str::to_string)
        .ok_or_else(|| Error::Io("the provider returned no name".into()))
}

fn io(path: &str, e: std::io::Error) -> Error {
    Error::Io(format!("{path}: {e}"))
}

impl Storage for SafStorage {
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        let full = self.full(dir)?;
        let v = call("list", &[&self.tree, &full])?;
        v.as_array()
            .ok_or_else(|| Error::Io(format!("bad listing of {dir}")))?
            .iter()
            .map(entry)
            .collect()
    }

    fn stat(&self, path: &str) -> Result<Option<Entry>> {
        let full = self.full(path)?;
        self.stat_full(&full)
    }

    fn read(&self, path: &str) -> Result<Vec<u8>> {
        let mut f = self.open(path, "r")?;
        let mut out = Vec::new();
        f.read_to_end(&mut out).map_err(|e| io(path, e))?;
        Ok(out)
    }

    fn create_file(&self, dir: &str, name: &str, data: &[u8]) -> Result<String> {
        check_name(name)?;
        let full = self.full(dir)?;
        let got = name_of(call("createFile", &[&self.tree, &full, name])?)?;
        self.write(&join(dir, &got), data)?;
        Ok(got)
    }

    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        let mut f = self.open(path, "wt")?;
        f.write_all(data).map_err(|e| io(path, e))?;
        f.sync_all().map_err(|e| io(path, e))?;
        Ok(())
    }

    fn create_dir(&self, dir: &str, name: &str) -> Result<String> {
        check_name(name)?;
        let full = self.full(dir)?;
        name_of(call("createDir", &[&self.tree, &full, name])?)
    }

    fn rename(&self, path: &str, new_name: &str) -> Result<String> {
        check_name(new_name)?;
        if path.is_empty() {
            return Err(Error::Invalid("can't rename the notes folder".into()));
        }
        let full = self.full(path)?;
        name_of(call("rename", &[&self.tree, &full, new_name])?)
    }

    fn move_to(&self, path: &str, new_dir: &str) -> Result<String> {
        if path.is_empty() {
            return Err(Error::Invalid("can't move the notes folder".into()));
        }
        let full = self.full(path)?;
        let to = self.full(new_dir)?;
        call("moveTo", &[&self.tree, &full, &to])?;
        let (_, name) = shadow_core::storage::split(path);
        Ok(join(new_dir, name))
    }

    fn delete(&self, path: &str) -> Result<()> {
        if path.is_empty() {
            return Err(Error::Invalid("can't delete the notes folder".into()));
        }
        let full = self.full(path)?;
        call("delete", &[&self.tree, &full]).map(|_| ())
    }
}
