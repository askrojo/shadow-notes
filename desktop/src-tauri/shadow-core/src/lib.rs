//! shadow notes core.
//!
//! Every read and write of the notes folder goes through [`storage::Storage`], so the
//! same code runs on a normal file system ([`storage::fs::FsStorage`], Windows and
//! tests) and on Android, where the folder is one the person picked through the
//! Storage Access Framework and has no file paths.
//!
//! Start with [`notes::Notes::open`]: it finishes or undoes interrupted saves and
//! purges old trash before anything is listed.

pub mod home;
pub mod links;
pub mod names;
pub mod notes;
pub mod search;
pub mod share;
pub mod starter;
pub mod storage;
pub mod sync;
pub mod time;
pub mod trash;
pub mod write;

pub use notes::Notes;
pub use storage::{Entry, Error, Result, Storage};
