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
//! - A new note is named after the shared subject, else the page's own title (the
//!   Android side fetches the page once and hands its HTML over, Rohit's call in
//!   Dec 2026), else the first words, else the site.
//! - Chrome's "Including link: <page>" line in front of a highlight is dropped.
//! - Pictures and videos are copied into `Attachments/<year>-<month>/` (Rohit's
//!   call in M5, like the Windows app) and linked from the note. The copying itself
//!   streams on the Android side; [`attachment_slot`] gives it the file to fill.
//! - Nothing else is fetched from the web.
//!
//! [`undo`] takes a share back: a new note and its files are removed, an added-to
//! note gets its old text back.

use crate::names;
use crate::notes::Notes;
use crate::storage::{ensure_dirs, join, split as split_path, Error, Result, Storage};
use crate::time::Stamp;

pub const INBOX: &str = "Inbox";
pub const ATTACHMENTS: &str = crate::links::ATTACHMENTS;
/// The biggest file a share copies in: the Windows app's limit for attachments.
pub const MAX_FILE_BYTES: u64 = 200 * 1024 * 1024;

/// Query parameters that only say where a visit came from (as on Windows).
const TRACKING: &[&str] = &[
    "utm_source", "utm_medium", "utm_campaign", "utm_term", "utm_content", "fbclid", "gclid", "ref", "source",
    "platform", "mc_cid", "mc_eid", "igsh", "igshid",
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
    /// Where the note was when this share added to it, if it has been moved since
    /// from the share sheet: [`undo`] puts it back there.
    pub origin: Option<String>,
}

/// Splits shared text into the words and the page they came from. The page is a
/// link at the very end; a link in the middle of the words is part of them.
pub fn split(text: &str) -> (String, String) {
    let (text, lead_url) = strip_including_link(text);
    let (words, url) = split_end(&text);
    if url.is_empty() && !lead_url.is_empty() {
        return (words, lead_url);
    }
    (words, url)
}

/// Chrome's share sheet can put `Including link: <page>` in front of the shared
/// words. Gives the text without it, and that page.
fn strip_including_link(text: &str) -> (String, String) {
    let t = text.trim_start();
    const LEAD: &str = "including link:";
    if t.len() < LEAD.len() || !t.is_char_boundary(LEAD.len()) || !t[..LEAD.len()].eq_ignore_ascii_case(LEAD) {
        return (text.to_string(), String::new());
    }
    let rest = t[LEAD.len()..].trim_start();
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let link = &rest[..end];
    if link.starts_with("https://") || link.starts_with("http://") {
        (rest[end..].trim_start().to_string(), link.to_string())
    } else {
        (rest.to_string(), String::new())
    }
}

fn split_end(text: &str) -> (String, String) {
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

/// A subject that names the page, not one that is only a link or Chrome's
/// "Including link: ..." line.
pub fn real_subject(subject: &str) -> String {
    let t = subject.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = t.to_ascii_lowercase();
    if t.is_empty() || lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("including link") {
        return String::new();
    }
    t
}

/// The name for a new note: the shared subject, else the page's own title, else
/// the first words, else the site ("bloomberg.com").
pub fn title_for(subject: &str, page_title: &str, url: &str, words: &str) -> String {
    let t = real_subject(subject);
    if !t.is_empty() {
        return t;
    }
    let t = page_title.split_whitespace().collect::<Vec<_>>().join(" ");
    if !t.is_empty() {
        return t;
    }
    let first = first_words(words, 60);
    if !first.is_empty() {
        return first;
    }
    let host = host_of(url);
    if !host.is_empty() {
        return host;
    }
    "Shared".into()
}

/// Up to `max` characters of the words, cut at a word break.
fn first_words(words: &str, max: usize) -> String {
    let all = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if all.chars().count() <= max {
        return all;
    }
    let cut: String = all.chars().take(max).collect();
    match cut.rfind(' ') {
        Some(i) if i > max / 2 => cut[..i].trim_end_matches([',', ';', ':', '-']).to_string(),
        _ => cut,
    }
}

/// Titles that say a site blocked the fetch rather than what the page is.
const BLOCKED_TITLES: &[&str] = &[
    "are you a robot", "just a moment", "access denied", "attention required", "403 forbidden", "404 not found",
    "page not found", "not found", "forbidden", "robot check", "captcha", "please verify", "security check",
    "subscribe to read", "sign in", "log in", "error",
];

/// The page's own title from the start of its HTML: `og:title`, then
/// `twitter:title`, then `<title>`. Empty when the page has none, or the site
/// answered with a robot check instead of the page.
pub fn title_from_html(html: &str) -> String {
    let found = meta_content(html, "og:title")
        .or_else(|| meta_content(html, "twitter:title"))
        .or_else(|| title_tag(html))
        .unwrap_or_default();
    let t = decode_entities(&found).split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = t.to_lowercase();
    let blocked = |b: &&str| {
        lower.trim_end_matches(|c: char| !c.is_alphanumeric()) == *b
            || lower.strip_prefix(*b).and_then(|r| r.trim_start().chars().next()).is_some_and(|c| "?.!|:-\u{2013}\u{2014}".contains(c))
    };
    if t.is_empty() || BLOCKED_TITLES.iter().any(blocked) {
        return String::new();
    }
    t.chars().take(150).collect()
}

/// The `content` of `<meta property|name="key" content="...">`, in either order.
fn meta_content(html: &str, key: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find("<meta") {
        let start = from + i;
        let end = lower[start..].find('>').map(|e| start + e)?;
        let tag = &html[start..end];
        let tag_lower = &lower[start..end];
        if attr(tag, tag_lower, "property").or_else(|| attr(tag, tag_lower, "name")).is_some_and(|v| v.eq_ignore_ascii_case(key)) {
            if let Some(c) = attr(tag, tag_lower, "content") {
                if !c.trim().is_empty() {
                    return Some(c);
                }
            }
        }
        from = end;
    }
    None
}

fn attr(tag: &str, tag_lower: &str, name: &str) -> Option<String> {
    let mut from = 0;
    while let Some(i) = tag_lower[from..].find(name) {
        let at = from + i;
        from = at + name.len();
        let before_ok = at == 0 || tag_lower.as_bytes()[at - 1].is_ascii_whitespace();
        let rest = tag_lower[from..].trim_start();
        if !before_ok || !rest.starts_with('=') {
            continue;
        }
        let vstart = tag.len() - rest.len() + 1;
        let v = tag[vstart..].trim_start();
        let q = v.chars().next()?;
        return Some(if q == '"' || q == '\'' {
            v[1..].split(q).next().unwrap_or("").to_string()
        } else {
            v.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_string()
        });
    }
    None
}

fn title_tag(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let i = lower.find("<title")?;
    let open_end = i + lower[i..].find('>')? + 1;
    let close = open_end + lower[open_end..].find("</title")?;
    Some(html[open_end..close].to_string())
}

/// The HTML entities titles use: named basics and numeric ones.
fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(semi) = rest[..rest.len().min(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..semi];
        let ch = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "ndash" => Some('\u{2013}'),
            "mdash" => Some('\u{2014}'),
            "lsquo" => Some('\u{2018}'),
            "rsquo" => Some('\u{2019}'),
            "ldquo" => Some('\u{201c}'),
            "rdquo" => Some('\u{201d}'),
            "hellip" => Some('\u{2026}'),
            _ if name.starts_with("#x") || name.starts_with("#X") => u32::from_str_radix(&name[2..], 16).ok().and_then(char::from_u32),
            _ if name.starts_with('#') => name[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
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

pub use crate::links::link_to;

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

/// Folders a share never looks in or files into: hidden ones (`.trash`), the
/// pictures folder and other tools' folders.
fn skipped_dir(name: &str) -> bool {
    name.starts_with('.') || name.eq_ignore_ascii_case(ATTACHMENTS) || name == "node_modules"
}

/// The most notes [`find_note`] reads before it gives up and starts a new note:
/// on Android each read is a call to the folder's app, so a big notes folder
/// would otherwise hold the share sheet up.
const FIND_READS: usize = 600;

/// Every note under `dir` (hidden folders, Attachments and node_modules left
/// out), as (path, last change).
fn all_notes<S: Storage>(notes: &Notes<S>, dir: &str, out: &mut Vec<(String, i64)>) -> Result<()> {
    let entries = match notes.list(dir) {
        Ok(e) => e,
        Err(Error::NotFound(_)) => return Ok(()),
        Err(e) => return Err(e),
    };
    for e in entries {
        if e.is_dir {
            if !skipped_dir(&e.name) {
                all_notes(notes, &join(dir, &e.name), out)?;
            }
        } else if e.name.to_lowercase().ends_with(".md") {
            out.push((join(dir, &e.name), e.modified_ms));
        }
    }
    Ok(())
}

/// The note the page's earlier shares went into, wherever it is now (moved to
/// Work, say), as the Windows app looks for it: the one changed last. Notes are
/// read newest first, so the first match is the answer and a page saved lately
/// is found after a few reads.
fn find_note<S: Storage>(notes: &Notes<S>, url: &str) -> Result<Option<(String, String)>> {
    if url.is_empty() {
        return Ok(None);
    }
    let mut all = Vec::new();
    all_notes(notes, "", &mut all)?;
    // Newest first; on a tie, Inbox first, then by path, so the answer is stable.
    all.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| (!a.0.starts_with(&format!("{INBOX}/"))).cmp(&!b.0.starts_with(&format!("{INBOX}/"))))
            .then_with(|| a.0.cmp(&b.0))
    });
    for (path, _) in all.into_iter().take(FIND_READS) {
        let Ok(bytes) = notes.read(&path) else { continue };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if text.lines().any(|l| is_source_for(l, url)) {
            return Ok(Some((path, text)));
        }
    }
    Ok(None)
}

/// Saves a share: `text` and `subject` as another app handed them over, and the
/// files the Android side already copied in. See the module notes for the rules.
pub fn save<S: Storage>(notes: &Notes<S>, text: &str, subject: &str, files: &[Attached], now: Stamp) -> Result<Saved> {
    save_with_page(notes, text, subject, "", files, now)
}

/// [`save`], with the start of the shared page's HTML (empty if it wasn't
/// fetched): a new note is named after the page's own title when the sharing app
/// gave no subject.
pub fn save_with_page<S: Storage>(
    notes: &Notes<S>,
    text: &str,
    subject: &str,
    page_html: &str,
    files: &[Attached],
    now: Stamp,
) -> Result<Saved> {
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
    // A YouTube video or an Instagram reel: its link on a line of its own, which
    // the app shows as a player. Sharing it again adds the line to a note saved
    // before this was done.
    if crate::links::playable(&url) && !crate::links::has_line(&body, &url) {
        parts.push(url.clone());
        if found.is_some() {
            out.added += 1;
        }
    }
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
            out.note = notes.create_note(INBOX, &title_for(subject, &title_from_html(page_html), &url, &words), new_text.as_bytes(), now)?;
            out.created = true;
        }
    }
    Ok(out)
}

/// Takes a share back: the files it copied in go, and so does a note it made; a
/// note it added to gets its old text back, in the folder it was in before the
/// share sheet moved it. Missing files are not an error.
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
            let mut at = saved.note.clone();
            if let Some(origin) = saved.origin.as_deref().filter(|o| *o != at) {
                let (dir, name) = split_path(origin);
                at = move_into(notes, &at, dir)?;
                if split_path(&at).1 != name {
                    if let Ok(got) = s.rename(&at, name) {
                        at = join(dir, &got);
                    }
                }
            }
            notes.save(&at, before.as_bytes())?;
        }
    }
    for f in files {
        if f.starts_with(&format!("{ATTACHMENTS}/")) {
            gone(s.delete(f))?;
        }
    }
    Ok(())
}

/// A folder the share sheet offers: its path, how many notes are directly in it,
/// and when the newest of them changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub path: String,
    pub notes: usize,
    pub newest_ms: i64,
}

fn walk_folders<S: Storage>(notes: &Notes<S>, dir: &str, out: &mut Vec<Folder>) -> Result<()> {
    let entries = match notes.list(dir) {
        Ok(e) => e,
        Err(Error::NotFound(_)) => return Ok(()),
        Err(e) => return Err(e),
    };
    let mut here = Folder { path: dir.to_string(), notes: 0, newest_ms: 0 };
    let mut subs = Vec::new();
    for e in entries {
        if e.is_dir {
            if !skipped_dir(&e.name) {
                subs.push(join(dir, &e.name));
            }
        } else if e.name.to_lowercase().ends_with(".md") {
            here.notes += 1;
            here.newest_ms = here.newest_ms.max(e.modified_ms);
        }
    }
    if !dir.is_empty() {
        out.push(here);
    }
    for sub in subs {
        walk_folders(notes, &sub, out)?;
    }
    Ok(())
}

/// Every folder a share can go into: Inbox first (even before it exists), then the
/// ones with the newest notes. Not the top of the notes folder, hidden folders,
/// Attachments or node_modules.
pub fn folders<S: Storage>(notes: &Notes<S>) -> Result<Vec<Folder>> {
    let mut out = Vec::new();
    walk_folders(notes, "", &mut out)?;
    if !out.iter().any(|f| names::is_inbox(&f.path)) {
        out.push(Folder { path: INBOX.to_string(), notes: 0, newest_ms: 0 });
    }
    out.sort_by(|a, b| {
        (!names::is_inbox(&a.path))
            .cmp(&!names::is_inbox(&b.path))
            .then_with(|| b.newest_ms.cmp(&a.newest_ms))
            .then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase()))
    });
    Ok(out)
}

/// Moves a saved note into `folder` from the share sheet. Returns its new path.
/// The folder must exist (a folder deleted meanwhile is [`Error::NotFound`]) and
/// be one [`folders`] offers. A note of the same name there makes this one
/// `Title (2).md`. Links to its pictures are rewritten for the new folder depth.
/// The move is a move (not a copy and a delete), so sync sees a rename.
pub fn move_saved<S: Storage>(notes: &Notes<S>, note: &str, folder: &str) -> Result<String> {
    if folder.is_empty() || folder.split('/').any(skipped_dir) {
        return Err(Error::Invalid(format!("a share can't go into {folder:?}")));
    }
    move_into(notes, note, folder)
}

fn move_into<S: Storage>(notes: &Notes<S>, note: &str, folder: &str) -> Result<String> {
    let s = notes.storage();
    let (old_dir, name) = split_path(note);
    let text = String::from_utf8_lossy(&notes.read(note)?).into_owned();
    if !folder.is_empty() {
        // Looked up in its parent's listing, not with stat: on Android, asking for a
        // folder deleted a moment ago throws ("Failed to determine if ... is child")
        // instead of answering "not there".
        let (parent, leaf) = split_path(folder);
        let there = s.list(parent).ok().is_some_and(|l| l.iter().any(|e| e.is_dir && e.name == leaf));
        if !there {
            return Err(Error::NotFound(folder.to_string()));
        }
    }
    if old_dir == folder {
        return Ok(note.to_string());
    }
    // Android's folder provider can still list a folder deleted a moment ago in its
    // parent, then fail on the folder itself: that is a folder that's gone too.
    let there: Vec<String> = match s.list(folder) {
        Ok(l) => l.into_iter().map(|e| e.name).collect(),
        Err(_) => return Err(Error::NotFound(folder.to_string())),
    };
    let mut moving = note.to_string();
    if there.iter().any(|t| names::same_name(t, name)) {
        let here: Vec<String> = s.list(old_dir)?.into_iter().map(|e| e.name).filter(|n| !names::same_name(n, name)).collect();
        let stem = name.strip_suffix(names::NOTE_EXT).unwrap_or(name);
        let free = names::unique_name(there.iter().chain(here.iter()).map(String::as_str), stem, names::NOTE_EXT);
        let got = s.rename(note, &free)?;
        moving = join(old_dir, &got);
    }
    let moved = match s.move_to(&moving, folder) {
        Ok(p) => p,
        Err(e) => {
            if moving != note {
                let _ = s.rename(&moving, name);
            }
            // The folder went while we looked (Android's provider can still list it,
            // and then fails the move with "Missing file"): say so plainly.
            let missing = matches!(e, Error::NotFound(_)) || e.to_string().contains("Missing file") || e.to_string().contains("FileNotFoundException");
            let still = !missing && matches!(s.stat(folder), Ok(Some(d)) if d.is_dir);
            return Err(if still { e } else { Error::NotFound(folder.to_string()) });
        }
    };
    if let Some(fixed) = crate::links::rebase(&text, old_dir, folder) {
        notes.save(&moved, fixed.as_bytes())?;
    }
    Ok(moved)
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
        assert_eq!(clean_url("https://www.instagram.com/reel/DAbc123xyz/?igsh=MWx0cm9xb2k="), "https://www.instagram.com/reel/DAbc123xyz/");
        assert_eq!(clean_url("https://www.instagram.com/p/DAbc123xyz/?utm_source=ig_web_copy_link&igshid=abc"), "https://www.instagram.com/p/DAbc123xyz/");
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
        assert_eq!(read(&n, "Inbox/Test.md"), "https://youtube.com/watch?v=x\n\nSource: [https://youtube.com/watch?v=x](https://youtube.com/watch?v=x)\n");
        assert_eq!(host_of(&s.url), "youtube.com");
    }

    #[test]
    fn a_shared_reel_gets_its_link_on_a_line_of_its_own_once() {
        let (_d, n) = open();
        let reel = "https://www.instagram.com/reel/DgKQ6VIIvai/?dmpr=MTMxdGEza3h0b3hoYQ==";
        // A note saved before links got their own line: only the Source line.
        ensure_dirs(n.storage(), INBOX).unwrap();
        assert_eq!(n.create_note(INBOX, "Reel", format!("{}\n", source_line(reel)).as_bytes(), now()).unwrap(), "Inbox/Reel.md");
        let again = save(&n, reel, "Reel", &[], now()).unwrap();
        assert_eq!(again.note, "Inbox/Reel.md");
        assert!(!again.created);
        assert_eq!(again.added, 1, "sharing it again adds the player line");
        assert_eq!(read(&n, "Inbox/Reel.md"), format!("{reel}\n\n{}\n", source_line(reel)));
        let third = save(&n, reel, "Reel", &[], now()).unwrap();
        assert_eq!((third.added, third.created), (0, false), "the line is there already");
        assert_eq!(read(&n, "Inbox/Reel.md"), format!("{reel}\n\n{}\n", source_line(reel)));

        let post = save(&n, "\"Nice light\"\nhttps://www.instagram.com/p/C9xYZ12ab/", "Post", &[], now()).unwrap();
        assert!(post.created);
        assert_eq!(read(&n, &post.note), "https://www.instagram.com/p/C9xYZ12ab/\n\nNice light\n\nSource: [https://www.instagram.com/p/C9xYZ12ab/](https://www.instagram.com/p/C9xYZ12ab/)\n");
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
    fn a_page_saved_before_is_found_in_whatever_folder_its_note_moved_to() {
        let (_d, n) = open();
        let first = save(&n, "One https://a.com/p", "Page", &[], now()).unwrap();
        n.create_folder("", "Work").unwrap();
        n.create_folder("Work", "Clients").unwrap();
        let moved = move_saved(&n, &first.note, "Work/Clients").unwrap();
        assert_eq!(moved, "Work/Clients/Page.md");
        let again = save(&n, "Two https://a.com/p", "Page", &[], now()).unwrap();
        assert!(!again.created);
        assert_eq!(again.note, "Work/Clients/Page.md");
        assert!(read(&n, &again.note).contains("One") && read(&n, &again.note).contains("Two"));
        assert!(n.list(INBOX).unwrap().is_empty(), "no second note in Inbox");
        // A note in the trash or in Attachments is not the page's note.
        n.delete_note(&again.note, now()).unwrap();
        let third = save(&n, "Three https://a.com/p", "Page", &[], now()).unwrap();
        assert!(third.created);
        assert_eq!(third.note, "Inbox/Page.md");
    }

    #[test]
    fn moving_a_share_fixes_its_picture_links_and_never_overwrites() {
        let (_d, n) = open();
        let f = attachment_slot(n.storage(), "a b.png", now()).unwrap();
        let s = save(&n, "", "Snap", &[Attached { path: f.clone(), kind: "image".into() }], now()).unwrap();
        n.create_folder("", "Work").unwrap();
        n.create_folder("Work", "Deep").unwrap();
        let deep = move_saved(&n, &s.note, "Work/Deep").unwrap();
        assert_eq!(read(&n, &deep), "![a b](<../../Attachments/2026-12/a b.png>)\n");
        let top = move_saved(&n, &deep, "Work").unwrap();
        assert_eq!(read(&n, &top), "![a b](<../Attachments/2026-12/a b.png>)\n");
        assert_eq!(move_saved(&n, &top, "Work").unwrap(), top, "already there");

        // The same name in the folder: this one becomes "Snap (2)".
        let other = save(&n, "", "Snap", &[Attached { path: f, kind: "image".into() }], now()).unwrap();
        assert_eq!(other.note, "Inbox/Snap.md");
        let second = move_saved(&n, &other.note, "Work").unwrap();
        assert_eq!(second, "Work/Snap (2).md");
        assert_eq!(read(&n, "Work/Snap.md"), "![a b](<../Attachments/2026-12/a b.png>)\n");

        // Folders it can't go into, and one that's gone: the note stays put.
        let left = save(&n, "Left https://b.com", "Left", &[], now()).unwrap();
        for bad in ["", ".trash", "Attachments", "Attachments/2026-12", "Work/.hidden"] {
            assert!(move_saved(&n, &left.note, bad).is_err(), "{bad}");
        }
        assert!(matches!(move_saved(&n, &left.note, "Gone"), Err(Error::NotFound(_))));
        assert_eq!(n.storage().stat(&left.note).unwrap().map(|e| e.is_dir), Some(false));
    }

    #[test]
    fn undo_after_a_move_puts_an_added_to_note_back_where_it_was() {
        let (_d, n) = open();
        n.create_folder("", "Work").unwrap();
        let first = save(&n, "One https://a.com/p", "Page", &[], now()).unwrap();
        let before = read(&n, &first.note);
        let second = save(&n, "Two https://a.com/p", "Page", &[], now()).unwrap();
        let moved = move_saved(&n, &second.note, "Work").unwrap();
        let undone = Saved { note: moved.clone(), origin: Some(second.note.clone()), ..second.clone() };
        undo(&n, Some(&undone), &[]).unwrap();
        assert_eq!(read(&n, &first.note), before);
        assert_eq!(n.storage().stat(&moved).unwrap(), None);

        // A new note that was moved is simply removed.
        let made = save(&n, "New https://c.com", "New", &[], now()).unwrap();
        let there = move_saved(&n, &made.note, "Work").unwrap();
        undo(&n, Some(&Saved { note: there.clone(), origin: Some(made.note.clone()), ..made }), &[]).unwrap();
        assert_eq!(n.storage().stat(&there).unwrap(), None);
    }

    #[test]
    fn folders_put_inbox_first_then_the_newest() {
        let (_d, n) = open();
        assert_eq!(folders(&n).unwrap().iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["Inbox"]);
        for f in ["Work", "Home", "Attachments", ".trash2", "node_modules"] {
            n.storage().create_dir("", f).unwrap();
        }
        n.create_folder("Work", "Clients").unwrap();
        let s = n.storage();
        s.create_file("Home", "a.md", b"a").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        s.create_file("Work/Clients", "b.md", b"b").unwrap();
        save(&n, "x https://a.com", "A", &[], now()).unwrap();
        let got: Vec<String> = folders(&n).unwrap().into_iter().map(|f| f.path).collect();
        assert_eq!(got, ["Inbox", "Work/Clients", "Home", "Work"]);
    }

    #[test]
    fn titles_and_hosts() {
        assert_eq!(title_for("  A  post ", "", "", ""), "A post");
        assert_eq!(title_for("", "", "https://www.example.com/a/b/", ""), "example.com");
        assert_eq!(title_for("https://x.y", "", "", "some words here"), "some words here");
        assert_eq!(title_for("Including link: https://x.y/", "", "", "some words"), "some words");
        assert_eq!(title_for("", "The Page", "https://x.y/", "some words"), "The Page");
        assert_eq!(title_for("", "", "", ""), "Shared");
        let long = "Markets slid on Tuesday as investors weighed the latest inflation figures against hopes";
        assert_eq!(title_for("", "", "", long), "Markets slid on Tuesday as investors weighed the latest");
        assert_eq!(host_of("https://www.youtube.com/watch?v=x"), "youtube.com");
        assert_eq!(link_to("Inbox", "Attachments/2026-12/a b.png"), "<../Attachments/2026-12/a b.png>");
    }

    /// What Chrome on the Pixel 7a handed over for a highlight on bloomberg.com
    /// (Rohit's recording, Dec 2026): no title, and an "Including link:" line.
    #[test]
    fn a_chrome_including_link_share_is_named_after_the_page() {
        let text = "Including link: https://www.bloomberg.com/\n\"Stocks rose as traders bet the Fed will cut rates\"\nhttps://www.bloomberg.com/news/articles/2026-12-04/stocks-rise#:~:text=Stocks%20rose";
        let (w, u) = split(text);
        assert_eq!(w, "Stocks rose as traders bet the Fed will cut rates");
        assert!(u.starts_with("https://www.bloomberg.com/news/articles/"));
        assert_eq!(split("Including link: https://a.com/p"), (String::new(), "https://a.com/p".to_string()));

        let (_d, n) = open();
        let html = r#"<html><head><meta charset="utf-8"><title>Bloomberg</title>
            <meta content="Stocks Rise as Traders Bet on Fed Cut &amp; Bonds Rally" property="og:title"></head>"#;
        let s = save_with_page(&n, text, "Including link: https://www.bloomberg.com/", html, &[], now()).unwrap();
        assert_eq!(s.note, "Inbox/Stocks Rise as Traders Bet on Fed Cut & Bonds Rally.md");
        let body = read(&n, &s.note);
        assert!(!body.contains("Including link"), "{body}");
        assert!(body.starts_with("Stocks rose as traders"), "{body}");
        assert!(body.contains("Source: [https://www.bloomberg.com/news/articles/2026-12-04/stocks-rise]"), "{body}");

        // Offline (nothing fetched): the first words of the highlight.
        let (_d, n) = open();
        let s = save_with_page(&n, text, "Including link: https://www.bloomberg.com/", "", &[], now()).unwrap();
        assert_eq!(s.note, "Inbox/Stocks rose as traders bet the Fed will cut rates.md");
    }

    #[test]
    fn page_titles_from_html() {
        assert_eq!(title_from_html("<title>  A &quot;good&quot;\n page &#8212; Site </title>"), "A \"good\" page \u{2014} Site");
        assert_eq!(title_from_html("<meta name='twitter:title' content='Tw'><title>T</title>"), "Tw");
        assert_eq!(title_from_html(r#"<meta property="og:title" content="OG"><title>T</title>"#), "OG");
        assert_eq!(title_from_html("<title>Are you a robot?</title>"), "");
        assert_eq!(title_from_html("<title>Just a moment...</title>"), "");
        assert_eq!(title_from_html("<p>no title</p>"), "");
        assert_eq!(title_from_html("<title>Error rates fall in new chips</title>"), "Error rates fall in new chips");
        assert_eq!(title_from_html("<title>Access Denied | Site</title>"), "");
        assert_eq!(title_from_html(""), "");
        assert_eq!(title_from_html("<title>Fish &amp chips &#x41;</title>"), "Fish &amp chips A");
    }
}
