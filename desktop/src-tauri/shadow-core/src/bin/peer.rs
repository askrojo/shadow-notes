//! A computer to sync with, without the Windows app: a notes folder, a pairing
//! code, and the same sync engine. The Android checks run it on the host and the
//! emulator pairs with it over the IP fallback (the host is 10.0.2.2 there; mDNS
//! can't cross the emulator's network).
//!
//!     cargo run -p shadow-core --bin peer -- --dir /tmp/peer [--port 47821] [--name "Test PC"]
//!
//! Prints, one per line, for scripts to read:
//!
//!     PAIR CODE K7Q4-M2XP
//!     PAIR TEXT shadownotes:pair?c=K7Q4M2XP&a=...&f=...
//!     PORT 47821
//!     PAIRED Pixel 7a
//!     SYNCED Pixel 7a
//!
//! It shows a new code whenever the last one is used or runs out, and keeps
//! running until stopped. What it remembers (its key, paired devices) goes in
//! `<dir>.state/`, next to the notes folder, never inside it.

// The peer runs on a computer; shadow-core still builds for Android (where
// FsStorage doesn't exist), so there the binary is an empty stub.
#[cfg(target_os = "android")]
fn main() {}

#[cfg(not(target_os = "android"))]
fn main() {
    host::main()
}

#[cfg(not(target_os = "android"))]
mod host {
    use shadow_core::storage::fs::FsStorage;
    use shadow_core::sync::{Engine, Event, Folder, Options, StoragePrivate, PORT};
    use std::io::Write;
    use std::sync::Arc;
    use std::time::Duration;

    fn arg(args: &[String], name: &str) -> Option<String> {
        args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
    }

    fn say(line: String) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }

    pub fn main() {
        let args: Vec<String> = std::env::args().collect();
        let Some(dir) = arg(&args, "--dir") else {
            eprintln!("usage: peer --dir <notes folder> [--port {PORT}] [--name <name>]");
            std::process::exit(2);
        };
        let port = arg(&args, "--port").and_then(|p| p.parse().ok()).unwrap_or(PORT);
        let dir = std::path::PathBuf::from(dir);
        let state = std::path::PathBuf::from(format!("{}.state", dir.display()));
        // Made through the Storage trait too (plan invariant 1: no file calls outside
        // storage/fs.rs): each folder inside its parent.
        for d in [&dir, &state] {
            let made = d.parent().zip(d.file_name()).ok_or_else(|| "not a folder path".to_string()).and_then(|(parent, name)| {
                let s = FsStorage::new(if parent.as_os_str().is_empty() { std::path::Path::new(".") } else { parent }).map_err(|e| e.to_string())?;
                shadow_core::storage::ensure_dirs(&s, &name.to_string_lossy()).map_err(|e| e.to_string())
            });
            if let Err(e) = made {
                eprintln!("peer: can't make {}: {e}", d.display());
                std::process::exit(1);
            }
        }
        let storage = FsStorage::new(&dir).expect("notes folder");
        if let Ok(done) = shadow_core::write::recover(&storage) {
            if !done.is_empty() {
                eprintln!("peer: finished {} interrupted saves", done.len());
            }
        }
        let private = StoragePrivate::new(FsStorage::new(&state).expect("state folder"));
        let engine = Engine::new(
            Box::new(private),
            Options { port, ..Options::default() },
            Box::new(|e| match e {
                Event::Paired(name) => say(format!("PAIRED {name}")),
                Event::Conflicts(n) => say(format!("CONFLICTS {n}")),
                Event::Changed => {}
            }),
        )
        .expect("sync engine");
        if let Some(name) = arg(&args, "--name") {
            let _ = engine.set_name(&name);
        }
        engine.set_folder(Some(Folder::new(Arc::new(storage), Arc::default())));
        engine.start();

        let mut shown = String::new();
        let mut synced = std::collections::HashMap::new();
        loop {
            let s = engine.status();
            match &s.pairing {
                Some(p) if p.code != shown => {
                    shown = p.code.clone();
                    say(format!("PORT {}", engine.port().unwrap_or(port)));
                    say(format!("PAIR CODE {}", p.code));
                    say(format!("PAIR TEXT {}", p.text));
                }
                Some(_) => {}
                None => match engine.pair_start() {
                    Ok(_) => continue,
                    Err(e) => eprintln!("peer: can't pair: {e}"),
                },
            }
            for p in &s.peers {
                if let Some(t) = p.last_sync {
                    if synced.insert(p.id.clone(), t) != Some(t) {
                        say(format!("SYNCED {}", p.name));
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}
