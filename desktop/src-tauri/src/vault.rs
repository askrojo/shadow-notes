//! The Shadow folder ("vault"): every note is a `.md` file in one folder on disk.
//!
//! All paths that cross the IPC boundary are relative to the vault root, use `/`
//! as the separator, and are checked so they can never point outside the vault
//! or into hidden folders such as `.git` or `.trash`.

use serde::Serialize;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

pub const INBOX: &str = "Inbox";
pub const TRASH: &str = ".trash";
const FROM: &str = ".from";

/// Notes bigger than this are not opened or searched: the editor would grind to a
/// halt, and a note that size is almost certainly not one somebody typed.
pub const MAX_NOTE_BYTES: u64 = 5 * 1024 * 1024;

/// Folders that are never notes and can hold many thousands of entries, for
/// example when an agent runs `npm install` inside the notes folder.
pub(crate) const SKIPPED_FOLDERS: [&str; 1] = ["node_modules"];

pub(crate) const AGENTS_MD: &str = include_str!("../templates/AGENTS.md");
pub(crate) const CLAUDE_MD: &str = include_str!("../templates/CLAUDE.md");

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Folder,
    Note,
}

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub kind: Kind,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Entry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    #[serde(skip)]
    rank: u8,
    pub path: String,
    pub title: String,
    /// The first line of the note that mentions the first search word.
    pub snippet: String,
    /// When the note last changed (ms since 1970), where the search knows it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified: Option<i64>,
}

impl Hit {
    pub(crate) fn new(rank: u8, path: String, title: String, snippet: String) -> Self {
        Self { rank, path, title, snippet, modified: None }
    }
    /// A match from shadow-core's search index (already in order).
    pub(crate) fn found(f: shadow_core::search::Found) -> Self {
        Self { rank: u8::from(!f.in_title), path: f.path, title: f.title, snippet: f.snippet, modified: Some(f.modified) }
    }
}

pub type Result<T> = std::result::Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

pub struct Vault {
    root: PathBuf,
    /// The notes folder with links and short names resolved, for containment checks.
    real_root: Option<PathBuf>,
    /// Held while the app writes a note, so its check for changes made on disk
    /// and its own write happen as one step.
    write_lock: Arc<Mutex<()>>,
}

/// What happened when the app tried to save a note.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Saved {
    Saved,
    /// The file on disk was changed by something else since the app last read it,
    /// so nothing was written. `disk` is what the file holds now.
    Conflict { disk: String },
}

impl Vault {
    /// Opens the vault at `root`, creating it (with Inbox, AGENTS.md and CLAUDE.md)
    /// if it does not exist yet. Existing files are never overwritten.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(root.join(INBOX)).map_err(err)?;
        for (name, body) in [("AGENTS.md", AGENTS_MD), ("CLAUDE.md", CLAUDE_MD)] {
            let p = root.join(name);
            if !p.exists() {
                fs::write(&p, body).map_err(err)?;
            }
        }
        let real_root = root.canonicalize().ok();
        Ok(Self { root, real_root, write_lock: Arc::default() })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The lock the app's own saves take, for sync (shadow-core `sync::Folder`).
    pub fn lock_handle(&self) -> Arc<Mutex<()>> {
        self.write_lock.clone()
    }

    /// Turns a vault-relative path into an absolute one, refusing anything that
    /// could escape the vault or touch a hidden entry.
    pub fn resolve(&self, rel: &str) -> Result<PathBuf> {
        let rel = rel.replace('\\', "/");
        let mut out = self.root.clone();
        for comp in Path::new(&rel).components() {
            match comp {
                Component::Normal(part) => {
                    let s = part.to_string_lossy();
                    if s.starts_with('.') {
                        return Err(format!("hidden paths are not allowed: {rel}"));
                    }
                    // Blocks drive letters ("C:") and NTFS alternate data streams.
                    if s.contains(':') {
                        return Err(format!("path must stay inside the notes folder: {rel}"));
                    }
                    out.push(part);
                }
                Component::CurDir => {}
                _ => return Err(format!("path must stay inside the notes folder: {rel}")),
            }
        }
        self.check_real(&out, &rel)?;
        Ok(out)
    }

    /// The name checks above only see the path as written. A link or junction inside
    /// the folder (made by an agent, a sync tool or a downloaded archive) could still
    /// lead outside it, and on Windows a short name such as `GIT~1` can stand for a
    /// hidden folder. So the part of the path that exists is resolved on disk and
    /// must still be inside the notes folder and not hidden.
    fn check_real(&self, path: &Path, rel: &str) -> Result<()> {
        let outside = || format!("path must stay inside the notes folder: {rel}");
        let mut probe = path.to_path_buf();
        while fs::symlink_metadata(&probe).is_err() {
            if !probe.pop() || !probe.starts_with(&self.root) {
                return Err(outside());
            }
        }
        // A dangling link has no target to check; refuse it rather than write through it.
        let real = probe.canonicalize().map_err(|_| outside())?;
        let root = match &self.real_root {
            Some(r) => r.clone(),
            None => self.root.canonicalize().map_err(err)?,
        };
        let inner = real.strip_prefix(&root).map_err(|_| outside())?;
        if inner.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')) {
            return Err(format!("hidden paths are not allowed: {rel}"));
        }
        Ok(())
    }

    fn resolve_note(&self, rel: &str) -> Result<PathBuf> {
        if !rel.to_lowercase().ends_with(".md") {
            return Err(format!("not a note: {rel}"));
        }
        self.resolve(rel)
    }

    pub(crate) fn rel_of(&self, abs: &Path) -> String {
        abs.strip_prefix(&self.root)
            .unwrap_or(abs)
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    }

    /// Folders and `.md` notes, folders first, sorted by name. Hidden entries are skipped.
    pub fn tree(&self) -> Result<Vec<Entry>> {
        self.read_dir(&self.root)
    }

    fn read_dir(&self, dir: &Path) -> Result<Vec<Entry>> {
        let mut out = Vec::new();
        for item in fs::read_dir(dir).map_err(err)? {
            let item = item.map_err(err)?;
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || SKIPPED_FOLDERS.contains(&name.as_str()) {
                continue;
            }
            let path = item.path();
            // Not followed: links (and junctions on Windows) are left out of the tree.
            let ft = item.file_type().map_err(err)?;
            if ft.is_dir() {
                out.push(Entry {
                    children: self.read_dir(&path)?,
                    path: self.rel_of(&path),
                    name,
                    kind: Kind::Folder,
                });
            } else if ft.is_file() && name.to_lowercase().ends_with(".md") {
                out.push(Entry {
                    path: self.rel_of(&path),
                    name,
                    kind: Kind::Note,
                    children: Vec::new(),
                });
            }
        }
        out.sort_by(|a, b| {
            (a.kind != Kind::Folder, a.name.to_lowercase())
                .cmp(&(b.kind != Kind::Folder, b.name.to_lowercase()))
        });
        Ok(out)
    }

    pub fn read_note(&self, rel: &str) -> Result<String> {
        read_text(&self.resolve_note(rel)?)
    }

    /// When a note was last written, in milliseconds since 1970.
    pub fn note_modified(&self, rel: &str) -> Result<u64> {
        let meta = fs::metadata(self.resolve_note(rel)?).map_err(|e| e.to_string())?;
        let at = meta.modified().map_err(|e| e.to_string())?;
        Ok(at.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0))
    }

    /// Saves a note. With `expected`, the note is only written if the file still
    /// holds exactly that text (what the app last read or wrote); if an agent
    /// changed it in the meantime nothing is written and its text comes back, so
    /// the app can merge instead of overwriting the agent's work.
    pub fn write_note(&self, rel: &str, content: &str, expected: Option<&str>) -> Result<Saved> {
        let path = self.resolve_note(rel)?;
        let _guard = self.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(expected) = expected {
            // A missing file is written again: the edits on screen are the only copy.
            if path.exists() {
                let disk = read_text(&path)?;
                if disk != expected {
                    return Ok(Saved::Conflict { disk });
                }
            }
        }
        write_atomic(&path, content)?;
        Ok(Saved::Saved)
    }

    /// Puts a copy of some text in the trash as if `rel` had been deleted with that
    /// text in it, so a version replaced while sorting out a clash can be restored.
    pub fn trash_copy(&self, rel: &str, content: &str) -> Result<()> {
        let path = self.resolve_note(rel)?;
        let slot = self.trash_slot()?;
        let parent = path.parent().map(|p| self.rel_of(p)).unwrap_or_default();
        fs::write(slot.join(FROM), &parent).map_err(err)?;
        write_atomic(&slot.join(path.file_name().unwrap()), content)
    }

    /// The `.trash` folder. If it is a link or junction (an agent, a sync tool or an
    /// unpacked archive could leave one), it is refused: notes moved there would
    /// leave the notes folder, and deleting from the trash would delete whatever it
    /// points at.
    pub(crate) fn trash_root(&self) -> Result<PathBuf> {
        let dir = self.root.join(TRASH);
        match fs::symlink_metadata(&dir) {
            Ok(m) if !m.file_type().is_dir() => Err(format!(
                "the {TRASH} item in the notes folder is not a normal folder; move it away so the Trash can work"
            )),
            _ => Ok(dir),
        }
    }

    /// A new, empty `.trash/<milliseconds>` folder.
    pub(crate) fn trash_slot(&self) -> Result<PathBuf> {
        let trash = self.trash_root()?;
        let mut stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        loop {
            let slot = trash.join(stamp.to_string());
            fs::create_dir_all(&trash).map_err(err)?;
            match fs::create_dir(&slot) {
                Ok(()) => return Ok(slot),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => stamp += 1,
                Err(e) => return Err(err(e)),
            }
        }
    }

    /// Creates an empty note in `folder` ("" is the vault root) and returns its path.
    pub fn create_note(&self, folder: &str, title: &str) -> Result<String> {
        let dir = self.resolve(folder)?;
        if !dir.is_dir() {
            return Err(format!("no such folder: {folder}"));
        }
        let base = clean_name(title).unwrap_or_else(|| "Untitled".into());
        let path = unique(&dir, &base, ".md");
        fs::write(&path, "").map_err(err)?;
        Ok(self.rel_of(&path))
    }

    pub fn create_folder(&self, parent: &str, name: &str) -> Result<String> {
        let dir = self.resolve(parent)?;
        if !dir.is_dir() {
            return Err(format!("no such folder: {parent}"));
        }
        let base = clean_name(name).unwrap_or_else(|| "New folder".into());
        let path = unique(&dir, &base, "");
        fs::create_dir(&path).map_err(err)?;
        Ok(self.rel_of(&path))
    }

    /// Renames a note or folder in place. Notes keep their `.md` extension.
    pub fn rename(&self, rel: &str, new_name: &str) -> Result<String> {
        let from = self.resolve(rel)?;
        if from == self.root {
            return Err("cannot rename the notes folder".into());
        }
        if !from.exists() {
            return Err(format!("not found: {rel}"));
        }
        let mut name = clean_name(new_name).ok_or("name is empty")?;
        if from.is_file() && !name.to_lowercase().ends_with(".md") {
            name.push_str(".md");
        }
        let to = from.parent().unwrap().join(&name);
        if to == from {
            return Ok(rel.to_string());
        }
        // A case-only rename on Windows reports the target as existing; allow it.
        let same_ignoring_case = to.to_string_lossy().to_lowercase() == from.to_string_lossy().to_lowercase();
        if to.exists() && !same_ignoring_case {
            return Err(format!("\"{name}\" already exists"));
        }
        fs::rename(&from, &to).map_err(err)?;
        Ok(self.rel_of(&to))
    }

    /// Moves a note or folder into another folder ("" is the top of the vault),
    /// keeping its name. Refuses to overwrite or to move a folder into itself.
    pub fn move_to(&self, rel: &str, folder: &str) -> Result<String> {
        let from = self.resolve(rel)?;
        let dir = self.resolve(folder)?;
        if from == self.root {
            return Err("cannot move the notes folder".into());
        }
        if !from.exists() {
            return Err(format!("not found: {rel}"));
        }
        if !dir.is_dir() {
            return Err(format!("no such folder: {folder}"));
        }
        if dir.starts_with(&from) {
            return Err("cannot move a folder into itself".into());
        }
        let name = from.file_name().unwrap();
        let to = dir.join(name);
        if to == from {
            return Ok(self.rel_of(&from));
        }
        if to.exists() {
            return Err(format!(
                "\"{}\" already exists there",
                name.to_string_lossy()
            ));
        }
        fs::rename(&from, &to).map_err(err)?;
        let (from_rel, to_rel) = (self.rel_of(&from), self.rel_of(&to));
        // Links from these notes to their screenshots and files are relative, so a
        // move to another folder depth needs them rewritten.
        crate::attachments::after_move(self, &from_rel, &to_rel);
        Ok(to_rel)
    }

    /// Finds notes whose name or text contains every word of `query` (any case).
    /// Name matches come first. An empty query lists all notes by name.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Hit>> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut notes = Vec::new();
        collect_notes(&self.tree()?, &mut notes);
        let mut hits = Vec::new();
        for path in notes {
            let title = path.rsplit('/').next().unwrap_or(&path).trim_end_matches(".md").to_string();
            let path_lc = path.to_lowercase();
            // The agent instruction files go after real notes.
            let base = if matches!(path_lc.as_str(), "agents.md" | "claude.md") { 2 } else { 0 };
            if words.iter().all(|w| path_lc.contains(w)) {
                hits.push(Hit::new(base, path, title, String::new()));
                continue;
            }
            let Ok(text) = read_text(&self.root.join(&path)) else { continue };
            let text_lc = text.to_lowercase();
            if words.iter().all(|w| path_lc.contains(w) || text_lc.contains(w)) {
                let snippet = snippet_around(&text, &words[0]);
                hits.push(Hit::new(base + 1, path, title, snippet));
            }
        }
        hits.sort_by_key(|h| (h.rank, h.title.to_lowercase()));
        hits.truncate(limit);
        Ok(hits)
    }

    /// Removes a note that has nothing written in it, or a folder with nothing in it,
    /// for the app's clean-up of new notes and folders left untouched. Anything with
    /// content is kept, and `false` says so.
    pub fn discard(&self, rel: &str) -> Result<bool> {
        let path = self.resolve(rel)?;
        if path == self.root || path.to_string_lossy().to_lowercase() == self.root.join(INBOX).to_string_lossy().to_lowercase() {
            return Ok(false);
        }
        if path.is_file() {
            if !rel.to_lowercase().ends_with(".md") || !fs::read_to_string(&path).map_err(err)?.trim().is_empty() {
                return Ok(false);
            }
            fs::remove_file(&path).map_err(err)?;
            return Ok(true);
        }
        if path.is_dir() {
            if fs::read_dir(&path).map_err(err)?.next().is_some() {
                return Ok(false);
            }
            fs::remove_dir(&path).map_err(err)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Moves a note or folder into `.trash/<time>/<its name>`, with the folder it came
    /// from written in `.trash/<time>/.from`, so it can be restored to where it was.
    pub fn delete(&self, rel: &str) -> Result<()> {
        let from = self.resolve(rel)?;
        if from == self.root {
            return Err("cannot delete the notes folder".into());
        }
        if !from.exists() {
            return Err(format!("not found: {rel}"));
        }
        if from.is_dir() && from.parent() == Some(self.root.as_path()) && shadow_core::names::is_inbox(&self.rel_of(&from)) {
            return Err(shadow_core::names::INBOX_STAYS.into());
        }
        let slot = self.trash_slot()?;
        let parent = from.parent().map(|p| self.rel_of(p)).unwrap_or_default();
        fs::write(slot.join(FROM), &parent).map_err(err)?;
        // Screenshots and files only these notes use go to the trash with them.
        crate::attachments::stash(self, &from, &slot);
        fs::rename(&from, slot.join(from.file_name().unwrap())).map_err(err)
    }

    /// Everything in the trash, newest first.
    pub fn trash(&self) -> Result<Vec<Trashed>> {
        let mut out = Vec::new();
        let Ok(dir) = self.trash_root() else { return Ok(out) };
        let Ok(items) = fs::read_dir(&dir) else { return Ok(out) };
        for item in items.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            let path = item.path();
            // Links are never listed (nor restored or deleted through): they could
            // point at anything on the computer. Emptying the trash removes them.
            let Ok(ft) = item.file_type() else { continue };
            if ft.is_symlink() || name.starts_with('.') {
                continue;
            }
            match name.parse::<u64>() {
                // Current layout: .trash/<millis>/<name>, plus .from holding its old folder.
                Ok(stamp) if ft.is_dir() => {
                    let parent = fs::read_to_string(path.join(FROM)).unwrap_or_default();
                    for inner in fs::read_dir(&path).map_err(err)?.flatten() {
                        let n = inner.file_name().to_string_lossy().into_owned();
                        let Ok(ift) = inner.file_type() else { continue };
                        if n.starts_with('.') || ift.is_symlink() {
                            continue;
                        }
                        let orig = if parent.trim().is_empty() { n.clone() } else { format!("{}/{n}", parent.trim()) };
                        out.push(Trashed::new(format!("{name}/{n}"), orig, ift.is_dir(), stamp));
                    }
                }
                // Older layout: .trash/<millis> <name>
                _ => {
                    let (stamp, orig) = match name.split_once(' ') {
                        Some((n, rest)) if n.parse::<u64>().is_ok() => (n.parse().unwrap(), rest.to_string()),
                        _ => (0, name.clone()),
                    };
                    out.push(Trashed::new(name, orig, ft.is_dir(), stamp));
                }
            }
        }
        out.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at).then(a.original.cmp(&b.original)));
        Ok(out)
    }

    /// A trash item's path on disk. Every folder on the way to it must be a real
    /// folder inside the trash, not a link, so restoring or deleting it can only
    /// ever move or delete something that is in the trash. The item itself may be a
    /// link: moving or deleting a link moves or deletes only the link.
    fn resolve_trash(&self, id: &str) -> Result<PathBuf> {
        let missing = || format!("not in the trash: {id}");
        let mut out = self.trash_root()?;
        let mut parts = 0;
        for comp in Path::new(id).components() {
            match comp {
                Component::Normal(p) if !p.to_string_lossy().contains(':') && !p.to_string_lossy().starts_with('.') => {
                    if !fs::symlink_metadata(&out).map(|m| m.is_dir()).unwrap_or(false) {
                        return Err(missing());
                    }
                    out.push(p);
                    parts += 1;
                }
                _ => return Err(missing()),
            }
        }
        if parts == 0 || fs::symlink_metadata(&out).is_err() {
            return Err(missing());
        }
        Ok(out)
    }

    /// Puts a trashed note or folder back where it was. If that name is taken by now,
    /// it gets a number ("Note 2"). Returns where it ended up.
    pub fn restore(&self, id: &str) -> Result<String> {
        let from = self.resolve_trash(id)?;
        let item = self.trash()?.into_iter().find(|t| t.id == id).ok_or(format!("not in the trash: {id}"))?;
        // A paired phone drops its Trash copy: the note comes back there by sync.
        self.note_cleared(&[id.to_string()]);
        let target = self.resolve(&item.original)?;
        // An item whose old place is the notes folder itself (a hand-made ".from"
        // or name) would otherwise be put next to the notes folder, outside it.
        if target == self.root {
            return Err(format!("cannot restore {id}: it has no name"));
        }
        let dir = target.parent().unwrap().to_path_buf();
        fs::create_dir_all(&dir).map_err(err)?;
        let name = target.file_name().unwrap().to_string_lossy().into_owned();
        let to = if target.exists() {
            let (base, ext) = match name.rfind('.') {
                Some(i) if from.is_file() => (&name[..i], &name[i..]),
                _ => (name.as_str(), ""),
            };
            unique(&dir, base, ext)
        } else {
            target
        };
        fs::rename(&from, &to).map_err(err)?;
        if let Some(slot) = from.parent().filter(|s| s.parent() == Some(&self.root.join(TRASH))) {
            crate::attachments::unstash(self, slot);
        }
        self.prune_trash();
        Ok(self.rel_of(&to))
    }

    /// Deletes one trashed item for good.
    pub fn delete_forever(&self, id: &str) -> Result<()> {
        let p = self.resolve_trash(id)?;
        self.note_cleared(&[id.to_string()]);
        remove_entry(&p)?;
        // Its attachments go with it once nothing else is left in its slot.
        if let Some(slot) = p.parent().filter(|s| s.parent() == Some(&self.root.join(TRASH))) {
            let visible = fs::read_dir(slot)
                .map(|items| items.flatten().any(|i| !i.file_name().to_string_lossy().starts_with('.')))
                .unwrap_or(true);
            if !visible {
                let _ = fs::remove_dir_all(slot);
            }
        }
        self.prune_trash();
        Ok(())
    }

    pub fn empty_trash(&self) -> Result<()> {
        let dir = self.root.join(TRASH);
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.file_type().is_dir() => {
                let ids: Vec<String> = self.trash()?.into_iter().map(|t| t.id).collect();
                self.note_cleared(&ids);
                // Everything but the list of what was cleared, which sync hands to the phone.
                for item in fs::read_dir(&dir).map_err(err)?.flatten() {
                    if item.file_name() != shadow_core::trash::CLEARED {
                        remove_entry(&item.path())?;
                    }
                }
            }
            Ok(_) => remove_entry(&dir)?,
            Err(_) => {}
        }
        Ok(())
    }

    /// Notes that these trash items are leaving the Trash for good (or being
    /// restored), so a paired phone removes its copies at the next sync.
    /// (On Android the notes are reached through the picked folder, store.rs, whose
    /// Trash is shadow-core's own and notes this itself.)
    #[cfg(not(target_os = "android"))]
    fn note_cleared(&self, ids: &[String]) {
        // Only items this app lists itself: never anything reached through a link.
        let listed: Vec<String> = self.trash().map(|t| t.into_iter().map(|t| t.id).filter(|id| ids.contains(id)).collect()).unwrap_or_default();
        if listed.is_empty() {
            return;
        }
        let ids = &listed[..];
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        let done = shadow_core::storage::fs::FsStorage::new(&self.root).and_then(|s| shadow_core::trash::note_cleared(&s, ids, now));
        if let Err(e) = done {
            eprintln!("shadow notes: couldn't note what left the Trash: {e}");
        }
    }

    #[cfg(target_os = "android")]
    fn note_cleared(&self, _ids: &[String]) {}

    /// Removes folders in the trash that are left empty after a restore.
    fn prune_trash(&self) {
        fn prune(dir: &Path) -> bool {
            let Ok(items) = fs::read_dir(dir) else { return false };
            let mut empty = true;
            for item in items.flatten() {
                let p = item.path();
                if item.file_name() == FROM {
                    continue;
                }
                // Only real folders are looked into; a link is never followed.
                let real_dir = item.file_type().map(|t| t.is_dir()).unwrap_or(false);
                if !(real_dir && prune(&p) && fs::remove_dir(&p).is_ok()) {
                    empty = false;
                }
            }
            if empty {
                let _ = fs::remove_file(dir.join(FROM));
            }
            empty
        }
        if let Ok(trash) = self.trash_root() {
            prune(&trash);
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trashed {
    /// Path inside `.trash`, used to restore or delete it.
    pub id: String,
    /// Where it was before it was deleted.
    pub original: String,
    pub kind: Kind,
    /// Milliseconds since 1970, or 0 if unknown.
    pub deleted_at: u64,
}

impl Trashed {
    pub(crate) fn new(id: String, original: String, is_dir: bool, deleted_at: u64) -> Self {
        let kind = if is_dir { Kind::Folder } else { Kind::Note };
        Self { id, original, kind, deleted_at }
    }
}

/// Deletes a file, or a folder with everything in it. A link or junction is removed
/// itself, and what it points at is left alone.
fn remove_entry(path: &Path) -> Result<()> {
    let ft = fs::symlink_metadata(path).map_err(err)?.file_type();
    if ft.is_symlink() {
        // On Windows a link to a folder, and a junction, are removed like folders.
        fs::remove_file(path).or_else(|_| fs::remove_dir(path)).map_err(err)
    } else if ft.is_dir() {
        fs::remove_dir_all(path).map_err(err)
    } else {
        fs::remove_file(path).map_err(err)
    }
}

/// Reads a note as text. Files saved by Windows tools may start with a byte order
/// mark or be UTF-16 (PowerShell 5 writes that); both are read. Anything else that
/// is not UTF-8 is refused rather than opened with characters lost, since saving
/// it again would destroy them.
pub fn read_text(path: &Path) -> Result<String> {
    let size = fs::metadata(path).map_err(err)?.len();
    if size > MAX_NOTE_BYTES {
        return Err(format!(
            "this note is too big to open here ({:.1} MB); open it in another editor",
            size as f64 / 1_048_576.0
        ));
    }
    decode(&fs::read(path).map_err(err)?)
}

pub(crate) fn decode(bytes: &[u8]) -> Result<String> {
    let utf16 = |be: bool| {
        let units = bytes[2..]
            .chunks(2)
            .map(|c| if c.len() < 2 { 0xFFFD } else if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) });
        char::decode_utf16(units)
            .collect::<std::result::Result<String, _>>()
            .map_err(|_| "this note is not valid UTF-16 text".to_string())
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).map_err(|_| not_utf8()),
        [0xFF, 0xFE, ..] => utf16(false),
        [0xFE, 0xFF, ..] => utf16(true),
        _ => String::from_utf8(bytes.to_vec()).map_err(|_| not_utf8()),
    }
}

fn not_utf8() -> String {
    "this note is not UTF-8 text, so it is not opened (saving it would change its characters)".into()
}

/// Writes a file atomically (temp file, then rename) so a crash or an agent reading
/// at the same moment never sees half a file. The temp file gets a fresh name and is
/// created only if nothing is there, so a planted link cannot redirect the write.
pub(crate) fn write_atomic(path: &Path, content: impl AsRef<[u8]>) -> Result<()> {
    let content = content.as_ref();
    let dir = path.parent().ok_or("note has no folder")?;
    fs::create_dir_all(dir).map_err(err)?;
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    let name = path.file_name().unwrap().to_string_lossy();
    for n in 0..100u32 {
        let tmp = dir.join(format!(".{name}.{:x}.shadow-tmp", nanos.wrapping_add(n)));
        let mut f = match fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(err(e)),
        };
        let write = || -> io::Result<()> {
            f.write_all(content)?;
            f.sync_all()?;
            drop(f);
            fs::rename(&tmp, path)
        };
        return write().map_err(|e| {
            let _ = fs::remove_file(&tmp);
            err(e)
        });
    }
    Err("could not create a temporary file next to the note".into())
}

pub(crate) fn collect_notes(entries: &[Entry], out: &mut Vec<String>) {
    for e in entries {
        match e.kind {
            Kind::Note => out.push(e.path.clone()),
            Kind::Folder => collect_notes(&e.children, out),
        }
    }
}

pub(crate) fn snippet_around(text: &str, word: &str) -> String {
    let line = text
        .lines()
        .find(|l| l.to_lowercase().contains(word))
        .unwrap_or("")
        .trim()
        .trim_start_matches(['#', '-', '*', '>', ' '])
        .trim_start_matches("[ ] ")
        .trim_start_matches("[x] ");
    let mut out: String = line.chars().take(140).collect();
    if line.chars().count() > 140 {
        out.push('…');
    }
    out
}

/// Makes a user-typed name safe as a Windows file name. Returns None if nothing is left.
pub fn clean_name(raw: &str) -> Option<String> {
    let mut s: String = raw
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    s = s.trim().trim_start_matches('.').trim_end_matches(['.', ' ']).to_string();
    if s.is_empty() {
        return None;
    }
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        s.insert(0, '_');
    }
    Some(s.chars().take(120).collect())
}

pub(crate) fn unique(dir: &Path, base: &str, ext: &str) -> PathBuf {
    let base = base
        .strip_suffix(ext)
        .filter(|_| !ext.is_empty())
        .unwrap_or(base);
    let mut candidate = dir.join(format!("{base}{ext}"));
    let mut n = 2;
    while candidate.exists() {
        candidate = dir.join(format!("{base} {n}{ext}"));
        n += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path().join("Shadow")).unwrap();
        (dir, v)
    }

    #[test]
    fn open_creates_inbox_and_agent_files_without_overwriting() {
        let (_d, v) = vault();
        assert!(v.root().join("Inbox").is_dir());
        assert!(v.root().join("AGENTS.md").is_file());
        fs::write(v.root().join("CLAUDE.md"), "mine").unwrap();
        let v = Vault::open(v.root().to_path_buf()).unwrap();
        assert_eq!(fs::read_to_string(v.root().join("CLAUDE.md")).unwrap(), "mine");
    }

    #[test]
    fn discard_removes_only_untouched_notes_and_folders() {
        let (_d, v) = vault();
        let empty = v.create_note("", "Untitled").unwrap();
        v.write_note(&empty, "  \n", None).unwrap();
        let written = v.create_note("", "Untitled").unwrap();
        v.write_note(&written, "hello\n", None).unwrap();
        let folder = v.create_folder("", "New folder").unwrap();
        let full = v.create_folder("", "New folder").unwrap();
        v.create_note(&full, "Untitled").unwrap();

        assert!(v.discard(&empty).unwrap());
        assert!(!v.root().join(&empty).exists());
        assert!(!v.discard(&written).unwrap());
        assert!(v.discard(&folder).unwrap());
        assert!(!v.root().join(&folder).exists());
        assert!(!v.discard(&full).unwrap(), "a folder with a note in it stays");
        assert!(!v.discard("Inbox").unwrap(), "Inbox stays even when empty");
        assert!(!v.discard("./inbox").unwrap(), "however it is written");
        assert!(!v.discard("missing.md").unwrap());
        assert!(v.discard("../x").is_err());
    }

    #[test]
    fn refuses_paths_outside_the_vault_or_hidden() {
        let (_d, v) = vault();
        for bad in ["../x.md", "/etc/passwd.md", "a/../../x.md", ".git/config.md", ".trash/x.md", "C:\\x.md"] {
            assert!(v.write_note(bad, "x", None).is_err(), "{bad} should be refused");
        }
        assert!(v.read_note("AGENTS").is_err(), "non-.md must be refused");
    }

    #[test]
    fn write_read_roundtrip_is_atomic() {
        let (_d, v) = vault();
        v.write_note("Ideas/pricing.md", "# Pricing\n\n- one\n", None).unwrap();
        assert_eq!(v.read_note("Ideas/pricing.md").unwrap(), "# Pricing\n\n- one\n");
        v.write_note("Ideas/pricing.md", "short", None).unwrap();
        assert_eq!(v.read_note("Ideas/pricing.md").unwrap(), "short");
        let leftovers: Vec<_> = fs::read_dir(v.root().join("Ideas")).unwrap().collect();
        assert_eq!(leftovers.len(), 1, "temp file must not be left behind");
    }

    #[test]
    fn tree_lists_folders_first_and_skips_hidden_and_non_md() {
        let (_d, v) = vault();
        v.write_note("b.md", "", None).unwrap();
        v.write_note("A note.md", "", None).unwrap();
        fs::write(v.root().join("image.png"), "").unwrap();
        fs::create_dir(v.root().join(".git")).unwrap();
        let t = v.tree().unwrap();
        let names: Vec<_> = t.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Inbox", "A note.md", "AGENTS.md", "b.md", "CLAUDE.md"]);
    }

    #[test]
    fn create_note_picks_unique_names() {
        let (_d, v) = vault();
        assert_eq!(v.create_note("", "").unwrap(), "Untitled.md");
        assert_eq!(v.create_note("", "Untitled").unwrap(), "Untitled 2.md");
        assert_eq!(v.create_note("Inbox", "a/b?").unwrap(), "Inbox/a-b-.md");
        assert!(v.create_note("Missing", "x").is_err());
    }

    #[test]
    fn rename_keeps_extension_and_refuses_clobber() {
        let (_d, v) = vault();
        let a = v.create_note("", "a").unwrap();
        v.create_note("", "b").unwrap();
        assert!(v.rename(&a, "b").is_err());
        assert_eq!(v.rename(&a, "c").unwrap(), "c.md");
        let f = v.create_folder("", "Work").unwrap();
        assert_eq!(v.rename(&f, "Projects").unwrap(), "Projects");
        assert!(v.rename("", "x").is_err());
    }

    #[test]
    fn delete_then_restore_puts_it_back() {
        let (_d, v) = vault();
        v.write_note("Ideas/Deep/gone.md", "keep me", None).unwrap();
        v.delete("Ideas/Deep/gone.md").unwrap();
        assert!(!v.root().join("Ideas/Deep/gone.md").exists());
        let t = v.trash().unwrap();
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].original, "Ideas/Deep/gone.md");
        assert_eq!(t[0].kind, Kind::Note);
        assert!(v.tree().unwrap().iter().all(|e| e.name != ".trash"), "trash stays hidden from the tree");
        // Its folder was deleted meanwhile: restore recreates it.
        v.delete("Ideas").unwrap();
        let note = v.trash().unwrap().into_iter().find(|x| x.original == "Ideas/Deep/gone.md").unwrap();
        assert_eq!(v.restore(&note.id).unwrap(), "Ideas/Deep/gone.md");
        assert_eq!(v.read_note("Ideas/Deep/gone.md").unwrap(), "keep me");
        assert!(v.delete("").is_err());
    }

    #[test]
    fn inbox_cannot_be_deleted_but_what_is_in_it_can() {
        let (_d, v) = vault();
        v.write_note("Inbox/Saved page.md", "x", None).unwrap();
        v.write_note("Inbox/Later/deep.md", "y", None).unwrap();
        for p in ["Inbox", "Inbox/"] {
            assert_eq!(v.delete(p).unwrap_err(), "Inbox can't be deleted", "{p}");
        }
        assert!(v.root().join("Inbox/Saved page.md").exists());
        v.delete("Inbox/Saved page.md").unwrap();
        v.delete("Inbox/Later").unwrap();
        // A folder named Inbox further down is an ordinary folder, and so is a note named Inbox.
        v.write_note("Work/Inbox/a.md", "a", None).unwrap();
        v.delete("Work/Inbox").unwrap();
        v.write_note("Inbox.md", "note", None).unwrap();
        v.delete("Inbox.md").unwrap();
        assert!(v.root().join("Inbox").is_dir());
    }

    #[test]
    fn restore_does_not_overwrite_and_folders_come_back_whole() {
        let (_d, v) = vault();
        v.write_note("a.md", "old", None).unwrap();
        v.delete("a.md").unwrap();
        v.write_note("a.md", "new", None).unwrap();
        let id = v.trash().unwrap()[0].id.clone();
        assert_eq!(v.restore(&id).unwrap(), "a 2.md");
        assert_eq!(v.read_note("a.md").unwrap(), "new");

        v.write_note("Work/x.md", "x", None).unwrap();
        v.write_note("Work/y.md", "y", None).unwrap();
        v.delete("Work").unwrap();
        let t = v.trash().unwrap();
        assert_eq!(t.len(), 1, "a deleted folder is one item: {t:?}");
        assert_eq!((t[0].original.as_str(), &t[0].kind), ("Work", &Kind::Folder));
        v.restore(&t[0].id).unwrap();
        assert_eq!(v.read_note("Work/y.md").unwrap(), "y");
        assert!(v.trash().unwrap().is_empty());
        // Only the list of what left the Trash (for a paired phone) stays.
        let left: Vec<_> = fs::read_dir(v.root().join(".trash")).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, [shadow_core::trash::CLEARED], "empty folders pruned");
    }

    #[test]
    fn delete_forever_and_empty_trash() {
        let (_d, v) = vault();
        v.write_note("a.md", "", None).unwrap();
        v.write_note("b.md", "", None).unwrap();
        v.delete("a.md").unwrap();
        v.delete("b.md").unwrap();
        let id = v.trash().unwrap()[0].id.clone();
        v.delete_forever(&id).unwrap();
        assert_eq!(v.trash().unwrap().len(), 1);
        assert!(v.delete_forever("../a.md").is_err());
        assert!(v.delete_forever("").is_err());
        v.empty_trash().unwrap();
        assert!(v.trash().unwrap().is_empty());
    }

    #[test]
    fn what_leaves_the_trash_is_noted_for_the_phone() {
        let (_d, v) = vault();
        v.write_note("a.md", "one", None).unwrap();
        v.write_note("Work/b.md", "bee", None).unwrap();
        v.write_note("c.md", "sea", None).unwrap();
        v.delete("a.md").unwrap();
        v.delete("Work").unwrap();
        v.delete("c.md").unwrap();
        let s = shadow_core::storage::fs::FsStorage::new(v.root()).unwrap();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64;
        let c = v.trash().unwrap().into_iter().find(|t| t.original == "c.md").unwrap();
        v.restore(&c.id).unwrap();
        let a = v.trash().unwrap().into_iter().find(|t| t.original == "a.md").unwrap();
        v.delete_forever(&a.id).unwrap();
        v.empty_trash().unwrap();
        assert!(v.trash().unwrap().is_empty());
        let mut got: Vec<String> = shadow_core::trash::cleared(&s, now).into_iter().map(|c| c.path).collect();
        got.sort();
        assert_eq!(got, ["Work", "Work/b.md", "a.md", "c.md"]);
        // The list stays in the emptied Trash, and is never listed as an item.
        assert!(v.root().join(".trash/.cleared").is_file());
    }

    #[test]
    fn old_trash_layout_still_listed() {
        let (_d, v) = vault();
        fs::create_dir_all(v.root().join(".trash")).unwrap();
        fs::write(v.root().join(".trash/1700000000000 old.md"), "x").unwrap();
        let t = v.trash().unwrap();
        assert_eq!((t[0].original.as_str(), t[0].deleted_at), ("old.md", 1700000000000));
        assert_eq!(v.restore(&t[0].id).unwrap(), "old.md");
    }

    #[test]
    fn move_to_folder_and_back() {
        let (_d, v) = vault();
        let n = v.create_note("", "idea").unwrap();
        assert_eq!(v.move_to(&n, "Inbox").unwrap(), "Inbox/idea.md");
        assert_eq!(v.move_to("Inbox/idea.md", "").unwrap(), "idea.md");
        v.create_note("Inbox", "idea").unwrap();
        assert!(v.move_to("idea.md", "Inbox").is_err(), "must not overwrite");
        let f = v.create_folder("", "Work").unwrap();
        v.create_folder("Work", "Sub").unwrap();
        assert!(v.move_to(&f, "Work/Sub").is_err(), "folder into itself");
        assert!(v.move_to(&f, "Work").is_err(), "folder into itself");
        assert_eq!(v.move_to(&f, "Inbox").unwrap(), "Inbox/Work");
        assert!(v.move_to("Inbox/idea.md", "../x").is_err());
    }

    #[test]
    fn search_matches_names_first_then_text() {
        let (_d, v) = vault();
        v.write_note("Pricing.md", "nothing here", None).unwrap();
        v.write_note("Ideas/Launch.md", "# Plan\n\n- Talk about **pricing** with Asha\n", None).unwrap();
        v.write_note("Other.md", "unrelated", None).unwrap();
        let hits = v.search("PRICING", 10).unwrap();
        let paths: Vec<_> = hits.iter().map(|h| h.path.as_str()).collect();
        assert_eq!(paths, ["Pricing.md", "Ideas/Launch.md"]);
        assert_eq!(hits[1].snippet, "Talk about **pricing** with Asha");
        assert_eq!(v.search("pricing asha", 10).unwrap().len(), 1, "all words must match");
        assert_eq!(v.search("ideas launch", 10).unwrap()[0].path, "Ideas/Launch.md", "folder names count");
        assert!(v.search("", 2).unwrap().len() == 2, "empty query lists notes, capped");
        let all: Vec<_> = v.search("", 10).unwrap().into_iter().map(|h| h.path).collect();
        assert_eq!(all.last().map(String::as_str), Some("CLAUDE.md"), "agent files last: {all:?}");
    }

    #[test]
    fn save_refuses_to_overwrite_a_change_made_on_disk() {
        let (_d, v) = vault();
        v.write_note("a.md", "mine\n", None).unwrap();
        // Nothing else touched it: saved.
        assert_eq!(v.write_note("a.md", "mine 2\n", Some("mine\n")).unwrap(), Saved::Saved);
        // An agent rewrites it; the app's next save still expects "mine 2".
        fs::write(v.root().join("a.md"), "agent\n").unwrap();
        assert_eq!(
            v.write_note("a.md", "mine 3\n", Some("mine 2\n")).unwrap(),
            Saved::Conflict { disk: "agent\n".into() }
        );
        assert_eq!(v.read_note("a.md").unwrap(), "agent\n", "the agent's text is kept");
        // Deleted on disk while open: the text on screen is written back rather than lost.
        fs::remove_file(v.root().join("a.md")).unwrap();
        assert_eq!(v.write_note("a.md", "mine 3\n", Some("agent\n")).unwrap(), Saved::Saved);
        assert_eq!(v.read_note("a.md").unwrap(), "mine 3\n");
    }

    #[test]
    fn trash_copy_can_be_restored_beside_the_note() {
        let (_d, v) = vault();
        v.write_note("Work/plan.md", "agent version", None).unwrap();
        v.trash_copy("Work/plan.md", "my version").unwrap();
        let t = v.trash().unwrap();
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].original, "Work/plan.md");
        assert_eq!(v.restore(&t[0].id).unwrap(), "Work/plan 2.md");
        assert_eq!(v.read_note("Work/plan 2.md").unwrap(), "my version");
        assert_eq!(v.read_note("Work/plan.md").unwrap(), "agent version");
    }

    #[test]
    fn reads_windows_encodings_and_refuses_what_it_would_damage() {
        let (_d, v) = vault();
        fs::write(v.root().join("bom.md"), b"\xEF\xBB\xBFhello").unwrap();
        assert_eq!(v.read_note("bom.md").unwrap(), "hello");
        let mut utf16 = vec![0xFF, 0xFE];
        for u in "héllo".encode_utf16() {
            utf16.extend(u.to_le_bytes());
        }
        fs::write(v.root().join("ps.md"), utf16).unwrap();
        assert_eq!(v.read_note("ps.md").unwrap(), "héllo");
        fs::write(v.root().join("ansi.md"), b"caf\xE9").unwrap();
        assert!(v.read_note("ansi.md").unwrap_err().contains("not UTF-8"));
        let big = fs::File::create(v.root().join("big.md")).unwrap();
        big.set_len(MAX_NOTE_BYTES + 1).unwrap();
        assert!(v.read_note("big.md").unwrap_err().contains("too big"));
        assert!(v.search("anything", 10).is_ok(), "search skips what it cannot read");
    }

    #[test]
    fn tree_skips_node_modules() {
        let (_d, v) = vault();
        fs::create_dir_all(v.root().join("node_modules/pkg")).unwrap();
        assert!(v.tree().unwrap().iter().all(|e| e.name != "node_modules"));
    }

    #[cfg(unix)]
    #[test]
    fn links_out_of_the_folder_are_not_followed() {
        use std::os::unix::fs::symlink;
        let (d, v) = vault();
        let outside = d.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("secret.md"), "secret").unwrap();
        symlink(&outside, v.root().join("Linked")).unwrap();
        symlink(outside.join("secret.md"), v.root().join("alias.md")).unwrap();
        symlink(v.root().join(".trash"), v.root().join("Bin")).unwrap();
        fs::create_dir_all(v.root().join(".trash")).unwrap();
        assert!(v.read_note("Linked/secret.md").is_err());
        assert!(v.write_note("Linked/new.md", "x", None).is_err());
        assert!(!outside.join("new.md").exists());
        assert!(v.read_note("alias.md").is_err());
        assert!(v.write_note("Bin/x.md", "x", None).is_err(), "a link into a hidden folder is refused");
        assert!(v.create_note("Linked", "x").is_err());
        assert!(v.delete("Linked/secret.md").is_err());
        assert_eq!(fs::read_to_string(outside.join("secret.md")).unwrap(), "secret");
        let names: Vec<_> = v.tree().unwrap().into_iter().map(|e| e.name).collect();
        assert!(!names.iter().any(|n| n == "Linked" || n == "alias.md"), "links are left out: {names:?}");
        // A link to another note inside the folder is fine.
        v.write_note("real.md", "real", None).unwrap();
        symlink(v.root().join("real.md"), v.root().join("same.md")).unwrap();
        assert_eq!(v.read_note("same.md").unwrap(), "real");
    }

    #[cfg(unix)]
    #[test]
    fn the_trash_never_reaches_through_links() {
        use std::os::unix::fs::symlink;
        let (d, v) = vault();
        let outside = d.path().join("outside");
        fs::create_dir_all(outside.join("Docs/empty")).unwrap();
        fs::write(outside.join("Docs/keep.txt"), "keep").unwrap();
        fs::write(outside.join(".from"), "").unwrap();

        // A slot in the trash that is a link to a folder elsewhere.
        fs::create_dir_all(v.root().join(".trash")).unwrap();
        symlink(&outside, v.root().join(".trash/123")).unwrap();
        assert!(v.trash().unwrap().is_empty(), "links in the trash are not listed");
        assert!(v.delete_forever("123/Docs").is_err());
        assert!(v.restore("123/Docs").is_err());
        // Pruning after a normal restore does not wander into the link.
        v.write_note("a.md", "a", None).unwrap();
        v.delete("a.md").unwrap();
        let id = v.trash().unwrap()[0].id.clone();
        v.restore(&id).unwrap();
        assert!(outside.join("Docs/empty").is_dir(), "empty folders outside are kept");
        assert!(outside.join(".from").exists());
        assert_eq!(fs::read_to_string(outside.join("Docs/keep.txt")).unwrap(), "keep");
        // Deleting the link itself removes only the link.
        v.delete_forever("123").unwrap();
        assert!(fs::symlink_metadata(v.root().join(".trash/123")).is_err());
        assert_eq!(fs::read_to_string(outside.join("Docs/keep.txt")).unwrap(), "keep");

        // The whole trash folder replaced by a link.
        v.empty_trash().unwrap();
        fs::remove_dir_all(v.root().join(".trash")).unwrap();
        symlink(&outside, v.root().join(".trash")).unwrap();
        v.write_note("b.md", "b", None).unwrap();
        assert!(v.delete("b.md").is_err(), "nothing is moved out through the link");
        assert!(v.root().join("b.md").exists());
        assert!(v.trash_copy("b.md", "copy").is_err());
        assert!(v.trash().unwrap().is_empty());
        assert!(v.delete_forever("Docs").is_err());
        v.empty_trash().unwrap();
        assert!(fs::symlink_metadata(v.root().join(".trash")).is_err(), "the link is gone");
        assert_eq!(fs::read_to_string(outside.join("Docs/keep.txt")).unwrap(), "keep");
        // And the trash works again afterwards.
        v.delete("b.md").unwrap();
        assert_eq!(v.trash().unwrap().len(), 1);
    }

    #[test]
    fn a_trash_item_with_no_old_place_is_not_restored_outside() {
        let (d, v) = vault();
        fs::create_dir_all(v.root().join(".trash")).unwrap();
        fs::write(v.root().join(".trash/5 ."), "x").unwrap();
        let items = v.trash().unwrap();
        let odd = items.iter().find(|t| t.id == "5 .").expect("listed");
        assert!(v.restore(&odd.id).is_err());
        let siblings: Vec<_> = fs::read_dir(d.path()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(siblings.len(), 1, "nothing was put next to the notes folder: {siblings:?}");
    }

    #[test]
    fn clean_name_handles_windows_rules() {
        assert_eq!(clean_name("  hello. ").as_deref(), Some("hello"));
        assert_eq!(clean_name("CON").as_deref(), Some("_CON"));
        assert_eq!(clean_name("com1.md").as_deref(), Some("_com1.md"));
        assert_eq!(clean_name("...").as_deref(), None);
    }
}
