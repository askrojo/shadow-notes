//! Works out what one sync between two devices has to do, from what each has now
//! and what both had after their last sync (the base). Pure, so it is easy to test.

use std::collections::{BTreeMap, BTreeSet};

/// path -> content hash
pub type Hashes = BTreeMap<String, String>;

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
}

impl Action {
    pub fn path(&self) -> &str {
        match self {
            Action::Same(p) | Action::Pull(p) | Action::Push(p) | Action::TrashHere(p) | Action::TrashThere(p) | Action::Both(p) => p,
        }
    }
}

pub fn plan(here: &Hashes, there: &Hashes, base: &Hashes) -> Vec<Action> {
    let paths: BTreeSet<&String> = here.keys().chain(there.keys()).chain(base.keys()).collect();
    let mut out = Vec::new();
    for p in paths {
        let (l, r, b) = (here.get(p), there.get(p), base.get(p));
        let action = match (l, r) {
            (None, None) => continue,
            _ if l == r => Action::Same(p.clone()),
            // Unchanged here since the last sync: the other side's version wins.
            _ if l == b => match r {
                Some(_) => Action::Pull(p.clone()),
                None => Action::TrashHere(p.clone()),
            },
            // Unchanged there: this side wins.
            _ if r == b => match l {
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
    out
}

/// A free name for the other device's copy of `path` when both changed it:
/// `Notes/Plan (conflict, Pixel 8).md`, then `Plan (conflict 2, Pixel 8).md` and so on.
pub fn conflict_name(path: &str, device: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let (dir, file) = match path.rsplit_once('/') {
        Some((d, f)) => (format!("{d}/"), f),
        None => (String::new(), path),
    };
    let (stem, ext) = match file.rfind('.') {
        Some(i) if i > 0 => (&file[..i], &file[i..]),
        _ => (file, ""),
    };
    let device: String = device.chars().filter(|c| !"<>:\"/\\|?*.".contains(*c)).collect();
    let device = device.trim();
    let device = if device.is_empty() { "other device" } else { device };
    for n in 1.. {
        let n = if n == 1 { String::new() } else { format!(" {n}") };
        let name = format!("{dir}{stem} (conflict{n}, {device}){ext}");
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

    #[test]
    fn first_sync_copies_each_sides_notes_across() {
        let here = h(&[("a.md", "1"), ("same.md", "s")]);
        let there = h(&[("b.md", "2"), ("same.md", "s")]);
        let p = plan(&here, &there, &Hashes::new());
        assert_eq!(p, vec![Action::Push("a.md".into()), Action::Pull("b.md".into()), Action::Same("same.md".into())]);
    }

    #[test]
    fn edits_go_the_right_way() {
        let base = h(&[("a.md", "1"), ("b.md", "1")]);
        let here = h(&[("a.md", "2"), ("b.md", "1")]);
        let there = h(&[("a.md", "1"), ("b.md", "3")]);
        assert_eq!(plan(&here, &there, &base), vec![Action::Push("a.md".into()), Action::Pull("b.md".into())]);
    }

    #[test]
    fn deletes_go_to_the_trash_on_the_other_side() {
        let base = h(&[("a.md", "1"), ("b.md", "1")]);
        let here = h(&[("b.md", "1")]);
        let there = h(&[("a.md", "1")]);
        assert_eq!(plan(&here, &there, &base), vec![Action::TrashThere("a.md".into()), Action::TrashHere("b.md".into())]);
    }

    #[test]
    fn deleted_on_both_sides_is_forgotten() {
        let base = h(&[("a.md", "1")]);
        assert_eq!(plan(&Hashes::new(), &Hashes::new(), &base), vec![]);
    }

    #[test]
    fn an_edit_beats_a_delete() {
        let base = h(&[("a.md", "1"), ("b.md", "1")]);
        let here = h(&[("a.md", "2")]);
        let there = h(&[("b.md", "2")]);
        assert_eq!(plan(&here, &there, &base), vec![Action::Push("a.md".into()), Action::Pull("b.md".into())]);
    }

    #[test]
    fn changed_on_both_sides() {
        let base = h(&[("a.md", "1")]);
        assert_eq!(plan(&h(&[("a.md", "2")]), &h(&[("a.md", "3")]), &base), vec![Action::Both("a.md".into())]);
        // New on both sides with different content, too.
        assert_eq!(plan(&h(&[("n.md", "2")]), &h(&[("n.md", "3")]), &Hashes::new()), vec![Action::Both("n.md".into())]);
    }

    #[test]
    fn conflict_names() {
        let none = |_: &str| false;
        assert_eq!(conflict_name("Ideas/Plan.md", "Pixel 8", &none), "Ideas/Plan (conflict, Pixel 8).md");
        assert_eq!(conflict_name("photo.png", "PC", &none), "photo (conflict, PC).png");
        let first_taken = |n: &str| n == "Plan (conflict, PC).md";
        assert_eq!(conflict_name("Plan.md", "PC", &first_taken), "Plan (conflict 2, PC).md");
        assert_eq!(conflict_name("Plan.md", "a/b:c", &none), "Plan (conflict, abc).md");
    }
}
