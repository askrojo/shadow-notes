//! File names that work on Android and Windows alike (plan C5).
//!
//! - `\ / : * ? " < > |` become `-`, control characters become spaces.
//! - Leading dots (hidden files) and trailing dots and spaces are trimmed.
//! - Windows' reserved names (CON, PRN, AUX, NUL, COM1–9, LPT1–9) are refused by
//!   [`check_name`]; a note titled "CON" is saved as `_CON.md`.
//! - A name is at most [`MAX_BYTES`] bytes, extension included.
//! - Names are compared ignoring letter case, and a taken name becomes `Title (2).md`.
//! - An empty title becomes `Untitled YYYY-MM-DD HHmm.md`.

use crate::storage::{Error, Result};
use crate::time::Stamp;

pub const MAX_BYTES: usize = 120;
pub const NOTE_EXT: &str = ".md";

fn bad_char(c: char) -> bool {
    matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()
}

/// The part Windows looks at for reserved names: everything before the first dot.
fn is_reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

/// Whether `name` may be used as-is for a note or folder the person sees.
pub fn check_name(name: &str) -> Result<()> {
    let why = if name.is_empty() {
        Some("a name can't be empty")
    } else if name.len() > MAX_BYTES {
        Some("that name is too long")
    } else if name.chars().any(bad_char) {
        Some("a name can't contain \\ / : * ? \" < > | or control characters")
    } else if name.starts_with('.') {
        Some("a name can't start with a dot")
    } else if name.ends_with('.') || name.ends_with(' ') {
        Some("a name can't end with a dot or a space")
    } else if is_reserved(name) {
        Some("Windows reserves that name (CON, PRN, AUX, NUL, COM1-9, LPT1-9)")
    } else {
        None
    };
    match why {
        Some(m) => Err(Error::Invalid(format!("{m}: {name}"))),
        None => Ok(()),
    }
}

/// Cuts `s` to at most `max` bytes, on a character boundary.
fn cut(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn tidy(s: &str) -> String {
    s.trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' '])
        .trim()
        .to_string()
}

/// The file-name stem for a title (no extension): cleaned, never empty, never a
/// reserved name, short enough to take `ext` and a ` (99)` suffix.
pub fn stem_for_title(title: &str, ext: &str, now: Stamp) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_control() {
                ' '
            } else if bad_char(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    let mut stem = tidy(&cleaned);
    if stem.is_empty() {
        stem = format!("Untitled {}", now.file_stamp());
    }
    if is_reserved(&stem) {
        stem.insert(0, '_');
    }
    let room = MAX_BYTES - ext.len() - " (99)".len();
    let short = tidy(cut(&stem, room));
    if short.is_empty() {
        format!("Untitled {}", now.file_stamp())
    } else {
        short
    }
}

/// `stem` + `ext`, or `stem (2)` + `ext`, `stem (3)` + `ext`, ... : the first one
/// not in `taken`, comparing without letter case. `taken` are the names already in
/// the folder.
pub fn unique_name<'a>(taken: impl IntoIterator<Item = &'a str>, stem: &str, ext: &str) -> String {
    let taken: std::collections::HashSet<String> =
        taken.into_iter().map(|n| n.to_lowercase()).collect();
    let mut n = 1u32;
    loop {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!(" ({n})")
        };
        let room = MAX_BYTES.saturating_sub(ext.len() + suffix.len());
        let name = format!("{}{suffix}{ext}", tidy(cut(stem, room)));
        if !taken.contains(&name.to_lowercase()) {
            return name;
        }
        n += 1;
    }
}

/// The folder at the top of the notes folder where shared pages and highlights land.
pub const INBOX: &str = "Inbox";

/// Whether `rel` is the Inbox folder itself (not a note or folder inside it). The
/// Inbox can't be deleted: Share and the browser extension always save into it.
pub fn is_inbox(rel: &str) -> bool {
    rel.trim_matches(|c| c == '/' || c == '\\').eq_ignore_ascii_case(INBOX)
}

pub const INBOX_STAYS: &str = "Inbox can't be deleted";

/// Whether two names are the same name on a case-insensitive file system.
pub fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}
