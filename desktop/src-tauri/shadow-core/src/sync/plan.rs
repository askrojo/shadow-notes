//! Works out what one sync between two devices has to do, from what each has now
//! and what both had after their last sync (the base). Pure, so it is easy to test.
//!
//! Three things make it more than a comparison of two file lists:
//!
//! - **Renames** (plan C4). A note renamed on one device must be renamed on the
//!   other, not deleted there and created again, or an edit made there in the
//!   meantime would end up as a conflict copy. A rename is found from the device's
//!   own record of what it renamed (the app writes it down when it renames, see
//!   [`Moves`]), and failing that from the content: a file that is new since the
//!   last sync and holds exactly what a file that has gone held then.
//! - **Tombstones** (plan C6). A device remembers what it deleted (path and hash).
//!   If the other device has that very file and the two have no shared past for it
//!   (a new pairing, or a third device), the delete wins: the note doesn't come
//!   back from the dead.
//! - **Conflict copies** (plan W3) are decided by the engine, from [`Action::Both`].

use std::collections::{BTreeMap, BTreeSet};

/// path -> content hash
pub type Hashes = BTreeMap<String, String>;

/// A device's record of what it renamed or moved: new path -> old path. A folder
/// is recorded with a `/` at the end of both (`"Work/" -> "Projects/"`), and
/// covers everything in it.
pub type Moves = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Both have the same file; nothing to do.
    Same(String),
    /// Only the other device changed it (or made it): copy it here.
    Pull(String),
    /// Only this device changed it (or made it): copy it there.
    Push(String),
    /// The other device deleted it and this one did not change it: move it to the trash here.
    TrashHere(String),
    /// This device deleted it and the other did not change it: trash it there.
    TrashThere(String),
    /// Both changed it differently since the last sync: merge, or keep both.
    Both(String),
    /// The other device renamed `from` to `to`: rename it here too. Comes before any
    /// action on `to`, which then compares the contents under the new name.
    RenameHere { from: String, to: String },
    /// This device renamed `from` to `to`: rename it there too.
    RenameThere { from: String, to: String },
}

impl Action {
    /// The path the action leaves the file at.
    pub fn path(&self) -> &str {
        match self {
            Action::Same(p) | Action::Pull(p) | Action::Push(p) | Action::TrashHere(p) | Action::TrashThere(p) | Action::Both(p) => p,
            Action::RenameHere { to, .. } | Action::RenameThere { to, .. } => to,
        }
    }
}

/// One device's side of a sync.
#[derive(Debug, Clone, Copy)]
pub struct Side<'a> {
    pub files: &'a Hashes,
    pub moves: &'a Moves,
    /// What it deleted: path -> the hash the file had.
    pub tombs: &'a Hashes,
    /// What it deleted and then brought back (restored from the trash): these
    /// are wanted, whatever the other device's tombstones say.
    pub revived: &'a Hashes,
}

/// Where `path` came from, by the record of moves: follows a chain of renames
/// (`a -> b -> c`) back to a path the last sync knew.
fn origin(path: &str, moves: &Moves, base: &Hashes) -> Option<String> {
    let mut at = path.to_string();
    for _ in 0..16 {
        let prev = match moves.get(&at) {
            Some(p) => p.clone(),
            None => {
                // Inside a moved folder?
                let hit = moves.iter().filter(|(new, _)| new.ends_with('/') && at.starts_with(new.as_str())).max_by_key(|(new, _)| new.len());
                match hit {
                    Some((new, old)) => format!("{old}{}", &at[new.len()..]),
                    None => return None,
                }
            }
        };
        if prev == at {
            return None;
        }
        at = prev;
        if base.contains_key(&at) {
            return Some(at);
        }
    }
    None
}

/// The renames one side made since the last sync: old path -> new path.
/// Folders (`Work/`) are never renames: the notes in a renamed folder are, and the
/// folder itself goes across as a new one and a deleted one.
pub fn renames(side: Side, base: &Hashes) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut used = BTreeSet::new();
    let fresh: Vec<&String> = side.files.keys().filter(|p| !base.contains_key(*p) && !is_dir(p)).collect();
    let gone = |o: &str| base.contains_key(o) && !side.files.contains_key(o) && !is_dir(o);
    // 1. What the device wrote down.
    let mut unmatched = Vec::new();
    for n in fresh {
        match origin(n, side.moves, base) {
            Some(o) if gone(&o) && !used.contains(&o) => {
                used.insert(o.clone());
                out.insert(o, n.clone());
            }
            _ => unmatched.push(n),
        }
    }
    // 2. Same content under a new name (renamed by an agent, Explorer, another app).
    // Only when that leaves no doubt: one candidate, or one with the same file name
    // (a note moved to another folder).
    for n in unmatched {
        let h = &side.files[n];
        let candidates: Vec<&String> = base.iter().filter(|(o, bh)| *bh == h && gone(o) && !used.contains(*o)).map(|(o, _)| o).collect();
        let name = |p: &str| p.rsplit('/').next().unwrap_or(p).to_lowercase();
        let pick = match candidates.as_slice() {
            [one] => Some((*one).clone()),
            many => {
                let same: Vec<&&String> = many.iter().filter(|o| name(o) == name(n)).collect();
                (same.len() == 1).then(|| (**same[0]).clone())
            }
        };
        if let Some(o) = pick {
            used.insert(o.clone());
            out.insert(o, n.clone());
        }
    }
    out
}

fn move_key(map: &mut Hashes, from: &str, to: &str) {
    if let Some(h) = map.remove(from) {
        map.insert(to.to_string(), h);
    }
}

pub fn plan(here: Side, there: Side, base: &Hashes) -> Vec<Action> {
    plan_with_base(here, there, base).0
}

/// [`plan`], and the base as it is after the renames: what the content actions
/// compare against, and what a skipped action keeps for the next sync.
pub fn plan_with_base(here: Side, there: Side, base: &Hashes) -> (Vec<Action>, Hashes) {
    let mut out = Vec::new();
    let mut h = here.files.clone();
    let mut t = there.files.clone();
    let mut b = base.clone();
    let rh = renames(here, base);
    let rt = renames(there, base);

    // Renames first: afterwards both sides (and the base) use the new names, and the
    // contents are compared as usual.
    for (o, n) in &rh {
        match rt.get(o) {
            // Renamed the same way on both.
            Some(n2) if n2 == n => move_key(&mut b, o, n),
            // Renamed differently on both: this device's name wins (it started the sync).
            Some(n2) => {
                if !t.contains_key(n) {
                    out.push(Action::RenameThere { from: n2.clone(), to: n.clone() });
                    move_key(&mut t, n2, n);
                    move_key(&mut b, o, n);
                }
            }
            None => match t.get(o) {
                // Something else already has the new name there: compared as files.
                Some(_) if t.contains_key(n) => {}
                Some(_) => {
                    out.push(Action::RenameThere { from: o.clone(), to: n.clone() });
                    move_key(&mut t, o, n);
                    move_key(&mut b, o, n);
                }
                // Deleted there, renamed here: the rename is a change, so the note is
                // kept and goes across as new.
                None => {
                    b.remove(o);
                }
            },
        }
    }
    for (o, n) in &rt {
        if rh.contains_key(o) {
            continue;
        }
        match h.get(o) {
            Some(_) if h.contains_key(n) => {}
            Some(_) => {
                out.push(Action::RenameHere { from: o.clone(), to: n.clone() });
                move_key(&mut h, o, n);
                move_key(&mut b, o, n);
            }
            None => {
                b.remove(o);
            }
        }
    }

    let paths: BTreeSet<&String> = h.keys().chain(t.keys()).chain(b.keys()).collect();
    for p in paths {
        let (l, r, bb) = (h.get(p), t.get(p), b.get(p));
        let action = match (l, r) {
            (None, None) => continue,
            _ if l == r => Action::Same(p.clone()),
            // No shared past, and this device deleted exactly that file: it stays deleted.
            // (Not for folders: an empty folder that comes back does no harm.)
            (None, Some(r)) if bb.is_none() && !is_dir(p) && here.tombs.get(p) == Some(r) && !there.revived.contains_key(p) => Action::TrashThere(p.clone()),
            (Some(l), None) if bb.is_none() && !is_dir(p) && there.tombs.get(p) == Some(l) && !here.revived.contains_key(p) => Action::TrashHere(p.clone()),
            // Unchanged here since the last sync: the other side's version wins.
            _ if l == bb => match r {
                Some(_) => Action::Pull(p.clone()),
                None => Action::TrashHere(p.clone()),
            },
            // Unchanged there: this side wins.
            _ if r == bb => match l {
                Some(_) => Action::Push(p.clone()),
                None => Action::TrashThere(p.clone()),
            },
            // Deleted on one side, changed on the other: the change is kept.
            (None, Some(_)) => Action::Pull(p.clone()),
            (Some(_), None) => Action::Push(p.clone()),
            (Some(_), Some(_)) => Action::Both(p.clone()),
        };
        out.push(action);
    }
    // A deleted folder goes last, deepest first: by then the notes in it have gone.
    let dir_delete = |a: &Action| matches!(a, Action::TrashHere(p) | Action::TrashThere(p) if is_dir(p));
    let (mut dirs, mut rest): (Vec<Action>, Vec<Action>) = out.into_iter().partition(dir_delete);
    dirs.sort_by(|a, b| b.path().len().cmp(&a.path().len()).then_with(|| a.path().cmp(b.path())));
    rest.extend(dirs);
    (rest, b)
}

/// Whether a path is a folder (`Work/`): see [`super::files::is_dir`].
fn is_dir(path: &str) -> bool {
    path.ends_with('/')
}

/// Whether `path` is a conflict copy: `Plan (conflict · Pixel 7a · 2026-12-02 10.24).md`,
/// or the older `Plan (conflict, Pixel 8).md`.
pub fn is_conflict_copy(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.contains(" (conflict · ") || file.contains(" (conflict, ") || file.contains(" (conflict 2, ")
}

/// A free name for the other device's copy of `path` when both changed it (plan W3):
/// `Notes/Plan (conflict · Pixel 7a · 2026-12-02 10.24).md`, next to the original,
/// then `... 10.24 2).md` and so on. `when` is the local date and time, as
/// "2026-12-02 10.24". Kept within the 120-byte name limit by shortening the title.
pub fn conflict_name(path: &str, device: &str, when: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let (dir, file) = match path.rsplit_once('/') {
        Some((d, f)) => (format!("{d}/"), f),
        None => (String::new(), path),
    };
    let (stem, ext) = match file.rfind('.') {
        Some(i) if i > 0 => (&file[..i], &file[i..]),
        _ => (file, ""),
    };
    let device: String = device.chars().filter(|c| !"<>:\"/\\|?*.".contains(*c) && !c.is_control()).take(40).collect();
    let device = device.trim();
    let device = if device.is_empty() { "other device" } else { device };
    for n in 1.. {
        let n = if n == 1 { String::new() } else { format!(" {n}") };
        let tail = format!(" (conflict · {device} · {when}{n}){ext}");
        let room = crate::names::MAX_BYTES.saturating_sub(tail.len());
        let mut cut = stem.len().min(room);
        while !stem.is_char_boundary(cut) {
            cut -= 1;
        }
        let name = format!("{dir}{}{tail}", stem[..cut].trim_end());
        if !taken(&name) {
            return name;
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(pairs: &[(&str, &str)]) -> Hashes {
        pairs.iter().map(|(p, h)| (p.to_string(), h.to_string())).collect()
    }

    static NONE: Hashes = Hashes::new();

    fn side<'a>(files: &'a Hashes, moves: &'a Moves, tombs: &'a Hashes) -> Side<'a> {
        Side { files, moves, tombs, revived: &NONE }
    }

    /// The plan with no record of moves and no tombstones.
    fn simple(here: &Hashes, there: &Hashes, base: &Hashes) -> Vec<Action> {
        let none = Hashes::new();
        plan(side(here, &none, &none), side(there, &none, &none), base)
    }

    #[test]
    fn first_sync_copies_each_sides_notes_across() {
        let here = h(&[("a.md", "1"), ("same.md", "s")]);
        let there = h(&[("b.md", "2"), ("same.md", "s")]);
        let p = simple(&here, &there, &Hashes::new());
        assert_eq!(p, vec![Action::Push("a.md".into()), Action::Pull("b.md".into()), Action::Same("same.md".into())]);
    }

    #[test]
    fn edits_go_the_right_way() {
        let base = h(&[("a.md", "1"), ("b.md", "1")]);
        let here = h(&[("a.md", "2"), ("b.md", "1")]);
        let there = h(&[("a.md", "1"), ("b.md", "3")]);
        assert_eq!(simple(&here, &there, &base), vec![Action::Push("a.md".into()), Action::Pull("b.md".into())]);
    }

    #[test]
    fn deletes_go_to_the_trash_on_the_other_side() {
        let base = h(&[("a.md", "1"), ("b.md", "2")]);
        let here = h(&[("b.md", "2")]);
        let there = h(&[("a.md", "1")]);
        assert_eq!(simple(&here, &there, &base), vec![Action::TrashThere("a.md".into()), Action::TrashHere("b.md".into())]);
    }

    #[test]
    fn deleted_on_both_sides_is_forgotten() {
        let base = h(&[("a.md", "1")]);
        assert_eq!(simple(&Hashes::new(), &Hashes::new(), &base), vec![]);
    }

    #[test]
    fn an_edit_beats_a_delete() {
        let base = h(&[("a.md", "1"), ("b.md", "1")]);
        let here = h(&[("a.md", "2")]);
        let there = h(&[("b.md", "2")]);
        assert_eq!(simple(&here, &there, &base), vec![Action::Push("a.md".into()), Action::Pull("b.md".into())]);
    }

    #[test]
    fn changed_on_both_sides() {
        let base = h(&[("a.md", "1")]);
        assert_eq!(simple(&h(&[("a.md", "2")]), &h(&[("a.md", "3")]), &base), vec![Action::Both("a.md".into())]);
        // New on both sides with different content, too.
        assert_eq!(simple(&h(&[("n.md", "2")]), &h(&[("n.md", "3")]), &Hashes::new()), vec![Action::Both("n.md".into())]);
    }

    #[test]
    fn a_rename_is_found_by_its_content() {
        let base = h(&[("Plan.md", "1"), ("x.md", "9")]);
        let here = h(&[("Launch plan.md", "1"), ("x.md", "9")]);
        let there = h(&[("Plan.md", "1"), ("x.md", "9")]);
        assert_eq!(
            simple(&here, &there, &base),
            vec![Action::RenameThere { from: "Plan.md".into(), to: "Launch plan.md".into() }, Action::Same("Launch plan.md".into()), Action::Same("x.md".into())]
        );
        // And from the other side.
        assert_eq!(simple(&there, &here, &base), vec![Action::RenameHere { from: "Plan.md".into(), to: "Launch plan.md".into() }, Action::Same("Launch plan.md".into()), Action::Same("x.md".into())]);
    }

    #[test]
    fn a_rename_with_an_edit_is_found_from_the_record() {
        let base = h(&[("Plan.md", "1")]);
        let here = h(&[("Work/Launch plan.md", "2")]);
        let there = h(&[("Plan.md", "3")]);
        let none = Hashes::new();
        // Renamed twice and moved into Work, then edited.
        let moves: Moves = [("Launch plan.md".to_string(), "Plan.md".to_string()), ("Work/Launch plan.md".to_string(), "Launch plan.md".to_string())].into_iter().collect();
        let p = plan(side(&here, &moves, &none), side(&there, &none, &none), &base);
        assert_eq!(p, vec![Action::RenameThere { from: "Plan.md".into(), to: "Work/Launch plan.md".into() }, Action::Both("Work/Launch plan.md".into())]);
        // A moved folder carries its notes.
        let moves: Moves = [("Work/".to_string(), "Old/".to_string())].into_iter().collect();
        let base = h(&[("Old/a.md", "1")]);
        let p = plan(side(&h(&[("Work/a.md", "2")]), &moves, &none), side(&h(&[("Old/a.md", "1")]), &none, &none), &base);
        assert_eq!(p, vec![Action::RenameThere { from: "Old/a.md".into(), to: "Work/a.md".into() }, Action::Push("Work/a.md".into())]);
    }

    #[test]
    fn renamed_differently_on_both_takes_this_sides_name() {
        let base = h(&[("Plan.md", "1")]);
        let p = simple(&h(&[("A.md", "1")]), &h(&[("B.md", "1")]), &base);
        assert_eq!(p, vec![Action::RenameThere { from: "B.md".into(), to: "A.md".into() }, Action::Same("A.md".into())]);
    }

    #[test]
    fn renamed_here_and_deleted_there_is_kept() {
        let base = h(&[("Plan.md", "1")]);
        assert_eq!(simple(&h(&[("A.md", "1")]), &Hashes::new(), &base), vec![Action::Push("A.md".into())]);
    }

    #[test]
    fn a_tombstone_stops_a_resurrection() {
        let none = Hashes::new();
        let tombs = h(&[("old.md", "1")]);
        // No shared past (a new pairing): the other device still has what this one deleted.
        let there = h(&[("old.md", "1"), ("b.md", "2")]);
        let p = plan(side(&none, &none, &tombs), side(&there, &none, &none), &none);
        assert_eq!(p, vec![Action::Pull("b.md".into()), Action::TrashThere("old.md".into())]);
        // But an edited copy is a change, and comes back.
        let there = h(&[("old.md", "5")]);
        assert_eq!(plan(side(&none, &none, &tombs), side(&there, &none, &none), &none), vec![Action::Pull("old.md".into())]);
        // And so does one the other device restored from its trash.
        let there = h(&[("old.md", "1")]);
        let revived = h(&[("old.md", "")]);
        let theirs = Side { files: &there, moves: &none, tombs: &none, revived: &revived };
        assert_eq!(plan(side(&none, &none, &tombs), theirs, &none), vec![Action::Pull("old.md".into())]);
    }

    #[test]
    fn folders_go_across_and_are_deleted_after_their_notes() {
        // An empty folder on this side only: it goes there.
        let p = simple(&h(&[("Ideas/", "dir")]), &Hashes::new(), &Hashes::new());
        assert_eq!(p, vec![Action::Push("Ideas/".into())]);
        // Deleted here with its notes: the notes first, then the folders, deepest first.
        let base = h(&[("Work/", "dir"), ("Work/Sub/", "dir"), ("Work/a.md", "1"), ("Work/Sub/b.md", "2"), ("x.md", "3")]);
        let p = simple(&h(&[("x.md", "3")]), &base, &base);
        assert_eq!(
            p,
            vec![
                Action::TrashThere("Work/Sub/b.md".into()),
                Action::TrashThere("Work/a.md".into()),
                Action::Same("x.md".into()),
                Action::TrashThere("Work/Sub/".into()),
                Action::TrashThere("Work/".into()),
            ]
        );
        // A renamed folder: its note is renamed, the new folder made and the old one deleted.
        let base = h(&[("Old/", "dir"), ("Old/a.md", "1")]);
        let here = h(&[("New/", "dir"), ("New/a.md", "1")]);
        assert_eq!(
            simple(&here, &base, &base),
            vec![
                Action::RenameThere { from: "Old/a.md".into(), to: "New/a.md".into() },
                Action::Push("New/".into()),
                Action::Same("New/a.md".into()),
                Action::TrashThere("Old/".into()),
            ]
        );
        // A tombstone never deletes a folder on a new pairing.
        let none = Hashes::new();
        let tombs = h(&[("Ideas/", "dir")]);
        let there = h(&[("Ideas/", "dir")]);
        assert_eq!(plan(side(&none, &none, &tombs), side(&there, &none, &none), &none), vec![Action::Pull("Ideas/".into())]);
    }

    #[test]
    fn conflict_names() {
        let none = |_: &str| false;
        let when = "2026-12-02 10.24";
        assert_eq!(conflict_name("Ideas/Plan.md", "Pixel 7a", when, &none), "Ideas/Plan (conflict · Pixel 7a · 2026-12-02 10.24).md");
        assert_eq!(conflict_name("photo.png", "PC", when, &none), "photo (conflict · PC · 2026-12-02 10.24).png");
        let first_taken = |n: &str| n == "Plan (conflict · PC · 2026-12-02 10.24).md";
        assert_eq!(conflict_name("Plan.md", "PC", when, &first_taken), "Plan (conflict · PC · 2026-12-02 10.24 2).md");
        assert_eq!(conflict_name("Plan.md", "a/b:c", when, &none), "Plan (conflict · abc · 2026-12-02 10.24).md");
        let long = format!("{}.md", "word ".repeat(30).trim());
        let got = conflict_name(&long, "Pixel 7a", when, &none);
        assert!(got.len() <= crate::names::MAX_BYTES, "{got}");
        assert!(crate::names::check_name(&got).is_ok());
        assert!(is_conflict_copy(&got));
        assert!(is_conflict_copy("Work/Plan (conflict, Pixel 8).md"));
        assert!(!is_conflict_copy("Work/Plan.md"));
    }
}
