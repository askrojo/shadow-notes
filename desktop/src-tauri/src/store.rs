//! The notes folder through shadow-core's `Storage` trait: on Android, the folder
//! the person picked (SafStorage over JNI), which has no file path the app may use.
//! Every read and write goes through the trait; saves follow plan C1 (shadow-core
//! `write`), deletes go to `.trash/` (shadow-core `trash`).
//!
//! It behaves like [`crate::vault::Vault`] towards the page (same commands, same
//! answers), so the page doesn't care which one it talks to. Tested on the
//! computer with `FsStorage`.

use crate::attachments;
use crate::folder::{Folder, Home};
use crate::vault::{decode, Entry, Hit, Kind, Result, Saved, Trashed, INBOX, MAX_NOTE_BYTES};
use shadow_core::home::{self, Index, Row};
use shadow_core::search::SearchIndex;
use shadow_core::storage::{ensure_dirs, join, split, Storage};
use shadow_core::time::Stamp;
use shadow_core::{names, trash, write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const FROM: &str = ".from";
/// How long a listing stays fresh enough for search (a search per keystroke
/// shouldn't list every folder again).
const LISTING_FRESH: std::time::Duration = std::time::Duration::from_secs(2);
const SKIPPED: [&str; 1] = ["node_modules"];

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// A path the page may use: inside the folder and not hidden.
fn visible(rel: &str) -> Result<()> {
    shadow_core::storage::check_path(rel).map_err(err)?;
    if rel.split('/').any(|p| p.starts_with('.')) {
        return Err(format!("hidden paths are not allowed: {rel}"));
    }
    Ok(())
}

fn note_path(rel: &str) -> Result<()> {
    visible(rel)?;
    if !home::is_note(rel) {
        return Err(format!("not a note: {rel}"));
    }
    Ok(())
}

/// Told when the previews Home shows have been read (so it can show them).
pub type Notify = Box<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct StoreFolder {
    inner: Arc<Inner>,
}

struct Inner {
    s: Arc<dyn Storage>,
    label: String,
    /// Held while the app saves a note, so the check for an outside change and the
    /// save happen as one step.
    write_lock: Arc<Mutex<()>>,
    index: Mutex<Index>,
    /// Where the index is kept between launches (app-private storage).
    index_file: Option<PathBuf>,
    filling: AtomicBool,
    /// Set by the first Home listing of this launch, which may come from the index.
    listed: AtomicBool,
    notify: Notify,
    /// Every note's text for search (plan M6), loaded on first use, and where it is
    /// kept between launches (app-private storage, next to the Home index).
    search: Mutex<Option<SearchIndex>>,
    search_file: Option<PathBuf>,
    /// The last full listing and when it was made, for search.
    rows: Mutex<Option<(std::time::Instant, Vec<Row>)>>,
    /// The search index is being filled in the background.
    warming: AtomicBool,
}

impl StoreFolder {
    /// The lock the app's saves take, for sync (shadow-core `sync::Folder`).
    pub fn lock_handle(&self) -> Arc<Mutex<()>> {
        self.inner.write_lock.clone()
    }

    /// Opens the folder: finishes or undoes interrupted saves and empties old trash
    /// first (plan C1: recovery runs before any listing), then loads the Home index.
    pub fn open(s: Arc<dyn Storage>, label: String, index_file: Option<PathBuf>, notify: Notify) -> Result<StoreFolder> {
        let t = std::time::Instant::now();
        let recovered = write::recover(s.as_ref()).map_err(err)?;
        if !recovered.is_empty() {
            eprintln!("shadow notes: finished {} interrupted save(s): {recovered:?}", recovered.len());
        }
        eprintln!("shadow notes: recovery took {} ms", t.elapsed().as_millis());
        // Emptying trash older than 30 days can wait: it isn't on the cold start's path.
        let purge = s.clone();
        let _ = std::thread::Builder::new().name("shadow-purge".into()).spawn(move || {
            if let Err(e) = trash::purge(purge.as_ref(), Stamp::now().ms) {
                eprintln!("shadow notes: could not empty old trash: {e}");
            }
        });
        let index = index_file
            .as_ref()
            .and_then(|f| std::fs::read(f).ok())
            .map(|b| Index::from_json(&b))
            .unwrap_or_default();
        Ok(StoreFolder {
            inner: Arc::new(Inner {
                s,
                label,
                write_lock: Arc::default(),
                index: Mutex::new(index),
                // Next to the Home index, named like it (home-index-<folder>.json).
                search_file: index_file.as_ref().map(|f| {
                    let name = f.file_name().map(|n| n.to_string_lossy().replace("home-index", "search-index")).unwrap_or_default();
                    f.with_file_name(if name.contains("search-index") { name } else { "search-index.json".into() })
                }),
                index_file,
                filling: AtomicBool::new(false),
                listed: AtomicBool::new(false),
                notify,
                search: Mutex::new(None),
                rows: Mutex::new(None),
                warming: AtomicBool::new(false),
            }),
        })
    }

    /// After a move from folder `old_parent` into `new_parent`, fixes the picture
    /// and file links of every note that moved (the Windows app's `after_move`):
    /// they are relative, so another folder depth breaks them.
    fn after_move(&self, old_parent: &str, new_parent: &str, to: &str) {
        if old_parent.split('/').filter(|p| !p.is_empty()).count() == new_parent.split('/').filter(|p| !p.is_empty()).count() {
            return;
        }
        let mut moved = Vec::new();
        if home::is_note(to) {
            moved.push(to.to_string());
        } else if let Ok(tree) = self.list_tree(to) {
            fn notes(t: &[Entry], out: &mut Vec<String>) {
                for e in t {
                    if e.kind == Kind::Note {
                        out.push(e.path.clone());
                    }
                    notes(&e.children, out);
                }
            }
            notes(&tree, &mut moved);
        }
        let was = join(old_parent, split(to).1);
        for note in moved {
            let old_note = format!("{was}{}", &note[to.len()..]);
            let (old_dir, new_dir) = (split(&old_note).0, split(&note).0);
            let Ok(text) = self.read_text(&note) else { continue };
            if let Some(fixed) = shadow_core::links::rebase(&text, old_dir, new_dir) {
                let _ = write::save(self.s(), &note, fixed.as_bytes());
            }
        }
    }

    fn s(&self) -> &dyn Storage {
        self.inner.s.as_ref()
    }

    fn list_tree(&self, dir: &str) -> Result<Vec<Entry>> {
        let mut out = Vec::new();
        for e in self.s().list(dir).map_err(err)? {
            if e.name.starts_with('.') || SKIPPED.contains(&e.name.as_str()) {
                continue;
            }
            let path = join(dir, &e.name);
            if e.is_dir {
                out.push(Entry { children: self.list_tree(&path)?, path, name: e.name, kind: Kind::Folder });
            } else if home::is_note(&e.name) {
                out.push(Entry { path, name: e.name, kind: Kind::Note, children: Vec::new() });
            }
        }
        out.sort_by(|a, b| (a.kind != Kind::Folder, a.name.to_lowercase()).cmp(&(b.kind != Kind::Folder, b.name.to_lowercase())));
        Ok(out)
    }

    fn read_text(&self, rel: &str) -> Result<String> {
        let e = self.s().stat(rel).map_err(err)?.ok_or_else(|| format!("not found: {rel}"))?;
        if e.size > MAX_NOTE_BYTES {
            return Err(format!(
                "this note is too big to open here ({:.1} MB); open it in another editor",
                e.size as f64 / 1_048_576.0
            ));
        }
        decode(&self.s().read(rel).map_err(err)?)
    }

    fn names_in(&self, dir: &str) -> Result<Vec<String>> {
        Ok(self.s().list(dir).map_err(err)?.into_iter().map(|e| e.name).collect())
    }

    fn need_dir(&self, dir: &str) -> Result<()> {
        visible(dir)?;
        match self.s().stat(dir).map_err(err)? {
            Some(e) if e.is_dir => Ok(()),
            _ => Err(format!("no such folder: {dir}")),
        }
    }

    /// Every note, from a listing at most [`LISTING_FRESH`] old.
    fn rows(&self) -> Result<Vec<Row>> {
        if let Some((at, rows)) = &*self.inner.rows.lock().unwrap_or_else(|e| e.into_inner()) {
            if at.elapsed() < LISTING_FRESH {
                return Ok(rows.clone());
            }
        }
        let listing = self.scan_and_keep().map_err(err)?;
        self.inner.fresh(&listing.notes);
        Ok(listing.notes)
    }

    /// Fills the search index on a thread of its own, a few seconds after Home is
    /// up, so the first search needn't read every note.
    fn warm_search(&self, rows: Vec<Row>) {
        if self.inner.warming.swap(true, Ordering::SeqCst) {
            return;
        }
        let inner = self.inner.clone();
        let spawned = std::thread::Builder::new().name("shadow-search".into()).spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(3));
            if let Err(e) = inner.with_search(&rows, |_| ()) {
                eprintln!("shadow notes: search index not filled: {e}");
            }
            inner.warming.store(false, Ordering::SeqCst);
        });
        if spawned.is_err() {
            self.inner.warming.store(false, Ordering::SeqCst);
        }
    }

    /// Lists the folder for Home, and saves the index at once if the listing found
    /// a note gone or folders changed: the next cold start shows Home from it, and
    /// a deleted note still at the top would push every row down when the live
    /// list lands (new and changed notes are saved once their previews are read).
    fn scan_and_keep(&self) -> shadow_core::storage::Result<home::Listing> {
        let (listing, changed) = {
            let mut index = self.inner.index.lock().unwrap_or_else(|e| e.into_inner());
            let listing = index.scan(self.s())?;
            let changed = index.take_changed() && Index::stale(&listing).is_empty();
            (listing, changed)
        };
        if changed {
            self.inner.save_index();
        }
        Ok(listing)
    }

    /// The rescan after a cold start showed `shown`: reads what is new and tells the
    /// page when Home differs.
    fn rescan(&self, shown: &home::Listing) {
        let t = std::time::Instant::now();
        let listing = match self.scan_and_keep() {
            Ok(l) => l,
            Err(e) => {
                eprintln!("shadow notes: Home rescan failed: {e}");
                return;
            }
        };
        self.inner.fresh(&listing.notes);
        self.warm_search(listing.notes.clone());
        let same = Index::same(shown, &listing);
        eprintln!(
            "shadow notes: Home rescanned {} notes in {} ms ({})",
            listing.notes.len(),
            t.elapsed().as_millis(),
            if same { "unchanged" } else { "changed" }
        );
        if !same {
            self.fill_later(Index::stale(&listing));
            (self.inner.notify)();
        }
    }

    /// Reads the notes Home has no preview for yet, newest first, on a thread of its
    /// own; saves the index and tells the page when done (and every 200 notes).
    fn fill_later(&self, stale: Vec<Row>) {
        if stale.is_empty() || self.inner.filling.swap(true, Ordering::SeqCst) {
            return;
        }
        let inner = self.inner.clone();
        let spawned = std::thread::Builder::new().name("shadow-previews".into()).spawn(move || {
            let mut done = 0;
            for row in &stale {
                // Read without holding the index, so Home can rescan meanwhile.
                let p = home::read_preview(inner.s.as_ref(), row).unwrap_or_default();
                inner.index.lock().unwrap_or_else(|e| e.into_inner()).remember(row, p);
                done += 1;
                if done % 200 == 0 {
                    inner.save_index();
                    (inner.notify)();
                }
            }
            inner.save_index();
            inner.filling.store(false, Ordering::SeqCst);
            (inner.notify)();
        });
        if spawned.is_err() {
            self.inner.filling.store(false, Ordering::SeqCst);
        }
    }
}

impl Inner {
    /// Remembers a full listing for search.
    fn fresh(&self, rows: &[Row]) {
        *self.rows.lock().unwrap_or_else(|e| e.into_inner()) = Some((std::time::Instant::now(), rows.to_vec()));
    }

    /// The app changed the folder: the next search lists it again.
    fn changed(&self) {
        *self.rows.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Brings the search index up to date with `rows` (reading new and changed
    /// notes), saves it if anything changed, and runs `then` on it.
    fn with_search<T>(&self, rows: &[Row], then: impl FnOnce(&SearchIndex) -> T) -> Result<T> {
        let mut guard = self.search.lock().unwrap_or_else(|e| e.into_inner());
        let index = guard.get_or_insert_with(|| {
            self.search_file
                .as_ref()
                .and_then(|f| std::fs::read(f).ok())
                .map(|b| SearchIndex::from_json(&b))
                .unwrap_or_default()
        });
        let t = std::time::Instant::now();
        let u = index.update(self.s.as_ref(), rows).map_err(err)?;
        if u.changed() {
            eprintln!(
                "shadow notes: search index: read {}, renamed {}, forgot {} in {} ms ({} notes)",
                u.read,
                u.renamed,
                u.forgotten,
                t.elapsed().as_millis(),
                index.len()
            );
            if let Some(f) = &self.search_file {
                let tmp = f.with_extension("tmp");
                if std::fs::write(&tmp, index.to_json()).and_then(|_| std::fs::rename(&tmp, f)).is_err() {
                    eprintln!("shadow notes: could not save the search index");
                }
            }
        }
        Ok(then(index))
    }

    fn save_index(&self) {
        let Some(f) = &self.index_file else { return };
        let json = self.index.lock().unwrap_or_else(|e| e.into_inner()).to_json();
        let tmp = f.with_extension("tmp");
        if std::fs::write(&tmp, json).and_then(|_| std::fs::rename(&tmp, f)).is_err() {
            eprintln!("shadow notes: could not save the Home index");
        }
    }
}

impl Folder for StoreFolder {
    fn info(&self) -> String {
        self.inner.label.clone()
    }

    fn tree(&self) -> Result<Vec<Entry>> {
        self.list_tree("")
    }

    fn read_note(&self, rel: &str) -> Result<String> {
        note_path(rel)?;
        self.read_text(rel)
    }

    fn note_modified(&self, rel: &str) -> Result<u64> {
        note_path(rel)?;
        let e = self.s().stat(rel).map_err(err)?.ok_or_else(|| format!("not found: {rel}"))?;
        Ok(e.modified_ms.max(0) as u64)
    }

    fn write_note(&self, rel: &str, content: &str, expected: Option<&str>) -> Result<Saved> {
        self.inner.changed();
        note_path(rel)?;
        let _guard = self.inner.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(expected) = expected {
            // A missing file is written again: the edits on screen are the only copy.
            if self.s().stat(rel).map_err(err)?.is_some() {
                let disk = self.read_text(rel)?;
                if disk != expected {
                    return Ok(Saved::Conflict { disk });
                }
            }
        }
        write::save(self.s(), rel, content.as_bytes()).map_err(err)?;
        Ok(Saved::Saved)
    }

    fn trash_copy(&self, rel: &str, content: &str) -> Result<()> {
        note_path(rel)?;
        let s = self.s();
        ensure_dirs(s, trash::TRASH).map_err(err)?;
        let mut stamp = Stamp::now().ms;
        let slot = loop {
            let name = stamp.to_string();
            if s.stat(&join(trash::TRASH, &name)).map_err(err)?.is_none() {
                break join(trash::TRASH, &s.create_dir(trash::TRASH, &name).map_err(err)?);
            }
            stamp += 1;
        };
        let (dir, name) = split(rel);
        s.create_file(&slot, FROM, dir.as_bytes()).map_err(err)?;
        s.create_file(&slot, name, content.as_bytes()).map_err(err)?;
        Ok(())
    }

    fn create_note(&self, folder: &str, title: &str) -> Result<String> {
        self.inner.changed();
        self.need_dir(folder)?;
        let now = Stamp::now();
        let taken = self.names_in(folder)?;
        let stem = names::stem_for_title(title, names::NOTE_EXT, now);
        let name = names::unique_name(taken.iter().map(String::as_str), &stem, names::NOTE_EXT);
        let got = self.s().create_file(folder, &name, b"").map_err(err)?;
        Ok(join(folder, &got))
    }

    fn create_folder(&self, parent: &str, name: &str) -> Result<String> {
        self.inner.changed();
        self.need_dir(parent)?;
        let stem = names::stem_for_title(name, "", Stamp::now());
        let taken = self.names_in(parent)?;
        let name = names::unique_name(taken.iter().map(String::as_str), &stem, "");
        let got = self.s().create_dir(parent, &name).map_err(err)?;
        Ok(join(parent, &got))
    }

    fn rename(&self, rel: &str, new_name: &str) -> Result<String> {
        self.inner.changed();
        visible(rel)?;
        if rel.is_empty() {
            return Err("cannot rename the notes folder".into());
        }
        let e = self.s().stat(rel).map_err(err)?.ok_or_else(|| format!("not found: {rel}"))?;
        let ext = if e.is_dir { "" } else { names::NOTE_EXT };
        let typed = if !e.is_dir && home::is_note(new_name) { &new_name[..new_name.len() - 3] } else { new_name };
        let stem = names::stem_for_title(typed, ext, Stamp::now());
        if stem.starts_with("Untitled ") && typed.trim().is_empty() {
            return Err("name is empty".into());
        }
        let name = format!("{stem}{ext}");
        let (dir, old) = split(rel);
        if name == old {
            return Ok(rel.to_string());
        }
        if self.names_in(dir)?.iter().any(|n| names::same_name(n, &name) && !names::same_name(n, old)) {
            return Err(format!("\"{name}\" already exists"));
        }
        let got = self.s().rename(rel, &name).map_err(err)?;
        Ok(join(dir, &got))
    }

    fn move_to(&self, rel: &str, folder: &str) -> Result<String> {
        self.inner.changed();
        visible(rel)?;
        if rel.is_empty() {
            return Err("cannot move the notes folder".into());
        }
        self.need_dir(folder)?;
        if folder == rel || folder.starts_with(&format!("{rel}/")) {
            return Err("cannot move a folder into itself".into());
        }
        if self.s().stat(rel).map_err(err)?.is_none() {
            return Err(format!("not found: {rel}"));
        }
        let (dir, name) = split(rel);
        if dir == folder {
            return Ok(rel.to_string());
        }
        if self.names_in(folder)?.iter().any(|n| names::same_name(n, name)) {
            return Err(format!("\"{name}\" already exists there"));
        }
        let to = self.s().move_to(rel, folder).map_err(err)?;
        self.after_move(dir, folder, &to);
        Ok(to)
    }

    /// Every word in the title or the text, from the search index (plan M6): brought
    /// up to date first against a listing at most 2 s old, so outside changes and
    /// renames show.
    fn search(&self, query: &str, limit: usize) -> Result<Vec<Hit>> {
        let rows = self.rows()?;
        let found = self.inner.with_search(&rows, |i| i.query(query, limit))?;
        Ok(found.into_iter().map(Hit::found).collect())
    }

    fn delete(&self, rel: &str) -> Result<()> {
        self.inner.changed();
        visible(rel)?;
        if rel.is_empty() {
            return Err("cannot delete the notes folder".into());
        }
        if names::is_inbox(rel) && self.s().stat(rel).ok().flatten().is_some_and(|e| e.is_dir) {
            return Err(names::INBOX_STAYS.into());
        }
        trash::trash(self.s(), rel, Stamp::now().ms).map(|_| ()).map_err(err)
    }

    fn trash(&self) -> Result<Vec<Trashed>> {
        Ok(trash::list(self.s())
            .map_err(err)?
            .into_iter()
            .map(|t| Trashed::new(t.id, t.original, t.is_dir, t.deleted_ms.max(0) as u64))
            .collect())
    }

    fn restore(&self, id: &str) -> Result<String> {
        self.inner.changed();
        trash::restore(self.s(), id).map_err(err)
    }

    fn delete_forever(&self, id: &str) -> Result<()> {
        trash::delete_forever(self.s(), id).map_err(err)
    }

    fn empty_trash(&self) -> Result<()> {
        trash::empty(self.s()).map_err(err)
    }

    fn discard(&self, rel: &str) -> Result<bool> {
        self.inner.changed();
        visible(rel)?;
        if rel.is_empty() || rel.eq_ignore_ascii_case(INBOX) {
            return Ok(false);
        }
        let Some(e) = self.s().stat(rel).map_err(err)? else { return Ok(false) };
        if e.is_dir {
            if !self.s().list(rel).map_err(err)?.is_empty() {
                return Ok(false);
            }
        } else if !home::is_note(rel) || !self.read_text(rel)?.trim().is_empty() {
            return Ok(false);
        }
        self.s().delete(rel).map_err(err)?;
        Ok(true)
    }

    fn home(&self) -> Result<Home> {
        let t = std::time::Instant::now();
        // A cold start shows the last Home from the index at once (no storage
        // call), rescans on a thread of its own and tells the page if anything changed.
        if !self.inner.listed.swap(true, Ordering::SeqCst) {
            let snap = self.inner.index.lock().unwrap_or_else(|e| e.into_inner()).snapshot();
            if let Some(snap) = snap {
                eprintln!("shadow notes: Home from the saved index: {} notes in {} ms; rescanning", snap.notes.len(), t.elapsed().as_millis());
                let me = self.clone();
                let shown = snap.clone();
                let spawned = std::thread::Builder::new().name("shadow-rescan".into()).spawn(move || me.rescan(&shown));
                if spawned.is_ok() {
                    return Ok(Home { notes: snap.notes, folders: snap.folders });
                }
            }
        }
        let listing = self.scan_and_keep().map_err(err)?;
        let stale = Index::stale(&listing);
        eprintln!(
            "shadow notes: Home listed {} notes in {} folders in {} ms ({} without a preview yet)",
            listing.notes.len(),
            listing.folders.len(),
            t.elapsed().as_millis(),
            stale.len()
        );
        self.fill_later(stale);
        self.inner.fresh(&listing.notes);
        self.warm_search(listing.notes.clone());
        Ok(Home { notes: listing.notes, folders: listing.folders })
    }

    fn save_attachment(&self, name: &str, bytes: &[u8]) -> Result<String> {
        if bytes.len() > attachments::MAX_ATTACHMENT_BYTES {
            return Err(format!("\"{name}\" is over {} MB, so it was not added", attachments::MAX_ATTACHMENT_BYTES / 1024 / 1024));
        }
        let name = crate::vault::clean_name(name).unwrap_or_else(|| "Attachment".into());
        let folder = attachments::folder_now();
        ensure_dirs(self.s(), &folder).map_err(err)?;
        let (base, ext) = match name.rfind('.') {
            Some(i) if i > 0 => (&name[..i], &name[i..]),
            _ => (name.as_str(), ""),
        };
        // Never over another file: a free name, and the provider's answer is the name it got.
        let taken = self.names_in(&folder)?;
        let free = names::unique_name(taken.iter().map(String::as_str), base, ext);
        let got = self.s().create_file(&folder, &free, bytes).map_err(err)?;
        Ok(join(&folder, &got))
    }

    fn find_attachment(&self, note: &str, target: &str) -> Result<Option<attachments::Found>> {
        let found = |rel: String, size: u64, moved: bool| attachments::Found { path: String::new(), pdf: attachments::named_pdf(&rel), rel, size, moved };
        if let Some(rel) = attachments::join_link(attachments::parent_of(note), target) {
            if visible(&rel).is_ok() {
                if let Some(e) = self.s().stat(&rel).map_err(err)? {
                    if !e.is_dir {
                        return Ok(Some(found(rel, e.size, false)));
                    }
                }
            }
        } else {
            return Ok(None);
        }
        // A broken link (the note was moved, say): a file of that name under Attachments, two levels deep.
        let decoded = attachments::decode_target(target);
        let name = decoded.rsplit('/').next().unwrap_or("");
        if name.is_empty() || name.starts_with('.') {
            return Ok(None);
        }
        let Some(top) = self.s().stat(attachments::ATTACHMENTS).map_err(err)? else { return Ok(None) };
        if !top.is_dir {
            return Ok(None);
        }
        let mut dirs = vec![attachments::ATTACHMENTS.to_string()];
        for depth in 0..3 {
            let mut next = Vec::new();
            for dir in &dirs {
                for e in self.s().list(dir).map_err(err)? {
                    if e.name.starts_with('.') {
                        continue;
                    }
                    let path = join(dir, &e.name);
                    if e.is_dir {
                        next.push(path);
                    } else if names::same_name(&e.name, name) {
                        return Ok(Some(found(path, e.size, true)));
                    }
                }
            }
            if depth == 2 {
                break;
            }
            dirs = next;
        }
        Ok(None)
    }

    fn read_file(&self, rel: &str) -> Result<Vec<u8>> {
        visible(rel)?;
        if rel.is_empty() {
            return Err("not a file".into());
        }
        self.s().read(rel).map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shadow_core::storage::fs::FsStorage;
    use std::sync::atomic::AtomicUsize;

    fn folder() -> (tempfile::TempDir, StoreFolder, Arc<AtomicUsize>) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("notes")).unwrap();
        let s = Arc::new(FsStorage::new(dir.path().join("notes")).unwrap());
        let told = Arc::new(AtomicUsize::new(0));
        let t = told.clone();
        let f = StoreFolder::open(
            s,
            "test".into(),
            Some(dir.path().join("index.json")),
            Box::new(move || {
                t.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .unwrap();
        (dir, f, told)
    }

    fn wait_for_previews(f: &StoreFolder) {
        for _ in 0..200 {
            if !f.inner.filling.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("previews never finished");
    }

    #[test]
    fn pictures_go_to_attachments_by_month_and_are_found_and_read() {
        let (_d, f, _) = folder();
        f.create_folder("", "Inbox").unwrap();
        let note = f.create_note("Inbox", "Trip").unwrap();
        let png = b"\x89PNG\r\n\x1a\nfake";
        let rel = f.save_attachment("photo.png", png).unwrap();
        let month = attachments::folder_now();
        assert_eq!(rel, format!("{month}/photo.png"));
        // A second one with the same name gets a free name, never over the first.
        let rel2 = f.save_attachment("photo.png", b"other").unwrap();
        assert_eq!(rel2, format!("{month}/photo (2).png"));
        assert_eq!(f.read_file(&rel).unwrap(), png);
        // As the note links it, from Inbox/.
        let link = attachments::link_to("Inbox", &rel);
        assert_eq!(link, format!("../{month}/photo.png"));
        let found = f.find_attachment(&note, &link).unwrap().unwrap();
        assert_eq!((found.rel.as_str(), found.moved, found.size), (rel.as_str(), false, png.len() as u64));
        // A broken link is found by the file's name.
        let moved = f.find_attachment(&note, "old/place/photo.png").unwrap().unwrap();
        assert!(moved.moved);
        assert!(f.find_attachment(&note, "https://example.com/x.png").unwrap().is_none());
        assert!(f.find_attachment(&note, "missing.png").unwrap().is_none());
        // Never from hidden folders.
        assert!(f.read_file(".trash/x.png").is_err());
        assert!(f.read_file("../x.png").is_err());
    }

    #[test]
    fn notes_round_trip_like_the_vault() {
        let (_d, f, _) = folder();
        f.create_folder("", "Inbox").unwrap();
        let p = f.create_note("Inbox", "Groceries").unwrap();
        assert_eq!(p, "Inbox/Groceries.md");
        assert_eq!(f.create_note("Inbox", "groceries").unwrap(), "Inbox/groceries (2).md");
        assert_eq!(f.write_note(&p, "# Groceries\nMilk", Some("")).unwrap(), Saved::Saved);
        assert_eq!(f.read_note(&p).unwrap(), "# Groceries\nMilk");
        // Somebody else changed it: nothing is written, their text comes back.
        assert_eq!(
            f.write_note(&p, "mine", Some("old")).unwrap(),
            Saved::Conflict { disk: "# Groceries\nMilk".into() }
        );
        let q = f.rename(&p, "Shopping").unwrap();
        assert_eq!(q, "Inbox/Shopping.md");
        assert!(f.rename("Inbox/groceries (2).md", "shopping").is_err(), "names are compared ignoring case");
        let w = f.create_folder("", "Work").unwrap();
        assert_eq!(f.create_folder("", "work").unwrap(), "work (2)");
        let moved = f.move_to(&q, &w).unwrap();
        assert_eq!(moved, "Work/Shopping.md");
        assert!(f.move_to("Work", "Work").is_err());
        let tree = f.tree().unwrap();
        let names: Vec<&str> = tree.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Inbox", "Work", "work (2)"]);
        assert!(f.read_note(".trash/x.md").is_err());
        assert!(f.read_note("../x.md").is_err());
        assert_eq!(f.search("milk", 10).unwrap()[0].path, "Work/Shopping.md");
    }

    #[test]
    fn moving_to_another_depth_keeps_picture_links_working() {
        let (_d, f, _) = folder();
        f.create_folder("", "Inbox").unwrap();
        let w = f.create_folder("", "Work").unwrap();
        let deep = f.create_folder(&w, "Deep").unwrap();
        let p = f.create_note("Inbox", "Snap").unwrap();
        f.write_note(&p, "![a](<../Attachments/2026-12/a b.png>)\n", None).unwrap();
        let q = f.move_to(&p, &w).unwrap();
        assert_eq!(f.read_note(&q).unwrap(), "![a](<../Attachments/2026-12/a b.png>)\n", "same depth: untouched");
        let r = f.move_to(&q, &deep).unwrap();
        assert_eq!(f.read_note(&r).unwrap(), "![a](<../../Attachments/2026-12/a b.png>)\n");
        // A folder moving down a level takes its notes' links with it.
        let x = f.create_folder("", "Trip").unwrap();
        let n = f.create_note(&x, "Day 1").unwrap();
        f.write_note(&n, "![p](../Attachments/2026-12/p.png)", None).unwrap();
        let moved = f.move_to(&x, &w).unwrap();
        assert_eq!(moved, "Work/Trip");
        assert_eq!(f.read_note("Work/Trip/Day 1.md").unwrap(), "![p](../../Attachments/2026-12/p.png)");
    }

    #[test]
    fn delete_to_trash_restore_and_folder_delete() {
        let (_d, f, _) = folder();
        f.create_folder("", "Work").unwrap();
        let a = f.create_note("Work", "a").unwrap();
        f.write_note(&a, "text", None).unwrap();
        let b = f.create_note("", "b").unwrap();
        f.delete(&b).unwrap();
        let t = f.trash().unwrap();
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].original, "b.md");
        assert_eq!(f.restore(&t[0].id).unwrap(), "b.md");
        // A folder goes to the Trash with its notes, and comes back with them.
        f.delete("Work").unwrap();
        assert!(f.home().unwrap().notes.iter().all(|r| !r.path.starts_with("Work/")));
        let t = f.trash().unwrap();
        assert_eq!((t[0].original.as_str(), t[0].kind.clone()), ("Work", Kind::Folder));
        f.restore(&t[0].id).unwrap();
        assert_eq!(f.read_note("Work/a.md").unwrap(), "text");
        f.delete(&a).unwrap();
        f.empty_trash().unwrap();
        assert!(f.trash().unwrap().is_empty());
    }

    #[test]
    fn discard_keeps_what_has_content() {
        let (_d, f, _) = folder();
        f.create_folder("", "Inbox").unwrap();
        let n = f.create_note("", "Untitled").unwrap();
        assert!(f.discard(&n).unwrap());
        let n = f.create_note("", "Kept").unwrap();
        f.write_note(&n, "words", None).unwrap();
        assert!(!f.discard(&n).unwrap());
        assert!(!f.discard("Inbox").unwrap());
        let d = f.create_folder("", "New folder").unwrap();
        assert!(f.discard(&d).unwrap());
    }

    #[test]
    fn inbox_cannot_be_deleted_but_what_is_in_it_can() {
        let (_d, f, _) = folder();
        f.create_folder("", "Inbox").unwrap();
        let n = f.create_note("Inbox", "Saved page").unwrap();
        assert_eq!(f.delete("Inbox").unwrap_err(), "Inbox can't be deleted");
        assert!(f.trash().unwrap().is_empty());
        f.delete(&n).unwrap();
        f.create_folder("", "Work").unwrap();
        f.create_folder("Work", "Inbox").unwrap();
        f.delete("Work/Inbox").unwrap();
    }

    #[test]
    fn home_fills_previews_later_and_remembers_them() {
        let (dir, f, told) = folder();
        f.create_folder("", "Work").unwrap();
        for i in 0..5 {
            let p = f.create_note("Work", &format!("Note {i}")).unwrap();
            f.write_note(&p, &format!("# Note {i}\nline {i}"), None).unwrap();
        }
        let h = f.home().unwrap();
        assert_eq!(h.notes.len(), 5);
        assert_eq!(h.folders, ["Work"]);
        wait_for_previews(&f);
        assert!(told.load(Ordering::SeqCst) >= 1, "the page is told");
        let h = f.home().unwrap();
        assert!(h.notes.iter().all(|r| r.preview.as_deref().is_some_and(|p| p.starts_with("line "))));
        // A restart: previews come from the saved index straight away.
        drop(f);
        // A note added while the app was closed: the first listing (from the index)
        // lacks it, the rescan behind it finds it and tells the page.
        std::fs::write(dir.path().join("notes/Work/Outside.md"), "from an agent").unwrap();
        let s = Arc::new(FsStorage::new(dir.path().join("notes")).unwrap());
        let told = Arc::new(AtomicUsize::new(0));
        let t2 = told.clone();
        let f = StoreFolder::open(s, "t".into(), Some(dir.path().join("index.json")), Box::new(move || {
            t2.fetch_add(1, Ordering::SeqCst);
        }))
        .unwrap();
        let h = f.home().unwrap();
        assert_eq!(h.notes.len(), 5);
        assert!(h.notes.iter().all(|r| r.preview.is_some()));
        for _ in 0..200 {
            if told.load(Ordering::SeqCst) > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(told.load(Ordering::SeqCst) > 0, "the rescan tells the page");
        wait_for_previews(&f);
        let h = f.home().unwrap();
        assert_eq!(h.notes.len(), 6);
    }

    #[test]
    fn the_next_start_does_not_show_a_deleted_note() {
        let (dir, f, _) = folder();
        f.create_folder("", "Work").unwrap();
        let mut paths = vec![];
        for i in 0..3 {
            let p = f.create_note("Work", &format!("Note {i}")).unwrap();
            f.write_note(&p, &format!("# Note {i}\nline {i}"), None).unwrap();
            paths.push(p);
        }
        f.home().unwrap();
        wait_for_previews(&f);
        // Gone to the Trash; Home lists again (nothing left to read, so no preview
        // pass saves the index): the saved index must drop it all the same.
        f.delete(&paths[2]).unwrap();
        assert_eq!(f.home().unwrap().notes.len(), 2);
        drop(f);
        let s = Arc::new(FsStorage::new(dir.path().join("notes")).unwrap());
        let f = StoreFolder::open(s, "t".into(), Some(dir.path().join("index.json")), Box::new(|| ())).unwrap();
        let first = f.home().unwrap();
        assert_eq!(first.notes.len(), 2, "the cold start's Home from the index");
        assert!(first.notes.iter().all(|r| r.path != paths[2]));
    }

    #[test]
    fn search_follows_saves_renames_and_outside_changes() {
        let (dir, f, _) = folder();
        f.create_folder("", "Work").unwrap();
        let a = f.create_note("Work", "Client call").unwrap();
        f.write_note(&a, "Move launch to Friday", None).unwrap();
        let b = f.create_note("", "Groceries").unwrap();
        f.write_note(&b, "Milk and eggs", None).unwrap();
        let hits = f.search("launch", 50).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].path.as_str(), hits[0].snippet.as_str()), ("Work/Client call.md", "Move launch to Friday"));
        assert!(hits[0].modified.is_some());
        // The app's own save shows at once (no waiting for the listing to go stale).
        f.write_note(&b, "Milk and saffron", Some("Milk and eggs")).unwrap();
        assert_eq!(f.search("saffron", 50).unwrap()[0].path, "Groceries.md");
        assert!(f.search("eggs", 50).unwrap().is_empty());
        // A rename through the app.
        let r = f.rename(&a, "Ramme site call").unwrap();
        let paths = |q: &str| f.search(q, 50).unwrap().into_iter().map(|h| h.path).collect::<Vec<_>>();
        assert_eq!(paths("friday"), [r.clone()]);
        assert_eq!(paths("ramme"), [r.clone()]);
        // Another app writes a note while the app runs: found once the listing is
        // older than 2 s (or at once after the app's next change).
        std::fs::write(dir.path().join("notes/Work/From agent.md"), "Written by an agent: saffron rice").unwrap();
        std::thread::sleep(LISTING_FRESH + std::time::Duration::from_millis(100));
        // Both match; which is newer can tie on a coarse clock, so order isn't checked.
        let mut both = paths("saffron");
        both.sort();
        assert_eq!(both, ["Groceries.md", "Work/From agent.md"]);
        // Deleted notes go from the results.
        f.delete("Groceries.md").unwrap();
        assert_eq!(paths("saffron"), ["Work/From agent.md"]);
        // Kept between launches, next to the Home index.
        drop(f);
        assert!(dir.path().join("search-index.json").exists());
    }

    #[test]
    fn interrupted_save_is_recovered_on_open() {
        let dir = tempfile::tempdir().unwrap();
        let s = FsStorage::new(dir.path()).unwrap();
        s.create_file("", "a.md", b"old").unwrap();
        // A save that stopped after the temporary copy and its target mark were written.
        ensure_dirs(&s, ".shadow-tmp/x").unwrap();
        s.create_file(".shadow-tmp/x", "a.md", b"new").unwrap();
        s.create_file(".shadow-tmp/x", ".target", b"a.md\nshadow-save-complete\n").unwrap();
        s.delete("a.md").unwrap();
        let f = StoreFolder::open(Arc::new(s), "t".into(), None, Box::new(|| {})).unwrap();
        assert_eq!(f.read_note("a.md").unwrap(), "new");
    }
}
