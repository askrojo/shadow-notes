//! Watches the notes folder, so notes that an agent (or any other program) changes
//! show up in the app straight away instead of being overwritten by it.
//!
//! Changes are collected for a moment and sent to the page as one `vault-changed`
//! event. Paths are relative to the notes folder, like everywhere else.

use crate::vault::TRASH;
use notify_debouncer_full::notify::event::{AccessKind, EventKind, ModifyKind, RenameMode};
use notify_debouncer_full::notify::{Event, RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{new_debouncer, DebounceEventResult, Debouncer, RecommendedCache};
use serde::Serialize;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

pub const EVENT: &str = "vault-changed";

/// How long the folder must be quiet before changes are reported. Short enough to
/// feel live, long enough that an agent writing a file in pieces is seen once.
const QUIET: Duration = Duration::from_millis(150);

#[derive(Debug, Default, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    /// Notes and folders that were written, created or removed.
    pub paths: Vec<String>,
    /// Notes and folders renamed or moved inside the folder, as (from, to).
    pub renamed: Vec<(String, String)>,
    /// Something appeared, disappeared or moved, so the sidebar needs reloading.
    pub structure: bool,
    /// Something changed in the trash.
    pub trash: bool,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.renamed.is_empty() && !self.trash
    }
}

/// Where a changed path sits, as far as the app cares.
enum Place {
    /// A note or folder the app shows.
    Shown(String),
    Trash,
    /// The notes folder itself, `.git`, temp files and other hidden things.
    Ignored,
}

fn place(root: &Path, path: &Path) -> Place {
    let Ok(rel) = path.strip_prefix(root) else { return Place::Ignored };
    let parts: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(p) => Some(p.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    match parts.first() {
        None => Place::Ignored,
        Some(first) if first == TRASH => Place::Trash,
        _ if parts.iter().any(|p| p.starts_with('.') || p == "node_modules") => Place::Ignored,
        _ => Place::Shown(parts.join("/")),
    }
}

/// Boils a batch of file system events down to what the page needs to know.
pub fn summarize(root: &Path, events: &[Event]) -> Changes {
    let mut out = Changes::default();
    let touch = |out: &mut Changes, p: Place, structural: bool| match p {
        Place::Shown(rel) => {
            if !out.paths.contains(&rel) {
                out.paths.push(rel);
            }
            out.structure |= structural;
        }
        Place::Trash => out.trash = true,
        Place::Ignored => {}
    };
    for ev in events {
        match ev.kind {
            // Reads, and the "closed after writing" that follows a write already seen.
            EventKind::Access(AccessKind::Close(_)) | EventKind::Access(_) => {}
            EventKind::Modify(ModifyKind::Metadata(_)) => {}
            EventKind::Modify(ModifyKind::Data(_)) => {
                for p in &ev.paths {
                    touch(&mut out, place(root, p), false);
                }
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)) if ev.paths.len() == 2 => {
                match (place(root, &ev.paths[0]), place(root, &ev.paths[1])) {
                    (Place::Shown(from), Place::Shown(to)) => {
                        out.renamed.push((from, to));
                        out.structure = true;
                    }
                    // A temp file renamed over a note is how notes are saved (the app
                    // and many editors do it), so it counts as the note being written.
                    (from, to) => {
                        touch(&mut out, from, true);
                        touch(&mut out, to, true);
                    }
                }
            }
            // Created, removed, a rename seen from one side only, or something the
            // platform could not describe: report the paths and reload the sidebar.
            _ => {
                for p in &ev.paths {
                    touch(&mut out, place(root, p), true);
                }
            }
        }
    }
    out
}

pub type Watcher = Debouncer<RecommendedWatcher, RecommendedCache>;

/// Starts watching `root`. `send` gets each non-empty batch of changes. The watch
/// stops when the returned value is dropped.
pub fn start(root: PathBuf, send: impl Fn(Changes) + Send + 'static) -> Result<Watcher, String> {
    let base = root.clone();
    let mut debouncer = new_debouncer(QUIET, None, move |res: DebounceEventResult| match res {
        Ok(events) => {
            let events: Vec<Event> = events.into_iter().map(|e| e.event).collect();
            let changes = summarize(&base, &events);
            if !changes.is_empty() {
                send(changes);
            }
        }
        Err(errors) => {
            for e in errors {
                eprintln!("shadow notes: folder watch error: {e}");
            }
        }
    })
    .map_err(|e| e.to_string())?;
    debouncer.watch(&root, RecursiveMode::Recursive).map_err(|e| e.to_string())?;
    Ok(debouncer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify_debouncer_full::notify::event::{CreateKind, DataChange, RemoveKind};
    use std::sync::mpsc;

    fn ev(kind: EventKind, paths: &[&str]) -> Event {
        let mut e = Event::new(kind);
        for p in paths {
            e = e.add_path(PathBuf::from("/notes").join(p));
        }
        e
    }

    #[test]
    fn summarize_reports_notes_and_skips_hidden_things() {
        let root = Path::new("/notes");
        let c = summarize(
            root,
            &[
                ev(EventKind::Modify(ModifyKind::Data(DataChange::Content)), &["Ideas/a.md"]),
                ev(EventKind::Modify(ModifyKind::Data(DataChange::Content)), &["Ideas/a.md"]),
                ev(EventKind::Create(CreateKind::File), &[".git/index"]),
                ev(EventKind::Create(CreateKind::File), &["Ideas/.a.md.1f.shadow-tmp"]),
                ev(EventKind::Access(AccessKind::Close(notify_debouncer_full::notify::event::AccessMode::Write)), &["b.md"]),
            ],
        );
        assert_eq!(c.paths, ["Ideas/a.md"]);
        assert!(!c.structure, "a write alone does not reload the sidebar");
        assert!(!c.trash);
    }

    #[test]
    fn summarize_pairs_renames_and_treats_temp_file_swaps_as_writes() {
        let root = Path::new("/notes");
        let c = summarize(
            root,
            &[
                ev(EventKind::Modify(ModifyKind::Name(RenameMode::Both)), &["a.md", "Work/a.md"]),
                ev(EventKind::Modify(ModifyKind::Name(RenameMode::Both)), &[".b.md.9.shadow-tmp", "b.md"]),
                ev(EventKind::Modify(ModifyKind::Name(RenameMode::Both)), &["c.md", ".trash/c.md"]),
                ev(EventKind::Remove(RemoveKind::Folder), &["Old"]),
            ],
        );
        assert_eq!(c.renamed, [("a.md".to_string(), "Work/a.md".to_string())]);
        assert_eq!(c.paths, ["b.md", "c.md", "Old"]);
        assert!(c.structure && c.trash);
    }

    #[test]
    fn watching_sees_a_file_written_by_another_program() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (tx, rx) = mpsc::channel();
        let _w = start(root.clone(), move |c| {
            let _ = tx.send(c);
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(root.join("agent.md"), "hello").unwrap();
        let mut seen = Vec::new();
        while let Ok(c) = rx.recv_timeout(Duration::from_secs(3)) {
            seen.extend(c.paths);
            if seen.iter().any(|p| p == "agent.md") {
                return;
            }
        }
        panic!("no change reported, saw {seen:?}");
    }

    /// Collects what the watch reports until `done` is satisfied or time runs out.
    fn watch_until(root: &Path, act: impl FnOnce(), done: impl Fn(&Changes) -> bool) -> Changes {
        let (tx, rx) = mpsc::channel();
        let _w = start(root.to_path_buf(), move |c| {
            let _ = tx.send(c);
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        act();
        let mut all = Changes::default();
        while let Ok(c) = rx.recv_timeout(Duration::from_secs(3)) {
            all.paths.extend(c.paths);
            all.renamed.extend(c.renamed);
            all.structure |= c.structure;
            all.trash |= c.trash;
            if done(&all) {
                break;
            }
        }
        all
    }

    #[test]
    fn watching_pairs_a_move_into_another_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("Inbox")).unwrap();
        std::fs::create_dir_all(root.join("Reading")).unwrap();
        std::fs::write(root.join("Inbox/a.md"), "x").unwrap();
        let want = ("Inbox/a.md".to_string(), "Reading/a.md".to_string());
        let seen = watch_until(
            &root,
            || std::fs::rename(root.join("Inbox/a.md"), root.join("Reading/a.md")).unwrap(),
            |c| c.renamed.contains(&want),
        );
        assert!(seen.renamed.contains(&want), "saw {seen:?}");
        assert!(seen.structure);
    }

    #[test]
    fn watching_sees_an_agent_tidying_into_a_new_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let seen = watch_until(
            &root,
            || {
                std::fs::create_dir_all(root.join("Pricing")).unwrap();
                std::fs::write(root.join("Pricing/Summary.md"), "# Summary").unwrap();
                std::fs::write(root.join(".git-like-temp"), "ignored").unwrap();
            },
            |c| c.paths.iter().any(|p| p == "Pricing/Summary.md"),
        );
        // On Linux a file written the instant its folder appears can be missed
        // (the folder is not watched yet), so the folder alone may be reported.
        // Either way the page re-reads the folder and marks what is inside.
        assert!(seen.paths.iter().any(|p| p == "Pricing/Summary.md" || p == "Pricing"), "saw {seen:?}");
        assert!(seen.structure, "a new note reloads the sidebar");
        assert!(!seen.paths.iter().any(|p| p.starts_with('.')), "hidden files are not reported: {seen:?}");
    }
}
