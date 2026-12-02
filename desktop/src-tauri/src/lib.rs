mod attachments;
mod browsers;
mod capture;
mod preview;
mod update;
mod vault;
mod watch;

use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{Emitter, Manager, State, Url, Webview, Wry};
use tauri_plugin_opener::OpenerExt;
use vault::{Entry, Hit, Result, Saved, Trashed, Vault};

// Commands marked `async` run off the main thread, so reading a big folder or
// searching many notes never freezes the window.

#[tauri::command]
fn vault_info(v: State<Vault>) -> String {
    v.root().to_string_lossy().into_owned()
}

#[tauri::command(async)]
fn list_tree(v: State<Vault>) -> Result<Vec<Entry>> {
    v.tree()
}

#[tauri::command(async)]
fn read_note(v: State<Vault>, path: String) -> Result<String> {
    v.read_note(&path)
}

#[tauri::command(async)]
fn note_modified(v: State<Vault>, path: String) -> Result<u64> {
    v.note_modified(&path)
}

#[tauri::command(async)]
fn write_note(v: State<Vault>, path: String, content: String, expected: Option<String>) -> Result<Saved> {
    v.write_note(&path, &content, expected.as_deref())
}

#[tauri::command(async)]
fn trash_copy(v: State<Vault>, path: String, content: String) -> Result<()> {
    v.trash_copy(&path, &content)
}

#[tauri::command(async)]
fn create_note(v: State<Vault>, folder: String, title: String) -> Result<String> {
    v.create_note(&folder, &title)
}

#[tauri::command(async)]
fn create_folder(v: State<Vault>, parent: String, name: String) -> Result<String> {
    v.create_folder(&parent, &name)
}

#[tauri::command(async)]
fn rename_entry(v: State<Vault>, path: String, name: String) -> Result<String> {
    v.rename(&path, &name)
}

#[tauri::command(async)]
fn move_entry(v: State<Vault>, path: String, folder: String) -> Result<String> {
    v.move_to(&path, &folder)
}

#[tauri::command(async)]
fn search_notes(v: State<Vault>, query: String) -> Result<Vec<Hit>> {
    v.search(&query, 50)
}

#[tauri::command(async)]
fn list_trash(v: State<Vault>) -> Result<Vec<Trashed>> {
    v.trash()
}

#[tauri::command(async)]
fn restore_entry(v: State<Vault>, id: String) -> Result<String> {
    v.restore(&id)
}

#[tauri::command(async)]
fn delete_forever(v: State<Vault>, id: String) -> Result<()> {
    v.delete_forever(&id)
}

#[tauri::command(async)]
fn empty_trash(v: State<Vault>) -> Result<()> {
    v.empty_trash()
}

#[tauri::command(async)]
fn delete_entry(v: State<Vault>, path: String) -> Result<()> {
    v.delete(&path)
}

#[tauri::command(async)]
fn discard_entry(v: State<Vault>, path: String) -> Result<bool> {
    v.discard(&path)
}

/// Copies a pasted or dropped file into `Attachments/<year>-<month>/` and returns its
/// path in the notes folder. The file comes as the raw request body (no JSON), its
/// name in the `x-file-name` header.
#[tauri::command(async)]
fn save_attachment(v: State<Vault>, request: tauri::ipc::Request<'_>) -> Result<String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected the file's bytes".into());
    };
    let name = request
        .headers()
        .get("x-file-name")
        .and_then(|h| h.to_str().ok())
        .map(|n| url::form_urlencoded::parse(format!("n={n}").as_bytes()).map(|(_, v)| v.into_owned()).next().unwrap_or_default())
        .unwrap_or_default();
    attachments::save(&v, &name, bytes)
}

/// The file a note links to (`target` as written in the note), if it exists.
#[tauri::command(async)]
fn find_attachment(v: State<Vault>, note: String, target: String) -> Result<Option<attachments::Found>> {
    attachments::find(&v, &note, &target)
}

/// Opens an attached file in its usual app. Only known safe kinds (pictures,
/// media, PDFs, documents) are opened; anything else is shown in File Explorer.
#[tauri::command(async)]
fn open_attachment(app: tauri::AppHandle, v: State<Vault>, rel: String, reveal: bool) -> Result<()> {
    let path = v.resolve(&rel)?;
    if !std::fs::symlink_metadata(&path).map(|m| m.is_file()).unwrap_or(false) {
        return Err(format!("not found: {rel}"));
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
fn paste_image(v: State<Vault>, name: String) -> Result<Option<String>> {
    let Ok(mut clipboard) = arboard::Clipboard::new() else { return Ok(None) };
    let Ok(img) = clipboard.get_image() else { return Ok(None) };
    let png = attachments::encode_png(img.width, img.height, &img.bytes)?;
    attachments::save(&v, &name, &png).map(Some)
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
    let installer = update::download(&url)?;
    update::run(&installer)?;
    app.exit(0);
    Ok(())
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
    // Frames inside a note: a PDF from the notes folder, and a YouTube video the
    // person clicked to play.
    let pdf = url.path().to_ascii_lowercase().ends_with(".pdf")
        && (url.scheme() == "asset" || (url.scheme() == "http" && url.host_str() == Some("asset.localhost")));
    let youtube = url.scheme() == "https" && url.host_str() == Some("www.youtube-nocookie.com") && url.path().starts_with("/embed/");
    if pdf || youtube {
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // The plugin's page script would open any `target="_blank"` link on a plain
        // click, links in notes included. Links open only through openLink() in
        // vault.ts (Ctrl+click or the link bar), which checks them first.
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build())
        .plugin(
            tauri::plugin::Builder::<Wry>::new("navigation-guard")
                .on_navigation(allow_navigation)
                .build(),
        )
        .setup(|app| {
            let vault = Vault::open(default_vault_root())?;
            // Agents edit the folder directly; tell the page whenever something changes.
            let handle = app.handle().clone();
            let watcher = watch::start(vault.root().to_path_buf(), move |changes| {
                let _ = handle.emit(watch::EVENT, changes);
            })
            .map_err(|e| eprintln!("shadow notes: not watching the notes folder: {e}"))
            .ok();
            app.manage(Watching(Mutex::new(watcher)));
            // Pictures and videos in notes are shown straight from the notes folder,
            // and from nowhere else on the computer.
            let scope = app.asset_protocol_scope();
            scope.allow_directory(vault.root(), true).map_err(|e| e.to_string())?;
            for hidden in [vault::TRASH, ".git"] {
                let _ = scope.forbid_directory(vault.root().join(hidden), true);
            }
            app.manage(preview::Previews::new(app.path().app_cache_dir().ok().map(|d| d.join("link-previews.json"))));
            app.manage(vault);
            // Keeps saving from the browser pointed at this copy of the app.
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
            show_extension_folder
        ])
        .run(tauri::generate_context!())
        .expect("error while running shadow notes");
}
