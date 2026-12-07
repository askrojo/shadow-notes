//! Lets the shadow notes browser extension reach the app.
//!
//! Chrome, Edge and Brave only start a program for an extension if that program is
//! registered for it ("native messaging"): a small JSON file names the program and
//! the extensions allowed to start it, and the browser finds that file through the
//! registry on Windows (a folder on Linux and macOS). The app writes both every time
//! it starts, so they always point at wherever it is installed, and the installer
//! removes them when it is uninstalled.
//!
//! The program is the app itself: started with the extension's address as its
//! argument, it saves what it was sent and exits without opening a window.

use serde::Serialize;
use std::path::{Path, PathBuf};

/// The name the extension asks for.
pub const HOST_NAME: &str = "app.shadow.notes";

/// The extensions allowed to save into the notes folder: the copy shipped with the
/// app (its ID is fixed by the `key` in its manifest), then the Chrome Web Store copy.
pub const EXTENSION_IDS: &[&str] = &["ldilckngdgigeglcnmekoinhfoddagfj", STORE_ID];

/// The extension's ID on the Chrome Web Store ("Save to Shadow").
pub const STORE_ID: &str = "bncglcbmoijckdeljokkgcnbelgggjfo";

/// The Chrome Web Store page.
pub const STORE_URL: Option<&str> = Some("https://chromewebstore.google.com/detail/save-to-shadow/bncglcbmoijckdeljokkgcnbelgggjfo");

/// This program's path. On Linux a program replaced while running (an update) is
/// reported with " (deleted)" after it; the new file is at the plain path.
pub fn exe_path() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(match exe.to_string_lossy().strip_suffix(" (deleted)") {
        Some(plain) => PathBuf::from(plain),
        None => exe,
    })
}

/// True when the browser started the app as the extension's helper.
pub fn started_by_browser(args: &[String]) -> bool {
    args.iter().skip(1).any(|a| a.starts_with("chrome-extension://"))
}

fn manifest(exe: &Path) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "name": HOST_NAME,
        "description": "Saves highlights, pictures and videos from the shadow notes browser extension into your notes folder.",
        "path": exe.to_string_lossy(),
        "type": "stdio",
        "allowed_origins": EXTENSION_IDS.iter().map(|id| format!("chrome-extension://{id}/")).collect::<Vec<_>>(),
    }))
    .unwrap_or_default()
}

/// Browsers that run Chrome extensions, with their registry key (Windows) and
/// settings folder (Linux, macOS).
const BROWSERS: &[(&str, &str, &str, &str)] = &[
    ("Chrome", r"Software\Google\Chrome", "google-chrome", "Google/Chrome"),
    ("Edge", r"Software\Microsoft\Edge", "microsoft-edge", "Microsoft Edge"),
    ("Brave", r"Software\BraveSoftware\Brave-Browser", "BraveSoftware/Brave-Browser", "BraveSoftware/Brave-Browser"),
    ("Chromium", r"Software\Chromium", "chromium", "Chromium"),
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Browsers the helper is registered with.
    pub browsers: Vec<String>,
    /// The copy of the extension that comes with the app, for "Load unpacked".
    pub extension_folder: Option<String>,
    /// The Chrome Web Store page, once there is one.
    pub store_url: Option<String>,
}

/// Where the app keeps its own manifest file on Windows.
#[cfg(windows)]
fn manifest_file() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("app.shadow.notepad").join(format!("{HOST_NAME}.json")))
}

/// The manifest file for each browser on Linux and macOS.
#[cfg(not(windows))]
fn manifest_files() -> Vec<(&'static str, PathBuf)> {
    let base = if cfg!(target_os = "macos") {
        dirs::home_dir().map(|h| h.join("Library/Application Support"))
    } else {
        dirs::config_dir()
    };
    let Some(base) = base else { return Vec::new() };
    BROWSERS
        .iter()
        .map(|(name, _, linux, mac)| {
            let dir = if cfg!(target_os = "macos") { base.join(mac) } else { base.join(linux) };
            (*name, dir.join("NativeMessagingHosts").join(format!("{HOST_NAME}.json")))
        })
        .collect()
}

/// Registers the app as the extension's helper with every browser.
pub fn register(exe: &Path) -> Result<(), String> {
    let json = manifest(exe);
    #[cfg(windows)]
    {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        let file = manifest_file().ok_or("no app data folder")?;
        std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
        if std::fs::read_to_string(&file).ok().as_deref() != Some(json.as_str()) {
            std::fs::write(&file, &json).map_err(|e| e.to_string())?;
        }
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for (_, key, _, _) in BROWSERS {
            let (k, _) = hkcu
                .create_subkey(format!(r"{key}\NativeMessagingHosts\{HOST_NAME}"))
                .map_err(|e| e.to_string())?;
            k.set_value("", &file.to_string_lossy().to_string()).map_err(|e| e.to_string())?;
        }
    }
    #[cfg(not(windows))]
    {
        for (_, file) in manifest_files() {
            // Only for browsers that are installed (their settings folder exists).
            let Some(browser_dir) = file.parent().and_then(Path::parent) else { continue };
            if !browser_dir.is_dir() {
                continue;
            }
            std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
            if std::fs::read_to_string(&file).ok().as_deref() != Some(json.as_str()) {
                std::fs::write(&file, &json).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

/// Removes the registration (on uninstall).
pub fn unregister() {
    #[cfg(windows)]
    {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for (_, key, _, _) in BROWSERS {
            let _ = hkcu.delete_subkey_all(format!(r"{key}\NativeMessagingHosts\{HOST_NAME}"));
        }
        if let Some(f) = manifest_file() {
            let _ = std::fs::remove_file(f);
        }
    }
    #[cfg(not(windows))]
    for (_, file) in manifest_files() {
        let _ = std::fs::remove_file(file);
    }
}

/// Which browsers the helper is registered with, pointing at this copy of the app.
pub fn status(exe: &Path, resources: Option<&Path>) -> Status {
    let mut browsers = Vec::new();
    let points_here = |file: &Path| {
        std::fs::read_to_string(file)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v["path"].as_str().map(PathBuf::from))
            .is_some_and(|p| p == exe)
    };
    #[cfg(windows)]
    {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for (name, key, _, _) in BROWSERS {
            let file: Option<String> = hkcu
                .open_subkey(format!(r"{key}\NativeMessagingHosts\{HOST_NAME}"))
                .and_then(|k| k.get_value(""))
                .ok();
            // Chromium is only listed when it is the only one.
            if file.is_some_and(|f| points_here(Path::new(&f))) && *name != "Chromium" {
                browsers.push(name.to_string());
            }
        }
    }
    #[cfg(not(windows))]
    for (name, file) in manifest_files() {
        if points_here(&file) {
            browsers.push(name.to_string());
        }
    }
    let extension_folder = resources
        .map(|r| r.join("extension"))
        .filter(|d| d.join("manifest.json").is_file())
        .map(|d| simplify(&d).to_string_lossy().into_owned());
    Status { browsers, extension_folder, store_url: STORE_URL.map(str::to_string) }
}

/// Windows paths without the `\\?\` prefix canonical paths get, so people can read
/// and paste them.
fn simplify(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_allows_only_our_extensions() {
        let m: serde_json::Value = serde_json::from_str(&manifest(Path::new("/opt/shadow notes/shadow"))).unwrap();
        assert_eq!(m["name"], HOST_NAME);
        assert_eq!(m["type"], "stdio");
        assert_eq!(m["path"], "/opt/shadow notes/shadow");
        assert_eq!(m["allowed_origins"][0], "chrome-extension://ldilckngdgigeglcnmekoinhfoddagfj/");
        assert_eq!(m["allowed_origins"][1], "chrome-extension://bncglcbmoijckdeljokkgcnbelgggjfo/");
        assert_eq!(m["allowed_origins"].as_array().unwrap().len(), 2);
        assert!(STORE_URL.unwrap().ends_with(STORE_ID));
    }

    #[test]
    fn knows_when_a_browser_started_it() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(started_by_browser(&args(&["shadow", "chrome-extension://abc/", "--parent-window=0"])));
        assert!(!started_by_browser(&args(&["shadow"])));
        assert!(!started_by_browser(&args(&["chrome-extension://abc/"])));
    }

    #[test]
    fn the_shipped_extension_has_this_id() {
        // The ID comes from the public key in the extension's manifest.
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../extension/manifest.json")).unwrap();
        let key = manifest["key"].as_str().unwrap();
        assert_eq!(extension_id(key), EXTENSION_IDS[0]);
    }

    /// Chrome's rule: the first 32 hex digits of the SHA-256 of the key, written a to p.
    fn extension_id(key_b64: &str) -> String {
        let der = crate::capture::decode_base64(key_b64).unwrap();
        let hash = sha256(&der);
        hash.iter().take(16).flat_map(|b| [b >> 4, b & 15]).map(|n| (b'a' + n) as char).collect()
    }

    fn sha256(data: &[u8]) -> [u8; 32] {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
            0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
            0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
            0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
            0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
            0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
            0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
        ];
        let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
        let mut msg = data.to_vec();
        msg.push(0x80);
        while msg.len() % 64 != 56 {
            msg.push(0);
        }
        msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
        for chunk in msg.chunks(64) {
            let mut w = [0u32; 64];
            for i in 0..16 {
                w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
            }
            let mut v = h;
            for i in 0..64 {
                let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
                let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
                let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
                let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
                let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
                let t2 = s0.wrapping_add(maj);
                v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
            }
            for i in 0..8 {
                h[i] = h[i].wrapping_add(v[i]);
            }
        }
        let mut out = [0u8; 32];
        for (i, x) in h.iter().enumerate() {
            out[4 * i..4 * i + 4].copy_from_slice(&x.to_be_bytes());
        }
        out
    }
}
