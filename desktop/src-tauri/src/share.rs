//! Android's "Share" menu: text, a link or pictures shared from another app are
//! saved like the browser extension saves them. A highlight shared from a page
//! goes into that page's note in Inbox, after the highlights already there.

use crate::capture::{self, Item, Outcome, Save};
use crate::vault::{Result, Vault};
use base64::Engine as _;
use std::path::Path;

/// Where the Android side copies shared files before handing them over.
fn share_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("SHADOW_SHARE").map(std::path::PathBuf::from).and_then(|d| d.canonicalize().ok())
}

/// Splits shared text into the words and the page they came from. Chrome shares a
/// highlight as `"the words" https://page#:~:text=...`; other apps put the link
/// on its own line, or share only a link.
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

/// Saves what was shared. `files` are paths in the share folder the Android side wrote.
pub fn save(v: &Vault, text: &str, subject: &str, files: &[(String, String)]) -> Result<Outcome> {
    let (words, url) = split(text);
    let mut items = Vec::new();
    if !words.is_empty() {
        items.push(Item { kind: "text".into(), text: words, ..Default::default() });
    }
    let dir = share_dir();
    for (path, mime) in files {
        let Some(dir) = dir.as_deref() else { break };
        let Ok(real) = Path::new(path).canonicalize() else { continue };
        if !real.starts_with(dir) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&real) else { continue };
        let _ = std::fs::remove_file(&real);
        let kind = if mime.starts_with("video/") { "video" } else if mime.starts_with("audio/") { "audio" } else { "image" };
        let name = real.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        items.push(Item {
            kind: kind.into(),
            alt: name,
            mime: mime.clone(),
            data: Some(base64::engine::general_purpose::STANDARD.encode(bytes)),
            ..Default::default()
        });
    }
    let save = Save { url, title: subject.trim().to_string(), items };
    // Shared things are never fetched from the web: only what was handed over is kept.
    let no_fetch = |_: &url::Url, _: &str| -> Result<capture::Fetched> { Err("not downloaded".into()) };
    capture::save_to_note(v, &save, &no_fetch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_a_chrome_highlight() {
        let (w, u) = split("\"The quick brown fox\"\nhttps://example.com/article#:~:text=The%20quick");
        assert_eq!(w, "The quick brown fox");
        assert_eq!(u, "https://example.com/article#:~:text=The%20quick");
    }

    #[test]
    fn a_bare_link_or_bare_words() {
        assert_eq!(split("https://example.com/a"), (String::new(), "https://example.com/a".to_string()));
        assert_eq!(split("Buy milk"), ("Buy milk".to_string(), String::new()));
        // A link in the middle of the words is part of them.
        assert_eq!(split("see https://a.com for more").1, "");
    }

    #[test]
    fn highlights_from_one_page_go_into_one_note() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault::open(dir.path()).unwrap();
        let a = save(&v, "\u{201c}First bit\u{201d} https://example.com/post#:~:text=First", "A post", &[]).unwrap();
        let b = save(&v, "\"Second bit\"\nhttps://example.com/post#:~:text=Second", "A post", &[]).unwrap();
        assert!(a.created);
        assert!(!b.created);
        assert_eq!(a.note, b.note);
        let text = v.read_note(&a.note).unwrap();
        assert!(text.contains("First bit") && text.contains("Second bit"));
        assert!(text.find("First bit").unwrap() < text.find("Second bit").unwrap());
        assert!(text.contains("https://example.com/post"));
    }
}
