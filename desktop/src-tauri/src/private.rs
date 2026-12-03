//! Sync's private files (shadow-core `sync::Private`) as plain files in the app's
//! own data folder: `<data>/sync/`, the folder the Windows app has always used, so
//! existing pairings carry over. Never the notes folder.

use shadow_core::sync::Private;
use std::fs;
use std::path::{Path, PathBuf};

pub struct DirPrivate {
    dir: PathBuf,
}

impl DirPrivate {
    pub fn open(dir: impl Into<PathBuf>) -> std::result::Result<Self, String> {
        let dir = dir.into();
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(Self { dir })
    }

    /// Only plain names inside the folder: `peers.json`, `base/ab12.json`.
    fn path(&self, name: &str) -> Option<PathBuf> {
        let ok = !name.is_empty() && name.split('/').all(|p| !p.is_empty() && p != "." && p != ".." && !p.contains('\\'));
        ok.then(|| self.dir.join(name))
    }
}

/// Writes a file whole or not at all.
fn write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

impl Private for DirPrivate {
    fn get(&self, name: &str) -> Option<Vec<u8>> {
        fs::read(self.path(name)?).ok()
    }
    fn put(&self, name: &str, data: &[u8]) -> std::result::Result<(), String> {
        let p = self.path(name).ok_or("bad name")?;
        write_file(&p, data).map_err(|e| e.to_string())
    }
    fn remove(&self, name: &str) {
        if let Some(p) = self.path(name) {
            let _ = fs::remove_file(p);
        }
    }
    fn list(&self, dir: &str) -> Vec<String> {
        let Some(p) = self.path(dir) else { return Vec::new() };
        fs::read_dir(p)
            .map(|d| d.flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.ends_with(".tmp")).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_files_in_the_folder_and_nowhere_else() {
        let dir = tempfile::tempdir().unwrap();
        let p = DirPrivate::open(dir.path().join("sync")).unwrap();
        p.put("base/ab.json", b"{}").unwrap();
        p.put("peers.json", b"[]").unwrap();
        assert_eq!(p.get("base/ab.json").unwrap(), b"{}");
        assert_eq!(p.list("base"), vec!["ab.json"]);
        assert!(p.put("../x", b"no").is_err());
        assert!(p.get("../sync/peers.json").is_none());
        p.remove("peers.json");
        assert!(p.get("peers.json").is_none());
    }
}
