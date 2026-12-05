//! Devices in one process, talking over loopback: each with a notes folder (plain
//! files through `FsStorage`) and its own private state.
//!
//! Plan M8's checks are the four `m8_` tests: a rename never makes a conflict copy,
//! a delete propagates and doesn't come back, a note edited on both sides gives
//! exactly one conflict copy, and `.trash/` is never synced.

use super::*;
use crate::storage::fs::FsStorage;
use crate::storage::Storage;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

struct Device {
    dir: tempfile::TempDir,
    engine: Arc<Engine>,
    folder: Folder,
    conflicts: Arc<Mutex<usize>>,
}

impl Device {
    fn new(name: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        FsStorage::new(dir.path()).unwrap().create_dir("", "Shadow").unwrap();
        let folder = Folder::new(Arc::new(FsStorage::new(dir.path().join("Shadow")).unwrap()), Arc::default());
        let conflicts = Arc::new(Mutex::new(0));
        let seen = conflicts.clone();
        let engine = Engine::new(
            Box::<MemPrivate>::default(),
            Options { port: 0, mdns: false, listens: true },
            Box::new(move |e| {
                if let Event::Conflicts(n) = e {
                    *seen.lock().unwrap() += n;
                }
            }),
        )
        .unwrap();
        engine.set_name(name).unwrap();
        engine.set_folder(Some(folder.clone()));
        Self { dir, engine, folder, conflicts }
    }
    fn root(&self) -> PathBuf {
        self.dir.path().join("Shadow")
    }
    fn s(&self) -> &dyn crate::storage::Storage {
        self.folder.storage.as_ref()
    }
    /// Writes a file as another program would: straight into the folder.
    fn write(&self, rel: &str, text: &str) {
        let (dir, name) = crate::storage::split(rel);
        crate::storage::ensure_dirs(self.s(), dir).unwrap();
        match self.s().stat(rel).unwrap() {
            Some(_) => self.s().write(rel, text.as_bytes()).unwrap(),
            None => {
                self.s().create_file(dir, name, text.as_bytes()).unwrap();
            }
        }
    }
    fn read(&self, rel: &str) -> Option<String> {
        String::from_utf8(self.s().read(rel).ok()?).ok()
    }
    fn exists(&self, rel: &str) -> bool {
        self.s().stat(rel).unwrap().is_some()
    }
    /// Renames a note as the app does: in the folder, and in sync's record.
    fn rename(&self, from: &str, to: &str) {
        let s = self.folder.storage.as_ref();
        let (dir, name) = crate::storage::split(to);
        if crate::storage::split(from).0 != dir {
            crate::storage::ensure_dirs(s, dir).unwrap();
            s.move_to(from, dir).unwrap();
            s.rename(&crate::storage::join(dir, crate::storage::split(from).1), name).unwrap();
        } else {
            s.rename(from, name).unwrap();
        }
        self.engine.renamed(from, to, false);
    }
    /// Deletes a note as the app does: into `.trash/`.
    fn delete(&self, rel: &str) {
        crate::trash::trash(self.folder.storage.as_ref(), rel, 1_000).unwrap();
    }
    fn sync(&self) -> Report {
        self.sync_with(0)
    }
    fn sync_with(&self, i: usize) -> Report {
        let peer = self.engine.peers()[i].clone();
        self.engine.sync_with(&peer).unwrap().expect("not busy")
    }
    fn trash(&self) -> Vec<crate::trash::Trashed> {
        crate::trash::list(self.folder.storage.as_ref()).unwrap()
    }
    fn conflict_copies(&self) -> Vec<String> {
        files_in(&self.root()).into_iter().filter(|p| plan::is_conflict_copy(p)).collect()
    }
}

fn files_in(root: &Path) -> Vec<String> {
    let f = Folder::new(Arc::new(FsStorage::new(root).unwrap()), Arc::default());
    files::manifest(&f, &files::HashCache::default()).unwrap().into_keys().collect()
}

/// `b` pairs with `a` by its code and address, like scanning the QR code.
fn pair_with(a: &Device, b: &Device) {
    let info = a.engine.pair_start().unwrap();
    let target = parse_pairing(&info.text).unwrap();
    let addr = format!("127.0.0.1:{}", a.engine.port().unwrap());
    let name = b.engine.pair_join(&target.code, &[addr], target.fingerprint.as_deref()).unwrap();
    assert_eq!(name, a.engine.name());
}

fn pair() -> (Device, Device) {
    let pc = Device::new("Rohit's PC");
    let phone = Device::new("Pixel 7a");
    pair_with(&pc, &phone);
    // The computer saw the phone by its name.
    assert_eq!(pc.engine.status().peers[0].name, "Pixel 7a");
    assert!(pc.engine.status().pairing.is_none());
    (pc, phone)
}

// ---- plan M8's checks ----

#[test]
fn m8_a_rename_produces_no_conflict() {
    let (pc, phone) = pair();
    pc.write("Work/Plan.md", "# Plan\n\nOne\n\nTwo\n\nThree\n");
    phone.sync();

    // Renamed on the phone while the PC edits the note: renamed there, edit kept.
    phone.rename("Work/Plan.md", "Work/Launch plan.md");
    pc.write("Work/Plan.md", "# Plan\n\nOne\n\nTwo\n\nThree, from the PC\n");
    let r = phone.sync();
    assert_eq!((r.conflicts, r.renamed), (0, 1), "{r:?}");
    for d in [&pc, &phone] {
        assert!(!d.exists("Work/Plan.md"));
        assert_eq!(d.read("Work/Launch plan.md").unwrap(), "# Plan\n\nOne\n\nTwo\n\nThree, from the PC\n");
        assert!(d.conflict_copies().is_empty());
        assert!(d.trash().is_empty(), "a rename is not a delete");
    }

    // Renamed and moved on the PC, edited on the phone at the same time, different lines: merged.
    pc.rename("Work/Launch plan.md", "Ideas/Launch.md");
    pc.write("Ideas/Launch.md", "# Launch\n\nOne\n\nTwo\n\nThree, from the PC\n");
    phone.write("Work/Launch plan.md", "# Plan\n\nOne, from the phone\n\nTwo\n\nThree, from the PC\n");
    let r = phone.sync();
    assert_eq!(r.conflicts, 0, "{r:?}");
    for d in [&pc, &phone] {
        assert_eq!(d.read("Ideas/Launch.md").unwrap(), "# Launch\n\nOne, from the phone\n\nTwo\n\nThree, from the PC\n");
        assert!(!d.exists("Work/Launch plan.md"));
        assert!(d.conflict_copies().is_empty());
    }

    // Renamed by another program (no record): found by its content.
    pc.s().rename("Ideas/Launch.md", "Launch v2.md").unwrap();
    let r = pc.sync();
    assert_eq!((r.conflicts, r.renamed), (0, 1), "{r:?}");
    assert!(phone.exists("Ideas/Launch v2.md") && !phone.exists("Ideas/Launch.md"));
    assert!(phone.trash().is_empty());

    // Nothing left to do.
    assert_eq!(phone.sync(), Report::default());
}

#[test]
fn m8_a_delete_propagates_and_does_not_resurrect() {
    let (pc, phone) = pair();
    pc.write("Notes/a.md", "one\n");
    pc.write("Notes/b.md", "bee\n");
    phone.sync();
    assert!(phone.exists("Notes/a.md"));

    // Deleted on the PC: gone from the phone, into the phone's own trash.
    pc.delete("Notes/a.md");
    phone.sync();
    assert!(!phone.exists("Notes/a.md"));
    let trash = phone.trash();
    assert_eq!(trash.len(), 1);
    assert_eq!(trash[0].original, "Notes/a.md");
    // And it stays gone, whichever side syncs.
    assert_eq!(pc.sync(), Report::default());
    assert_eq!(phone.sync(), Report::default());
    assert!(!pc.exists("Notes/a.md") && !phone.exists("Notes/a.md"));

    // A laptop that still has the old note (and no history with the PC) pairs: the
    // delete wins there too, instead of the note coming back.
    let laptop = Device::new("Laptop");
    laptop.write("Notes/a.md", "one\n");
    pair_with(&pc, &laptop);
    laptop.sync();
    assert!(!laptop.exists("Notes/a.md"));
    assert!(!pc.exists("Notes/a.md"));
    assert_eq!(laptop.trash().len(), 1);
    assert_eq!(laptop.read("Notes/b.md").unwrap(), "bee\n");

    // Restoring it from the phone's trash syncs it back as a new note, and takes
    // the copy out of the PC's Trash (round 3), and then out of the laptop's.
    assert_eq!(pc.trash().len(), 1);
    crate::trash::restore(phone.folder.storage.as_ref(), &phone.trash()[0].id).unwrap();
    phone.sync();
    assert_eq!(pc.read("Notes/a.md").unwrap(), "one\n");
    assert!(pc.trash().is_empty(), "{:?}", pc.trash());
    let r = laptop.sync();
    assert_eq!(r.cleared, 1, "{r:?}");
    assert!(laptop.trash().is_empty() && laptop.exists("Notes/a.md"));
}

#[test]
fn m8_a_concurrent_edit_produces_exactly_one_conflict_copy() {
    let (pc, phone) = pair();
    pc.write("Plan.md", "Meet at 5\n");
    phone.sync();
    pc.write("Plan.md", "Meet at 6\n");
    phone.write("Plan.md", "Meet at 7\n");
    let r = phone.sync();
    assert_eq!(r.conflicts, 1);
    // The phone started the sync, so its version keeps the name on both; the PC's is the copy.
    let copies = phone.conflict_copies();
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(copies[0].starts_with("Plan (conflict · Rohit's PC · ") && copies[0].ends_with(").md"), "{}", copies[0]);
    for d in [&pc, &phone] {
        assert_eq!(d.read("Plan.md").unwrap(), "Meet at 7\n");
        assert_eq!(d.conflict_copies(), copies);
        assert_eq!(d.read(&copies[0]).unwrap(), "Meet at 6\n");
    }
    // Both devices were told, once (the one-time message).
    assert_eq!((*phone.conflicts.lock().unwrap(), *pc.conflicts.lock().unwrap()), (1, 1));
    assert_eq!(phone.sync(), Report::default());

    // The copy edited on both sides: no copy of the copy.
    pc.write(&copies[0], "Meet at 6, PC\n");
    phone.write(&copies[0], "Meet at 6, phone\n");
    let r = phone.sync();
    assert_eq!(r.conflicts, 0);
    for d in [&pc, &phone] {
        assert_eq!(d.conflict_copies().len(), 1);
        assert_eq!(d.read(&copies[0]).unwrap(), "Meet at 6, phone\n");
    }
    // The PC's version is in its trash, not lost.
    assert_eq!(pc.trash().len(), 1);
}

#[test]
fn m8_trash_is_ignored() {
    let (pc, phone) = pair();
    pc.write("Keep.md", "keep\n");
    pc.write("Old.md", "old\n");
    phone.sync();
    pc.delete("Old.md");
    // Things in the PC's trash (and its temporary saves) stay there.
    pc.write(".shadow-tmp/1/Half.md", "half a save\n");
    phone.sync();
    assert!(phone.trash().iter().all(|t| t.original == "Old.md"));
    let on_phone = files_in(&phone.root());
    assert_eq!(on_phone, vec!["Keep.md"]);
    // The phone's trash doesn't travel either.
    phone.delete("Keep.md");
    phone.sync();
    assert_eq!(files_in(&pc.root()), Vec::<String>::new());
    let pc_trash: Vec<String> = pc.trash().into_iter().map(|t| t.original).collect();
    assert_eq!(pc_trash.len(), 2);
    // Neither device's .trash/ ever shows up in what it sends.
    let m = files::manifest(&phone.folder, &files::HashCache::default()).unwrap();
    assert!(m.keys().all(|p| !p.starts_with('.')));
}

// ---- more ----

#[test]
fn pairing_with_a_wrong_code_fails() {
    let pc = Device::new("PC");
    let phone = Device::new("Phone");
    pc.engine.pair_start().unwrap();
    let addr = format!("127.0.0.1:{}", pc.engine.port().unwrap());
    assert!(phone.engine.pair_join("0000-0000", &[addr], None).is_err());
    assert!(pc.engine.status().peers.is_empty());
    assert!(phone.engine.status().peers.is_empty());
}

#[test]
fn pairing_checks_the_fingerprint_in_the_qr_code() {
    let pc = Device::new("PC");
    let phone = Device::new("Phone");
    let info = pc.engine.pair_start().unwrap();
    let t = parse_pairing(&info.text).unwrap();
    let addr = format!("127.0.0.1:{}", pc.engine.port().unwrap());
    // Someone else's QR code, with this code: refused before anything is saved.
    let err = phone.engine.pair_join(&t.code, &[addr.clone()], Some("0011223344556677")).unwrap_err();
    assert!(err.contains("isn't the device"), "{err}");
    assert!(phone.engine.status().peers.is_empty());
    // The right one.
    phone.engine.pair_join(&t.code, &[addr], t.fingerprint.as_deref()).unwrap();
    assert_eq!(phone.engine.status().peers[0].id, pc.engine.id());
}

#[test]
fn pairing_codes_read_from_a_qr_code() {
    let t = parse_pairing("shadownotes:pair?c=K7Q4M2XP&a=192.168.1.5:47821,10.0.0.4:47821&f=1A2B3C4D5E6F7081").unwrap();
    assert_eq!(t.code, "K7Q4M2XP");
    assert_eq!(t.addrs, vec!["192.168.1.5:47821", "10.0.0.4:47821"]);
    assert_eq!(t.fingerprint.as_deref(), Some("1a2b3c4d5e6f7081"));
    // Older codes have no fingerprint.
    assert_eq!(parse_pairing("shadownotes:pair?c=K7Q4M2XP&a=").unwrap().fingerprint, None);
    assert!(parse_pairing("https://example.com").is_none());
    assert_eq!(with_port("192.168.1.5"), "192.168.1.5:47821");
    assert_eq!(with_port(" 10.0.2.2:50000 "), "10.0.2.2:50000");
}

#[test]
fn first_sync_brings_both_folders_together() {
    let (pc, phone) = pair();
    pc.write("Ideas/Pricing.md", "# Pricing\n");
    pc.write("Attachments/2026-12/shot.png", "\u{89}PNG fake");
    phone.write("Inbox/From the bus.md", "Idea on the bus\n");
    // The computer's starting AGENTS.md was rewritten by an agent; the phone's untouched copy gives way.
    pc.write("AGENTS.md", "# My own rules\n");
    phone.write("AGENTS.md", engine::AGENTS_MD);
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
fn edits_follow_either_way() {
    let (pc, phone) = pair();
    pc.write("Notes/a.md", "one\n");
    phone.sync();
    phone.write("Notes/a.md", "one, edited on the phone\n");
    // Either side can start the sync.
    pc.sync();
    assert_eq!(pc.read("Notes/a.md").unwrap(), "one, edited on the phone\n");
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
fn an_edit_beats_a_delete() {
    let (pc, phone) = pair();
    pc.write("a.md", "one\n");
    phone.sync();
    phone.delete("a.md");
    pc.write("a.md", "one, still wanted\n");
    phone.sync();
    assert_eq!(phone.read("a.md").unwrap(), "one, still wanted\n");
}

#[test]
fn a_third_device_gets_changes_through_the_phone() {
    let (pc, phone) = pair();
    let laptop = Device::new("Laptop");
    pair_with(&phone, &laptop);
    pc.write("From the PC.md", "hello\n");
    phone.sync();
    laptop.sync();
    assert_eq!(laptop.read("From the PC.md").unwrap(), "hello\n");
    assert_eq!(phone.engine.status().peers.len(), 2);
    // A rename on the PC reaches the laptop as a rename too.
    pc.rename("From the PC.md", "Hello.md");
    phone.sync();
    let r = laptop.sync();
    assert_eq!(r.renamed, 1, "{r:?}");
    assert!(laptop.exists("Hello.md") && laptop.trash().is_empty());
}

#[test]
fn a_device_that_was_forgotten_gets_nothing() {
    let (pc, phone) = pair();
    pc.write("secret.md", "x\n");
    let id = pc.engine.status().peers[0].id.clone();
    pc.engine.forget(&id).unwrap();
    let peer = phone.engine.peers()[0].clone();
    assert!(phone.engine.sync_with(&peer).is_err());
    assert!(!phone.exists("secret.md"));
}

#[test]
fn no_wifi_means_no_tries_and_says_so() {
    let (pc, phone) = pair();
    pc.write("a.md", "x\n");
    phone.engine.set_network(false);
    assert_eq!(phone.engine.sync_all(), 0);
    assert!(!phone.engine.status().network);
    assert!(!phone.exists("a.md"));
    phone.engine.set_network(true);
    assert_eq!(phone.engine.sync_all(), 1);
    assert!(phone.exists("a.md"));
}

#[test]
fn an_unreachable_device_is_marked() {
    let (pc, phone) = pair();
    pc.engine.stop();
    // The PC's address now answers nothing: point the phone's memory of it elsewhere.
    let mut peer = phone.engine.peers()[0].clone();
    peer.addrs = vec!["127.0.0.1:9".into()];
    assert_eq!(phone.engine.sync_with(&peer).unwrap_err(), "unreachable");
    let s = phone.engine.status();
    assert!(s.peers[0].unreachable && !s.peers[0].online && s.peers[0].error.is_none());
    drop(pc);
}

#[test]
fn a_file_that_cant_be_written_is_skipped_not_fatal() {
    let (pc, phone) = pair();
    pc.write("Good.md", "fine\n");
    // A folder on the phone where the PC has a note of that name.
    phone.s().create_dir("", "Clash.md").unwrap();
    pc.write("Clash.md", "a note\n");
    phone.sync();
    assert_eq!(phone.read("Good.md").unwrap(), "fine\n");
}

#[test]
fn empty_folders_sync_and_their_deletes_follow() {
    let (pc, phone) = pair();
    // Folders made on the computer before the phone app existed, with no notes in them.
    crate::storage::ensure_dirs(pc.s(), "Ideas/Later").unwrap();
    crate::storage::ensure_dirs(pc.s(), "Clients").unwrap();
    pc.write("Work/a.md", "a\n");
    phone.sync();
    assert!(phone.exists("Ideas/Later") && phone.exists("Clients") && phone.exists("Work/a.md"));
    // And the other way.
    crate::storage::ensure_dirs(phone.s(), "Trips").unwrap();
    phone.sync();
    assert!(pc.exists("Trips"));
    assert_eq!(files_in(&pc.root()), files_in(&phone.root()));
    // A folder emptied on one device stays on both.
    pc.delete("Work/a.md");
    phone.sync();
    assert!(!phone.exists("Work/a.md") && phone.exists("Work"));
    assert_eq!(phone.sync(), Report::default());
    // A folder deleted with its notes goes on the other device too.
    phone.write("Clients/acme.md", "acme\n");
    phone.sync();
    pc.delete("Clients");
    pc.delete("Ideas/Later");
    phone.sync();
    assert!(!phone.exists("Clients") && !phone.exists("Ideas/Later") && phone.exists("Ideas"));
    assert_eq!(phone.trash().len(), 2, "acme.md and a.md");
    assert_eq!(files_in(&pc.root()), files_in(&phone.root()));
    assert_eq!(phone.sync(), Report::default());
    assert_eq!(pc.sync(), Report::default());
}

// ---- round 3: the Trash stays the same on both devices ----

fn s_of(d: &Device) -> &dyn crate::storage::Storage {
    d.folder.storage.as_ref()
}

#[test]
fn delete_forever_and_empty_trash_follow_to_the_other_device() {
    let (pc, phone) = pair();
    pc.write("Notes/a.md", "one\n");
    pc.write("Notes/b.md", "bee\n");
    pc.write("c.md", "sea\n");
    phone.sync();
    pc.delete("Notes/a.md");
    pc.delete("Notes/b.md");
    pc.delete("c.md");
    phone.sync();
    assert_eq!(phone.trash().len(), 3);
    // Delete forever on the PC: gone from the phone's Trash at the next sync, the rest stays.
    let a = pc.trash().into_iter().find(|t| t.original == "Notes/a.md").unwrap();
    crate::trash::delete_forever(s_of(&pc), &a.id).unwrap();
    let r = phone.sync();
    assert_eq!(r.cleared, 1, "{r:?}");
    let left: Vec<String> = phone.trash().into_iter().map(|t| t.original).collect();
    assert_eq!(left.len(), 2);
    assert!(!left.contains(&"Notes/a.md".to_string()));
    // Empty Trash on the phone: the PC's Trash empties when the PC syncs (the other way round).
    crate::trash::empty(s_of(&phone)).unwrap();
    assert!(phone.trash().is_empty());
    let r = pc.sync();
    assert_eq!(r.cleared, 2, "{r:?}");
    assert!(pc.trash().is_empty(), "{:?}", pc.trash());
    // Nothing else moved, and doing it again changes nothing.
    assert!(!pc.exists("c.md") && !phone.exists("c.md"));
    assert_eq!(pc.sync(), Report::default());
    assert_eq!(phone.sync(), Report::default());
}

#[test]
fn a_trash_copy_with_other_content_is_kept() {
    let (pc, phone) = pair();
    pc.write("a.md", "one\n");
    phone.sync();
    // Each side changes and deletes it on its own before they sync again.
    pc.write("a.md", "two\n");
    pc.delete("a.md");
    phone.delete("a.md");
    phone.sync();
    crate::trash::empty(s_of(&phone)).unwrap();
    phone.sync();
    let t = pc.trash();
    assert_eq!(t.len(), 1, "the PC's own version stays in its Trash");
    assert_eq!(String::from_utf8(s_of(&pc).read(&format!(".trash/{}", t[0].id)).unwrap()).unwrap(), "two\n");
}

#[test]
fn a_folder_deleted_whole_on_one_side_clears_note_by_note_on_the_other() {
    let (pc, phone) = pair();
    pc.write("Work/a.md", "aa\n");
    pc.write("Work/Deep/b.md", "bb\n");
    phone.sync();
    // The PC deletes the folder as one item; the phone gets each note in its Trash.
    pc.delete("Work");
    phone.sync();
    phone.sync();
    assert!(!phone.exists("Work"));
    assert_eq!(phone.trash().len(), 2, "{:?}", phone.trash());
    crate::trash::empty(s_of(&pc)).unwrap();
    phone.sync();
    assert!(phone.trash().is_empty(), "{:?}", phone.trash());

    // The other way: the phone deletes a folder whole, the PC has its notes one by one.
    phone.write("Ideas/x.md", "xx\n");
    pc.sync();
    phone.delete("Ideas");
    pc.sync();
    pc.sync();
    assert_eq!(pc.trash().len(), 1);
    assert_eq!(phone.trash().len(), 1);
    assert!(phone.trash()[0].is_dir);
    crate::trash::empty(s_of(&pc)).unwrap();
    phone.sync();
    assert!(phone.trash().is_empty(), "the folder goes once all in it matched: {:?}", phone.trash());
}
