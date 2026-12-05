//! The storage contract suite (plan M1, and M2 runs it again over JNI against the
//! folder picked on the phone).
//!
//! Each case gets an empty notes folder and returns `Err(what went wrong)` instead
//! of panicking, so any runner (cargo test, an Android instrumented test) can
//! report it. Run them all with [`run_all`].

use super::faulty::Faulty;
use super::{Error, Storage};
use crate::names::{self, check_name, stem_for_title, NOTE_EXT};
use crate::notes::Notes;
use crate::time::Stamp;
use crate::trash::TRASH;
use crate::write::{self, TMP};

pub type Outcome = std::result::Result<(), String>;
pub type Case = fn(&dyn Storage) -> Outcome;

/// Every case, by name.
pub const CASES: &[(&str, Case)] = &[
    ("storage_basics", storage_basics),
    (
        "interrupted_write_recovers_at_every_step",
        interrupted_write_recovers_at_every_step,
    ),
    (
        "interrupted_recovery_recovers_too",
        interrupted_recovery_recovers_too,
    ),
    ("recovery_runs_before_listing", recovery_runs_before_listing),
    ("duplicate_title_gets_2", duplicate_title_gets_2),
    ("reserved_names_are_rejected", reserved_names_are_rejected),
    (
        "case_insensitive_collisions_are_caught",
        case_insensitive_collisions_are_caught,
    ),
    ("file_names_from_titles", file_names_from_titles),
    (
        "folder_delete_moves_its_notes_to_trash",
        folder_delete_moves_its_notes_to_trash,
    ),
    (
        "purge_removes_items_older_than_30_days",
        purge_removes_items_older_than_30_days,
    ),
    (
        "restore_comes_back_as_2_when_the_name_is_taken",
        restore_comes_back_as_2_when_the_name_is_taken,
    ),
];

/// Runs every case, each on a fresh empty folder from `fresh`.
pub fn run_all<S: Storage>(fresh: &mut dyn FnMut() -> S) -> Vec<(&'static str, Outcome)> {
    CASES
        .iter()
        .map(|(name, case)| (*name, case(&fresh())))
        .collect()
}

macro_rules! ensure {
    ($cond:expr, $($msg:tt)+) => {
        if !$cond {
            return Err(format!($($msg)+));
        }
    };
}

fn ok<T>(r: super::Result<T>, what: &str) -> std::result::Result<T, String> {
    r.map_err(|e| format!("{what}: {e}"))
}

const DAY: i64 = 86_400_000;
/// 2026-12-02 10:24 UTC
const NOW: i64 = 1_796_207_040_000;

fn now() -> Stamp {
    Stamp::utc(NOW)
}

fn text(s: &dyn Storage, path: &str) -> std::result::Result<Option<Vec<u8>>, String> {
    match s.stat(path) {
        Ok(None) => Ok(None),
        Ok(Some(_)) => s
            .read(path)
            .map(Some)
            .map_err(|e| format!("read {path}: {e}")),
        Err(e) => Err(format!("stat {path}: {e}")),
    }
}

/// Empties the folder (between runs inside one case).
fn wipe(s: &dyn Storage) -> Outcome {
    for e in ok(s.list(""), "list")? {
        ok(s.delete(&e.name), "wipe")?;
    }
    Ok(())
}

fn tmp_is_empty(s: &dyn Storage) -> Outcome {
    match s.list(TMP) {
        Ok(l) => {
            ensure!(
                l.is_empty(),
                "{TMP} still holds {:?}",
                l.iter().map(|e| &e.name).collect::<Vec<_>>()
            );
            Ok(())
        }
        Err(Error::NotFound(_)) => Ok(()),
        Err(e) => Err(format!("list {TMP}: {e}")),
    }
}

fn storage_basics(s: &dyn Storage) -> Outcome {
    ensure!(
        ok(s.list(""), "list")?.is_empty(),
        "a fresh folder should be empty"
    );
    ensure!(
        ok(s.create_dir("", "Work"), "create_dir")? == "Work",
        "create_dir returned another name"
    );
    ensure!(
        ok(s.create_file("Work", "a.md", b"hello world"), "create_file")? == "a.md",
        "create_file returned another name"
    );
    ensure!(
        ok(s.read("Work/a.md"), "read")? == b"hello world",
        "read gave other bytes"
    );
    // A shorter write must truncate ("wt", not "w").
    ok(s.write("Work/a.md", b"hi"), "write")?;
    ensure!(
        ok(s.read("Work/a.md"), "read")? == b"hi",
        "write did not truncate the file"
    );
    let e = ok(s.stat("Work/a.md"), "stat")?.ok_or("stat found nothing")?;
    ensure!(
        !e.is_dir && e.size == 2 && e.name == "a.md",
        "stat gave {e:?}"
    );
    ensure!(
        ok(s.stat("Work/nothing.md"), "stat")?.is_none(),
        "stat of a missing file should be None"
    );
    ensure!(
        ok(s.rename("Work/a.md", "b.md"), "rename")? == "b.md",
        "rename returned another name"
    );
    ok(s.create_dir("", "Done"), "create_dir")?;
    ensure!(
        ok(s.move_to("Work/b.md", "Done"), "move_to")? == "Done/b.md",
        "move_to returned another path"
    );
    ok(s.create_file("Work", "b.md", b"x"), "create_file")?;
    ensure!(
        s.move_to("Work/b.md", "Done").is_err(),
        "move_to onto an existing name must fail"
    );
    let list = ok(s.list(""), "list")?;
    ensure!(
        list.len() == 2 && list.iter().all(|e| e.is_dir),
        "list gave {list:?}"
    );
    ok(s.delete("Done"), "delete folder")?;
    ensure!(
        ok(s.stat("Done/b.md"), "stat")?.is_none(),
        "delete left the folder's files"
    );
    ensure!(
        s.read("../x").is_err() && s.read("/etc/hosts").is_err(),
        "paths outside the folder must be refused"
    );
    Ok(())
}

const OLD: &[u8] = b"# Note\n\nThe old text, long enough to be torn in half.\n";
const NEW: &[u8] = b"# Note\n\nThe new text, also long enough to be torn in half, and longer.\n";

/// Saves over `Work/Note.md` (or saves it new), crashing after `n` changes. Then
/// optionally crashes the first recovery after `k` changes, and recovers for real.
fn crash_save(
    s: &dyn Storage,
    existing: bool,
    n: usize,
    k: Option<usize>,
) -> std::result::Result<bool, String> {
    wipe(s)?;
    ok(s.create_dir("", "Work"), "setup")?;
    if existing {
        ok(s.create_file("Work", "Note.md", OLD), "setup")?;
    }
    let f = Faulty::new(s, n);
    let r = write::save(&f, "Work/Note.md", NEW);
    let crashed = f.crashed();
    ensure!(crashed || r.is_ok(), "save failed without a crash: {r:?}");
    if let Some(k) = k {
        let f = Faulty::new(s, k);
        let _ = write::recover(&f);
    }
    // The next start.
    let (notes, _) = ok(Notes::open(s, now()), "open after crash")?;
    let got = text(s, "Work/Note.md")?;
    let fine = match (&got, existing) {
        (Some(t), true) => t == OLD || t == NEW,
        (Some(t), false) => t == NEW,
        (None, false) => true,
        (None, true) => false,
    };
    ensure!(
        fine,
        "after a crash at change {n}{}: Work/Note.md is {:?}",
        k.map(|k| format!(" and a recovery crash at change {k}"))
            .unwrap_or_default(),
        got.map(|t| String::from_utf8_lossy(&t).into_owned())
    );
    if !crashed {
        ensure!(
            got.as_deref() == Some(NEW),
            "a save that finished must hold the new text"
        );
    }
    tmp_is_empty(s)?;
    let names: Vec<String> = ok(notes.list("Work"), "list")?
        .into_iter()
        .map(|e| e.name)
        .collect();
    ensure!(
        names.iter().all(|n| n == "Note.md"),
        "the folder shows {names:?}"
    );
    Ok(crashed)
}

fn interrupted_write_recovers_at_every_step(s: &dyn Storage) -> Outcome {
    for existing in [true, false] {
        let mut n = 0;
        while crash_save(s, existing, n, None)? {
            n += 1;
            ensure!(n < 100, "save never finished");
        }
        // Over an existing note the save takes at least: tmp folder, slot, temp
        // file, commit mark, delete, move, cleanup.
        ensure!(
            !existing || n >= 7,
            "expected a crash point at every step, the save only has {n}"
        );
    }
    Ok(())
}

fn interrupted_recovery_recovers_too(s: &dyn Storage) -> Outcome {
    for existing in [true, false] {
        let mut n = 0;
        while crash_save(s, existing, n, None)? {
            for k in 0..6 {
                crash_save(s, existing, n, Some(k))?;
            }
            n += 1;
            ensure!(n < 100, "save never finished");
        }
    }
    Ok(())
}

fn recovery_runs_before_listing(s: &dyn Storage) -> Outcome {
    // A save that crashed after deleting the original and before moving the new
    // file in: only `.shadow-tmp` holds the note.
    ok(s.create_dir("", "Work"), "setup")?;
    ok(s.create_dir("", TMP), "setup")?;
    ok(s.create_dir(TMP, "slot-1"), "setup")?;
    ok(
        s.create_file(&format!("{TMP}/slot-1"), "Note.md", NEW),
        "setup",
    )?;
    ok(
        s.create_file(
            &format!("{TMP}/slot-1"),
            ".target",
            b"Work/Note.md\nshadow-save-complete\n",
        ),
        "setup",
    )?;
    // An uncommitted one (no complete mark): must be thrown away.
    ok(s.create_dir(TMP, "slot-2"), "setup")?;
    ok(
        s.create_file(&format!("{TMP}/slot-2"), "Other.md", b"half"),
        "setup",
    )?;
    ok(
        s.create_file(
            &format!("{TMP}/slot-2"),
            ".target",
            b"Work/Other.md\nshadow-sa",
        ),
        "setup",
    )?;
    let (notes, startup) = ok(Notes::open(s, now()), "open")?;
    ensure!(
        startup.recovered == vec!["Work/Note.md".to_string()],
        "recovered {:?}",
        startup.recovered
    );
    let names: Vec<String> = ok(notes.list("Work"), "list")?
        .into_iter()
        .map(|e| e.name)
        .collect();
    ensure!(names == vec!["Note.md".to_string()], "Work shows {names:?}");
    ensure!(
        ok(notes.read("Work/Note.md"), "read")? == NEW,
        "the recovered note has other text"
    );
    ensure!(
        !ok(notes.list(""), "list")?
            .iter()
            .any(|e| e.name.starts_with('.')),
        "hidden folders are listed"
    );
    tmp_is_empty(s)
}

fn duplicate_title_gets_2(s: &dyn Storage) -> Outcome {
    let (notes, _) = ok(Notes::open(s, now()), "open")?;
    let a = ok(notes.create_note("", "Groceries", b"milk", now()), "create")?;
    let b = ok(notes.create_note("", "Groceries", b"eggs", now()), "create")?;
    let c = ok(
        notes.create_note("", "Groceries", b"basil", now()),
        "create",
    )?;
    ensure!(
        a == "Groceries.md" && b == "Groceries (2).md" && c == "Groceries (3).md",
        "got {a}, {b}, {c}"
    );
    ensure!(
        ok(notes.read(&b), "read")? == b"eggs",
        "the second note has other text"
    );
    // Renaming another note to the same title.
    let d = ok(notes.create_note("", "Shopping", b"", now()), "create")?;
    let d = ok(notes.rename_note(&d, "Groceries", now()), "rename")?;
    ensure!(d == "Groceries (4).md", "rename to a taken title gave {d}");
    Ok(())
}

fn reserved_names_are_rejected(s: &dyn Storage) -> Outcome {
    for bad in [
        "CON", "con.md", "PRN.md", "AUX", "Nul.txt", "COM1.md", "com9", "LPT1.md", "lpt9.txt",
        "CON .md",
    ] {
        ensure!(check_name(bad).is_err(), "{bad} should be refused");
    }
    for fine in [
        "Console.md",
        "COM0.md",
        "COM10.md",
        "LPT.md",
        "Connections.md",
        "aux-notes.md",
    ] {
        ensure!(check_name(fine).is_ok(), "{fine} should be allowed");
    }
    let (notes, _) = ok(Notes::open(s, now()), "open")?;
    ensure!(
        notes.create_folder("", "NUL").is_err(),
        "a folder named NUL was created"
    );
    // A note titled with a reserved name still saves, under a safe name.
    let p = ok(notes.create_note("", "CON", b"x", now()), "create")?;
    ensure!(p == "_CON.md", "a note titled CON was saved as {p}");
    Ok(())
}

fn case_insensitive_collisions_are_caught(s: &dyn Storage) -> Outcome {
    let (notes, _) = ok(Notes::open(s, now()), "open")?;
    let a = ok(notes.create_note("", "Groceries", b"a", now()), "create")?;
    let b = ok(notes.create_note("", "GROCERIES", b"b", now()), "create")?;
    ensure!(
        a == "Groceries.md" && b == "GROCERIES (2).md",
        "got {a}, {b}"
    );
    ensure!(
        ok(notes.read(&a), "read")? == b"a",
        "the first note was overwritten"
    );
    // Changing only the letter case of its own name is fine.
    let c = ok(notes.rename_note(&a, "groceries", now()), "rename")?;
    ensure!(c == "groceries.md", "case-only rename gave {c}");
    ok(notes.create_folder("", "Work"), "folder")?;
    ensure!(
        notes.create_folder("", "work").is_err(),
        "a folder differing only in case was created"
    );
    ensure!(
        names::unique_name(["Ä.md"], "ä", NOTE_EXT) == "ä (2).md",
        "non-ASCII letters compared with case"
    );
    Ok(())
}

fn file_names_from_titles(_s: &dyn Storage) -> Outcome {
    let t = now();
    let cases = [
        ("Plans: Q1/Q2 <draft>?", "Plans- Q1-Q2 -draft--"),
        ("  Trailing dots...  ", "Trailing dots"),
        (".hidden", "hidden"),
        ("tab\there", "tab here"),
        ("", "Untitled 2026-12-02 1024"),
        ("   ", "Untitled 2026-12-02 1024"),
        ("...", "Untitled 2026-12-02 1024"),
        ("CON", "_CON"),
    ];
    for (title, want) in cases {
        let got = stem_for_title(title, NOTE_EXT, t);
        ensure!(
            got == want,
            "title {title:?} gave {got:?}, expected {want:?}"
        );
        ensure!(
            check_name(&format!("{got}{NOTE_EXT}")).is_ok(),
            "{got:?} is not a valid name"
        );
    }
    // At most 120 bytes even with a suffix, cut on a character boundary.
    let long = "ä".repeat(200);
    let stem = stem_for_title(&long, NOTE_EXT, t);
    let name = names::unique_name([format!("{stem}.md").as_str()], &stem, NOTE_EXT);
    ensure!(
        name.len() <= names::MAX_BYTES && name.ends_with(" (2).md"),
        "long name: {} bytes",
        name.len()
    );
    ensure!(check_name(&name).is_ok(), "the long name is not valid");
    Ok(())
}

fn folder_delete_moves_its_notes_to_trash(s: &dyn Storage) -> Outcome {
    let (notes, _) = ok(Notes::open(s, now()), "open")?;
    ok(notes.create_folder("", "Work"), "folder")?;
    ok(notes.create_folder("Work", "Clients"), "folder")?;
    ok(notes.create_note("Work", "Plan", b"plan", now()), "create")?;
    ok(
        notes.create_note("Work/Clients", "Ramme", b"ramme", now()),
        "create",
    )?;
    let id = ok(notes.delete_folder("Work", now()), "delete folder")?;
    ensure!(
        ok(notes.list(""), "list")?.is_empty(),
        "the folder is still listed"
    );
    let t = ok(notes.trash(), "trash")?;
    ensure!(
        t.len() == 1 && t[0].id == id && t[0].original == "Work" && t[0].is_dir,
        "trash shows {t:?}"
    );
    let inside = format!("{TRASH}/{id}");
    ensure!(
        ok(s.read(&format!("{inside}/Plan.md")), "read")? == b"plan",
        "Plan.md is not in the Trash"
    );
    ensure!(
        ok(s.read(&format!("{inside}/Clients/Ramme.md")), "read")? == b"ramme",
        "Clients/Ramme.md is not in the Trash"
    );
    // And back.
    let back = ok(notes.restore(&id), "restore")?;
    ensure!(back == "Work", "restored to {back}");
    ensure!(
        ok(notes.read("Work/Clients/Ramme.md"), "read")? == b"ramme",
        "the restored folder lost a note"
    );
    ensure!(
        ok(notes.trash(), "trash")?.is_empty(),
        "the Trash is not empty after restoring"
    );
    ensure!(
        notes.delete_folder("Work/Plan.md", now()).is_err(),
        "delete_folder took a note"
    );
    if s.stat("Inbox").ok().flatten().is_none() {
        ok(notes.create_folder("", "Inbox"), "create Inbox")?;
    }
    ensure!(
        notes.delete_folder("Inbox", now()).is_err() && notes.delete_folder("inbox", now()).is_err(),
        "delete_folder took the Inbox"
    );
    ensure!(s.stat("Inbox").ok().flatten().is_some_and(|e| e.is_dir), "the Inbox is gone");
    Ok(())
}

fn purge_removes_items_older_than_30_days(s: &dyn Storage) -> Outcome {
    let (notes, _) = ok(Notes::open(s, now()), "open")?;
    for (title, days) in [("Old", 31), ("Edge", 29), ("New", 1)] {
        let p = ok(
            notes.create_note("", title, title.as_bytes(), now()),
            "create",
        )?;
        ok(
            notes.delete_note(&p, Stamp::utc(NOW - days * DAY)),
            "delete",
        )?;
    }
    // A note in the Windows app's older trash layout, 40 days old.
    ok(
        s.create_file(TRASH, &format!("{} Ancient.md", NOW - 40 * DAY), b"x"),
        "setup",
    )?;
    ensure!(
        ok(notes.trash(), "trash")?.len() == 4,
        "expected 4 items in the Trash"
    );
    // The next start purges.
    let (notes, startup) = ok(Notes::open(s, now()), "open")?;
    ensure!(
        startup.purged == 2,
        "purged {} trash slots, expected 2",
        startup.purged
    );
    let left: Vec<String> = ok(notes.trash(), "trash")?
        .into_iter()
        .map(|t| t.original)
        .collect();
    ensure!(
        left == vec!["New.md".to_string(), "Edge.md".to_string()],
        "the Trash holds {left:?}"
    );
    Ok(())
}

fn restore_comes_back_as_2_when_the_name_is_taken(s: &dyn Storage) -> Outcome {
    let (notes, _) = ok(Notes::open(s, now()), "open")?;
    ok(notes.create_folder("", "Ideas"), "folder")?;
    let p = ok(
        notes.create_note("Ideas", "Book", b"first", now()),
        "create",
    )?;
    let id = ok(notes.delete_note(&p, now()), "delete")?;
    ok(
        notes.create_note("Ideas", "book", b"second", now()),
        "create",
    )?;
    let back = ok(notes.restore(&id), "restore")?;
    ensure!(back == "Ideas/Book (2).md", "restored as {back}");
    ensure!(
        ok(notes.read(&back), "read")? == b"first",
        "the restored note has other text"
    );
    // Restoring into a folder that was deleted since recreates it.
    let id = ok(notes.delete_note(&back, now()), "delete")?;
    ok(notes.delete_folder("Ideas", now()), "delete folder")?;
    let back = ok(notes.restore(&id), "restore")?;
    ensure!(back == "Ideas/Book (2).md", "restored as {back}");
    Ok(())
}
