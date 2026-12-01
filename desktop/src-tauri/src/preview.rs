//! Link cards: the title, site name and picture of a web page whose link sits on
//! its own line in a note (YouTube videos included).
//!
//! The app fetches the page itself, once, and keeps the result in its cache folder
//! (never in the notes folder). The picture comes back as a `data:` URL, so the
//! window never loads anything from the web and a note cannot make it do so.
//! Addresses on this computer or the local network are never fetched, so a link in
//! a clipped web page cannot reach a router or a local service.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{self, Read};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use url::Url;

const MAX_PAGE_BYTES: u64 = 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 3 * 1024 * 1024;
const MAX_CACHED: usize = 1000;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub url: String,
    pub title: String,
    pub site: String,
    pub description: String,
    /// The page's picture as a `data:` URL, or empty.
    pub image: String,
}

pub struct Previews {
    cache: Mutex<HashMap<String, Preview>>,
    file: Option<PathBuf>,
}

impl Previews {
    pub fn new(file: Option<PathBuf>) -> Self {
        let cache = file
            .as_ref()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self { cache: Mutex::new(cache), file }
    }

    pub fn get(&self, raw: &str) -> Result<Preview, String> {
        let url = Url::parse(raw.trim()).map_err(|_| "not a web link".to_string())?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
            return Err("only web links get a preview".into());
        }
        let key = url.as_str().to_string();
        if let Some(p) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return Ok(p.clone());
        }
        let p = fetch(&url)?;
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= MAX_CACHED {
            cache.clear();
        }
        cache.insert(key, p.clone());
        if let Some(f) = &self.file {
            if let Some(dir) = f.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(json) = serde_json::to_vec(&*cache) {
                let _ = std::fs::write(f, json);
            }
        }
        Ok(p)
    }
}

/// True for addresses that are not out on the internet.
fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            a.is_loopback()
                || a.is_private()
                || a.is_link_local()
                || a.is_unspecified()
                || a.is_broadcast()
                || a.is_documentation()
                || o[0] == 0
                || (o[0] == 100 && (64..128).contains(&o[1])) // carrier-grade NAT
                || o[0] >= 224
        }
        IpAddr::V6(a) => {
            let s = a.segments();
            a.is_loopback()
                || a.is_unspecified()
                || a.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // unique local
                || (s[0] & 0xffc0) == 0xfe80 // link local
                || a.to_ipv4_mapped().is_some_and(|v4| is_local(IpAddr::V4(v4)))
        }
    }
}

fn agent() -> ureq::Agent {
    agent_builder()
        .timeout(Duration::from_secs(8))
        .user_agent("Mozilla/5.0 (compatible; shadow-notes link preview)")
        .build()
}

/// Web requests that never reach this computer or the local network. Also used to
/// download pictures and videos saved from the browser extension.
pub(crate) fn agent_builder() -> ureq::AgentBuilder {
    ureq::AgentBuilder::new()
        .redirects(5)
        // Every connection, redirects included, goes through this check.
        .resolver(|netloc: &str| -> io::Result<Vec<SocketAddr>> {
            let addrs: Vec<SocketAddr> = netloc.to_socket_addrs()?.filter(|a| !is_local(a.ip())).collect();
            if addrs.is_empty() {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "local addresses are not fetched"));
            }
            Ok(addrs)
        })
}

fn fetch(url: &Url) -> Result<Preview, String> {
    let agent = agent();
    let res = agent.get(url.as_str()).call().map_err(|e| format!("could not load the page: {e}"))?;
    let final_url = Url::parse(res.get_url()).unwrap_or_else(|_| url.clone());
    let kind = res.content_type().to_ascii_lowercase();
    if !kind.contains("html") {
        return Ok(Preview { url: url.to_string(), title: final_url.to_string(), site: site_of(&final_url), ..Default::default() });
    }
    let mut body = Vec::new();
    res.into_reader().take(MAX_PAGE_BYTES).read_to_end(&mut body).map_err(|e| e.to_string())?;
    let html = String::from_utf8_lossy(&body);
    let meta = read_meta(&html);
    let pick = |keys: &[&str]| keys.iter().find_map(|k| meta.get(*k).filter(|v| !v.is_empty()).cloned()).unwrap_or_default();
    let title = pick(&["og:title", "twitter:title", "<title>"]);
    let site = Some(pick(&["og:site_name"])).filter(|s| !s.is_empty()).unwrap_or_else(|| site_of(&final_url));
    let description = pick(&["og:description", "twitter:description", "description"]);
    let image_url = pick(&["og:image", "og:image:url", "twitter:image"]);
    let image = final_url.join(&image_url).ok().filter(|_| !image_url.is_empty()).and_then(|u| image_data(&agent, &u)).unwrap_or_default();
    Ok(Preview {
        url: url.to_string(),
        title: clip(&title, 200),
        site: clip(&site, 80),
        description: clip(&description, 300),
        image,
    })
}

fn site_of(url: &Url) -> String {
    url.host_str().unwrap_or("").trim_start_matches("www.").to_string()
}

fn clip(s: &str, n: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= n {
        s
    } else {
        s.chars().take(n).collect::<String>() + "…"
    }
}

fn image_data(agent: &ureq::Agent, url: &Url) -> Option<String> {
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let res = agent.get(url.as_str()).call().ok()?;
    let kind = res.content_type().to_ascii_lowercase();
    if !matches!(kind.as_str(), "image/png" | "image/jpeg" | "image/jpg" | "image/gif" | "image/webp") {
        return None;
    }
    let mut bytes = Vec::new();
    res.into_reader().take(MAX_IMAGE_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return None;
    }
    Some(format!("data:{kind};base64,{}", base64(&bytes)))
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// `<meta property|name="…" content="…">` values (lower-case keys) and the
/// `<title>` (as "<title>"), from the page's head.
fn read_meta(html: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let lower = html.to_ascii_lowercase();
    let end = lower.find("</head>").unwrap_or(lower.len());
    let (head, head_lc) = (&html[..end], &lower[..end]);
    if let Some(s) = head_lc.find("<title") {
        if let Some(gt) = head_lc[s..].find('>') {
            let from = s + gt + 1;
            if let Some(e) = head_lc[from..].find("</title>") {
                out.insert("<title>".into(), decode_entities(&head[from..from + e]));
            }
        }
    }
    let mut at = 0;
    while let Some(i) = head_lc[at..].find("<meta") {
        let start = at + i;
        let Some(len) = head_lc[start..].find('>') else { break };
        let tag = &head[start..start + len];
        let key = attr(tag, "property").or_else(|| attr(tag, "name"));
        if let (Some(k), Some(v)) = (key, attr(tag, "content")) {
            out.entry(k.to_ascii_lowercase()).or_insert_with(|| decode_entities(&v));
        }
        at = start + len;
    }
    out
}

/// The value of attribute `name` in a tag's text.
fn attr(tag: &str, name: &str) -> Option<String> {
    let lc = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lc[from..].find(name) {
        let at = from + i;
        from = at + name.len();
        let before_ok = at > 0 && lc.as_bytes()[at - 1].is_ascii_whitespace();
        let rest = lc[from..].trim_start();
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

fn decode_entities(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_open_graph_tags_and_the_title() {
        let html = r#"<html><head><title>Plain &amp; simple</title>
            <meta property="og:title" content="A &quot;great&quot; video">
            <meta name='description' content='About it'>
            <meta content="https://i.example/x.jpg" property="og:image" />
            </head><body><meta property="og:title" content="ignored"></body></html>"#;
        let m = read_meta(html);
        assert_eq!(m["<title>"], "Plain & simple");
        assert_eq!(m["og:title"], "A \"great\" video");
        assert_eq!(m["description"], "About it");
        assert_eq!(m["og:image"], "https://i.example/x.jpg");
    }

    #[test]
    fn local_addresses_are_refused() {
        for ip in ["127.0.0.1", "10.0.0.1", "192.168.1.1", "172.16.0.1", "169.254.169.254", "0.0.0.0", "::1", "fd00::1", "fe80::1", "::ffff:192.168.0.1"] {
            assert!(is_local(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "142.250.72.14", "2606:4700::1111"] {
            assert!(!is_local(ip.parse().unwrap()), "{ip}");
        }
        let p = Previews::new(None);
        assert!(p.get("http://127.0.0.1:9/").is_err());
        assert!(p.get("http://localhost:9/").is_err());
        assert!(p.get("file:///C:/Windows/win.ini").is_err());
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
