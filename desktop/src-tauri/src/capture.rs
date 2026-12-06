//! Saving from the browser: highlights, pictures, GIFs, videos and links sent by the
//! shadow notes browser extension.
//!
//! The rules are the ones the old Shadow extension and share screen followed:
//!
//! - Everything saved from one article goes into one note. The article is known by
//!   its link, cleaned of tracking parameters and `#:~:text=` highlight anchors, and
//!   the note is the one whose `Source: [link](link)` line matches it, wherever the
//!   note is in the notes folder (so moving or renaming it does not split it).
//! - A new save goes under a `---` divider and the Source line moves to the bottom.
//! - A highlight or file already in the note is not added again.
//! - If the article's note is in the trash, it is put back first.
//! - A new note goes in Inbox, named after the page title.
//!
//! Pictures and videos are copied into `Attachments/<year>-<month>/` like a pasted
//! file. When one cannot be downloaded, the note gets its web link instead.

use crate::attachments::{self, MAX_ATTACHMENT_BYTES};
use crate::vault::{self, read_text, Result, Vault, INBOX, TRASH};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use url::Url;

/// Query parameters that only say where a visit came from. The same list as the
/// old app's `cleanSourceUrl`.
const TRACKING: &[&str] = &[
    "utm_source", "utm_medium", "utm_campaign", "utm_term", "utm_content", "fbclid", "gclid", "ref", "source",
    "platform", "mc_cid", "mc_eid", "igsh", "igshid",
];

/// Pictures and files sent by the extension itself (from `data:` and `blob:` links)
/// are at most this big; bigger ones come as a web link and are downloaded here.
const MAX_INLINE_BYTES: usize = 32 * 1024 * 1024;

/// What the extension asks for.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Request {
    /// "Are you there?" The popup uses it to show whether saving works.
    Ping,
    Save(Save),
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Save {
    /// The page the things were saved from (the tab's address, as it is).
    pub url: String,
    pub title: String,
    /// In the order they appear on the page.
    pub items: Vec<Item>,
}

/// One thing to save.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Item {
    /// `text`, `image`, `video`, `audio` or `link`.
    pub kind: String,
    /// The words, for `text`.
    pub text: String,
    /// Where the picture, video or link points.
    pub src: String,
    /// A picture's alt text, or a link's words.
    pub alt: String,
    /// The file itself, base64, when the page made it (`data:` and `blob:` links).
    pub data: Option<String>,
    /// Its type, when `data` is given ("image/png").
    pub mime: String,
}

/// What happened, for the message the extension shows on the page.
#[derive(Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// The note, from the top of the notes folder ("Inbox/Some article.md").
    pub note: String,
    /// True when the note was made just now.
    pub created: bool,
    /// True when the note was in the trash and was put back.
    pub restored: bool,
    /// Highlights and files added.
    pub added: usize,
    /// Highlights and files that were already in the note.
    pub skipped: usize,
    /// Things that could not be saved as asked, in plain words.
    pub warnings: Vec<String>,
}

/// A file from the web.
pub struct Fetched {
    pub bytes: Vec<u8>,
    /// From the `Content-Type` header, lower case, without parameters.
    pub mime: String,
    /// Where it ended up after redirects.
    pub url: String,
}

/// Downloads files for a save. Tests use a stand-in.
pub type Fetch<'a> = &'a dyn Fn(&Url, &str) -> Result<Fetched>;

pub fn handle(v: &Vault, req: Request, fetch: Fetch) -> serde_json::Value {
    let result = match req {
        Request::Ping => Ok(serde_json::json!({
            "version": env!("CARGO_PKG_VERSION"),
            "folder": v.root().to_string_lossy(),
        })),
        Request::Save(save) => {
            let _lock = Lock::take(v.root());
            save_to_note(v, &save, fetch).map(|o| serde_json::to_value(o).unwrap_or_default())
        }
    };
    match result {
        Ok(serde_json::Value::Object(mut map)) => {
            map.insert("ok".into(), true.into());
            serde_json::Value::Object(map)
        }
        Ok(_) => serde_json::json!({ "ok": true }),
        Err(e) => serde_json::json!({ "ok": false, "error": e }),
    }
}

/// The article link that decides which note a save goes in: the page address
/// without `#:~:text=` highlight anchors, `#` parts, tracking parameters and the
/// `/` after a bare domain. Empty for no address.
pub fn clean_url(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    // Chrome's "copy link to highlight" anchors, written plainly or encoded.
    for marker in ["#:~:text=", "%23:~:text=", ":~:text=", "%3A~%3Atext%3D"] {
        let lower = s.to_ascii_lowercase();
        if let Some(i) = lower.find(&marker.to_ascii_lowercase()) {
            s.truncate(i);
        }
    }
    let s = s.trim_end_matches('#').trim_end_matches("%23").to_string();
    let Ok(mut u) = Url::parse(&s) else { return s };
    if !matches!(u.scheme(), "http" | "https") {
        u.set_fragment(None);
        return u.to_string();
    }
    let pairs: Vec<(String, String)> = u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    let kept: Vec<&(String, String)> = pairs.iter().filter(|(k, _)| !TRACKING.contains(&k.as_str())).collect();
    if kept.len() != pairs.len() {
        if kept.is_empty() {
            u.set_query(None);
        } else {
            u.query_pairs_mut().clear().extend_pairs(kept.iter().map(|(k, v)| (k, v)));
        }
    }
    if u.query() == Some("") {
        u.set_query(None);
    }
    let mut out = format!("{}{}", u.origin().ascii_serialization(), if u.path() == "/" { "" } else { u.path() });
    if let Some(q) = u.query() {
        out.push('?');
        out.push_str(q);
    }
    out
}

/// `Source: [link](link)`, written so any Markdown viewer shows it as a link.
pub fn source_line(url: &str) -> String {
    let label = url.replace('[', "\\[").replace(']', "\\]");
    let target = url.replace(' ', "%20").replace('(', "%28").replace(')', "%29").replace('<', "%3C").replace('>', "%3E");
    format!("Source: [{label}]({target})")
}

/// The article link on a Source line (`Source: [x](link)`, `> Source: link`), cleaned.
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

fn same_article(a: &str, b: &str) -> bool {
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

/// Where the article's note is.
#[derive(Debug, PartialEq, Eq)]
enum Found {
    Note(String),
    /// In the trash, by its trash id.
    Trashed(String),
}

fn mentions(text: &str, url: &str) -> bool {
    text.lines().any(|l| l.contains("Source:") && source_of(l).is_some_and(|s| same_article(&s, url)))
}

/// The note for `url`: one in Inbox first, then the one changed most recently;
/// failing that, a note in the trash.
fn find_note(v: &Vault, url: &str) -> Result<Option<Found>> {
    if url.is_empty() {
        return Ok(None);
    }
    let mut notes = Vec::new();
    vault::collect_notes(&v.tree()?, &mut notes);
    let mut best: Option<(bool, SystemTime, String)> = None;
    for rel in notes {
        let path = v.root().join(&rel);
        let Ok(text) = read_text(&path) else { continue };
        if !mentions(&text, url) {
            continue;
        }
        let key = (rel.starts_with(&format!("{INBOX}/")), fs::metadata(&path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH), rel);
        if best.as_ref().is_none_or(|b| (key.0, key.1) > (b.0, b.1)) {
            best = Some(key);
        }
    }
    if let Some((_, _, rel)) = best {
        return Ok(Some(Found::Note(rel)));
    }
    // Only notes deleted on their own: one inside a deleted folder would bring the
    // whole folder back.
    for t in v.trash()? {
        if t.kind != vault::Kind::Note || !t.original.to_lowercase().ends_with(".md") {
            continue;
        }
        let path = v.root().join(TRASH).join(&t.id);
        if read_text(&path).is_ok_and(|text| mentions(&text, url)) {
            return Ok(Some(Found::Trashed(t.id)));
        }
    }
    Ok(None)
}

/// The name for a new note.
fn title_for(save: &Save, url: &str) -> String {
    let t = save.title.split_whitespace().collect::<Vec<_>>().join(" ");
    if !t.is_empty() && !t.starts_with("http://") && !t.starts_with("https://") {
        return t;
    }
    if let Ok(u) = Url::parse(url) {
        if let Some(host) = u.host_str() {
            let path = u.path().trim_end_matches('/');
            return format!("{}{}", host.trim_start_matches("www."), path);
        }
    }
    let first = save.items.iter().find(|i| i.kind == "text").map(|i| i.text.trim()).unwrap_or("");
    let words: String = first.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(50).collect();
    if words.is_empty() { "Saved from the web".into() } else { words }
}

/// Highlighted words as Markdown: line breaks kept, and anything that looks like an
/// HTML tag shown as text rather than taken as one.
fn text_block(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let mut out = String::new();
    let mut blank = 0;
    for line in lines {
        if line.trim().is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            // One blank line between paragraphs; a single break stays a line break.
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

/// The note's text without its Source line for `url`, and whatever came after it.
fn split_source(text: &str, url: &str) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !(l.contains("Source:") && source_of(l).is_some_and(|s| same_article(&s, url)))).collect();
    lines.join("\n").trim().to_string()
}

/// What a link to a downloaded file looks like in a note.
fn media_line(kind: &str, alt: &str, link: &str, name: &str) -> String {
    let alt: String = alt.replace(['[', ']', '\n', '\r'], " ").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect();
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    let alt = if alt.is_empty() { stem.to_string() } else { alt };
    match attachments_kind(name) {
        "file" if kind == "link" || kind == "file" => format!("[{}]({link})", name.replace(['[', ']'], " ")),
        _ => format!("![{alt}]({link})"),
    }
}

/// Mirrors `kindOf` in media.ts: how the app shows a file.
fn attachments_kind(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "avif" | "ico" => "image",
        "mp4" | "webm" | "mov" | "m4v" | "ogv" => "video",
        "mp3" | "m4a" | "wav" | "ogg" | "oga" | "flac" | "aac" | "opus" => "audio",
        _ => "file",
    }
}

fn ext_for_mime(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" | "image/pjpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "image/avif" => "avif",
        "image/bmp" => "bmp",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "video/ogg" => "ogv",
        "audio/mpeg" => "mp3",
        "audio/mp4" | "audio/x-m4a" => "m4a",
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav",
        "audio/ogg" => "ogg",
        "audio/flac" => "flac",
        "audio/aac" => "aac",
        "application/pdf" => "pdf",
        _ => return None,
    })
}

/// A file name for something downloaded from `url`: its last path part (or its alt
/// text, for a picture the page made itself), with the right extension for what it
/// turned out to be.
fn file_name(url: &str, mime: &str, kind: &str, alt: &str) -> String {
    let last = Url::parse(url)
        .ok()
        .and_then(|u| u.path_segments().and_then(|mut s| s.next_back().map(str::to_string)))
        .unwrap_or_default();
    let last = percent_decode(&last);
    let fallback = match kind {
        "image" => "Image",
        "video" => "Video",
        "audio" => "Audio",
        _ => "Download",
    };
    let alt: String = alt.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
    let name = vault::clean_name(&last)
        .or_else(|| vault::clean_name(&alt))
        .unwrap_or_else(|| fallback.into());
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let Some(want) = ext_for_mime(mime) else { return name };
    if ext == want || (want == "jpg" && ext == "jpeg") {
        return name;
    }
    // "photo.php" served as a JPEG becomes "photo.jpg"; "report.v2" as a PDF, "report.v2.pdf".
    const PAGES: &[&str] = &["php", "asp", "aspx", "jsp", "cgi", "html", "htm", "ashx", "axd", "pl"];
    match name.rsplit_once('.') {
        Some((stem, _)) if PAGES.contains(&ext.as_str()) || attachments_kind(&name) != "file" => format!("{stem}.{want}"),
        _ => format!("{name}.{want}"),
    }
}

fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_else(|| s.to_string())
}

/// Files that would run a program: never downloaded, saved as a link instead.
/// Also anything that isn't a known safe kind of file (a script for an installed
/// language, for example), since a page chooses the name.
fn runnable(name: &str) -> bool {
    !attachments::opens_safely(Path::new(name))
}

/// Links worth downloading rather than showing as a link card.
fn looks_like_file(url: &str) -> bool {
    let path = Url::parse(url).map(|u| u.path().to_ascii_lowercase()).unwrap_or_default();
    let ext = path.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    attachments_kind(&path) != "file"
        || matches!(ext, "pdf" | "zip" | "docx" | "doc" | "xlsx" | "xls" | "pptx" | "ppt" | "csv" | "txt" | "epub" | "md")
}

pub(crate) fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    let s = s.split_once("base64,").map(|(_, d)| d).unwrap_or(s);
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut acc = 0u32;
    let mut bits = 0;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

fn is_youtube(url: &str) -> bool {
    Url::parse(url).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").trim_start_matches("m.").to_string())).is_some_and(|h| {
        h == "youtube.com" || h == "youtu.be" || h == "music.youtube.com"
    })
}

/// Builds the Markdown for one save, downloading files as it goes. `note_dir` is the
/// folder of the note it goes in; `body` is what the note holds already.
fn block_for(v: &Vault, save: &Save, page: &str, note_dir: &str, body: &str, fetch: Fetch, out: &mut Outcome) -> String {
    let body_squashed = squash(body);
    let linked = attachments::linked(&format!("{note_dir}/x.md"), body);
    let mut parts: Vec<String> = Vec::new();
    let mut fresh_files: Vec<Vec<u8>> = Vec::new();
    for item in &save.items {
        match item.kind.as_str() {
            "text" => {
                let md = text_block(&item.text);
                if md.is_empty() {
                    continue;
                }
                let squashed = squash(&item.text);
                if body_squashed.contains(&squashed) || body_squashed.contains(&squash(&md)) {
                    out.skipped += 1;
                } else {
                    parts.push(md);
                    out.added += 1;
                }
            }
            "image" | "video" | "audio" | "link" => {
                if let Some(line) = media_for(v, item, page, note_dir, body, &linked, &mut fresh_files, fetch, out) {
                    parts.push(line);
                    out.added += 1;
                }
            }
            _ => {}
        }
    }
    parts.join("\n\n")
}

#[allow(clippy::too_many_arguments)]
fn media_for(
    v: &Vault,
    item: &Item,
    page: &str,
    note_dir: &str,
    body: &str,
    linked: &std::collections::BTreeSet<String>,
    fresh: &mut Vec<Vec<u8>>,
    fetch: Fetch,
    out: &mut Outcome,
) -> Option<String> {
    let kind = item.kind.as_str();
    let what = match kind {
        "image" => "picture",
        "video" => "video",
        "audio" => "audio",
        _ => "file",
    };
    let web = Url::parse(item.src.trim()).ok().filter(|u| matches!(u.scheme(), "http" | "https"));
    let skip = |out: &mut Outcome| {
        out.skipped += 1;
        None
    };
    // A link to a page (not a file) is a link card: the address on a line of its own.
    if kind == "link" {
        let Some(u) = web.as_ref() else {
            out.warnings.push("That link can't be saved.".into());
            return None;
        };
        if !looks_like_file(u.as_str()) {
            return if body.lines().any(|l| l.trim() == u.as_str()) { skip(out) } else { Some(u.to_string()) };
        }
    }
    // The file itself: sent by the extension, or downloaded here.
    let got: std::result::Result<(Vec<u8>, String, String), String> = match (&item.data, &web) {
        (Some(data), _) => match decode_base64(data) {
            Some(bytes) if bytes.len() <= MAX_INLINE_BYTES => {
                let mime = item.mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
                let name = match web.as_ref() {
                    Some(u) => file_name(u.as_str(), &mime, kind, &item.alt),
                    None => file_name("", &mime, kind, &item.alt),
                };
                // The page picks the type and the alt text, so it could name its
                // "picture" invoice.hta; a program is never saved.
                if runnable(&name) {
                    Err(format!("\"{name}\" isn't a kind of file shadow notes saves"))
                } else {
                    Ok((bytes, mime, name))
                }
            }
            _ => Err(format!("The {what} was too big to save")),
        },
        (None, Some(u)) => {
            let guess = file_name(u.as_str(), "", kind, &item.alt);
            // Only a guess until the file's type is known: a page address such as
            // chart.php may well be a picture. Programs are not even downloaded.
            if attachments::is_runnable(Path::new(&guess)) {
                Err(format!("\"{guess}\" is a program, so only its link was saved"))
            } else {
                fetch(u, page).and_then(|f| {
                    if f.mime.contains("html") {
                        return Err(format!("The {what} is a web page, not a file"));
                    }
                    let name = file_name(&f.url, &f.mime, kind, &item.alt);
                    if runnable(&name) {
                        return Err(format!("\"{name}\" isn't a kind of file shadow notes saves, so only its link was saved"));
                    }
                    Ok((f.bytes, f.mime, name))
                })
            }
        }
        (None, None) => Err(String::new()),
    };
    match got {
        Ok((bytes, _mime, name)) => {
            // The same file already in this note (or saved twice in one go) is not added again.
            let dup_on_disk = linked.iter().any(|rel| {
                v.resolve(rel).ok().is_some_and(|p| fs::metadata(&p).is_ok_and(|m| m.len() as usize == bytes.len()) && fs::read(&p).is_ok_and(|b| b == bytes))
            });
            if dup_on_disk || fresh.contains(&bytes) {
                return skip(out);
            }
            match attachments::save(v, &name, &bytes) {
                Ok(rel) => {
                    // Windows then treats it like any other download (SmartScreen,
                    // Protected View in Office).
                    if let Ok(path) = v.resolve(&rel) {
                        attachments::mark_from_web(&path, item.src.trim(), page);
                    }
                    fresh.push(bytes);
                    let link = attachments::link_to(note_dir, &rel);
                    Some(media_line(kind, &item.alt, &link, rel.rsplit('/').next().unwrap_or(&name)))
                }
                Err(e) => fallback(item, kind, what, page, body, e, out),
            }
        }
        Err(e) => fallback(item, kind, what, page, body, e, out),
    }
}

/// When a file can't be saved (`reason` says why, or is empty): its web link as a
/// card, or for a streaming video on YouTube, the video's page, which the app shows
/// as a player.
fn fallback(item: &Item, kind: &str, what: &str, page: &str, body: &str, reason: String, out: &mut Outcome) -> Option<String> {
    let src = item.src.trim();
    // YouTube or an Instagram post: the page itself plays in the note.
    let youtube = matches!(kind, "video" | "audio") && (is_youtube(page) || shadow_core::links::playable(page));
    let line = if youtube {
        Some(page.to_string())
    } else if src.starts_with("http://") || src.starts_with("https://") {
        Some(src.to_string())
    } else {
        None
    };
    match line {
        Some(l) if body.lines().any(|b| b.trim() == l) => {
            out.skipped += 1;
            None
        }
        Some(l) => {
            if !youtube {
                out.warnings.push(if reason.contains("link was saved") {
                    format!("{reason}.")
                } else if reason.is_empty() {
                    format!("The {what} couldn't be downloaded, so its link was saved instead.")
                } else {
                    format!("{reason}, so its link was saved instead.")
                });
            }
            Some(l)
        }
        None => {
            out.warnings.push(if matches!(kind, "video" | "audio") {
                format!("This {what} streams, so there is no file to save.")
            } else if reason.is_empty() {
                format!("The {what} couldn't be saved.")
            } else {
                format!("{reason}.")
            });
            None
        }
    }
}

/// Saves `save` into its article's note and says what happened.
pub fn save_to_note(v: &Vault, save: &Save, fetch: Fetch) -> Result<Outcome> {
    let url = clean_url(&save.url);
    let mut out = Outcome::default();
    let found = find_note(v, &url)?;
    let rel = match found {
        Some(Found::Note(rel)) => rel,
        Some(Found::Trashed(id)) => {
            out.restored = true;
            v.restore(&id)?
        }
        None => {
            let inbox = v.resolve(INBOX)?;
            fs::create_dir_all(&inbox).map_err(|e| e.to_string())?;
            out.created = true;
            String::new()
        }
    };
    let note_dir = if rel.is_empty() { INBOX.to_string() } else { rel.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default() };
    let existing = if rel.is_empty() { String::new() } else { v.read_note(&rel)? };
    let body = split_source(&existing, &url);
    let mut block = block_for(v, save, &url, &note_dir, &body, fetch, &mut out);
    // A YouTube video or an Instagram post: its link on a line of its own, which
    // the app shows as a player (once, whatever was saved from the page).
    if shadow_core::links::playable(&url) && !shadow_core::links::has_line(&body, &url) && !shadow_core::links::has_line(&block, &url) {
        block = if block.is_empty() { url.clone() } else { format!("{url}\n\n{block}") };
        if !out.created {
            out.added += 1;
        }
    }

    if block.is_empty() && !out.created {
        // Nothing new: the note is left exactly as it was.
        out.note = rel;
        return Ok(out);
    }
    let mut text = body;
    if !block.is_empty() {
        if !text.is_empty() {
            text.push_str("\n\n---\n\n");
        }
        text.push_str(&block);
    }
    if !url.is_empty() {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(&source_line(&url));
    }
    text.push('\n');

    let rel = if rel.is_empty() {
        if out.added == 0 && url.is_empty() {
            return Err("there was nothing to save".into());
        }
        v.create_note(INBOX, &title_for(save, &url))?
    } else {
        rel
    };
    let saved = v.write_note(&rel, &text, if out.created { Some("") } else { Some(existing.as_str()) })?;
    if saved != vault::Saved::Saved {
        // Changed in the moment between reading and writing: try once more on the new text.
        return Err("the note was being changed at the same moment; please save again".into());
    }
    out.note = rel;
    Ok(out)
}

/// Downloads a file the way a browser would, from the web only (never this computer
/// or the local network), up to the attachment size limit.
pub fn download(url: &Url, referer: &str) -> Result<Fetched> {
    let agent = crate::preview::agent_builder()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36 shadow-notes")
        .build();
    let mut req = agent.get(url.as_str()).set("Accept", "image/avif,image/webp,image/*,video/*,audio/*,*/*;q=0.8");
    if referer.starts_with("http") {
        req = req.set("Referer", referer);
    }
    let res = req.call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("The site refused the download ({code})"),
        _ => "The download didn't go through".to_string(),
    })?;
    let final_url = res.get_url().to_string();
    let mime = res.content_type().to_ascii_lowercase();
    if let Some(len) = res.header("Content-Length").and_then(|l| l.parse::<usize>().ok()) {
        if len > MAX_ATTACHMENT_BYTES {
            return Err(format!("The file is over {} MB", MAX_ATTACHMENT_BYTES / 1024 / 1024));
        }
    }
    let mut bytes = Vec::new();
    res.into_reader()
        .take(MAX_ATTACHMENT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "The download stopped half way".to_string())?;
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(format!("The file is over {} MB", MAX_ATTACHMENT_BYTES / 1024 / 1024));
    }
    Ok(Fetched { bytes, mime, url: final_url })
}

/// Saves from two browsers (or two quick clicks) one at a time, so neither is lost.
struct Lock(Option<PathBuf>);

impl Lock {
    fn take(root: &Path) -> Self {
        let path = root.join(".capture.lock");
        for _ in 0..200 {
            match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => return Lock(Some(path)),
                Err(_) => {
                    // A lock left by a save that crashed is ignored after half a minute.
                    let stale = fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .is_some_and(|age| age > Duration::from_secs(30));
                    if stale {
                        let _ = fs::remove_file(&path);
                        continue;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
        Lock(None)
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = fs::remove_file(p);
        }
    }
}

/// Runs as the browser's helper: Chrome, Edge or Brave start the app with the
/// extension's address as its argument, send one message on stdin (4-byte length,
/// then JSON) and read one answer on stdout.
pub fn run_native_host(root: PathBuf) {
    use std::io::Write;
    let reply = |value: serde_json::Value| {
        let bytes = serde_json::to_vec(&value).unwrap_or_default();
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(&(bytes.len() as u32).to_ne_bytes());
        let _ = out.write_all(&bytes);
        let _ = out.flush();
    };
    let mut stdin = std::io::stdin().lock();
    let mut len = [0u8; 4];
    if stdin.read_exact(&mut len).is_err() {
        return;
    }
    let len = u32::from_ne_bytes(len) as usize;
    if len > 64 * 1024 * 1024 {
        reply(serde_json::json!({ "ok": false, "error": "that is too much to save at once" }));
        return;
    }
    let mut buf = vec![0u8; len];
    if stdin.read_exact(&mut buf).is_err() {
        return;
    }
    let value = match serde_json::from_slice::<Request>(&buf) {
        Err(e) => serde_json::json!({ "ok": false, "error": format!("shadow notes didn't understand the request: {e}") }),
        Ok(req) => match Vault::open(root) {
            Err(e) => serde_json::json!({ "ok": false, "error": format!("the notes folder can't be opened: {e}") }),
            Ok(v) => handle(&v, req, &download),
        },
    };
    reply(value);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path().join("Shadow")).unwrap();
        (dir, v)
    }

    fn no_web(_: &Url, _: &str) -> Result<Fetched> {
        Err("offline".into())
    }

    fn text(s: &str) -> Item {
        Item { kind: "text".into(), text: s.into(), ..Default::default() }
    }

    fn save(v: &Vault, url: &str, title: &str, items: Vec<Item>) -> Outcome {
        save_to_note(v, &Save { url: url.into(), title: title.into(), items }, &no_web).unwrap()
    }

    #[test]
    fn cleans_links_like_the_old_app() {
        assert_eq!(clean_url("https://example.com/"), "https://example.com");
        assert_eq!(clean_url("https://example.com/post/"), "https://example.com/post/");
        assert_eq!(
            clean_url("https://example.com/post?utm_source=x&id=7&fbclid=abc&gclid=1&ref=hn&source=tw&platform=a&mc_cid=1&mc_eid=2"),
            "https://example.com/post?id=7"
        );
        assert_eq!(clean_url("https://example.com/post?utm_medium=email"), "https://example.com/post");
        assert_eq!(clean_url("https://example.com/post#:~:text=hello%20world"), "https://example.com/post");
        assert_eq!(clean_url("https://example.com/post%23:~:text=hello"), "https://example.com/post");
        assert_eq!(clean_url("https://example.com/post#section-2"), "https://example.com/post");
        assert_eq!(clean_url("https://example.com/post#"), "https://example.com/post");
        assert_eq!(clean_url("  https://EXAMPLE.com/Post  "), "https://example.com/Post");
        assert_eq!(clean_url("https://www.youtube.com/watch?v=abc&utm_source=x"), "https://www.youtube.com/watch?v=abc");
        assert_eq!(clean_url(""), "");
    }

    #[test]
    fn reads_source_lines_old_and_new() {
        let url = "https://example.com/a(1)";
        assert_eq!(source_of(&source_line(url)).as_deref(), Some(url));
        assert_eq!(source_of("> Source: [https://example.com/x](https://example.com/x)").as_deref(), Some("https://example.com/x"));
        assert_eq!(source_of("Source: https://example.com/x?utm_source=a").as_deref(), Some("https://example.com/x"));
        assert_eq!(source_of("Sources are great"), None);
    }

    #[test]
    fn highlights_from_one_article_go_in_one_note() {
        let (_d, v) = vault();
        let a = save(&v, "https://example.com/post?utm_source=x", "Why tools shape thinking", vec![text("First highlight.")]);
        assert!(a.created);
        assert_eq!(a.note, "Inbox/Why tools shape thinking.md");
        let b = save(&v, "https://example.com/post#:~:text=second", "Why tools shape thinking", vec![text("Second highlight.")]);
        assert!(!b.created);
        assert_eq!(b.note, a.note);
        assert_eq!(
            v.read_note(&a.note).unwrap(),
            "First highlight.\n\n---\n\nSecond highlight.\n\nSource: [https://example.com/post](https://example.com/post)\n"
        );
        // Another article: another note.
        let c = save(&v, "https://example.com/other", "Why tools shape thinking", vec![text("Elsewhere.")]);
        assert_eq!(c.note, "Inbox/Why tools shape thinking 2.md");
    }

    #[test]
    fn repeats_are_skipped_and_the_note_left_alone() {
        let (_d, v) = vault();
        let a = save(&v, "https://example.com/p", "P", vec![text("Same words\nover two lines")]);
        let before = v.read_note(&a.note).unwrap();
        let b = save(&v, "https://example.com/p", "P", vec![text("same words over   two lines")]);
        assert_eq!((b.added, b.skipped), (0, 1));
        assert_eq!(v.read_note(&a.note).unwrap(), before);
    }

    #[test]
    fn finds_the_note_after_it_was_moved_and_renamed_and_keeps_agent_text() {
        let (_d, v) = vault();
        let a = save(&v, "https://example.com/p", "P", vec![text("One.")]);
        v.create_folder("", "Reading").unwrap();
        let moved = v.move_to(&a.note, "Reading").unwrap();
        let renamed = v.rename(&moved, "Tools").unwrap();
        // An agent adds a summary at the top.
        let t = v.read_note(&renamed).unwrap();
        v.write_note(&renamed, &format!("# Summary\n\nShort version.\n\n{t}"), None).unwrap();
        let b = save(&v, "https://example.com/p", "P", vec![text("Two.")]);
        assert_eq!(b.note, "Reading/Tools.md");
        let t = v.read_note(&b.note).unwrap();
        assert!(t.starts_with("# Summary\n\nShort version.\n\nOne.\n\n---\n\nTwo.\n\nSource:"), "{t}");
        assert_eq!(t.matches("Source:").count(), 1);
    }

    #[test]
    fn a_trashed_note_comes_back_and_gets_the_highlight() {
        let (_d, v) = vault();
        let a = save(&v, "https://example.com/p", "P", vec![text("One.")]);
        v.delete(&a.note).unwrap();
        let b = save(&v, "https://example.com/p", "P", vec![text("Two.")]);
        assert!(b.restored && !b.created);
        assert_eq!(b.note, a.note);
        assert!(v.read_note(&b.note).unwrap().contains("One.\n\n---\n\nTwo."));
        assert!(v.trash().unwrap().is_empty());
    }

    #[test]
    fn titles_and_text_are_made_safe() {
        let (_d, v) = vault();
        let a = save(&v, "https://example.com/p", "A/B: what? <now>", vec![text("Use <script>alert(1)</script> and 3 < 4\r\nnext line\n\n\nnew para")]);
        assert_eq!(a.note, "Inbox/A-B- what- -now-.md");
        let t = v.read_note(&a.note).unwrap();
        assert!(t.starts_with("Use &lt;script>alert(1)&lt;/script> and 3 < 4  \nnext line\n\nnew para\n\nSource:"), "{t}");
        let b = save(&v, "https://example.com/q", "", vec![text("x")]);
        assert_eq!(b.note, "Inbox/example.com-q.md");
    }

    #[test]
    fn saving_a_page_without_anything_else_makes_its_note_once() {
        let (_d, v) = vault();
        let a = save(&v, "https://example.com/p", "P", vec![]);
        assert!(a.created);
        assert_eq!(v.read_note(&a.note).unwrap(), "Source: [https://example.com/p](https://example.com/p)\n");
        let b = save(&v, "https://example.com/p", "P", vec![]);
        assert!(!b.created && b.added == 0);
    }

    fn png() -> Vec<u8> {
        attachments::encode_png(1, 1, &[255, 0, 0, 255]).unwrap()
    }

    fn b64(bytes: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for c in bytes.chunks(3) {
            let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
            let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
            out.push(T[(n >> 18) as usize & 63] as char);
            out.push(T[(n >> 12) as usize & 63] as char);
            out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
            out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
        }
        out
    }

    #[test]
    fn pictures_and_text_land_together_and_twice_is_once() {
        let (_d, v) = vault();
        let web = |u: &Url, referer: &str| -> Result<Fetched> {
            assert_eq!(referer, "https://example.com/p");
            match u.path() {
                "/chart.php" => Ok(Fetched { bytes: png(), mime: "image/png".into(), url: u.to_string() }),
                "/clip.gif" => Ok(Fetched { bytes: b"GIF89a-not-really".to_vec(), mime: "image/gif".into(), url: u.to_string() }),
                "/movie.mp4" => Ok(Fetched { bytes: b"mp4".to_vec(), mime: "video/mp4".into(), url: u.to_string() }),
                _ => Err("The site refused the download (403)".into()),
            }
        };
        let img = |src: &str, alt: &str| Item { kind: "image".into(), src: src.into(), alt: alt.into(), ..Default::default() };
        let s = Save {
            url: "https://example.com/p".into(),
            title: "P".into(),
            items: vec![text("Look at this:"), img("https://cdn.example.com/chart.php?id=1", "Revenue chart"), text("and that.")],
        };
        let a = save_to_note(&v, &s, &web).unwrap();
        assert_eq!((a.added, a.skipped), (3, 0));
        let t = v.read_note(&a.note).unwrap();
        assert!(t.starts_with("Look at this:\n\n![Revenue chart](../Attachments/"), "{t}");
        assert!(t.contains("/chart.png)\n\nand that.\n\nSource:"), "{t}");

        // The same picture again (here sent as bytes by the extension) is skipped.
        let again = Item { kind: "image".into(), data: Some(format!("data:image/png;base64,{}", b64(&png()))), mime: "image/png".into(), ..Default::default() };
        let b = save_to_note(&v, &Save { url: s.url.clone(), title: "P".into(), items: vec![again] }, &web).unwrap();
        assert_eq!((b.added, b.skipped), (0, 1));

        // A "picture" the page made up as a program is not saved, whatever its alt text says.
        let program = Item {
            kind: "image".into(),
            src: "blob:https://example.com/1".into(),
            alt: "invoice.hta".into(),
            data: Some(format!("data:application/hta;base64,{}", b64(b"<script>evil</script>"))),
            mime: "application/hta".into(),
            ..Default::default()
        };
        let p = save_to_note(&v, &Save { url: s.url.clone(), title: "P".into(), items: vec![program] }, &web).unwrap();
        assert_eq!(p.added, 0);
        assert!(p.warnings.iter().any(|w| w.contains("invoice.hta")), "{:?}", p.warnings);
        let mut files = Vec::new();
        for month in fs::read_dir(v.root().join("Attachments")).unwrap().flatten() {
            files.extend(fs::read_dir(month.path()).unwrap().flatten().map(|f| f.file_name().to_string_lossy().into_owned()));
        }
        assert!(!files.iter().any(|f| f.ends_with(".hta")), "{files:?}");

        // A GIF and a video file are downloaded; a blocked picture keeps its link.
        let c = save_to_note(
            &v,
            &Save {
                url: s.url.clone(),
                title: "P".into(),
                items: vec![
                    img("https://cdn.example.com/clip.gif", ""),
                    Item { kind: "video".into(), src: "https://cdn.example.com/movie.mp4".into(), ..Default::default() },
                    img("https://blocked.example.com/x.jpg", "x"),
                ],
            },
            &web,
        )
        .unwrap();
        assert_eq!(c.added, 3);
        assert_eq!(c.warnings, vec!["The site refused the download (403), so its link was saved instead."]);
        let t = v.read_note(&a.note).unwrap();
        assert!(t.contains("---\n\n![clip](../Attachments/"), "{t}");
        assert!(t.contains("/clip.gif)\n\n![movie](../Attachments/"), "{t}");
        assert!(t.contains("/movie.mp4)\n\nhttps://blocked.example.com/x.jpg\n\nSource:"), "{t}");
    }

    #[test]
    fn streaming_video_and_links() {
        let (_d, v) = vault();
        let video = Item { kind: "video".into(), src: "blob:https://www.youtube.com/123".into(), ..Default::default() };
        let a = save_to_note(&v, &Save { url: "https://www.youtube.com/watch?v=abc&t=5".into(), title: "A talk".into(), items: vec![video.clone()] }, &no_web).unwrap();
        let t = v.read_note(&a.note).unwrap();
        assert!(t.starts_with("https://www.youtube.com/watch?v=abc&t=5\n\nSource:"), "{t}");
        // An Instagram reel: its video streams too, so the page plays in the note.
        let ig = Item { kind: "video".into(), src: "blob:https://www.instagram.com/9".into(), ..Default::default() };
        let r = save_to_note(&v, &Save { url: "https://www.instagram.com/reel/DgKQ6VIIvai/?igsh=x".into(), title: "A reel".into(), items: vec![ig] }, &no_web).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let t = v.read_note(&r.note).unwrap();
        assert!(t.starts_with("https://www.instagram.com/reel/DgKQ6VIIvai/\n\nSource:"), "{t}");
        // Saving only the page (no items) still writes the player line, once.
        let p = save_to_note(&v, &Save { url: "https://www.instagram.com/p/C9xYZ12ab/".into(), title: "A post".into(), items: vec![] }, &no_web).unwrap();
        let t = v.read_note(&p.note).unwrap();
        assert!(t.starts_with("https://www.instagram.com/p/C9xYZ12ab/\n\nSource:"), "{t}");
        let p2 = save_to_note(&v, &Save { url: "https://www.instagram.com/p/C9xYZ12ab/".into(), title: "A post".into(), items: vec![] }, &no_web).unwrap();
        assert_eq!(p2.added, 0);
        assert_eq!(v.read_note(&p.note).unwrap(), t);
        let b = save_to_note(&v, &Save { url: "https://example.com/live".into(), title: "Live".into(), items: vec![video] }, &no_web).unwrap();
        assert_eq!(b.warnings, vec!["This video streams, so there is no file to save."]);
        assert!(b.created);

        let link = |src: &str| Item { kind: "link".into(), src: src.into(), ..Default::default() };
        let c = save_to_note(&v, &Save { url: "https://example.com/p".into(), title: "P".into(), items: vec![link("https://other.example.com/article"), link("https://x.example.com/report.pdf")] }, &no_web).unwrap();
        let t = v.read_note(&c.note).unwrap();
        assert!(t.starts_with("https://other.example.com/article\n\nhttps://x.example.com/report.pdf\n\nSource:"), "{t}");
        assert_eq!(c.warnings, vec!["offline, so its link was saved instead."]);
        // A link to a file that downloads is a file card.
        let web = |u: &Url, _: &str| -> Result<Fetched> { Ok(Fetched { bytes: b"%PDF".to_vec(), mime: "application/pdf".into(), url: u.to_string() }) };
        let d = save_to_note(&v, &Save { url: "https://example.com/p".into(), title: "P".into(), items: vec![link("https://x.example.com/report.pdf")] }, &web).unwrap();
        assert_eq!(d.added, 1);
        assert!(v.read_note(&d.note).unwrap().contains("---\n\n[report.pdf](../Attachments/"));
    }

    #[test]
    fn file_names_get_the_right_extension() {
        assert_eq!(file_name("https://x.com/a/photo.php?id=1", "image/jpeg", "image", ""), "photo.jpg");
        assert_eq!(file_name("https://x.com/a/my%20chart.png", "image/png", "image", ""), "my chart.png");
        assert_eq!(file_name("https://x.com/a/pic.jpeg", "image/jpeg", "image", ""), "pic.jpeg");
        assert_eq!(file_name("https://x.com/", "image/webp", "image", ""), "Image.webp");
        assert_eq!(file_name("", "image/png", "image", "Revenue by year: 2020/2024"), "Revenue by year- 2020-2024.png");
        assert_eq!(file_name("https://x.com/v/master", "video/mp4", "video", ""), "master.mp4");
        assert_eq!(file_name("https://x.com/doc/report.v2", "application/pdf", "link", ""), "report.v2.pdf");
    }

    #[test]
    fn host_answers_a_ping_and_reports_errors() {
        let (_d, v) = vault();
        let r = handle(&v, Request::Ping, &no_web);
        assert_eq!(r["ok"], true);
        assert!(r["folder"].as_str().unwrap().ends_with("Shadow"));
        let r = handle(&v, Request::Save(Save::default()), &no_web);
        assert_eq!(r["ok"], false);
        let req: Request = serde_json::from_str(r#"{"type":"save","url":"https://e.com/a","title":"A","items":[{"kind":"text","text":"hi"}]}"#).unwrap();
        let r = handle(&v, req, &no_web);
        assert_eq!(r["ok"], true);
        assert_eq!(r["note"], "Inbox/A.md");
        assert!(!v.root().join(".capture.lock").exists());
    }
}
