//! What sync remembers, kept in the app's own private storage (never in the notes
//! folder, which agents and other programs read, and which syncs): this device's
//! key, the devices it is paired with, what each pair had after their last sync,
//! what this device renamed (plan C4) and deleted (tombstones, plan C6).
//!
//! The files are the ones the Windows app has always kept (`identity.json`,
//! `peers.json`, `settings.json`, `base/<peer>.json`, `objects/<hash>`), so an
//! existing pairing carries over. They live behind [`Private`]: plain files in the
//! app's data folder on the computer and the phone ([`StoragePrivate`] over a
//! storage for that folder), memory in tests.

use super::plan::{Hashes, Moves};
use crate::storage::{ensure_dirs, split, Error, Storage};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

pub type Result<T> = std::result::Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Private key-value files: names like `peers.json` or `base/ab12.json`.
pub trait Private: Send + Sync {
    fn get(&self, name: &str) -> Option<Vec<u8>>;
    /// Replaces the file whole.
    fn put(&self, name: &str, data: &[u8]) -> Result<()>;
    fn remove(&self, name: &str);
    /// The names of the files in `dir` (`"objects"`), without the folder.
    fn list(&self, dir: &str) -> Vec<String>;
}

/// [`Private`] in memory, for tests.
#[derive(Default)]
pub struct MemPrivate(Mutex<HashMap<String, Vec<u8>>>);

impl Private for MemPrivate {
    fn get(&self, name: &str) -> Option<Vec<u8>> {
        self.0.lock().unwrap().get(name).cloned()
    }
    fn put(&self, name: &str, data: &[u8]) -> Result<()> {
        self.0.lock().unwrap().insert(name.to_string(), data.to_vec());
        Ok(())
    }
    fn remove(&self, name: &str) {
        self.0.lock().unwrap().remove(name);
    }
    fn list(&self, dir: &str) -> Vec<String> {
        let prefix = format!("{dir}/");
        self.0.lock().unwrap().keys().filter_map(|k| k.strip_prefix(&prefix)).filter(|k| !k.contains('/')).map(str::to_string).collect()
    }
}

/// [`Private`] over a [`Storage`] for the app's data folder. A replaced file is
/// written next to the old one first, so a crash leaves one of the two whole.
pub struct StoragePrivate<S: Storage> {
    s: S,
    lock: Mutex<()>,
}

impl<S: Storage> StoragePrivate<S> {
    pub fn new(s: S) -> Self {
        Self { s, lock: Mutex::new(()) }
    }
}

impl<S: Storage> Private for StoragePrivate<S> {
    fn get(&self, name: &str) -> Option<Vec<u8>> {
        match self.s.read(name) {
            Ok(b) => Some(b),
            // A crash between the two steps below left only the new copy.
            Err(_) => self.s.read(&format!("{name}.new")).ok(),
        }
    }
    fn put(&self, name: &str, data: &[u8]) -> Result<()> {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, file) = split(name);
        ensure_dirs(&self.s, dir).map_err(err)?;
        let new = format!("{file}.new");
        let new_path = crate::storage::join(dir, &new);
        let _ = self.s.delete(&new_path);
        self.s.create_file(dir, &new, data).map_err(err)?;
        match self.s.delete(name) {
            Ok(()) | Err(Error::NotFound(_)) => {}
            Err(e) => return Err(err(e)),
        }
        self.s.rename(&new_path, file).map_err(err)?;
        Ok(())
    }
    fn remove(&self, name: &str) {
        let _ = self.s.delete(name);
    }
    fn list(&self, dir: &str) -> Vec<String> {
        self.s.list(dir).map(|l| l.into_iter().filter(|e| !e.is_dir && !e.name.ends_with(".new")).map(|e| e.name).collect()).unwrap_or_default()
    }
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
    /// Phone: sync in the background (about every 15 minutes on Wi-Fi).
    pub background: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { name: String::new(), background: true }
    }
}

/// A rename this device made: kept until every paired device has synced since.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Moved {
    pub to: String,
    pub from: String,
    pub ms: u64,
}

/// A file this device deleted, as it was then.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Tomb {
    pub hash: String,
    pub ms: u64,
}

/// How long renames and tombstones are remembered. A device that hasn't synced for
/// longer than this sees a rename as a delete and a new note, which loses nothing.
pub const KEEP_MS: u64 = 90 * 86_400_000;

pub struct Store {
    p: Box<dyn Private>,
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

/// A device's id, also the fingerprint its QR code carries: a short hash of its public key.
pub fn id_of(public: &[u8]) -> String {
    use blake2::{Blake2s256, Digest};
    hex(&Blake2s256::digest(public)[..8])
}

impl Store {
    pub fn open(p: Box<dyn Private>) -> Self {
        Self { p }
    }

    fn read<T: for<'de> Deserialize<'de>>(&self, name: &str) -> Option<T> {
        serde_json::from_slice(&self.p.get(name)?).ok()
    }

    fn write<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        self.p.put(name, &serde_json::to_vec_pretty(value).map_err(err)?)
    }

    /// This device's key pair, made the first time.
    pub fn identity(&self) -> Result<Identity> {
        if let Some(id) = self.read::<Identity>("identity.json") {
            if unhex(&id.private).map(|k| k.len()) == Some(32) {
                return Ok(id);
            }
        }
        let kp = snow::Builder::new(super::wire::SYNC_PATTERN.parse().map_err(err)?).generate_keypair().map_err(err)?;
        let id = Identity { private: hex(&kp.private), public: hex(&kp.public) };
        self.write("identity.json", &id)?;
        Ok(id)
    }

    pub fn peers(&self) -> Vec<Peer> {
        self.read("peers.json").unwrap_or_default()
    }

    pub fn save_peers(&self, peers: &[Peer]) -> Result<()> {
        self.write("peers.json", &peers)
    }

    pub fn settings(&self) -> Settings {
        self.read("settings.json").unwrap_or_default()
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        self.write("settings.json", s)
    }

    fn base_name(peer: &str) -> String {
        format!("base/{}.json", peer.replace(|c: char| !c.is_ascii_alphanumeric(), ""))
    }

    pub fn base(&self, peer: &str) -> Hashes {
        self.read(&Self::base_name(peer)).unwrap_or_default()
    }

    pub fn save_base(&self, peer: &str, base: &Hashes) -> Result<()> {
        self.write(&Self::base_name(peer), base)
    }

    pub fn forget(&self, peer: &str) {
        self.p.remove(&Self::base_name(peer));
        self.collect_garbage();
    }

    fn object_name(hash: &str) -> Option<String> {
        (!hash.is_empty() && hash.chars().all(|c| c.is_ascii_hexdigit())).then(|| format!("objects/{hash}"))
    }

    /// A note as it was at the last sync, for merging.
    pub fn object(&self, hash: &str) -> Option<String> {
        String::from_utf8(self.p.get(&Self::object_name(hash)?)?).ok()
    }

    pub fn has_object(&self, hash: &str) -> bool {
        Self::object_name(hash).is_some_and(|n| self.p.get(&n).is_some())
    }

    pub fn put_object(&self, hash: &str, text: &str) -> Result<()> {
        let name = Self::object_name(hash).ok_or("bad hash")?;
        if self.p.get(&name).is_some() {
            return Ok(());
        }
        self.p.put(&name, text.as_bytes())
    }

    /// Removes saved notes no device's base needs any more.
    pub fn collect_garbage(&self) {
        let mut keep = std::collections::HashSet::new();
        for b in self.p.list("base") {
            if let Some(b) = self.read::<Hashes>(&format!("base/{b}")) {
                keep.extend(b.into_values());
            }
        }
        for o in self.p.list("objects") {
            if !keep.contains(&o) {
                self.p.remove(&format!("objects/{o}"));
            }
        }
    }

    /// Makes sure what is remembered belongs to the notes folder `key`. Another
    /// folder (Settings › Change folder) starts with no shared past: comparing it with
    /// the old folder's would read every note of the old one as deleted. The first
    /// folder ever seen is adopted as it is (pairings from before this was kept).
    pub fn use_folder(&self, key: &str) -> Result<bool> {
        if key.is_empty() {
            return Ok(false);
        }
        let known: Option<String> = self.read("folder.json");
        if known.as_deref() == Some(key) {
            return Ok(false);
        }
        let reset = known.is_some();
        if reset {
            for b in self.p.list("base") {
                self.p.remove(&format!("base/{b}"));
            }
            for name in ["tombstones.json", "moves.json", "revived.json"] {
                self.p.remove(name);
            }
            self.collect_garbage();
        }
        self.write("folder.json", &key)?;
        Ok(reset)
    }

    // ---- renames (plan C4) ----

    fn moved(&self) -> Vec<Moved> {
        self.read("moves.json").unwrap_or_default()
    }

    /// Notes that this device renamed `from` to `to` (folders end in `/`).
    pub fn add_move(&self, from: &str, to: &str, now: u64) -> Result<()> {
        let mut m = self.moved();
        m.retain(|x| x.ms + KEEP_MS > now && x.to != to);
        m.push(Moved { to: to.to_string(), from: from.to_string(), ms: now });
        // A long record is pointless: the oldest go first.
        if m.len() > 2000 {
            m.drain(..m.len() - 2000);
        }
        self.write("moves.json", &m)
    }

    /// The renames as the plan reads them: new path -> old path.
    pub fn moves(&self) -> Moves {
        self.moved().into_iter().map(|m| (m.to, m.from)).collect()
    }

    // ---- tombstones (plan C6) ----

    pub fn tombs(&self) -> BTreeMap<String, Tomb> {
        self.read("tombstones.json").unwrap_or_default()
    }

    /// The tombstones as the plan reads them: path -> hash.
    pub fn tomb_hashes(&self) -> Hashes {
        self.tombs().into_iter().map(|(p, t)| (p, t.hash)).collect()
    }

    /// Notes deleted files (path -> hash), forgets the ones that came back (`present`)
    /// and the ones older than [`KEEP_MS`]. One that came back is remembered as
    /// revived (restored from the trash), so it isn't deleted again because of
    /// another device's tombstone.
    pub fn update_tombs(&self, deleted: &Hashes, present: &Hashes, now: u64) -> Result<()> {
        let before = self.tombs();
        let revived_before = self.revived();
        let mut t = before.clone();
        let mut revived = revived_before.clone();
        for (p, h) in deleted {
            t.insert(p.clone(), Tomb { hash: h.clone(), ms: now });
            revived.remove(p);
        }
        for p in t.keys().filter(|p| present.contains_key(*p)) {
            revived.insert(p.clone(), now);
        }
        t.retain(|p, x| !present.contains_key(p) && x.ms + KEEP_MS > now);
        revived.retain(|_, ms| *ms + KEEP_MS > now);
        if t != before {
            self.write("tombstones.json", &t)?;
        }
        if revived != revived_before {
            self.write("revived.json", &revived)?;
        }
        Ok(())
    }

    fn revived(&self) -> BTreeMap<String, u64> {
        self.read("revived.json").unwrap_or_default()
    }

    /// What this device deleted and then brought back, as the plan reads it.
    pub fn revived_paths(&self) -> Hashes {
        self.revived().into_keys().map(|p| (p, String::new())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::fs::FsStorage;

    #[test]
    fn keeps_identity_and_peers() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(Box::new(StoragePrivate::new(FsStorage::new(dir.path()).unwrap())));
        let id = s.identity().unwrap();
        assert_eq!(s.identity().unwrap().public, id.public);
        assert_eq!(unhex(&id.public).unwrap().len(), 32);
        let p = Peer { id: "ab".into(), name: "Phone".into(), key: "00".into(), addrs: vec![], last_sync: None, paired_at: 1 };
        s.save_peers(&[p.clone()]).unwrap();
        s.save_peers(&[p.clone()]).unwrap();
        assert_eq!(s.peers(), vec![p]);
        // The same files the Windows app always kept.
        assert!(dir.path().join("identity.json").is_file());
        assert!(dir.path().join("peers.json").is_file());
        assert!(!dir.path().join("peers.json.new").exists());
    }

    #[test]
    fn garbage_collection_keeps_what_a_base_needs() {
        let s = Store::open(Box::<MemPrivate>::default());
        s.put_object("aa", "kept").unwrap();
        s.put_object("bb", "dropped").unwrap();
        s.save_base("peer", &[("a.md".to_string(), "aa".to_string())].into_iter().collect()).unwrap();
        s.collect_garbage();
        assert_eq!(s.object("aa").as_deref(), Some("kept"));
        assert!(s.object("bb").is_none());
    }

    #[test]
    fn another_folder_starts_without_history() {
        let s = Store::open(Box::<MemPrivate>::default());
        let base: Hashes = [("a.md".to_string(), "aa".to_string())].into_iter().collect();
        s.save_base("peer", &base).unwrap();
        s.update_tombs(&base, &Hashes::new(), 1).unwrap();
        // The first folder is adopted with what was remembered.
        assert!(!s.use_folder("content://tree/Shadow").unwrap());
        assert_eq!(s.base("peer"), base);
        assert!(!s.use_folder("content://tree/Shadow").unwrap());
        // Another folder: nothing of the old one's history is left.
        assert!(s.use_folder("content://tree/Other").unwrap());
        assert!(s.base("peer").is_empty());
        assert!(s.tomb_hashes().is_empty());
    }

    #[test]
    fn tombstones_and_moves_expire() {
        let s = Store::open(Box::<MemPrivate>::default());
        let gone: Hashes = [("a.md".to_string(), "1".to_string())].into_iter().collect();
        s.update_tombs(&gone, &Hashes::new(), 1000).unwrap();
        assert_eq!(s.tomb_hashes(), gone);
        // Restored from the trash: no longer deleted.
        s.update_tombs(&Hashes::new(), &gone, 2000).unwrap();
        assert!(s.tomb_hashes().is_empty());
        s.update_tombs(&gone, &Hashes::new(), 1000).unwrap();
        s.update_tombs(&Hashes::new(), &Hashes::new(), 1000 + KEEP_MS).unwrap();
        assert!(s.tomb_hashes().is_empty());
        s.add_move("a.md", "b.md", 1).unwrap();
        assert_eq!(s.moves().get("b.md").map(String::as_str), Some("a.md"));
        s.add_move("c.md", "d.md", 2 + KEEP_MS).unwrap();
        assert_eq!(s.moves().len(), 1);
    }
}
