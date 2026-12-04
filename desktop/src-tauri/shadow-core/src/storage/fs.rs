//! [`Storage`] on a normal file system: Windows, and the host tests.
//!
//! This is the only file in shadow-core that touches `std::fs` (checked by the
//! plan's invariant 1). It never follows a link inside the notes folder, so an
//! agent or sync tool that plants one can't make it read or delete outside.

use super::{check_path, join, Entry, Error, Result, Storage};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub struct FsStorage {
    root: PathBuf,
}

impl FsStorage {
    /// The notes folder at `root`, which must exist.
    pub fn new(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        if !root.is_dir() {
            return Err(Error::NotFound(root.display().to_string()));
        }
        Ok(FsStorage { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Sets a file's last-modified time to `secs_ago` seconds ago, as another app
    /// writing it then would (tests of the indexes, which key notes by that time).
    #[cfg(test)]
    pub fn set_age(&self, path: &str, secs_ago: u64) {
        let f = fs::File::options().write(true).open(self.resolve(path).unwrap()).unwrap();
        f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(secs_ago)).unwrap();
    }

    /// The file system path for `path`. Every folder on the way must be a real
    /// folder (not a link); the last part may be anything or missing.
    fn resolve(&self, path: &str) -> Result<PathBuf> {
        check_path(path)?;
        let mut out = self.root.clone();
        let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
        for (i, part) in parts.iter().enumerate() {
            out.push(part);
            if i + 1 < parts.len() {
                match fs::symlink_metadata(&out) {
                    Ok(m) if m.is_dir() => {}
                    Ok(_) => {
                        return Err(Error::Invalid(format!(
                            "{} is not a folder",
                            parts[..=i].join("/")
                        )))
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(io_err(e)),
                }
            }
        }
        Ok(out)
    }

    /// A folder that must exist and be a real folder.
    fn resolve_dir(&self, dir: &str) -> Result<PathBuf> {
        let p = self.resolve(dir)?;
        match fs::symlink_metadata(&p) {
            Ok(m) if m.is_dir() => Ok(p),
            Ok(_) => Err(Error::Invalid(format!("{dir} is not a folder"))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Err(Error::NotFound(dir.to_string())),
            Err(e) => Err(io_err(e)),
        }
    }
}

fn io_err(e: io::Error) -> Error {
    match e.kind() {
        io::ErrorKind::NotFound => Error::NotFound(e.to_string()),
        io::ErrorKind::AlreadyExists => Error::Exists(e.to_string()),
        _ => Error::Io(e.to_string()),
    }
}

fn entry(name: String, m: &fs::Metadata) -> Entry {
    let modified_ms = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    Entry {
        name,
        is_dir: m.is_dir(),
        size: if m.is_dir() { 0 } else { m.len() },
        modified_ms,
    }
}

fn check_name(name: &str) -> Result<()> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name == "." || name == ".." {
        return Err(Error::Invalid(format!("not a file name: {name}")));
    }
    Ok(())
}

impl Storage for FsStorage {
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        let p = self.resolve_dir(dir)?;
        let mut out = Vec::new();
        for item in fs::read_dir(&p).map_err(io_err)? {
            let item = item.map_err(io_err)?;
            let Ok(m) = item.metadata() else { continue };
            out.push(entry(item.file_name().to_string_lossy().into_owned(), &m));
        }
        Ok(out)
    }

    fn stat(&self, path: &str) -> Result<Option<Entry>> {
        let p = self.resolve(path)?;
        match fs::symlink_metadata(&p) {
            Ok(m) => {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                Ok(Some(entry(name, &m)))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(io_err(e)),
        }
    }

    fn read(&self, path: &str) -> Result<Vec<u8>> {
        let p = self.resolve(path)?;
        if fs::symlink_metadata(&p)
            .map_err(io_err)?
            .file_type()
            .is_symlink()
        {
            return Err(Error::Invalid(format!("{path} is a link")));
        }
        fs::read(&p).map_err(io_err)
    }

    fn create_file(&self, dir: &str, name: &str, data: &[u8]) -> Result<String> {
        check_name(name)?;
        let p = self.resolve_dir(dir)?.join(name);
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
            .map_err(io_err)?;
        f.write_all(data)
            .and_then(|_| f.sync_all())
            .map_err(io_err)?;
        Ok(name.to_string())
    }

    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        let p = self.resolve(path)?;
        let m = fs::symlink_metadata(&p).map_err(io_err)?;
        if !m.is_file() {
            return Err(Error::Invalid(format!("{path} is not a file")));
        }
        let mut f = fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(&p)
            .map_err(io_err)?;
        f.write_all(data).and_then(|_| f.sync_all()).map_err(io_err)
    }

    fn create_dir(&self, dir: &str, name: &str) -> Result<String> {
        check_name(name)?;
        let p = self.resolve_dir(dir)?.join(name);
        fs::create_dir(&p).map_err(io_err)?;
        Ok(name.to_string())
    }

    fn rename(&self, path: &str, new_name: &str) -> Result<String> {
        check_name(new_name)?;
        let from = self.resolve(path)?;
        let to = from.with_file_name(new_name);
        fs::symlink_metadata(&from).map_err(io_err)?;
        // Only a change of letter case may land on a name that "exists" (on a
        // case-insensitive file system it is the same file).
        let same_file = from.file_name().map(|n| n.to_string_lossy().to_lowercase())
            == Some(new_name.to_lowercase());
        if !same_file && fs::symlink_metadata(&to).is_ok() {
            return Err(Error::Exists(new_name.to_string()));
        }
        fs::rename(&from, &to).map_err(io_err)?;
        Ok(new_name.to_string())
    }

    fn move_to(&self, path: &str, new_dir: &str) -> Result<String> {
        let from = self.resolve(path)?;
        fs::symlink_metadata(&from).map_err(io_err)?;
        let name = from
            .file_name()
            .ok_or_else(|| Error::Invalid(path.to_string()))?
            .to_string_lossy()
            .into_owned();
        let to = self.resolve_dir(new_dir)?.join(&name);
        if fs::symlink_metadata(&to).is_ok() {
            return Err(Error::Exists(join(new_dir, &name)));
        }
        fs::rename(&from, &to).map_err(io_err)?;
        Ok(join(new_dir, &name))
    }

    fn delete(&self, path: &str) -> Result<()> {
        if path.is_empty() {
            return Err(Error::Invalid(
                "won't delete the notes folder itself".into(),
            ));
        }
        let p = self.resolve(path)?;
        let m = fs::symlink_metadata(&p).map_err(io_err)?;
        // A link is removed itself; what it points to is left alone.
        if m.is_dir() {
            fs::remove_dir_all(&p).map_err(io_err)
        } else {
            fs::remove_file(&p).map_err(io_err)
        }
    }
}
