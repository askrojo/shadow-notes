//! The starter note: one short note the app puts in a notes folder the person has
//! just picked, so Home isn't empty on the first start. Only when the folder is
//! empty: a folder that already holds notes (from a computer, from sync, from an
//! earlier install) is never touched.

use crate::storage::{Result, Storage};

/// The starter note's file name.
pub const NAME: &str = "Welcome to shadow notes.md";

/// What the starter note says.
pub const TEXT: &str = "# Welcome to shadow notes

Every note is a plain Markdown file in the folder you picked. Open them with any app, back them up anywhere, or point an agent at the folder.

- Tap **+** to start a note.
- Share text, links or pictures from any app to save them to **Inbox**.
- Pair your computer to keep both in step over Wi-Fi. No cloud, no account.

Delete this note whenever you like.
";

/// True if `dir` holds nothing the person would see: hidden entries such as
/// `.trash` or `.shadow-tmp` don't count.
pub fn is_empty(s: &dyn Storage, dir: &str) -> Result<bool> {
    Ok(s.list(dir)?.iter().all(|e| e.name.starts_with('.')))
}

/// Puts the starter note in the folder if it is empty. Returns the note's name if
/// it made one, None if the folder already had something in it.
pub fn ensure(s: &dyn Storage) -> Result<Option<String>> {
    if !is_empty(s, "")? {
        return Ok(None);
    }
    s.create_file("", NAME, TEXT.as_bytes()).map(Some)
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;
    use crate::storage::fs::FsStorage;

    fn folder() -> (tempfile::TempDir, FsStorage) {
        let dir = tempfile::tempdir().unwrap();
        let s = FsStorage::new(dir.path()).unwrap();
        (dir, s)
    }

    #[test]
    fn an_empty_folder_gets_the_starter_note() {
        let (_d, s) = folder();
        assert_eq!(ensure(&s).unwrap().as_deref(), Some(NAME));
        assert_eq!(s.read(NAME).unwrap(), TEXT.as_bytes());
        assert_eq!(s.list("").unwrap().len(), 1);
    }

    #[test]
    fn a_folder_with_notes_gets_nothing() {
        let (_d, s) = folder();
        s.create_file("", "Groceries.md", b"milk").unwrap();
        assert_eq!(ensure(&s).unwrap(), None);
        let names: Vec<_> = s.list("").unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, vec!["Groceries.md".to_string()]);
    }

    #[test]
    fn a_folder_with_only_a_subfolder_gets_nothing() {
        let (_d, s) = folder();
        s.create_dir("", "Work").unwrap();
        assert_eq!(ensure(&s).unwrap(), None);
    }

    #[test]
    fn hidden_entries_dont_count() {
        let (_d, s) = folder();
        s.create_dir("", ".trash").unwrap();
        assert_eq!(ensure(&s).unwrap().as_deref(), Some(NAME));
    }

    #[test]
    fn a_second_pick_of_the_same_folder_adds_nothing() {
        let (_d, s) = folder();
        ensure(&s).unwrap();
        assert_eq!(ensure(&s).unwrap(), None);
        assert_eq!(s.list("").unwrap().len(), 1);
    }
}
