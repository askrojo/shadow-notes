//! JNI entry points for the share sheet (plan M7, `ShareActivity.kt`): shadow-core
//! `share` on the picked folder, through SafStorage. ShareActivity calls them from
//! its own worker thread, never the main one; each answers with JSON and never
//! throws: `{"error": "..."}` when something went wrong.

use crate::saf::SafStorage;
use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use serde_json::{json, Value};
use shadow_core::share::{self, Attached, Saved};
use shadow_core::time::Stamp;
use shadow_core::Notes;

fn arg(env: &mut JNIEnv, s: &JString) -> Result<String, String> {
    env.get_string(s).map(|s| s.into()).map_err(|e| e.to_string())
}

fn answer(mut env: JNIEnv, run: impl FnOnce(&mut JNIEnv) -> Result<Value, String>) -> jstring {
    let out = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&mut env))) {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => json!({ "error": e }),
        Err(_) => json!({ "error": "the share code panicked" }),
    };
    env.new_string(out.to_string()).map(|j| j.into_raw()).unwrap_or(std::ptr::null_mut())
}

fn now(offset_min: i32) -> Stamp {
    Stamp { offset_min, ..Stamp::now() }
}

fn notes(tree: &str, offset_min: i32) -> Result<Notes<SafStorage>, String> {
    let s = SafStorage::new(tree, "").map_err(|e| e.to_string())?;
    Notes::open(s, now(offset_min)).map(|(n, _)| n).map_err(|e| e.to_string())
}

/// `SafNative.shareSlot(tree, name): String`: the empty file a shared file is copied
/// into, `{"path": "Attachments/2026-12/clip.mp4"}`.
#[no_mangle]
pub extern "system" fn Java_app_shadow_android_SafNative_shareSlot(
    env: JNIEnv,
    _class: JClass,
    tree: JString,
    name: JString,
) -> jstring {
    answer(env, |env| {
        let tree = arg(env, &tree)?;
        let name = arg(env, &name)?;
        let s = SafStorage::new(&tree, "").map_err(|e| e.to_string())?;
        let path = share::attachment_slot(&s, &name, Stamp::now()).map_err(|e| e.to_string())?;
        Ok(json!({ "path": path }))
    })
}

/// `SafNative.shareSave(tree, json): String`. In: `{"text", "subject", "html"
/// (the start of the shared page, fetched for its title; may be missing), "offset"
/// (minutes from UTC), "files": [{"path", "kind"}]}`. Out: `{"note", "created",
/// "before", "added", "skipped", "url", "host"}`.
#[no_mangle]
pub extern "system" fn Java_app_shadow_android_SafNative_shareSave(
    env: JNIEnv,
    _class: JClass,
    tree: JString,
    request: JString,
) -> jstring {
    answer(env, |env| {
        let tree = arg(env, &tree)?;
        let req: Value = serde_json::from_str(&arg(env, &request)?).map_err(|e| e.to_string())?;
        let text = req["text"].as_str().unwrap_or("");
        let subject = req["subject"].as_str().unwrap_or("");
        let html = req["html"].as_str().unwrap_or("");
        let offset = req["offset"].as_i64().unwrap_or(0) as i32;
        let files: Vec<Attached> = req["files"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|f| {
                        Some(Attached { path: f["path"].as_str()?.to_string(), kind: f["kind"].as_str().unwrap_or("file").to_string() })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let n = notes(&tree, offset)?;
        let s = share::save_with_page(&n, text, subject, html, &files, now(offset)).map_err(|e| e.to_string())?;
        Ok(json!({
            "note": s.note,
            "created": s.created,
            "before": s.before,
            "added": s.added,
            "skipped": s.skipped,
            "host": share::host_of(&s.url),
            "folder": shadow_core::storage::split(&s.note).0,
            "url": s.url,
        }))
    })
}

/// `SafNative.shareUndo(tree, json): String`. In: what shareSave answered (or `{}`
/// when it never got that far) plus `"files": [path, ...]`. Out: `{"undone": true}`.
#[no_mangle]
pub extern "system" fn Java_app_shadow_android_SafNative_shareUndo(
    env: JNIEnv,
    _class: JClass,
    tree: JString,
    request: JString,
) -> jstring {
    answer(env, |env| {
        let tree = arg(env, &tree)?;
        let req: Value = serde_json::from_str(&arg(env, &request)?).map_err(|e| e.to_string())?;
        let saved = req["note"].as_str().filter(|n| !n.is_empty()).map(|note| Saved {
            note: note.to_string(),
            created: req["created"].as_bool().unwrap_or(false),
            before: req["before"].as_str().map(str::to_string),
            origin: req["origin"].as_str().filter(|o| !o.is_empty()).map(str::to_string),
            ..Default::default()
        });
        let files: Vec<String> = req["files"]
            .as_array()
            .map(|a| a.iter().filter_map(|f| f.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        let n = notes(&tree, 0)?;
        share::undo(&n, saved.as_ref(), &files).map_err(|e| e.to_string())?;
        Ok(json!({ "undone": true }))
    })
}

/// `SafNative.shareFolders(tree): String`: the folders a share can go into,
/// `{"folders": [{"path", "notes", "newest"}]}`, Inbox first, then the ones with
/// the newest notes.
#[no_mangle]
pub extern "system" fn Java_app_shadow_android_SafNative_shareFolders(env: JNIEnv, _class: JClass, tree: JString) -> jstring {
    answer(env, |env| {
        let tree = arg(env, &tree)?;
        let n = notes(&tree, 0)?;
        let list = share::folders(&n).map_err(|e| e.to_string())?;
        Ok(json!({
            "folders": list.iter().map(|f| json!({ "path": f.path, "notes": f.notes, "newest": f.newest_ms })).collect::<Vec<_>>()
        }))
    })
}

/// `SafNative.shareMove(tree, json): String`. In: `{"note", "folder"}`. Out:
/// `{"note"}`, its new path; `{"error", "gone": true}` when the folder is gone.
#[no_mangle]
pub extern "system" fn Java_app_shadow_android_SafNative_shareMove(env: JNIEnv, _class: JClass, tree: JString, request: JString) -> jstring {
    answer(env, |env| {
        let tree = arg(env, &tree)?;
        let req: Value = serde_json::from_str(&arg(env, &request)?).map_err(|e| e.to_string())?;
        let note = req["note"].as_str().unwrap_or("");
        let folder = req["folder"].as_str().unwrap_or("");
        let n = notes(&tree, 0)?;
        match share::move_saved(&n, note, folder) {
            Ok(to) => Ok(json!({ "note": to })),
            Err(shadow_core::storage::Error::NotFound(_)) => Ok(json!({ "error": "that folder is gone", "gone": true })),
            Err(e) => Err(e.to_string()),
        }
    })
}
