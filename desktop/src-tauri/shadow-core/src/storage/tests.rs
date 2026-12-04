//! The contract suite on [`FsStorage`], one test per case:
//! `cargo test -p shadow-core storage::`

use super::contract::{Case, CASES};
use super::fs::FsStorage;

fn run(name: &str) {
    let case: Case = CASES
        .iter()
        .find(|(n, _)| *n == name)
        .expect("no such case")
        .1;
    let dir = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(dir.path()).unwrap();
    if let Err(e) = case(&storage) {
        panic!("{name}: {e}");
    }
}

macro_rules! cases {
    ($($name:ident),* $(,)?) => {
        $( #[test] fn $name() { run(stringify!($name)); } )*

        #[test]
        fn every_case_has_a_test() {
            let tested = [$(stringify!($name)),*];
            for (name, _) in CASES {
                assert!(tested.contains(name), "contract case {name} has no test here");
            }
        }
    };
}

cases!(
    storage_basics,
    interrupted_write_recovers_at_every_step,
    interrupted_recovery_recovers_too,
    recovery_runs_before_listing,
    duplicate_title_gets_2,
    reserved_names_are_rejected,
    case_insensitive_collisions_are_caught,
    file_names_from_titles,
    folder_delete_moves_its_notes_to_trash,
    purge_removes_items_older_than_30_days,
    restore_comes_back_as_2_when_the_name_is_taken,
);

#[test]
fn links_inside_the_folder_are_not_followed() {
    #[cfg(unix)]
    {
        use crate::storage::Storage;
        let outside = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let s = FsStorage::new(dir.path()).unwrap();
        s.create_file("", "secret-check.md", b"x").unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("Linked")).unwrap();
        assert!(s.list("Linked").is_err(), "listed through a link");
        assert!(
            s.create_file("Linked", "a.md", b"x").is_err(),
            "wrote through a link"
        );
        s.delete("Linked").unwrap();
        assert!(
            outside.path().exists(),
            "deleting the link deleted its target"
        );
    }
}
