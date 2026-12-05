//! Links from a note to its pictures and files in `Attachments/`, the same rules
//! as the Windows app's `attachments.rs`: links are relative to the note's folder
//! (`../Attachments/2026-12/a.png`, in `<>` when they have spaces), so a note that
//! moves to another folder depth needs them rewritten ([`rebase`]).

pub const ATTACHMENTS: &str = "Attachments";

/// A link target as a path: `<>` taken off, `%20` and the like decoded.
pub fn decode_target(target: &str) -> String {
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

/// A link to another site, an email address, a page anchor or an absolute path:
/// anything that is not a file next to the note.
fn is_external(target: &str) -> bool {
    let t = target.trim_start_matches('<');
    if t.starts_with('/') || t.starts_with('#') || t.is_empty() {
        return true;
    }
    match t.find(':') {
        Some(i) => !t[..i].contains('/'),
        None => false,
    }
}

/// `dir` joined with a relative link target, `.` and `..` worked out. None if it
/// climbs out of the notes folder or isn't a file link.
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

/// The link a note in `from_dir` uses for the file at `rel` (both inside the notes
/// folder): `../Attachments/2026-12/a.png`, in `<>` when it has spaces or brackets.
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

/// Every link target in Markdown, as byte ranges (with `<>` if it has them):
/// `[text](target)` and `![alt](target "title")`.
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

/// A note's text with its links into `Attachments` rewritten after it moved from
/// folder `old_dir` to `new_dir`. None when nothing needed changing.
pub fn rebase(text: &str, old_dir: &str, new_dir: &str) -> Option<String> {
    if old_dir == new_dir {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut changed = false;
    for (s, e) in link_targets(text) {
        let target = &text[s..e];
        let Some(rel) = join_link(old_dir, target) else { continue };
        if !is_attachment(&rel) || join_link(new_dir, target).as_deref() == Some(rel.as_str()) {
            continue;
        }
        out.push_str(&text[last..s]);
        out.push_str(&link_to(new_dir, &rel));
        last = e;
        changed = true;
    }
    if !changed {
        return None;
    }
    out.push_str(&text[last..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_like_the_windows_app() {
        assert_eq!(link_to("", "Attachments/2026-12/a.png"), "Attachments/2026-12/a.png");
        assert_eq!(link_to("Ideas", "Attachments/2026-12/a.png"), "../Attachments/2026-12/a.png");
        assert_eq!(link_to("Ideas/Deep", "Attachments/2026-12/a b.png"), "<../../Attachments/2026-12/a b.png>");
        assert_eq!(join_link("Ideas", "<../Attachments/2026-12/a b.png>").as_deref(), Some("Attachments/2026-12/a b.png"));
        assert_eq!(join_link("Ideas", "../Attachments/2026-12/a%20b.png").as_deref(), Some("Attachments/2026-12/a b.png"));
        assert_eq!(join_link("", "../../etc/passwd"), None);
        assert_eq!(join_link("Inbox", "https://a.com/x.png"), None);
    }

    #[test]
    fn rebase_rewrites_only_attachment_links() {
        let text = "![a](../Attachments/2026-12/a.png)\n[doc](<../Attachments/2026-12/my doc.pdf>)\n[web](https://x.y/z) [n](Other.md)\n";
        assert_eq!(
            rebase(text, "Inbox", "Work/Clients").unwrap(),
            "![a](../../Attachments/2026-12/a.png)\n[doc](<../../Attachments/2026-12/my doc.pdf>)\n[web](https://x.y/z) [n](Other.md)\n"
        );
        assert_eq!(rebase(text, "Inbox", "Work"), None, "same depth: nothing to change");
        assert_eq!(rebase(text, "Inbox", "Inbox"), None);
        assert_eq!(
            rebase(text, "Inbox", "").unwrap(),
            "![a](Attachments/2026-12/a.png)\n[doc](<Attachments/2026-12/my doc.pdf>)\n[web](https://x.y/z) [n](Other.md)\n"
        );
        let back = rebase(&rebase(text, "Inbox", "A/B/C").unwrap(), "A/B/C", "Inbox").unwrap();
        assert_eq!(back, text);
    }
}
