//! Images, screenshots, PDFs and other files kept with notes.
//!
//! A note stays a plain `.md` file. A file added to it is copied into
//! `Attachments/<year>-<month>/` at the top of the notes folder, and the note holds
//! an ordinary Markdown link to it, relative to the note:
//! `![Screenshot](<../Attachments/2026-12/Screenshot 2026-12-01 093412.png>)`.
//! Any Markdown viewer shows it, and agents can open the file.
//!
//! The app keeps those links working: moving a note rewrites them, deleting a note
//! takes the files only it uses to the trash with it (and restoring brings them
//! back), and a link an agent broke by moving a note is still found by file name.

use crate::vault::{collect_notes, unique, Result, Vault};
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const ATTACHMENTS: &str = "Attachments";
/// Inside a trash slot, the attachments that went to the trash with a note.
pub const TRASHED_ATTACHMENTS: &str = ".attachments";
/// Files bigger than this are not copied into the notes folder.
pub const MAX_ATTACHMENT_BYTES: usize = 200 * 1024 * 1024;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Kinds of file that would run a program if opened, so the app shows them in
/// File Explorer instead of opening them.
const RUNNABLE: &[&str] = &[
    "exe", "com", "bat", "cmd", "msi", "msp", "msc", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta",
    "scr", "pif", "lnk", "url", "cpl", "reg", "jar", "appref-ms", "application", "gadget", "inf", "chm", "settingcontent-ms",
    "library-ms", "search-ms", "diagcab", "xll", "sh",
];

pub fn is_runnable(path: &Path) -> bool {
    RUNNABLE.contains(&ext_of(path).as_str())
}

/// Kinds of file the app opens in their usual app, and the only kinds it saves
/// from the browser extension. Anything else (a script for an installed language,
/// a .theme or .rdp file, an unknown type) is only shown in File Explorer: a list of
/// what is safe can't miss a new kind of program the way a list of programs can.
const OPENABLE: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif", "ico", "heic", "tif", "tiff",
    "mp4", "webm", "mov", "m4v", "ogv", "mkv", "avi",
    "mp3", "m4a", "wav", "ogg", "oga", "flac", "aac", "opus",
    "pdf", "txt", "md", "csv", "rtf", "epub", "zip",
    "docx", "doc", "xlsx", "xls", "pptx", "ppt", "odt", "ods", "odp",
];

pub fn opens_safely(path: &Path) -> bool {
    OPENABLE.contains(&ext_of(path).as_str())
}

fn ext_of(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// True if the file really is a PDF (starts with `%PDF-`). Only those are shown in
/// the viewer inside a note: the window's file server decides a file's type by
/// looking at what is in it, so a web page saved as "x.pdf" would run as a page.
pub fn is_pdf(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 5];
    fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head == b"%PDF-"
}

/// Marks a file saved from the web as downloaded from the internet (the
/// `Zone.Identifier` stream browsers write), so Windows warns before it runs
/// anything in it and Office opens it in Protected View. Nothing on other systems.
pub fn mark_from_web(path: &Path, src: &str, page: &str) {
    if !cfg!(windows) {
        return;
    }
    let web = |u: &str| u.starts_with("https://") || u.starts_with("http://");
    let mut zone = String::from("[ZoneTransfer]\r\nZoneId=3\r\n");
    if web(page) {
        zone.push_str(&format!("ReferrerUrl={}\r\n", page.replace(['\r', '\n'], "")));
    }
    if web(src) {
        zone.push_str(&format!("HostUrl={}\r\n", src.replace(['\r', '\n'], "")));
    }
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    let _ = fs::write(stream, zone);
}

/// Year and month (UTC) for a time in seconds since 1970.
pub(crate) fn year_month(secs: u64) -> (i64, u32) {
    // Howard Hinnant's days-to-civil.
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y, m)
}

/// Where an attachment saved now goes: `Attachments/<year>-<month>` (UTC), on the
/// computer and on the phone alike (Rohit's call in M5).
pub fn folder_now() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (y, m) = year_month(secs);
    format!("{ATTACHMENTS}/{y:04}-{m:02}")
}

/// Whether a file name is a PDF by its name (the phone can't cheaply sniff it).
pub fn named_pdf(name: &str) -> bool {
    name.to_lowercase().ends_with(".pdf")
}

/// The media type to serve a file in the notes folder with, by its name.
pub fn mime_of(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "heic" => "image/heic",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" | "oga" => "audio/ogg",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// Copies `bytes` into `Attachments/<year>-<month>/` under a free name based on
/// `name`, and returns its path inside the notes folder.
/// An RGBA picture (as the clipboard gives it) as a PNG file.
pub fn encode_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>> {
    if width == 0 || height == 0 || rgba.len() != width * height * 4 {
        return Err("the clipboard picture could not be read".into());
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, width as u32, height as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(rgba).map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn save(v: &Vault, name: &str, bytes: &[u8]) -> Result<String> {
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(format!("\"{name}\" is over {} MB, so it was not added", MAX_ATTACHMENT_BYTES / 1024 / 1024));
    }
    let name = crate::vault::clean_name(name).unwrap_or_else(|| "Attachment".into());
    let folder = folder_now();
    let dir = v.resolve(&folder)?;
    fs::create_dir_all(&dir).map_err(err)?;
    // Checked again now that it exists, in case a link stands where it was made.
    let dir = v.resolve(&folder)?;
    let (base, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name.as_str(), ""),
    };
    // Never overwrite: `create_new` fails if another save took the name first.
    for _ in 0..20 {
        let path = unique(&dir, base, ext);
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                use std::io::Write;
                if let Err(e) = f.write_all(bytes).and_then(|_| f.sync_all()) {
                    drop(f);
                    let _ = fs::remove_file(&path);
                    return Err(err(e));
                }
                return Ok(v.rel_of(&path));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(err(e)),
        }
    }
    Err("could not find a free name for the attachment".into())
}

/// A file a note links to, found on disk.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    /// Full path on this computer, for showing it in the window.
    pub path: String,
    /// Path inside the notes folder.
    pub rel: String,
    pub size: u64,
    /// Found by its file name because the link no longer pointed at it.
    pub moved: bool,
    /// A real PDF, which may be shown inside the note.
    pub pdf: bool,
}

/// The text of a link target as a path: without `<>`, with `%20` and the like decoded.
pub(crate) fn decode_target(target: &str) -> String {
    let t = target.trim();
    let t = t.strip_prefix('<').and_then(|s| s.strip_suffix('>')).unwrap_or(t);
    let bytes = t.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(b) = hex {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).replace('\\', "/")
}

/// True for a link to another site, an email address, a page anchor or an absolute
/// path: anything that is not a file next to the note.
fn is_external(target: &str) -> bool {
    let t = target.trim_start_matches('<');
    if t.starts_with('/') || t.starts_with('#') || t.is_empty() {
        return true;
    }
    // A scheme ("https:", "mailto:", "C:") before any slash.
    match t.find(':') {
        Some(i) => !t[..i].contains('/'),
        None => false,
    }
}

/// `dir` (a folder inside the notes folder, "" for the top) joined with a relative
/// link target, with `.` and `..` worked out. None if it climbs out of the folder.
pub fn join_link(dir: &str, target: &str) -> Option<String> {
    if is_external(target) {
        return None;
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    let decoded = decode_target(target);
    for p in decoded.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

pub(crate) fn parent_of(rel: &str) -> &str {
    rel.rfind('/').map(|i| &rel[..i]).unwrap_or("")
}

/// The link to write in a note in `from_dir` for a file at `rel`, both inside the
/// notes folder. Uses `<…>` around it when it has spaces, as Markdown needs.
pub fn link_to(from_dir: &str, rel: &str) -> String {
    let from: Vec<&str> = from_dir.split('/').filter(|p| !p.is_empty()).collect();
    let to: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<&str> = vec![".."; from.len() - common];
    parts.extend(&to[common..]);
    let link = parts.join("/");
    if link.contains([' ', '(', ')', '<', '>']) {
        format!("<{}>", link.replace('<', "%3C").replace('>', "%3E"))
    } else {
        link
    }
}

/// Finds the file a note at `note` links to as `target`. When the link is broken
/// (an agent moved the note, say), a file with the same name under `Attachments`
/// is used instead. None if there is no such file.
pub fn find(v: &Vault, note: &str, target: &str) -> Result<Option<Found>> {
    if is_external(target) {
        return Ok(None);
    }
    if let Some(rel) = join_link(parent_of(note), target) {
        if let Ok(path) = v.resolve(&rel) {
            if let Ok(meta) = fs::metadata(&path) {
                if meta.is_file() {
                    let pdf = is_pdf(&path);
                    return Ok(Some(Found { path: path.to_string_lossy().into_owned(), rel, size: meta.len(), moved: false, pdf }));
                }
            }
        }
    }
    let decoded = decode_target(target);
    let name = decoded.rsplit('/').next().unwrap_or("").to_string();
    if name.is_empty() || name == ".." || name == "." {
        return Ok(None);
    }
    Ok(find_by_name(v, &name).map(|path| {
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Found { rel: v.rel_of(&path), path: path.to_string_lossy().into_owned(), size, moved: true, pdf: is_pdf(&path) }
    }))
}

/// A file called `name` somewhere under `Attachments` (two levels deep at most).
fn find_by_name(v: &Vault, name: &str) -> Option<PathBuf> {
    fn walk(dir: &Path, name: &str, depth: u8) -> Option<PathBuf> {
        let items = fs::read_dir(dir).ok()?;
        let mut dirs = Vec::new();
        for item in items.flatten() {
            let n = item.file_name().to_string_lossy().into_owned();
            if n.starts_with('.') {
                continue;
            }
            // file_type does not follow links, so a link out of the folder is not entered.
            let Ok(t) = item.file_type() else { continue };
            if t.is_file() && n.eq_ignore_ascii_case(name) {
                return Some(item.path());
            }
            if t.is_dir() && depth > 0 {
                dirs.push(item.path());
            }
        }
        dirs.sort();
        dirs.into_iter().rev().find_map(|d| walk(&d, name, depth - 1))
    }
    let root = v.resolve(ATTACHMENTS).ok()?;
    let found = walk(&root, name, 2)?;
    // The same checks as any other path from a note.
    v.resolve(&v.rel_of(&found)).ok()
}

/// Every link target in a note's Markdown, as byte ranges of the target text
/// (including `<>` if it has them): `[text](target)` and `![alt](target "title")`.
fn link_targets(text: &str) -> Vec<(usize, usize)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i] == b']' && b[i + 1] == b'(' {
            let start = i + 2;
            let mut j = start;
            if b.get(j) == Some(&b'<') {
                while j < b.len() && b[j] != b'>' && b[j] != b'\n' {
                    j += 1;
                }
                if b.get(j) == Some(&b'>') {
                    out.push((start, j + 1));
                }
            } else {
                let mut depth = 0;
                while j < b.len() {
                    match b[j] {
                        b'(' => depth += 1,
                        b')' if depth == 0 => break,
                        b')' => depth -= 1,
                        b' ' | b'\n' | b'\t' => break,
                        _ => {}
                    }
                    j += 1;
                }
                if j > start {
                    out.push((start, j));
                }
            }
            i = j.max(i + 2);
        } else {
            i += 1;
        }
    }
    out
}

fn is_attachment(rel: &str) -> bool {
    rel.split('/').next().is_some_and(|first| first.eq_ignore_ascii_case(ATTACHMENTS))
}

/// The attachments a note's text links to, as paths inside the notes folder.
pub fn linked(note: &str, text: &str) -> BTreeSet<String> {
    link_targets(text)
        .into_iter()
        .filter_map(|(s, e)| join_link(parent_of(note), &text[s..e]))
        .filter(|rel| is_attachment(rel))
        .collect()
}

/// Rewrites a note's links into `Attachments` after the note moved from folder
/// `old_dir` to `new_dir`. None when nothing needed changing.
pub fn rebase(text: &str, old_dir: &str, new_dir: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut changed = false;
    for (s, e) in link_targets(text) {
        let target = &text[s..e];
        let Some(rel) = join_link(old_dir, target) else { continue };
        if !is_attachment(&rel) {
            continue;
        }
        let new = link_to(new_dir, &rel);
        if join_link(new_dir, target).as_deref() == Some(rel.as_str()) {
            continue;
        }
        out.push_str(&text[last..s]);
        out.push_str(&new);
        last = e;
        changed = true;
    }
    if !changed {
        return None;
    }
    out.push_str(&text[last..]);
    Some(out)
}

/// The notes at or under `abs` (a note or a folder), as paths inside the notes folder.
fn notes_under(v: &Vault, abs: &Path) -> Vec<String> {
    let rel = v.rel_of(abs);
    if abs.is_file() {
        return if rel.to_lowercase().ends_with(".md") { vec![rel] } else { vec![] };
    }
    let mut all = Vec::new();
    if let Ok(tree) = v.tree() {
        collect_notes(&tree, &mut all);
    }
    let prefix = format!("{rel}/");
    all.into_iter().filter(|n| n.starts_with(&prefix)).collect()
}

/// After the app moved a note or folder from `from_rel` to `to_rel`, fixes the
/// attachment links of every note that moved to another folder depth.
pub fn after_move(v: &Vault, from_rel: &str, to_rel: &str) {
    let Ok(to_abs) = v.resolve(to_rel) else { return };
    for note in notes_under(v, &to_abs) {
        let old_note = format!("{from_rel}{}", &note[to_rel.len()..]);
        let (old_dir, new_dir) = (parent_of(&old_note), parent_of(&note));
        if old_dir == new_dir {
            continue;
        }
        let Ok(text) = v.read_note(&note) else { continue };
        if let Some(fixed) = rebase(&text, old_dir, new_dir) {
            // Only if nothing else changed the note in the meantime.
            let _ = v.write_note(&note, &fixed, Some(&text));
        }
    }
}

/// Before a note or folder at `abs` goes to the trash slot `slot`: moves the
/// attachments that only its notes link to into `slot/.attachments`, keeping their
/// paths, so they leave with it and come back with it.
pub fn stash(v: &Vault, abs: &Path, slot: &Path) {
    let leaving = notes_under(v, abs);
    if leaving.is_empty() {
        return;
    }
    let mut used = BTreeSet::new();
    for note in &leaving {
        if let Ok(text) = v.read_note(note) {
            used.extend(linked(note, &text));
        }
    }
    if used.is_empty() {
        return;
    }
    // Keep anything another note still links to.
    let mut all = Vec::new();
    if let Ok(tree) = v.tree() {
        collect_notes(&tree, &mut all);
    }
    for note in all.iter().filter(|n| !leaving.contains(n)) {
        if let Ok(text) = v.read_note(note) {
            for rel in linked(note, &text) {
                used.remove(&rel);
            }
        }
        if used.is_empty() {
            return;
        }
    }
    for rel in used {
        let Ok(from) = v.resolve(&rel) else { continue };
        // Only plain files: never a link or a folder.
        if !fs::symlink_metadata(&from).map(|m| m.is_file()).unwrap_or(false) {
            continue;
        }
        let to = slot.join(TRASHED_ATTACHMENTS).join(&rel);
        if let Some(dir) = to.parent() {
            if fs::create_dir_all(dir).is_err() {
                continue;
            }
        }
        let _ = fs::rename(&from, &to);
    }
}

/// After a restore from the trash slot `slot`: puts its attachments back where they
/// were (unless something new has taken that name).
pub fn unstash(v: &Vault, slot: &Path) {
    let base = slot.join(TRASHED_ATTACHMENTS);
    // A link here could bring files in from anywhere on the computer.
    if !fs::symlink_metadata(&base).map(|m| m.is_dir()).unwrap_or(false) {
        return;
    }
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(items) = fs::read_dir(dir) else { return };
        for item in items.flatten() {
            let Ok(t) = item.file_type() else { continue };
            if t.is_dir() {
                walk(&item.path(), out);
            } else if t.is_file() {
                out.push(item.path());
            }
        }
    }
    let mut files = Vec::new();
    walk(&base, &mut files);
    for file in files {
        let Ok(inner) = file.strip_prefix(&base) else { continue };
        let rel = inner.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
        if !is_attachment(&rel) {
            continue;
        }
        let Ok(to) = v.resolve(&rel) else { continue };
        if to.exists() {
            continue;
        }
        if let Some(dir) = to.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ = fs::rename(&file, &to);
    }
    let _ = remove_empty_dirs(&base);
}

/// Removes empty folders under and including `dir`; true if `dir` went.
fn remove_empty_dirs(dir: &Path) -> bool {
    let Ok(items) = fs::read_dir(dir) else { return false };
    let mut empty = true;
    for item in items.flatten() {
        let is_dir = item.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if !(is_dir && remove_empty_dirs(&item.path())) {
            empty = false;
        }
    }
    empty && fs::remove_dir(dir).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_pictures_become_png_files() {
        let png = encode_png(2, 1, &[255, 0, 0, 255, 0, 0, 255, 128]).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert!(encode_png(2, 2, &[0; 4]).is_err());
    }

    fn vault() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path().join("Shadow")).unwrap();
        (dir, v)
    }

    #[test]
    fn year_month_is_right() {
        assert_eq!(year_month(0), (1970, 1));
        assert_eq!(year_month(1_796_083_200), (2026, 12)); // 2026-12-01
        assert_eq!(year_month(951_782_400), (2000, 2)); // 2000-02-29
    }

    #[test]
    fn links_are_relative_and_bracketed_when_needed() {
        assert_eq!(link_to("", "Attachments/2026-12/a.png"), "Attachments/2026-12/a.png");
        assert_eq!(link_to("Ideas", "Attachments/2026-12/a.png"), "../Attachments/2026-12/a.png");
        assert_eq!(link_to("Ideas/Deep", "Attachments/2026-12/a b.png"), "<../../Attachments/2026-12/a b.png>");
        assert_eq!(join_link("Ideas", "<../Attachments/2026-12/a b.png>").as_deref(), Some("Attachments/2026-12/a b.png"));
        assert_eq!(join_link("Ideas", "../Attachments/2026-12/a%20b.png").as_deref(), Some("Attachments/2026-12/a b.png"));
        assert_eq!(join_link("", "../../etc/passwd"), None);
        assert_eq!(join_link("", "https://example.com/a.png"), None);
        assert_eq!(join_link("", "C:/Windows/a.png"), None);
    }

    #[test]
    fn save_puts_files_in_a_month_folder_without_overwriting() {
        let (_d, v) = vault();
        let a = save(&v, "Screenshot.png", b"one").unwrap();
        let b = save(&v, "Screenshot.png", b"two").unwrap();
        assert!(a.starts_with("Attachments/") && a.ends_with("/Screenshot.png"), "{a}");
        assert!(b.ends_with("/Screenshot 2.png"), "{b}");
        assert_eq!(fs::read(v.resolve(&a).unwrap()).unwrap(), b"one");
        assert!(save(&v, "big.bin", &vec![0u8; MAX_ATTACHMENT_BYTES + 1]).is_err());
        let odd = save(&v, "../../x:y.png", b"z").unwrap();
        assert!(odd.starts_with("Attachments/") && odd.split('/').count() == 3, "{odd}");
    }

    #[test]
    fn find_follows_the_link_then_the_file_name() {
        let (_d, v) = vault();
        let rel = save(&v, "pic.png", b"x").unwrap();
        fs::create_dir_all(v.root().join("Ideas")).unwrap();
        let link = link_to("Ideas", &rel);
        let f = find(&v, "Ideas/Note.md", &link).unwrap().unwrap();
        assert_eq!((f.rel.as_str(), f.size, f.moved), (rel.as_str(), 1, false));
        // The same link from a note an agent moved to the top level is now broken.
        let f = find(&v, "Note.md", &link).unwrap().unwrap();
        assert!(f.moved);
        assert_eq!(f.rel, rel);
        assert!(find(&v, "Note.md", "missing.png").unwrap().is_none());
    }

    #[test]
    fn moving_a_note_rewrites_its_attachment_links_only() {
        let text = "![a](../Attachments/2026-12/a.png)\n[doc](<../Attachments/2026-12/my doc.pdf>)\n[web](https://x.y/z) [n](Other.md)\n";
        let moved = rebase(text, "Ideas", "").unwrap();
        assert_eq!(moved, "![a](Attachments/2026-12/a.png)\n[doc](<Attachments/2026-12/my doc.pdf>)\n[web](https://x.y/z) [n](Other.md)\n");
        assert_eq!(rebase(text, "Ideas", "Work"), None, "same depth: nothing to change");
        assert_eq!(rebase(&moved, "", "Ideas").unwrap(), text);
    }

    #[test]
    fn after_move_fixes_notes_in_a_moved_folder() {
        let (_d, v) = vault();
        let rel = save(&v, "pic.png", b"x").unwrap();
        fs::create_dir_all(v.root().join("A/B")).unwrap();
        let body = format!("![p]({})\n", link_to("A/B", &rel));
        v.write_note("A/B/n.md", &body, None).unwrap();
        let to = v.move_to("A/B", "").unwrap();
        assert_eq!(to, "B");
        assert_eq!(v.read_note("B/n.md").unwrap(), format!("![p]({})\n", link_to("B", &rel)));
    }

    #[test]
    fn trash_takes_attachments_only_one_note_uses_and_restore_brings_them_back() {
        let (_d, v) = vault();
        let only = save(&v, "only.png", b"1").unwrap();
        let shared = save(&v, "shared.png", b"2").unwrap();
        v.write_note("a.md", &format!("![]({only})\n![]({shared})\n"), None).unwrap();
        v.write_note("b.md", &format!("![]({shared})\n"), None).unwrap();
        v.delete("a.md").unwrap();
        assert!(!v.resolve(&only).unwrap().exists(), "only a.md used it");
        assert!(v.resolve(&shared).unwrap().exists(), "b.md still uses it");
        let id = v.trash().unwrap()[0].id.clone();
        assert_eq!(v.trash().unwrap().len(), 1, "attachments are not listed as items");
        v.restore(&id).unwrap();
        assert!(v.resolve(&only).unwrap().exists());
        assert!(v.trash().unwrap().is_empty());
    }

    #[test]
    fn delete_forever_removes_the_attachments_too() {
        let (_d, v) = vault();
        let only = save(&v, "only.png", b"1").unwrap();
        v.write_note("a.md", &format!("![]({only})\n"), None).unwrap();
        v.delete("a.md").unwrap();
        let id = v.trash().unwrap()[0].id.clone();
        v.delete_forever(&id).unwrap();
        // Nothing left but the list of what left the Trash (for a paired phone).
        let left = fs::read_dir(v.root().join(".trash")).map(|d| d.flatten().filter(|e| e.file_name() != shadow_core::trash::CLEARED).count()).unwrap_or(0);
        assert_eq!(left, 0);
    }

    #[test]
    fn runnable_files_are_recognised() {
        assert!(is_runnable(Path::new("a/Setup.EXE")));
        assert!(is_runnable(Path::new("x.lnk")));
        assert!(!is_runnable(Path::new("deck.pdf")));
        assert!(opens_safely(Path::new("deck.PDF")));
        for odd in ["x.py", "x.pyw", "x.pl", "x.rb", "x.theme", "x.rdp", "x.searchConnector-ms", "x.html", "x.exe", "noext"] {
            assert!(!opens_safely(Path::new(odd)), "{odd}");
        }
    }

    #[test]
    fn only_real_pdfs_count_as_pdf() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("real.pdf"), b"%PDF-1.7\n...").unwrap();
        fs::write(d.path().join("fake.pdf"), b"<script>alert(1)</script>").unwrap();
        assert!(is_pdf(&d.path().join("real.pdf")));
        assert!(!is_pdf(&d.path().join("fake.pdf")));
        assert!(!is_pdf(&d.path().join("missing.pdf")));
    }
}
