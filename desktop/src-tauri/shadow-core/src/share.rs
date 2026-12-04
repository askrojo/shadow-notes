//! Android's Share menu (plan M7): what another app shares lands in Inbox, through
//! the [`Storage`] trait, without the app's main screen.
//!
//! The rules are the Windows app's for the browser extension (`capture.rs` there),
//! so a page saved on the phone and on the computer ends up in the same note:
//!
//! - Shared text is split into the words and the page they came from. Chrome
//!   shares a highlight as `"the words" https://page#:~:text=...`.
//! - Everything shared from one page goes into one note in Inbox, the one whose
//!   `Source: [link](link)` line has the same page (cleaned of tracking parameters
//!   and highlight anchors). A new share goes under a `---` divider and the Source
//!   line moves to the bottom. Words already in the note are not added again.
//! - A new note is named after the shared subject, else the page, else the words.
//! - Pictures and videos are copied into `Attachments/<year>-<month>/` (Rohit's
//!   call in M5, like the Windows app) and linked from the note. The copying itself
//!   streams on the Android side; [`attachment_slot`] gives it the file to fill.
//! - Nothing is fetched from the web.
//!
//! [`undo`] takes a share back: a new note and its files are removed, an added-to
//! note gets its old text back.

use crate::names;
use crate::notes::Notes;
use crate::storage::{ensure_dirs, join, split as split_path, Error, Result, Storage};
use crate::time::Stamp;

pub const INBOX: &str = "Inbox";
pub const ATTACHMENTS: &str = "Attachments";
/// The biggest file a share copies in: the Windows app's limit for attachments.
pub const MAX_FILE_BYTES: u64 = 200 * 1024 * 1024;

/// Query parameters that only say where a visit came from (as on Windows).
const TRACKING: &[&str] = &[
    "utm_source", "utm_medium", "utm_campaign", "utm_term", "utm_content", "fbclid", "gclid", "ref", "source",
    "platform", "mc_cid", "mc_eid",
];

/// A file the Android side copied into the notes folder for this share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attached {
    /// Its path in the notes folder (`Attachments/2026-12/clip.mp4`).
    pub path: String,
    /// `image`, `video`, `audio` or `file`.
    pub kind: String,
}

/// Where a share went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    /// The note, from the top of the notes folder (`Inbox/Test.md`).
    pub note: String,
    /// A new note, rather than one the page's earlier shares went into.
    pub created: bool,
    /// The note's text before this share, when it was added to (for [`undo`]).
    pub before: Option<String>,
    /// Things added: the words and each file.
    pub added: usize,
    /// Words that were already in the note.
    pub skipped: usize,
    /// The page's address, cleaned (empty if none was shared).
    pub url: String,
}

/// Splits shared text into the words and the page they came from. The page is a
/// link at the very end; a link in the middle of the words is part of them.
pub fn split(text: &str) -> (String, String) {
    let mut url = String::new();
    let mut words: Vec<&str> = Vec::new();
    for token in text.split_inclusive(char::is_whitespace) {
        let t = token.trim();
        if url.is_empty() && (t.starts_with("https://") || t.starts_with("http://")) && text.trim_end().ends_with(t) {
            url = t.to_string();
        } else {
            words.push(token);
        }
    }
    let mut words = words.concat().trim().to_string();
    // Quotes some apps wrap around a highlight.
    for (open, close) in [('"', '"'), ('\u{201c}', '\u{201d}'), ('\u{2018}', '\u{2019}')] {
        if words.len() > 2 && words.starts_with(open) && words.ends_with(close) {
            words = words[open.len_utf8()..words.len() - close.len_utf8()].trim().to_string();
        }
    }
    (words, url)
}

/// The page link that decides which note a share goes in: the address without
/// `#:~:text=` highlight anchors, `#` parts, tracking parameters and the `/` after
/// a bare domain. The same answers as `clean_url` in the Windows app.
pub fn clean_url(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for marker in ["#:~:text=", "%23:~:text=", ":~:text=", "%3A~%3Atext%3D"] {
        let lower = s.to_ascii_lowercase();
        if let Some(i) = lower.find(&marker.to_ascii_lowercase()) {
            s.truncate(i);
        }
    }
    let s = s.trim_end_matches('#').trim_end_matches("%23").to_string();
    let lower = s.to_ascii_lowercase();
    let scheme_len = if lower.starts_with("https://") {
        8
    } else if lower.starts_with("http://") {
        7
    } else {
        return s.split('#').next().unwrap_or("").to_string();
    };
    let s = s.split('#').next().unwrap_or("");
    let (before_query, query) = match s.find('?') {
        Some(i) => (&s[..i], Some(&s[i + 1..])),
        None => (s, None),
    };
    // The scheme and host in lower case, as a URL parser writes them.
    let rest = &before_query[scheme_len..];
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let scheme = &lower[..scheme_len];
    let host = host.to_ascii_lowercase();
    let host = match (scheme, host.rsplit_once(':')) {
        ("https://", Some((h, "443"))) | ("http://", Some((h, "80"))) => h.to_string(),
        _ => host,
    };
    let mut out = format!("{scheme}{host}{}", if path == "/" { "" } else { path });
    if let Some(q) = query {
        let kept: Vec<&str> = q
            .split('&')
            .filter(|p| !p.is_empty())
            .filter(|p| !TRACKING.contains(&p.split('=').next().unwrap_or("")))
            .collect();
        if !kept.is_empty() {
            out.push('?');
            out.push_str(&kept.join("&"));
        }
    }
    out
}

/// `Source: [link](link)`, written so any Markdown viewer shows it as a link.
pub fn source_line(url: &str) -> String {
    let label = url.replace('[', "\\[").replace(']', "\\]");
    let target = url.replace(' ', "%20").replace('(', "%28").replace(')', "%29").replace('<', "%3C").replace('>', "%3E");
    format!("Source: [{label}]({target})")
}

/// The page link on a Source line (`Source: [x](link)`, `> Source: link`), cleaned.
fn source_of(line: &str) -> Option<String> {
    let rest = line.trim().trim_start_matches('>').trim_start();
    let rest = rest.strip_prefix("Source:")?.trim();
    let link = match (rest.rfind("]("), rest.ends_with(')')) {
        (Some(i), true) => &rest[i + 2..rest.len() - 1],
        _ => rest.trim_start_matches('<').trim_end_matches('>'),
    };
    let link = link.trim().trim_start_matches('<').trim_end_matches('>');
    let link = link.replace("%28", "(").replace("%29", ")");
    if link.is_empty() {
        return None;
    }
    Some(clean_url(&link))
}

fn is_source_for(line: &str, url: &str) -> bool {
    line.contains("Source:") && source_of(line).is_some_and(|s| !url.is_empty() && s.eq_ignore_ascii_case(url))
}

/// The host of a page link, without `www.` ("youtube.com").
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or("");
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    host.trim_start_matches("www.").to_string()
}

/// The name for a new note: the shared subject, else the page, else the words.
pub fn title_for(subject: &str, url: &str, words: &str) -> String {
    let t = subject.split_whitespace().collect::<Vec<_>>().join(" ");
    if !t.is_empty() && !t.starts_with("http://") && !t.starts_with("https://") {
        return t;
    }
    if !url.is_empty() {
        let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
        let rest = rest.split(['?', '#']).next().unwrap_or("");
        let page = rest.trim_end_matches('/').trim_start_matches("www.");
        if !page.is_empty() {
            return page.to_string();
        }
    }
    let first: String = words.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(50).collect();
    if first.is_empty() {
        "Shared".into()
    } else {
        first
    }
}

/// Shared words as Markdown: line breaks kept, and anything that looks like an HTML
/// tag shown as text rather than taken as one.
fn text_block(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::new();
    let mut blank = 0;
    for line in text.lines().map(str::trim_end) {
        if line.trim().is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "  \n" });
        }
        blank = 0;
        out.push_str(&escape_tags(line));
    }
    out
}

fn escape_tags(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '<' && chars.peek().is_some_and(|n| n.is_ascii_alphabetic() || matches!(n, '/' | '!' | '?')) {
            out.push_str("&lt;");
        } else {
            out.push(c);
        }
    }
    out
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// A link from a note in `from_dir` to `rel` (both inside the notes folder), as
/// the Windows app writes it: `../Attachments/2026-12/a.png`, in `<>` when it has
/// spaces or brackets.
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

/// A file's line in the note: `![name](link)` for pictures, videos and sound
/// (the app shows them), `[name](link)` for anything else.
fn media_line(kind: &str, from_dir: &str, path: &str) -> String {
    let (_, name) = split_path(path);
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    let alt: String = stem.replace(['[', ']'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
    let link = link_to(from_dir, path);
    match kind {
        "image" | "video" | "audio" => format!("![{alt}]({link})"),
        _ => format!("[{}]({link})", name.replace(['[', ']'], " ")),
    }
}

/// `Attachments/<year>-<month>` for a moment (UTC, like the Windows app).
pub fn attachments_folder(now: Stamp) -> String {
    let (y, m, ..) = Stamp::utc(now.ms).local();
    format!("{ATTACHMENTS}/{y:04}-{m:02}")
}

/// Makes the empty file a shared file is copied into: a free name based on `name`
/// in `Attachments/<year>-<month>/` (never over another file). Returns its path.
pub fn attachment_slot(s: &dyn Storage, name: &str, now: Stamp) -> Result<String> {
    let folder = attachments_folder(now);
    ensure_dirs(s, &folder)?;
    let (base, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    // An extension the app can tell the kind of a file by: letters and digits only.
    let ext = if ext.len() > 1 && ext.len() <= 10 && ext[1..].chars().all(|c| c.is_ascii_alphanumeric()) {
        ext.to_ascii_lowercase()
    } else {
        String::new()
    };
    // Windows' rules for the name (see names.rs): no \ / : * ? " < > |, no reserved names.
    let stem = names::stem_for_title(base, &ext, now);
    let taken: Vec<String> = s.list(&folder)?.into_iter().map(|e| e.name).collect();
    let free = names::unique_name(taken.iter().map(String::as_str), &stem, &ext);
    let got = s.create_file(&folder, &free, &[])?;
    Ok(join(&folder, &got))
}

/// The Inbox note the page's earlier shares went into: the one changed last.
fn find_note<S: Storage>(notes: &Notes<S>, url: &str) -> Result<Option<(String, String)>> {
    if url.is_empty() {
        return Ok(None);
    }
    let entries = match notes.list(INBOX) {
        Ok(e) => e,
        Err(Error::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut best: Option<(i64, String, String)> = None;
    for e in entries {
        if e.is_dir || !e.name.to_lowercase().ends_with(".md") {
            continue;
        }
        let path = join(INBOX, &e.name);
        let Ok(bytes) = notes.read(&path) else { continue };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if !text.lines().any(|l| is_source_for(l, url)) {
            continue;
        }
        if best.as_ref().is_none_or(|b| e.modified_ms > b.0) {
            best = Some((e.modified_ms, path, text));
        }
    }
    Ok(best.map(|(_, p, t)| (p, t)))
}

/// Saves a share: `text` and `subject` as another app handed them over, and the
/// files the Android side already copied in. See the module notes for the rules.
pub fn save<S: Storage>(notes: &Notes<S>, text: &str, subject: &str, files: &[Attached], now: Stamp) -> Result<Saved> {
    let (words, raw_url) = split(text);
    let url = clean_url(&raw_url);
    let mut out = Saved { url: url.clone(), ..Default::default() };
    let found = find_note(notes, &url)?;
    let (note_dir, existing) = match &found {
        Some((path, text)) => (split_path(path).0.to_string(), text.clone()),
        None => (INBOX.to_string(), String::new()),
    };
    let body = existing.lines().filter(|l| !is_source_for(l, &url)).collect::<Vec<_>>().join("\n").trim().to_string();

    let mut parts: Vec<String> = Vec::new();
    let md = text_block(&words);
    if !md.is_empty() {
        let have = squash(&body);
        if !have.is_empty() && (have.contains(&squash(&words)) || have.contains(&squash(&md))) {
            out.skipped += 1;
        } else {
            parts.push(md);
            out.added += 1;
        }
    }
    for f in files {
        parts.push(media_line(&f.kind, &note_dir, &f.path));
        out.added += 1;
    }
    let block = parts.join("\n\n");

    if let Some((path, _)) = &found {
        out.note = path.clone();
        if block.is_empty() {
            // Nothing new: the note is left exactly as it was.
            return Ok(out);
        }
    } else if block.is_empty() && url.is_empty() {
        return Err(Error::Invalid("there was nothing to save".into()));
    }

    let mut new_text = body;
    if !block.is_empty() {
        if !new_text.is_empty() {
            new_text.push_str("\n\n---\n\n");
        }
        new_text.push_str(&block);
    }
    if !url.is_empty() {
        if !new_text.is_empty() {
            new_text.push_str("\n\n");
        }
        new_text.push_str(&source_line(&url));
    }
    new_text.push('\n');

    match found {
        Some((path, before)) => {
            notes.save(&path, new_text.as_bytes())?;
            out.before = Some(before);
        }
        None => {
            ensure_dirs(notes.storage(), INBOX)?;
            out.note = notes.create_note(INBOX, &title_for(subject, &url, &words), new_text.as_bytes(), now)?;
            out.created = true;
        }
    }
    Ok(out)
}

/// Takes a share back: the files it copied in go, and so does a note it made; a
/// note it added to gets its old text back. Missing files are not an error.
pub fn undo<S: Storage>(notes: &Notes<S>, saved: Option<&Saved>, files: &[String]) -> Result<()> {
    let s = notes.storage();
    let gone = |r: Result<()>| match r {
        Err(Error::NotFound(_)) => Ok(()),
        other => other,
    };
    if let Some(saved) = saved {
        if saved.created {
            gone(s.delete(&saved.note))?;
        } else if let Some(before) = &saved.before {
            notes.save(&saved.note, before.as_bytes())?;
        }
    }
    for f in files {
        if f.starts_with(&format!("{ATTACHMENTS}/")) {
            gone(s.delete(f))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::fs::FsStorage;

    fn open() -> (tempfile::TempDir, Notes<FsStorage>) {
        let dir = tempfile::tempdir().unwrap();
        let s = FsStorage::new(dir.path()).unwrap();
        let (n, _) = Notes::open(s, Stamp::utc(1_796_083_200_000)).unwrap();
        (dir, n)
    }

    fn now() -> Stamp {
        Stamp::utc(1_796_083_200_000) // 2026-12-01
    }

    fn read(n: &Notes<FsStorage>, p: &str) -> String {
        String::from_utf8(n.read(p).unwrap()).unwrap()
    }

    #[test]
    fn splits_a_chrome_highlight_a_bare_link_and_bare_words() {
        let (w, u) = split("\"The quick brown fox\"\nhttps://example.com/article#:~:text=The%20quick");
        assert_eq!(w, "The quick brown fox");
        assert_eq!(u, "https://example.com/article#:~:text=The%20quick");
        assert_eq!(split("https://example.com/a"), (String::new(), "https://example.com/a".to_string()));
        assert_eq!(split("Buy milk"), ("Buy milk".to_string(), String::new()));
        assert_eq!(split("see https://a.com for more").1, "");
    }

    #[test]
    fn cleans_links_like_the_windows_app() {
        assert_eq!(clean_url("https://Example.com/a?utm_source=x&id=3#:~:text=hi"), "https://example.com/a?id=3");
        assert_eq!(clean_url("https://example.com/"), "https://example.com");
        assert_eq!(clean_url("https://youtube.com/watch?v=x"), "https://youtube.com/watch?v=x");
        assert_eq!(clean_url("https://a.com/p?fbclid=1#top"), "https://a.com/p");
        assert_eq!(clean_url("https://a.com:443/p"), "https://a.com/p");
        assert_eq!(source_of("Source: [https://a.com/p](https://a.com/p)").as_deref(), Some("https://a.com/p"));
        assert_eq!(source_of("> Source: <https://a.com/p?utm_medium=x>").as_deref(), Some("https://a.com/p"));
    }

    #[test]
    fn a_shared_link_makes_a_note_in_inbox_named_after_the_subject() {
        let (_d, n) = open();
        let s = save(&n, "https://youtube.com/watch?v=x", "Test", &[], now()).unwrap();
        assert_eq!(s.note, "Inbox/Test.md");
        assert!(s.created);
        assert_eq!(read(&n, "Inbox/Test.md"), "Source: [https://youtube.com/watch?v=x](https://youtube.com/watch?v=x)\n");
        assert_eq!(host_of(&s.url), "youtube.com");
    }

    #[test]
    fn highlights_from_one_page_go_into_one_note_once() {
        let (_d, n) = open();
        let a = save(&n, "\u{201c}First bit\u{201d} https://example.com/post#:~:text=First", "A post", &[], now()).unwrap();
        let b = save(&n, "\"Second bit\"\nhttps://example.com/post?utm_source=x#:~:text=Second", "A post", &[], now()).unwrap();
        assert!(a.created && !b.created);
        assert_eq!(a.note, b.note);
        let t = read(&n, &a.note);
        assert_eq!(t, "First bit\n\n---\n\nSecond bit\n\nSource: [https://example.com/post](https://example.com/post)\n");
        assert_eq!(b.before.as_deref(), Some("First bit\n\nSource: [https://example.com/post](https://example.com/post)\n"));
        // The same words again: nothing changes.
        let c = save(&n, "\"Second bit\" https://example.com/post", "", &[], now()).unwrap();
        assert_eq!((c.added, c.skipped, c.before), (0, 1, None));
        assert_eq!(read(&n, &a.note), t);
    }

    #[test]
    fn words_without_a_page_make_their_own_note_and_tags_stay_text() {
        let (_d, n) = open();
        let s = save(&n, "Buy <b>milk</b>\nand eggs", "", &[], now()).unwrap();
        assert_eq!(s.note, "Inbox/Buy -b-milk--b- and eggs.md");
        assert_eq!(read(&n, &s.note), "Buy &lt;b>milk&lt;/b>  \nand eggs\n");
        let t = save(&n, "Buy <b>milk</b>\nand eggs", "", &[], now()).unwrap();
        assert_ne!(s.note, t.note, "no page, so no note to add to");
        assert!(save(&n, "   ", "", &[], now()).is_err());
    }

    #[test]
    fn files_go_to_attachments_by_month_and_are_linked_from_inbox() {
        let (_d, n) = open();
        let a = attachment_slot(n.storage(), "clip.mp4", now()).unwrap();
        let b = attachment_slot(n.storage(), "clip.mp4", now()).unwrap();
        let c = attachment_slot(n.storage(), "my photo:1.jpg", now()).unwrap();
        assert_eq!(a, "Attachments/2026-12/clip.mp4");
        assert_eq!(b, "Attachments/2026-12/clip (2).mp4");
        assert_eq!(c, "Attachments/2026-12/my photo-1.jpg");
        let files = vec![
            Attached { path: a.clone(), kind: "video".into() },
            Attached { path: c.clone(), kind: "image".into() },
        ];
        let s = save(&n, "", "", &files, now()).unwrap();
        assert!(s.created);
        assert_eq!(s.added, 2);
        assert_eq!(
            read(&n, &s.note),
            "![clip](../Attachments/2026-12/clip.mp4)\n\n![my photo-1](<../Attachments/2026-12/my photo-1.jpg>)\n"
        );
    }

    #[test]
    fn undo_removes_a_new_note_and_its_files_and_restores_an_added_to_note() {
        let (_d, n) = open();
        let f = attachment_slot(n.storage(), "a.png", now()).unwrap();
        let s = save(&n, "Look https://a.com/p", "Page", &[Attached { path: f.clone(), kind: "image".into() }], now()).unwrap();
        undo(&n, Some(&s), &[f.clone()]).unwrap();
        assert_eq!(n.storage().stat(&s.note).unwrap(), None);
        assert_eq!(n.storage().stat(&f).unwrap(), None);

        let first = save(&n, "One https://a.com/p", "Page", &[], now()).unwrap();
        let before = read(&n, &first.note);
        let second = save(&n, "Two https://a.com/p", "Page", &[], now()).unwrap();
        assert_ne!(read(&n, &first.note), before);
        undo(&n, Some(&second), &[]).unwrap();
        assert_eq!(read(&n, &first.note), before);
        // Undoing twice, or a file that's already gone, is fine.
        undo(&n, None, &[f]).unwrap();
    }

    #[test]
    fn titles_and_hosts() {
        assert_eq!(title_for("  A  post ", "", ""), "A post");
        assert_eq!(title_for("", "https://www.example.com/a/b/", ""), "example.com/a/b");
        assert_eq!(title_for("https://x.y", "", "some words here"), "some words here");
        assert_eq!(title_for("", "", ""), "Shared");
        assert_eq!(host_of("https://www.youtube.com/watch?v=x"), "youtube.com");
        assert_eq!(link_to("Inbox", "Attachments/2026-12/a b.png"), "<../Attachments/2026-12/a b.png>");
    }
}
