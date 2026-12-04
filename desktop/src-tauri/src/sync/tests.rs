//! Two devices in one process, talking over loopback.

use super::*;
use std::fs;
use std::path::Path;

struct Device {
    dir: tempfile::TempDir,
    engine: Arc<Engine>,
}

impl Device {
    fn new(name: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let vault = Arc::new(Vault::open(dir.path().join("Shadow")).unwrap());
        let engine = Engine::new(vault, dir.path().join("data"), Box::new(|_| {})).unwrap();
        engine.set_name(name).unwrap();
        Self { dir, engine }
    }
    fn root(&self) -> std::path::PathBuf {
        self.dir.path().join("Shadow")
    }
    fn write(&self, rel: &str, text: &str) {
        let p = self.root().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    fn read(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.root().join(rel)).ok()
    }
    fn exists(&self, rel: &str) -> bool {
        self.root().join(rel).exists()
    }
    fn sync(&self) -> Report {
        let peer = self.engine.peers.lock().unwrap()[0].clone();
        self.engine.sync_with(&peer).unwrap().expect("not busy")
    }
}

fn files_in(root: &Path) -> Vec<String> {
    let v = Vault::open(root).unwrap();
    files::manifest(&v, &HashCache::default()).unwrap().into_keys().collect()
}

/// A phone paired with a computer by its code and address, like scanning the QR code.
fn pair() -> (Device, Device) {
    let pc = Device::new("Rohit's PC");
    let phone = Device::new("Pixel 8");
    let info = pc.engine.pair_start().unwrap();
    let addr = format!("127.0.0.1:{}", pc.engine.port());
    let name = phone.engine.pair_join(&info.code, &[addr]).unwrap();
    assert_eq!(name, "Rohit's PC");
    // The computer saw the phone by its name.
    assert_eq!(pc.engine.status().peers[0].name, "Pixel 8");
    assert!(pc.engine.status().pairing.is_none());
    (pc, phone)
}

#[test]
fn pairing_with_a_wrong_code_fails() {
    let pc = Device::new("PC");
    let phone = Device::new("Phone");
    pc.engine.pair_start().unwrap();
    let addr = format!("127.0.0.1:{}", pc.engine.port());
    assert!(phone.engine.pair_join("0000-0000", &[addr]).is_err());
    assert!(pc.engine.status().peers.is_empty());
    assert!(phone.engine.status().peers.is_empty());
}

#[test]
fn pairing_codes_read_from_a_qr_code() {
    let (code, addrs) = parse_pairing("shadownotes:pair?c=K7Q4M2XP&a=192.168.1.5:47821,10.0.0.4:47821").unwrap();
    assert_eq!(code, "K7Q4M2XP");
    assert_eq!(addrs, vec!["192.168.1.5:47821", "10.0.0.4:47821"]);
    assert!(parse_pairing("https://example.com").is_none());
}

#[test]
fn first_sync_brings_both_folders_together() {
    let (pc, phone) = pair();
    pc.write("Ideas/Pricing.md", "# Pricing\n");
    pc.write("Attachments/2026-12/shot.png", "\u{89}PNG fake");
    phone.write("Inbox/From the bus.md", "Idea on the bus\n");
    // An agent rewrote AGENTS.md on the PC; the phone's untouched copy gives way.
    pc.write("AGENTS.md", "# My own rules\n");
    let r = phone.sync();
    assert_eq!(r.conflicts, 0);
    assert_eq!(files_in(&pc.root()), files_in(&phone.root()));
    assert_eq!(phone.read("Ideas/Pricing.md").unwrap(), "# Pricing\n");
    assert_eq!(pc.read("Inbox/From the bus.md").unwrap(), "Idea on the bus\n");
    assert_eq!(phone.read("AGENTS.md").unwrap(), "# My own rules\n");
    assert!(phone.exists("Attachments/2026-12/shot.png"));
    // A second sync has nothing to do.
    assert_eq!(phone.sync(), Report::default());
    assert_eq!(pc.sync(), Report::default());
}

#[test]
fn edits_and_deletes_follow() {
    let (pc, phone) = pair();
    pc.write("Notes/a.md", "one\n");
    pc.write("Notes/b.md", "bee\n");
    phone.sync();
    phone.write("Notes/a.md", "one, edited on the phone\n");
    fs::remove_file(pc.root().join("Notes/b.md")).unwrap();
    // Either side can start the sync.
    pc.sync();
    assert_eq!(pc.read("Notes/a.md").unwrap(), "one, edited on the phone\n");
    assert!(!phone.exists("Notes/b.md"));
    // It went to the phone's trash, where it can be restored.
    let trash = Vault::open(phone.root()).unwrap().trash().unwrap();
    assert_eq!(trash.len(), 1);
    assert_eq!(trash[0].original, "Notes/b.md");
}

#[test]
fn edits_to_different_parts_of_a_note_merge() {
    let (pc, phone) = pair();
    pc.write("Plan.md", "# Plan\n\nOne\n\nTwo\n\nThree\n");
    phone.sync();
    pc.write("Plan.md", "# Plan\n\nOne\n\nTwo\n\nThree, from the PC\n");
    phone.write("Plan.md", "# Plan\n\nOne, from the phone\n\nTwo\n\nThree\n");
    let r = phone.sync();
    assert_eq!(r.merged, 1);
    let want = "# Plan\n\nOne, from the phone\n\nTwo\n\nThree, from the PC\n";
    assert_eq!(pc.read("Plan.md").unwrap(), want);
    assert_eq!(phone.read("Plan.md").unwrap(), want);
    // And the merge is the new base: the next edits merge too.
    pc.write("Plan.md", &want.replace("Two", "Two, again"));
    phone.write("Plan.md", &format!("{want}\nFour\n"));
    assert_eq!(pc.sync().merged, 1);
    assert_eq!(phone.read("Plan.md").unwrap(), "# Plan\n\nOne, from the phone\n\nTwo, again\n\nThree, from the PC\n\nFour\n");
}

#[test]
fn the_same_line_changed_on_both_keeps_both_versions() {
    let (pc, phone) = pair();
    pc.write("Plan.md", "Meet at 5\n");
    phone.sync();
    pc.write("Plan.md", "Meet at 6\n");
    phone.write("Plan.md", "Meet at 7\n");
    let r = phone.sync();
    assert_eq!(r.conflicts, 1);
    // The phone started the sync, so its version keeps the name on both; the PC's is the copy.
    for d in [&pc, &phone] {
        assert_eq!(d.read("Plan.md").unwrap(), "Meet at 7\n");
        assert_eq!(d.read("Plan (conflict, Rohit's PC).md").unwrap(), "Meet at 6\n");
    }
    assert_eq!(phone.sync(), Report::default());
}

#[test]
fn an_edit_beats_a_delete() {
    let (pc, phone) = pair();
    pc.write("a.md", "one\n");
    phone.sync();
    fs::remove_file(phone.root().join("a.md")).unwrap();
    pc.write("a.md", "one, still wanted\n");
    phone.sync();
    assert_eq!(phone.read("a.md").unwrap(), "one, still wanted\n");
}

#[test]
fn a_third_device_gets_changes_through_the_phone() {
    let (pc, phone) = pair();
    let laptop = Device::new("Laptop");
    let info = phone.engine.pair_start().unwrap();
    laptop.engine.pair_join(&info.code, &[format!("127.0.0.1:{}", phone.engine.port())]).unwrap();
    pc.write("From the PC.md", "hello\n");
    phone.sync();
    let peer = laptop.engine.peers.lock().unwrap()[0].clone();
    laptop.engine.sync_with(&peer).unwrap().unwrap();
    assert_eq!(laptop.read("From the PC.md").unwrap(), "hello\n");
    assert_eq!(phone.engine.status().peers.len(), 2);
}

#[test]
fn a_device_that_was_forgotten_gets_nothing() {
    let (pc, phone) = pair();
    pc.write("secret.md", "x\n");
    let id = pc.engine.status().peers[0].id.clone();
    pc.engine.forget(&id).unwrap();
    let peer = phone.engine.peers.lock().unwrap()[0].clone();
    assert!(phone.engine.sync_with(&peer).is_err());
    assert!(!phone.exists("secret.md"));
}
