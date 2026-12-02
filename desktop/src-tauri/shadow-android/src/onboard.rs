//! JNI entry point for onboarding: the starter note in a newly picked folder.

use crate::saf::SafStorage;
use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;

/// `SafNative.starter(tree): String`. Puts the starter note in the picked folder if
/// it is empty (shadow-core `starter`), on a Rust thread of its own. Returns JSON:
/// `{"created": "<name>"}`, `{"created": null}` when the folder already had
/// something in it, or `{"error": "..."}`.
#[no_mangle]
pub extern "system" fn Java_app_shadow_android_SafNative_starter(
    mut env: JNIEnv,
    _class: JClass,
    tree: JString,
) -> jstring {
    let out = match env.get_string(&tree) {
        Ok(tree) => {
            let tree: String = tree.into();
            let worker = std::thread::Builder::new()
                .name("shadow-starter".into())
                .spawn(move || -> Result<Option<String>, String> {
                    let s = SafStorage::new(&tree, "").map_err(|e| e.to_string())?;
                    shadow_core::starter::ensure(&s).map_err(|e| e.to_string())
                });
            match worker.map(|h| h.join()) {
                Ok(Ok(Ok(name))) => serde_json::json!({ "created": name }),
                Ok(Ok(Err(e))) => serde_json::json!({ "error": e }),
                Ok(Err(_)) => serde_json::json!({ "error": "the starter thread panicked" }),
                Err(e) => serde_json::json!({ "error": format!("no thread: {e}") }),
            }
        }
        Err(e) => serde_json::json!({ "error": e.to_string() }),
    };
    env.new_string(out.to_string())
        .map(|j| j.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
