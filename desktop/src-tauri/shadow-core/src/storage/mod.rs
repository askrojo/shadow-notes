//! The one door to the notes folder.
//!
//! Paths are relative to the notes folder, with `/` between parts, and `""` is the
//! folder itself. They never contain `..`, empty parts or a leading `/`.
//!
//! The operations are the ones Android's Storage Access Framework offers, so that
//! `SafStorage` (Kotlin `DocumentsContract` over JNI) can implement them one to one:
//! there is no "rename over an existing file" and no file watcher. A provider may
//! give a new file or folder a different name than asked (`Note (1).md`), so every
//! call that creates or renames returns the name that was actually used.

#[cfg(not(target_os = "android"))]
pub mod fs;

pub mod contract;
pub mod faulty;

#[cfg(test)]
mod tests;

use std::fmt;

/// One file or folder in a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    /// Bytes, for files.
    pub size: u64,
    /// Last change, in milliseconds since 1970.
    pub modified_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    NotFound(String),
    Exists(String),
    /// A name or path the notes folder can't hold (see [`crate::names`]).
    Invalid(String),
    /// Anything else the storage reported.
    Io(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotFound(p) => write!(f, "not found: {p}"),
            Error::Exists(p) => write!(f, "already exists: {p}"),
            Error::Invalid(m) => write!(f, "{m}"),
            Error::Io(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

pub trait Storage: Send + Sync {
    /// The files and folders directly inside `dir`, in no particular order.
    /// One query on Android (document id, name, type, size, last modified).
    fn list(&self, dir: &str) -> Result<Vec<Entry>>;

    /// The entry at `path`, or None if nothing is there.
    fn stat(&self, path: &str) -> Result<Option<Entry>>;

    fn read(&self, path: &str) -> Result<Vec<u8>>;

    /// Creates a new file in `dir` holding `data`. Returns the name it got.
    /// Fails with [`Error::Exists`] or picks another name if `name` is taken,
    /// depending on the storage.
    fn create_file(&self, dir: &str, name: &str, data: &[u8]) -> Result<String>;

    /// Replaces the contents of an existing file (truncating, "wt" on Android).
    fn write(&self, path: &str, data: &[u8]) -> Result<()>;

    /// Creates a folder in `dir`. Returns the name it got.
    fn create_dir(&self, dir: &str, name: &str) -> Result<String>;

    /// Renames a file or folder in place. Returns the name it got.
    fn rename(&self, path: &str, new_name: &str) -> Result<String>;

    /// Moves a file or folder into `new_dir`, keeping its name. Returns its new
    /// path. Fails if something with that name is already there.
    fn move_to(&self, path: &str, new_dir: &str) -> Result<String>;

    /// Deletes a file, or a folder with everything in it.
    fn delete(&self, path: &str) -> Result<()>;
}

/// `dir` + `name` as a path.
pub fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// A path's folder and name: `"Work/a.md"` -> `("Work", "a.md")`, `"a.md"` -> `("", "a.md")`.
pub fn split(path: &str) -> (&str, &str) {
    match path.rfind('/') {
        Some(i) => (&path[..i], &path[i + 1..]),
        None => ("", path),
    }
}

/// Checks a path's shape: relative, `/`-separated, no empty, `.` or `..` parts.
pub fn check_path(path: &str) -> Result<()> {
    if path.is_empty() {
        return Ok(());
    }
    let bad = path.starts_with('/')
        || path.contains('\\')
        || path.contains('\0')
        || path
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..");
    if bad {
        return Err(Error::Invalid(format!(
            "not a path inside the notes folder: {path}"
        )));
    }
    Ok(())
}

/// Makes sure the folder `path` exists, creating any missing folders on the way.
pub fn ensure_dirs(s: &dyn Storage, path: &str) -> Result<()> {
    check_path(path)?;
    let mut at = String::new();
    for part in path.split('/').filter(|p| !p.is_empty()) {
        let next = join(&at, part);
        match s.stat(&next)? {
            Some(e) if e.is_dir => {}
            Some(_) => return Err(Error::Exists(next)),
            None => {
                let got = s.create_dir(&at, part)?;
                if got != part {
                    // The provider made "part (1)" because of a race; that isn't the folder we need.
                    return Err(Error::Io(format!("could not create the folder {next}")));
                }
            }
        }
        at = next;
    }
    Ok(())
}

/// A borrowed storage is a storage, so `Notes::open(&storage, ..)` works.
impl<T: Storage + ?Sized> Storage for &T {
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        (**self).list(dir)
    }
    fn stat(&self, path: &str) -> Result<Option<Entry>> {
        (**self).stat(path)
    }
    fn read(&self, path: &str) -> Result<Vec<u8>> {
        (**self).read(path)
    }
    fn create_file(&self, dir: &str, name: &str, data: &[u8]) -> Result<String> {
        (**self).create_file(dir, name, data)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        (**self).write(path, data)
    }
    fn create_dir(&self, dir: &str, name: &str) -> Result<String> {
        (**self).create_dir(dir, name)
    }
    fn rename(&self, path: &str, new_name: &str) -> Result<String> {
        (**self).rename(path, new_name)
    }
    fn move_to(&self, path: &str, new_dir: &str) -> Result<String> {
        (**self).move_to(path, new_dir)
    }
    fn delete(&self, path: &str) -> Result<()> {
        (**self).delete(path)
    }
}
