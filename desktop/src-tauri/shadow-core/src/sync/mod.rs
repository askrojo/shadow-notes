//! Wi-Fi sync: the notes folder kept the same on the person's own devices, copied
//! directly between them over the local network. No server and no account.
//!
//! The same engine runs in the Windows app (on the folder as plain files) and on
//! the phone (on the folder the person picked, through SafStorage), and in the
//! `peer` tool the Android checks sync against (`cargo run -p shadow-core --bin
//! peer -- --dir /tmp/peer`).
//!
//! - [`wire`]: the encrypted connection (Noise) and pairing by code.
//! - [`plan`]: what one sync has to do: copies, renames (plan C4), deletes and
//!   tombstones (C6), and which notes changed on both sides.
//! - [`merge`]: line-by-line merge of a note changed on both; failing that, a
//!   conflict copy (W3).
//! - [`files`]: the notes folder as sync sees it, through the `Storage` trait.
//!   `.trash/` and `.shadow-tmp/` are never synced.
//! - [`state`]: what sync remembers, in the app's private storage.
//! - [`engine`]: pairing, discovery (mDNS, with remembered and typed-in addresses
//!   as the fallback) and syncing.

pub mod engine;
pub mod files;
pub mod merge;
pub mod plan;
pub mod state;
pub mod wire;

pub use engine::{parse_pairing, sync_once, with_port, Engine, Event, Notify, Options, PairTarget, PairingInfo, PeerStatus, Report, Status, PORT};
pub use files::Folder;
pub use state::{MemPrivate, Private, StoragePrivate};

#[cfg(test)]
mod tests;
