//! "Check for updates": asks GitHub for the newest release of shadow notes, and
//! downloads and runs its installer, which upgrades the app in place.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read};
use std::path::PathBuf;
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/askrojo/shadow-notes/releases/latest";
/// Installers are only ever downloaded from this repository's releases.
const DOWNLOADS: &str = "https://github.com/askrojo/shadow-notes/releases/download/";
/// The release asset with a fixed name (the website links to it too): the Windows
/// installer, or the Android app.
const ASSET: &str = if cfg!(target_os = "android") { "shadow-notes.apk" } else { "shadow-notes-setup.exe" };
/// Far more than the installer needs; a guard against a runaway download.
const MAX_BYTES: u64 = 300 * 1024 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    /// The version running now.
    pub current: String,
    /// The newest published version.
    pub latest: String,
    /// True if `latest` is newer than `current` and has an installer.
    pub available: bool,
    /// Where its installer downloads from.
    pub url: Option<String>,
    /// The installer's size in bytes.
    pub size: u64,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

fn agent(timeout: u64) -> ureq::Agent {
    crate::preview::agent_builder()
        .timeout(Duration::from_secs(timeout))
        .user_agent("shadow-notes-updater")
        .build()
}

/// Asks GitHub for the newest release and compares it with `current`.
pub fn check(current: &str) -> Result<Update, String> {
    let response = agent(20)
        .get(LATEST)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Could not reach GitHub to check for updates ({e})"))?;
    let release: Release = serde_json::from_reader(response.into_reader().take(1024 * 1024))
        .map_err(|e| format!("GitHub sent an answer that could not be read ({e})"))?;
    let latest = release.tag_name.trim_start_matches('v').to_string();
    let asset = release.assets.iter().find(|a| a.name == ASSET);
    Ok(Update {
        available: asset.is_some() && is_newer(&latest, current),
        url: asset.map(|a| a.browser_download_url.clone()),
        size: asset.map(|a| a.size).unwrap_or(0),
        current: current.to_string(),
        latest,
    })
}

/// True if version `a` (like 1.2.0) is newer than `b`.
pub fn is_newer(a: &str, b: &str) -> bool {
    let parse = |v: &str| -> Option<(u64, u64, u64)> {
        let mut parts = v.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u64>().ok());
        Some((parts.next()??, parts.next()??, parts.next()??))
    };
    matches!((parse(a), parse(b)), (Some(a), Some(b)) if a > b)
}

/// True for this repository's release installer, checked on the address as a
/// browser would read it (so `..`, `%2e%2e` or a query can't point it elsewhere).
pub fn is_installer_url(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else { return false };
    let path = url.path();
    url.as_str() == raw
        && url.scheme() == "https"
        && url.host_str() == Some("github.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && path.starts_with(&DOWNLOADS["https://github.com".len()..])
        && path.ends_with(&format!("/{ASSET}"))
        // Exactly <downloads>/<tag>/<asset>.
        && path[DOWNLOADS.len() - "https://github.com".len()..].split('/').count() == 2
}

/// Downloads the installer at `url` into a temporary folder and returns its path.
pub fn download(url: &str) -> Result<PathBuf, String> {
    if !is_installer_url(url) {
        return Err("that is not a shadow notes installer".into());
    }
    let response = agent(300).get(url).call().map_err(|e| format!("The download failed ({e})"))?;
    let dir = std::env::temp_dir().join("shadow-notes-update");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(ASSET);
    let partial = dir.join(format!("{ASSET}.part"));
    let mut file = fs::File::create(&partial).map_err(|e| e.to_string())?;
    let written = io::copy(&mut response.into_reader().take(MAX_BYTES + 1), &mut file).map_err(|e| format!("The download failed ({e})"))?;
    drop(file);
    if written == 0 || written > MAX_BYTES {
        let _ = fs::remove_file(&partial);
        return Err("The download did not look like an installer".into());
    }
    fs::rename(&partial, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Starts the installer: a small progress window (`/P`) that closes this app,
/// upgrades it in place (`/UPDATE`) and opens it again (`/R`). Notes are not touched.
pub fn run(installer: &PathBuf) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new(installer)
            .args(["/P", "/UPDATE", "/R"])
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not start the installer ({e})"))
    }
    #[cfg(not(windows))]
    {
        let _ = installer;
        Err("Updating from inside the app works on Windows only".into())
    }
}

#[cfg(test)]
mod tests {
    use super::{is_installer_url, is_newer};

    #[test]
    fn only_this_repositorys_installer_is_downloaded() {
        assert!(is_installer_url("https://github.com/askrojo/shadow-notes/releases/download/v1.2.0/shadow-notes-setup.exe"));
        for bad in [
            "https://github.com/askrojo/shadow-notes/releases/download/../../../evil/repo/releases/download/v1/shadow-notes-setup.exe",
            "https://github.com/askrojo/shadow-notes/releases/download/%2e%2e/%2e%2e/%2e%2e/evil/x/releases/download/v1/shadow-notes-setup.exe",
            "https://github.com/askrojo/shadow-notes/releases/download/v1/x/shadow-notes-setup.exe",
            "https://github.com/askrojo/shadow-notes/releases/download/v1/shadow-notes-setup.exe?x=1",
            "https://github.com.evil.com/askrojo/shadow-notes/releases/download/v1/shadow-notes-setup.exe",
            "https://user@github.com/askrojo/shadow-notes/releases/download/v1/shadow-notes-setup.exe",
            "http://github.com/askrojo/shadow-notes/releases/download/v1/shadow-notes-setup.exe",
        ] {
            assert!(!is_installer_url(bad), "{bad}");
        }
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("1.2.0", "1.1.0"));
        assert!(is_newer("v1.10.0", "1.9.3"));
        assert!(is_newer("2.0.0", "1.99.99"));
        assert!(!is_newer("1.1.0", "1.1.0"));
        assert!(!is_newer("1.0.9", "1.1.0"));
        assert!(!is_newer("garbage", "1.0.0"));
    }
}
