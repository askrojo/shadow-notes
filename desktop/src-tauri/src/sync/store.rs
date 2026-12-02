//! What sync remembers, kept in the app's own data folder (never in the notes
//! folder, which agents and other programs read): this device's key, the devices
//! it is paired with, and what each pair had after their last sync.

use super::plan::Hashes;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Identity {
    /// Noise private key, hex.
    pub private: String,
    pub public: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub id: String,
    pub name: String,
    /// Its public key, hex.
    pub key: String,
    /// Where it was last reached ("192.168.1.20:47821"), newest first.
    #[serde(default)]
    pub addrs: Vec<String>,
    /// When the last sync with it finished, in ms since 1970.
    #[serde(default)]
    pub last_sync: Option<u64>,
    #[serde(default)]
    pub paired_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// What other devices see this one as.
    pub name: String,
    /// Desktop: keep running in the tray when the window is closed, so sync goes on.
    pub background: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { name: String::new(), background: true }
    }
}

pub struct Store {
    dir: PathBuf,
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

/// A device's id: a short fingerprint of its public key.
pub fn id_of(public: &[u8]) -> String {
    use blake2::{Blake2s256, Digest};
    hex(&Blake2s256::digest(public)[..8])
}

/// Writes a file whole or not at all.
fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(err)?;
    fs::rename(&tmp, path).map_err(err)
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    write_file(path, &serde_json::to_vec_pretty(value).map_err(err)?)
}

impl Store {
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(dir.join("base")).map_err(err)?;
        fs::create_dir_all(dir.join("objects")).map_err(err)?;
        Ok(Self { dir })
    }

    /// This device's key pair, made the first time.
    pub fn identity(&self) -> Result<Identity> {
        let path = self.dir.join("identity.json");
        if let Some(id) = read_json::<Identity>(&path) {
            if unhex(&id.private).map(|k| k.len()) == Some(32) {
                return Ok(id);
            }
        }
        let kp = snow::Builder::new(super::wire::SYNC_PATTERN.parse().map_err(err)?).generate_keypair().map_err(err)?;
        let id = Identity { private: hex(&kp.private), public: hex(&kp.public) };
        write_json(&path, &id)?;
        Ok(id)
    }

    pub fn peers(&self) -> Vec<Peer> {
        read_json(&self.dir.join("peers.json")).unwrap_or_default()
    }

    pub fn save_peers(&self, peers: &[Peer]) -> Result<()> {
        write_json(&self.dir.join("peers.json"), &peers)
    }

    pub fn settings(&self) -> Settings {
        read_json(&self.dir.join("settings.json")).unwrap_or_default()
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        write_json(&self.dir.join("settings.json"), s)
    }

    fn base_path(&self, peer: &str) -> PathBuf {
        self.dir.join("base").join(format!("{}.json", peer.replace(|c: char| !c.is_ascii_alphanumeric(), "")))
    }

    pub fn base(&self, peer: &str) -> Hashes {
        read_json(&self.base_path(peer)).unwrap_or_default()
    }

    pub fn save_base(&self, peer: &str, base: &Hashes) -> Result<()> {
        write_json(&self.base_path(peer), base)
    }

    pub fn forget(&self, peer: &str) {
        let _ = fs::remove_file(self.base_path(peer));
        self.collect_garbage();
    }

    fn object_path(&self, hash: &str) -> Option<PathBuf> {
        hash.chars().all(|c| c.is_ascii_hexdigit()).then(|| self.dir.join("objects").join(hash))
    }

    /// A note as it was at the last sync, for merging.
    pub fn object(&self, hash: &str) -> Option<String> {
        String::from_utf8(fs::read(self.object_path(hash)?).ok()?).ok()
    }

    pub fn has_object(&self, hash: &str) -> bool {
        self.object_path(hash).is_some_and(|p| p.exists())
    }

    pub fn put_object(&self, hash: &str, text: &str) -> Result<()> {
        let path = self.object_path(hash).ok_or("bad hash")?;
        if path.exists() {
            return Ok(());
        }
        write_file(&path, text.as_bytes())
    }

    /// Removes saved notes no device's base needs any more.
    pub fn collect_garbage(&self) {
        let mut keep = std::collections::HashSet::new();
        if let Ok(dir) = fs::read_dir(self.dir.join("base")) {
            for e in dir.flatten() {
                if let Some(b) = read_json::<Hashes>(&e.path()) {
                    keep.extend(b.into_values());
                }
            }
        }
        if let Ok(dir) = fs::read_dir(self.dir.join("objects")) {
            for e in dir.flatten() {
                if !keep.contains(&e.file_name().to_string_lossy().into_owned()) {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_identity_and_peers() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        let id = s.identity().unwrap();
        assert_eq!(s.identity().unwrap().public, id.public);
        assert_eq!(unhex(&id.public).unwrap().len(), 32);
        let p = Peer { id: "ab".into(), name: "Phone".into(), key: "00".into(), addrs: vec![], last_sync: None, paired_at: 1 };
        s.save_peers(&[p.clone()]).unwrap();
        assert_eq!(s.peers(), vec![p]);
    }

    #[test]
    fn garbage_collection_keeps_what_a_base_needs() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        s.put_object("aa", "kept").unwrap();
        s.put_object("bb", "dropped").unwrap();
        s.save_base("peer", &[("a.md".to_string(), "aa".to_string())].into_iter().collect()).unwrap();
        s.collect_garbage();
        assert_eq!(s.object("aa").as_deref(), Some("kept"));
        assert!(s.object("bb").is_none());
    }
}
