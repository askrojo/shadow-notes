#![cfg_attr(mobile, allow(dead_code))]

mod attachments;
mod browsers;
mod capture;
mod folder;
mod preview;
mod private;
mod share;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod store;
mod update;
mod vault;
mod watch;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, State, Url, Webview, Wry};
use shadow_core::sync;
use tauri_plugin_opener::OpenerExt;
use vault::{Entry, Hit, Result, Saved, Trashed, Vault};

type V<'a> = State<'a, Arc<Vault>>;
/// The notes folder as the page uses it: the folder on disk, or on Android the
/// picked folder through the Storage trait (see folder.rs).
type F<'a> = State<'a, Arc<dyn folder::Folder>>;
type Sync<'a> = State<'a, Arc<sync::Engine>>;

// Commands marked `async` run off the main thread, so reading a big folder or
// searching many notes never freezes the window.

#[tauri::command]
fn vault_info(v: F) -> String {
    v.info()
}

/// Every note with a line of its text, and every folder, for Home.
#[tauri::command(async)]
fn home_list(v: F) -> Result<folder::Home> {
    v.home()
}

#[tauri::command(async)]
fn list_tree(v: F) -> Result<Vec<Entry>> {
    v.tree()
}

#[tauri::command(async)]
fn read_note(v: F, path: String) -> Result<String> {
    v.read_note(&path)
}

#[tauri::command(async)]
fn note_modified(v: F, path: String) -> Result<u64> {
    v.note_modified(&path)
}

/// The phone has no file watcher (plan W1): the page's changes ask for a sync
/// themselves. On the computer the watcher does it, for agents' changes too.
fn touched<T>(s: &Sync, r: Result<T>) -> Result<T> {
    if cfg!(target_os = "android") && r.is_ok() {
        s.poke();
    }
    r
}

#[tauri::command(async)]
fn write_note(v: F, s: Sync, path: String, content: String, expected: Option<String>) -> Result<Saved> {
    touched(&s, v.write_note(&path, &content, expected.as_deref()))
}

#[tauri::command(async)]
fn trash_copy(v: F, path: String, content: String) -> Result<()> {
    v.trash_copy(&path, &content)
}

#[tauri::command(async)]
fn create_note(v: F, s: Sync, folder: String, title: String) -> Result<String> {
    touched(&s, v.create_note(&folder, &title))
}

#[tauri::command(async)]
fn create_folder(v: F, s: Sync, parent: String, name: String) -> Result<String> {
    touched(&s, v.create_folder(&parent, &name))
}

/// Tells sync about a rename or move the app made, so the other devices rename
/// their copy too instead of deleting it and getting a new note (plan C4).
fn moved(s: &Sync, from: &str, r: Result<String>) -> Result<String> {
    if let Ok(to) = &r {
        if to != from {
            // Notes end in .md; everything else the page renames is a folder.
            let is_dir = !to.to_ascii_lowercase().ends_with(".md");
            s.renamed(from, to, is_dir);
        }
    }
    r
}

#[tauri::command(async)]
fn rename_entry(v: F, s: Sync, path: String, name: String) -> Result<String> {
    moved(&s, &path, v.rename(&path, &name))
}

#[tauri::command(async)]
fn move_entry(v: F, s: Sync, path: String, folder: String) -> Result<String> {
    moved(&s, &path, v.move_to(&path, &folder))
}

#[tauri::command(async)]
fn search_notes(v: F, query: String) -> Result<Vec<Hit>> {
    v.search(&query, 50)
}

#[tauri::command(async)]
fn list_trash(v: F) -> Result<Vec<Trashed>> {
    v.trash()
}

#[tauri::command(async)]
fn restore_entry(v: F, s: Sync, id: String) -> Result<String> {
    cleared(&s, v.restore(&id))
}

/// Something left the Trash: a sync soon tells paired devices, so their Trash
/// follows (on Windows too, where the folder watcher never looks in the Trash).
fn cleared<T>(s: &Sync, r: Result<T>) -> Result<T> {
    if r.is_ok() {
        s.poke();
    }
    r
}

#[tauri::command(async)]
fn delete_forever(v: F, s: Sync, id: String) -> Result<()> {
    cleared(&s, v.delete_forever(&id))
}

#[tauri::command(async)]
fn empty_trash(v: F, s: Sync) -> Result<()> {
    cleared(&s, v.empty_trash())
}

#[tauri::command(async)]
fn delete_entry(v: F, s: Sync, path: String) -> Result<()> {
    touched(&s, v.delete(&path))
}

#[tauri::command(async)]
fn discard_entry(v: F, path: String) -> Result<bool> {
    v.discard(&path)
}

/// Copies a pasted or dropped file into `Attachments/<year>-<month>/` and returns its
/// path in the notes folder. The file comes as the raw request body (no JSON), its
/// name in the `x-file-name` header.
#[tauri::command(async)]
fn save_attachment(v: F, request: tauri::ipc::Request<'_>) -> Result<String> {
    // Android's WebView has no raw request bodies (its IPC is JSON over postMessage), so
    // there the page sends {name, data} with the bytes as base64.
    if let tauri::ipc::InvokeBody::Json(body) = request.body() {
        use base64::Engine as _;
        let name = body.get("name").and_then(|n| n.as_str()).unwrap_or_default();
        let data = body.get("data").and_then(|d| d.as_str()).ok_or("expected the file's bytes")?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| format!("the file's bytes were not base64: {e}"))?;
        return v.save_attachment(name, &bytes);
    }
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected the file's bytes".into());
    };
    let name = request
        .headers()
        .get("x-file-name")
        .and_then(|h| h.to_str().ok())
        .map(|n| url::form_urlencoded::parse(format!("n={n}").as_bytes()).map(|(_, v)| v.into_owned()).next().unwrap_or_default())
        .unwrap_or_default();
    v.save_attachment(&name, bytes)
}

/// The file a note links to (`target` as written in the note), if it exists.
#[tauri::command(async)]
fn find_attachment(v: F, note: String, target: String) -> Result<Option<attachments::Found>> {
    v.find_attachment(&note, &target)
}

/// Pictures and videos in notes, read through the notes folder (plan C7): on Android
/// the picked folder has no file path the asset protocol could use. The page asks
/// for `shadow://localhost/asset/<path in the notes folder>` (on Android
/// `http://shadow.localhost/asset/...`). Only files in the notes folder, never in its
/// hidden folders (Trash, saves in flight).
fn shadow_protocol<R: tauri::Runtime>(ctx: tauri::UriSchemeContext<'_, R>, request: tauri::http::Request<Vec<u8>>, responder: tauri::UriSchemeResponder) {
    let app = ctx.app_handle().clone();
    let path = request.uri().path().to_string();
    // Reading can take a moment through the folder picker's storage: off the WebView's thread.
    std::thread::spawn(move || {
        let reply = |status: u16, mime: &str, body: Vec<u8>| {
            tauri::http::Response::builder()
                .status(status)
                .header("Content-Type", mime)
                .header("Cache-Control", "no-cache")
                .header("Access-Control-Allow-Origin", "*")
                .body(body)
                .unwrap_or_default()
        };
        let Some(rel) = path.strip_prefix("/asset/").map(|p| attachments::decode_target(p)) else {
            return responder.respond(reply(404, "text/plain", b"not found".to_vec()));
        };
        let Some(folder) = app.try_state::<Arc<dyn folder::Folder>>() else {
            return responder.respond(reply(503, "text/plain", b"the notes folder is not open".to_vec()));
        };
        match folder.read_file(&rel) {
            Ok(bytes) => responder.respond(reply(200, attachments::mime_of(&rel), bytes)),
            Err(e) => {
                eprintln!("shadow notes: shadow:// could not read {rel}: {e}");
                responder.respond(reply(404, "text/plain", b"not found".to_vec()))
            }
        }
    });
}

/// Opens an attached file in its usual app. Only known safe kinds (pictures,
/// media, PDFs, documents) are opened; anything else is shown in File Explorer.
#[tauri::command(async)]
fn open_attachment(app: tauri::AppHandle, v: V, rel: String, reveal: bool) -> Result<()> {
    let path = v.resolve(&rel)?;
    if !std::fs::symlink_metadata(&path).map(|m| m.is_file()).unwrap_or(false) {
        return Err(format!("not found: {rel}"));
    }
    #[cfg(mobile)]
    if !attachments::opens_safely(&path) {
        return Err("this kind of file can't be opened here".into());
    }
    if reveal || !attachments::opens_safely(&path) {
        return app.opener().reveal_item_in_dir(&path).map_err(|e| e.to_string());
    }
    app.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

/// A picture on the clipboard (a screenshot), saved as `name` in Attachments.
/// Used when Ctrl+V reaches the window without the picture, which some systems do.
/// Returns where it was saved, or nothing when the clipboard holds no picture.
#[tauri::command(async)]
fn paste_image(v: V, name: String) -> Result<Option<String>> {
    #[cfg(mobile)]
    return {
        let _ = (v, name);
        Ok(None)
    };
    #[cfg(desktop)]
    {
        let Ok(mut clipboard) = arboard::Clipboard::new() else { return Ok(None) };
        let Ok(img) = clipboard.get_image() else { return Ok(None) };
        let png = attachments::encode_png(img.width, img.height, &img.bytes)?;
        attachments::save(&v, &name, &png).map(Some)
    }
}

/// A web link's title, site and picture, for a link card.
#[tauri::command(async)]
fn link_preview(p: State<preview::Previews>, url: String) -> Result<preview::Preview> {
    p.get(&url)
}

/// Asks GitHub whether a newer shadow notes has been released.
#[tauri::command(async)]
fn check_update(app: tauri::AppHandle) -> Result<update::Update> {
    update::check(&app.package_info().version.to_string())
}

/// Downloads the newer version's installer, starts it and closes the app; the
/// installer upgrades it in place and opens it again. Where the installer comes
/// from is asked of GitHub again here, never taken from the page, so nothing in
/// the window can make the app download and run another program.
#[tauri::command(async)]
fn install_update(app: tauri::AppHandle) -> Result<()> {
    let found = update::check(&app.package_info().version.to_string())?;
    let url = found.url.filter(|_| found.available).ok_or("there is no newer version to install")?;
    // On a phone the new version downloads in the browser, and Android installs it.
    #[cfg(mobile)]
    return app.opener().open_url(&url, None::<&str>).map_err(|e| e.to_string());
    #[cfg(desktop)]
    {
        let installer = update::download(&url)?;
        update::run(&installer)?;
        app.exit(0);
        Ok(())
    }
}

/// Whether the browser extension can save into the notes folder, and where the copy
/// of the extension that came with the app is.
#[tauri::command(async)]
fn browser_extension(app: tauri::AppHandle) -> browsers::Status {
    let exe = browsers::exe_path().unwrap_or_default();
    browsers::status(&exe, app.path().resource_dir().ok().as_deref())
}

/// Sets up saving from the browser again (in case something removed it).
#[tauri::command(async)]
fn connect_browsers() -> Result<()> {
    browsers::register(&browsers::exe_path().map_err(|e| e.to_string())?)
}

/// Shows the extension's folder in File Explorer, for "Load unpacked".
#[tauri::command(async)]
fn show_extension_folder(app: tauri::AppHandle) -> Result<()> {
    let dir = app.path().resource_dir().map_err(|e| e.to_string())?.join("extension");
    let manifest = dir.join("manifest.json");
    if !manifest.is_file() {
        return Err("the extension's folder is missing; reinstall shadow notes".into());
    }
    app.opener().reveal_item_in_dir(&manifest).map_err(|e| e.to_string())
}

/// Runs a start-up step, saying which one failed. On Android it tries a few more
/// times first: right after the folder picker (and the starter note) wrote to the
/// notes folder, the app's own view of shared storage can briefly say a file or
/// folder that is there doesn't exist.
fn settle<T, E: std::fmt::Display>(what: &str, mut step: impl FnMut() -> std::result::Result<T, E>) -> std::result::Result<T, String> {
    let tries = if cfg!(target_os = "android") { 10 } else { 1 };
    let mut last = String::new();
    for attempt in 1..=tries {
        match step() {
            Ok(v) => return Ok(v),
            Err(e) => {
                last = e.to_string();
                eprintln!("shadow notes: could not {what} (try {attempt} of {tries}): {last}");
                if attempt < tries {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                }
            }
        }
    }
    Err(format!("could not {what}: {last}"))
}

/// `SHADOW_DIR` overrides the location; otherwise the vault is `Documents/Shadow`.
/// The browser helper, which runs without the app, uses the same rule.
fn default_vault_root() -> PathBuf {
    if let Some(dir) = std::env::var_os("SHADOW_DIR") {
        return PathBuf::from(dir);
    }
    dirs::document_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Shadow")
}

/// What `main` does: the app, or one of its jobs without a window. A browser starts
/// it to save from the extension; the installer, to set that up or remove it.
pub fn main_entry() {
    let args: Vec<String> = std::env::args().collect();
    if browsers::started_by_browser(&args) {
        return capture::run_native_host(default_vault_root());
    }
    match args.get(1).map(String::as_str) {
        Some("--register-browser-helper") => {
            if let Ok(exe) = browsers::exe_path() {
                let _ = browsers::register(&exe);
            }
        }
        Some("--unregister-browser-helper") => browsers::unregister(),
        _ => run(),
    }
}

/// Keeps the folder watch running for as long as the app is open.
struct Watching(#[allow(dead_code)] Mutex<Option<watch::Watcher>>);

/// Which system the app runs on and its version, for the page.
#[derive(serde::Serialize)]
struct AppInfo {
    platform: &'static str,
    version: String,
}

#[tauri::command]
fn app_info(app: tauri::AppHandle) -> AppInfo {
    let platform = if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    AppInfo { platform, version: app.package_info().version.to_string() }
}

// ---- Wi-Fi sync ----

#[tauri::command]
fn sync_status(s: Sync) -> sync::Status {
    s.status()
}

/// Shows a code and QR code another device can pair with.
#[tauri::command(async)]
fn sync_pair_start(s: Sync) -> Result<sync::PairingInfo> {
    s.pair_start()
}

#[tauri::command]
fn sync_pair_stop(s: Sync) {
    s.pair_stop()
}

/// Pairs with the device showing `code`. `scanned` is the text of its QR code,
/// which also says where to find it and which device it is. `addr` is an address
/// typed in with the code, for when the devices can't find each other. Returns the
/// other device's name.
#[tauri::command(async)]
fn sync_pair_join(s: Sync, code: Option<String>, scanned: Option<String>, addr: Option<String>) -> Result<String> {
    if let Some(text) = scanned {
        let t = sync::parse_pairing(&text).ok_or("that QR code isn't a shadow notes pairing code")?;
        return s.pair_join(&t.code, &t.addrs, t.fingerprint.as_deref());
    }
    let addrs: Vec<String> = addr.iter().map(|a| a.trim()).filter(|a| !a.is_empty()).map(str::to_string).collect();
    s.pair_join(code.as_deref().unwrap_or(""), &addrs, None)
}

/// The page's UTC offset, for the time in a conflict copy's name.
#[tauri::command]
fn sync_set_offset(s: Sync, minutes: i32) {
    s.set_offset(minutes)
}

#[tauri::command]
fn sync_now(s: Sync) {
    s.poke()
}

#[tauri::command]
fn sync_forget(s: Sync, id: String) -> Result<()> {
    s.forget(&id)
}

#[tauri::command]
fn sync_set_name(s: Sync, name: String) -> Result<()> {
    s.set_name(&name)
}

#[tauri::command]
fn sync_set_background(s: Sync, on: bool) -> Result<()> {
    s.set_background(on)
}

/// Closing the window: with a device paired (and the setting on), the app hides in
/// the tray and goes on syncing. False means the window should close as usual.
#[tauri::command]
fn hide_to_tray(app: tauri::AppHandle, window: tauri::WebviewWindow, s: Sync) -> bool {
    #[cfg(desktop)]
    if s.keeps_running() && tray::ensure(&app).is_ok() {
        return window.hide().is_ok();
    }
    let _ = (app, window, s);
    false
}

/// Saves what another app shared (Android's Share menu) and says where it went.
#[tauri::command(async)]
fn save_share(v: V, text: String, subject: String, files: Vec<(String, String)>) -> Result<capture::Outcome> {
    share::save(&v, &text, &subject, &files)
}

#[cfg(desktop)]
mod tray {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use tauri::{AppHandle, Manager};

    pub fn show_main(app: &AppHandle) {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
        }
    }

    /// The icon by the clock while the window is hidden: open, sync now, quit.
    pub fn ensure(app: &AppHandle) -> tauri::Result<()> {
        if app.tray_by_id("main").is_some() {
            return Ok(());
        }
        let open = MenuItem::with_id(app, "open", "Open shadow notes", true, None::<&str>)?;
        let sync = MenuItem::with_id(app, "sync", "Sync now", true, None::<&str>)?;
        let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
        let menu = Menu::with_items(app, &[&open, &sync, &quit])?;
        let mut builder = TrayIconBuilder::with_id("main")
            .tooltip("shadow notes: syncing in the background")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, e| match e.id.as_ref() {
                "open" => show_main(app),
                "sync" => app.state::<std::sync::Arc<crate::sync::Engine>>().poke(),
                "quit" => app.exit(0),
                _ => {}
            })
            .on_tray_icon_event(|tray, e| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    show_main(tray.app_handle());
                }
            });
        if let Some(icon) = app.default_window_icon() {
            builder = builder.icon(icon.clone());
        }
        builder.build(app)?;
        Ok(())
    }
}

/// "/p/CODE/embed/" or "/reel/CODE/embed/": Instagram's player for one post, as
/// media.ts loads it. Nothing else on instagram.com may load in the window.
fn is_instagram_embed(path: &str) -> bool {
    let parts: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    matches!(parts.as_slice(), ["", "p" | "reel", code, "embed"] | ["", "p" | "reel", code, "embed", "captioned"]
        if !code.is_empty() && code.len() <= 40 && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
}

/// The window only ever shows the app itself. A link that tries to take the window
/// somewhere else (a dropped file, a stray `<a>`, a script that got in) is stopped,
/// and web and mail links go to the default browser or mail app instead.
fn allow_navigation(webview: &Webview<Wry>, url: &Url) -> bool {
    let own = match url.scheme() {
        "tauri" => true,
        "http" | "https" => matches!(url.host_str(), Some("tauri.localhost"))
            || (cfg!(debug_assertions) && matches!(url.host_str(), Some("localhost")) && url.port() == Some(1420)),
        "about" => url.as_str() == "about:blank",
        _ => false,
    };
    // Frames inside a note: a PDF from the notes folder, and a YouTube video or an
    // Instagram post the person clicked to play.
    let pdf = url.path().to_ascii_lowercase().ends_with(".pdf")
        && (url.scheme() == "asset" || (url.scheme() == "http" && url.host_str() == Some("asset.localhost")));
    let youtube = url.scheme() == "https" && url.host_str() == Some("www.youtube-nocookie.com") && url.path().starts_with("/embed/");
    let instagram = url.scheme() == "https" && url.host_str() == Some("www.instagram.com") && is_instagram_embed(url.path());
    if pdf || youtube || instagram {
        return true;
    }
    if own {
        return true;
    }
    if matches!(url.scheme(), "http" | "https" | "mailto") {
        let _ = webview.opener().open_url(url.as_str(), None::<&str>);
    }
    false
}

/// Opens the folder the person picked (its tree URI), through SafStorage: what
/// [`folder::Later`] runs at start and after Settings › Change folder. Each folder
/// keeps its own Home and search indexes (named by the folder), so switching back
/// is quick and one folder's index never shows another's notes.
#[cfg(target_os = "android")]
fn open_picked(
    handle: tauri::AppHandle,
    data: PathBuf,
    tree: String,
    engine: Arc<sync::Engine>,
) -> impl FnOnce() -> std::result::Result<Arc<dyn folder::Folder>, String> + Send + 'static {
    use std::hash::{Hash, Hasher};
    let label = tree.rsplit("%3A").next().map(|p| p.replace("%2F", "/")).unwrap_or_default();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    tree.hash(&mut h);
    let index = data.join(format!("home-index-{:016x}.json", h.finish()));
    move || {
        // Background priority (Android's THREAD_PRIORITY_BACKGROUND), so the window
        // and the page's saved first screen get the CPU first; the trash purge
        // started from here inherits it.
        // SAFETY: setpriority on the calling thread (who = 0) only.
        unsafe {
            libc::setpriority(libc::PRIO_PROCESS, 0, 10);
        }
        let t = std::time::Instant::now();
        let storage = settle("open the picked notes folder", || shadow_android::saf::SafStorage::new(&tree, ""))?;
        let opened = settle("open the picked notes folder", || {
            let handle = handle.clone();
            store::StoreFolder::open(
                Arc::new(storage.clone()),
                label.clone(),
                Some(index.clone()),
                Box::new(move || {
                    let _ = handle.emit("home-previews", ());
                }),
            )
        })?;
        eprintln!("shadow notes: notes folder {label} open after {} ms (on its own thread)", t.elapsed().as_millis());
        // Sync works on the same folder, under the same lock as the app's saves.
        engine.set_folder(Some(sync::Folder::new(Arc::new(storage), opened.lock_handle()).keyed(tree.clone())));
        Ok(Arc::new(opened) as Arc<dyn folder::Folder>)
    }
}

/// Settings › Change folder on the phone: MainActivity.kt has the new folder's
/// grant and has set SHADOW_TREE; the app now uses that folder. Returns its name.
#[cfg(target_os = "android")]
#[tauri::command(async)]
fn reopen_folder(app: tauri::AppHandle, later: State<Arc<folder::Later>>, s: Sync) -> Result<String> {
    use folder::Folder as _;
    let tree = std::env::var("SHADOW_TREE").unwrap_or_default();
    if tree.is_empty() {
        return Err("no notes folder was picked".into());
    }
    let data = std::env::var_os("SHADOW_DATA").map(PathBuf::from).ok_or("no data folder")?;
    // Nothing syncs into the old folder while the new one opens.
    s.set_folder(None);
    later.reopen(open_picked(app, data, tree, s.inner().clone()));
    // Waits until the new folder is open.
    later.home().map(|_| later.info())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn reopen_folder() -> Result<String> {
    Err("Change folder works in the Android app.".into())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // Opening the app again while it is hidden in the tray shows that window.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show_main(app)));
    builder
        // The plugin's page script would open any `target="_blank"` link on a plain
        // click, links in notes included. Links open only through openLink() in
        // vault.ts (Ctrl+click or the link bar), which checks them first.
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build())
        .register_asynchronous_uri_scheme_protocol("shadow", shadow_protocol)
        .plugin(
            tauri::plugin::Builder::<Wry>::new("navigation-guard")
                .on_navigation(allow_navigation)
                .build(),
        )
        .setup(|app| {
            let started = std::time::Instant::now();
            let step = |what: &str| eprintln!("shadow notes: start-up: {what} after {} ms", started.elapsed().as_millis());
            let root = default_vault_root();
            let vault = Arc::new(settle("open the notes folder", || Vault::open(root.clone()))?);
            // Wi-Fi sync. What it remembers lives in the app's own data folder.
            let data = std::env::var_os("SHADOW_DATA").map(PathBuf::from).or_else(|| app.path().app_data_dir().ok()).ok_or("no data folder")?;
            let handle = app.handle().clone();
            let engine = sync::Engine::new(
                Box::new(private::DirPrivate::open(data.join("sync"))?),
                sync::Options::default(),
                Box::new(move |e| match e {
                    sync::Event::Changed => {
                        let _ = handle.emit("sync-changed", ());
                    }
                    sync::Event::Paired(name) => {
                        let _ = handle.emit("sync-paired", name);
                    }
                    sync::Event::Conflicts(n) => {
                        let _ = handle.emit("sync-conflicts", n);
                    }
                }),
            )
            .map_err(|e| format!("could not start sync: {e}"))?;
            #[cfg(target_os = "android")]
            if NETWORK.load(std::sync::atomic::Ordering::SeqCst) == 2 {
                engine.set_network(false);
            }
            // The notes as the page sees them. On Android: the folder the person
            // picked, through SafStorage (it has no file path the app may use).
            #[cfg(target_os = "android")]
            let notes: Arc<dyn folder::Folder> = {
                let tree = std::env::var("SHADOW_TREE").unwrap_or_default();
                if tree.is_empty() {
                    return Err("no notes folder was picked".into());
                }
                // Opened on a thread of its own, so the window (and the page's saved
                // first screen) need not wait; the page's calls wait for it instead.
                let later = folder::Later::open(open_picked(app.handle().clone(), data.clone(), tree, engine.clone()));
                app.manage(later.clone());
                later
            };
            #[cfg(not(target_os = "android"))]
            let notes: Arc<dyn folder::Folder> = {
                // Sync saves the way the phone does (plan C1, through .shadow-tmp/);
                // finish or undo any save a crash interrupted before it starts.
                let fs = shadow_core::storage::fs::FsStorage::new(vault.root()).map_err(|e| e.to_string())?;
                if let Ok(done) = shadow_core::write::recover(&fs) {
                    if !done.is_empty() {
                        eprintln!("shadow notes: finished {} interrupted save(s): {done:?}", done.len());
                    }
                }
                engine.set_folder(Some(sync::Folder::new(Arc::new(fs), vault.lock_handle()).keyed(vault.root().to_string_lossy())));
                vault.clone()
            };
            step("notes folder open");
            app.manage(notes);
            // Agents edit the folder directly; tell the page whenever something
            // changes, and let the other devices know.
            let handle = app.handle().clone();
            let poke = engine.clone();
            let watcher = watch::start(vault.root().to_path_buf(), move |changes| {
                let _ = handle.emit(watch::EVENT, changes);
                poke.poke();
            })
            .map_err(|e| eprintln!("shadow notes: not watching the notes folder: {e}"))
            .ok();
            app.manage(Watching(Mutex::new(watcher)));
            engine.start();
            #[cfg(desktop)]
            if engine.keeps_running() {
                let _ = tray::ensure(app.handle());
            }
            app.manage(engine);
            // Pictures and videos in notes are shown straight from the notes folder,
            // and from nowhere else on the computer.
            let scope = app.asset_protocol_scope();
            scope.allow_directory(vault.root(), true).map_err(|e| e.to_string())?;
            for hidden in [vault::TRASH, ".git"] {
                let _ = scope.forbid_directory(vault.root().join(hidden), true);
            }
            step("sync and watch started");
            app.manage(preview::Previews::new(app.path().app_cache_dir().ok().map(|d| d.join("link-previews.json"))));
            app.manage(vault);
            // Keeps saving from the browser pointed at this copy of the app.
            #[cfg(desktop)]
            std::thread::spawn(|| {
                if let Ok(exe) = browsers::exe_path() {
                    if let Err(e) = browsers::register(&exe) {
                        eprintln!("shadow notes: browser extension not set up: {e}");
                    }
                }
            });
            // The window starts hidden and the page shows it once the first note
            // has drawn, so there is no blank flash. This is a safety net in case
            // the page never gets that far.
            #[cfg(desktop)]
            if let Some(win) = app.get_webview_window("main") {
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    let _ = win.show();
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            vault_info,
            home_list,
            list_tree,
            read_note,
            note_modified,
            write_note,
            trash_copy,
            create_note,
            create_folder,
            rename_entry,
            move_entry,
            search_notes,
            reopen_folder,
            list_trash,
            restore_entry,
            delete_forever,
            empty_trash,
            delete_entry,
            discard_entry,
            check_update,
            install_update,
            save_attachment,
            find_attachment,
            open_attachment,
            link_preview,
            paste_image,
            browser_extension,
            connect_browsers,
            show_extension_folder,
            app_info,
            sync_status,
            sync_pair_start,
            sync_pair_stop,
            sync_pair_join,
            sync_now,
            sync_forget,
            sync_set_name,
            sync_set_background,
            sync_set_offset,
            hide_to_tray,
            save_share
        ])
        .build(tauri::generate_context!())
        .expect("error while running shadow notes")
        .run(on_run_event);
}

/// On Android the app's screen is an activity, and Android may close it (the
/// folder went away, the system needs memory, a test finishes it) while the
/// process lives on. Tauri would then exit the whole process, which also kills
/// whatever screen comes next (the folder access screen). Instead the app keeps
/// running and gives the next activity a new window.
#[allow(unused_variables)]
fn on_run_event(app: &tauri::AppHandle, event: tauri::RunEvent) {
    #[cfg(target_os = "android")]
    match event {
        tauri::RunEvent::ExitRequested { code: None, api, .. } => {
            eprintln!("shadow notes: the last activity closed; the app keeps running");
            api.prevent_exit();
        }
        tauri::RunEvent::ActivityRequested { activity_id, activity_name } => {
            eprintln!("shadow notes: new window for activity {activity_id} ({activity_name})");
            let label = format!("main-{activity_id}");
            if let Err(e) = tauri::WebviewWindowBuilder::new(app, label, tauri::WebviewUrl::default())
                .activity_id(activity_id)
                .build()
            {
                eprintln!("shadow notes: no window for the new activity: {e}");
            }
        }
        _ => {}
    }
}

// The JNI functions of app.shadow.android.SafNative live in this crate; naming it
// keeps them in the library Android loads (libshadow_lib.so).
#[cfg(target_os = "android")]
pub use shadow_android;

/// Android's background sync (see SyncWorker.kt): one sync with every paired
/// device it can reach, in the picked folder through SafStorage (plan C3: the
/// worker checked the grant first). Returns how many it reached, or -1 if sync
/// couldn't run.
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_app_shadow_notepad_SyncNative_syncOnce(_env: *mut std::ffi::c_void, _this: *mut std::ffi::c_void) -> i32 {
    let (Ok(tree), Some(data)) = (std::env::var("SHADOW_TREE"), std::env::var_os("SHADOW_DATA")) else { return -1 };
    if tree.is_empty() {
        return -1;
    }
    let run = || -> Result<usize> {
        let storage = shadow_android::saf::SafStorage::new(&tree, "").map_err(|e| e.to_string())?;
        let folder = sync::Folder::new(Arc::new(storage), Arc::default()).keyed(tree.clone());
        sync::sync_once(folder, Box::new(private::DirPrivate::open(PathBuf::from(data).join("sync"))?))
    };
    match std::panic::catch_unwind(run) {
        Ok(Ok(n)) => n as i32,
        Ok(Err(e)) => {
            eprintln!("shadow notes: background sync: {e}");
            -1
        }
        Err(_) => -1,
    }
}

/// Wi-Fi on the phone: 0 not told yet, 1 on, 2 off. MainActivity tells it as
/// Android reports Wi-Fi coming and going, before or after the engine starts.
#[cfg(target_os = "android")]
static NETWORK: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// SyncNative.network(on): the phone joined or left Wi-Fi (or a cable). Without
/// it sync doesn't try, and the status dot shows why.
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_app_shadow_notepad_SyncNative_network(_env: *mut std::ffi::c_void, _this: *mut std::ffi::c_void, on: u8) {
    let on = on != 0;
    NETWORK.store(if on { 1 } else { 2 }, std::sync::atomic::Ordering::SeqCst);
    if let Some(e) = sync::Engine::running() {
        e.set_network(on);
    }
}

#[cfg(test)]
mod frame_tests {
    use super::is_instagram_embed;

    #[test]
    fn only_instagram_post_players_load_in_a_note() {
        assert!(is_instagram_embed("/p/DAbc123xyz/embed/"));
        assert!(is_instagram_embed("/reel/DAbc_12-3/embed"));
        assert!(is_instagram_embed("/p/DAbc123xyz/embed/captioned/"));
        assert!(!is_instagram_embed("/p/DAbc123xyz/"));
        assert!(!is_instagram_embed("/accounts/login/"));
        assert!(!is_instagram_embed("/someone/embed/"));
        assert!(!is_instagram_embed("/p//embed/"));
        assert!(!is_instagram_embed("/p/a.b/embed/"));
    }
}
