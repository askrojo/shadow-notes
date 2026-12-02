//! JNI entry points of `app.shadow.android.SafNative`: starting the bridge, and
//! running shadow-core's storage contract suite (the one `cargo test` runs on
//! plain files) against the folder picked on the phone.

use crate::bridge;
use crate::saf::SafStorage;
use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use shadow_core::storage::contract::CASES;
use shadow_core::storage::{ensure_dirs, join};
use shadow_core::Storage;
use std::time::Instant;

fn to_java(env: &mut JNIEnv, s: &str) -> jstring {
    env.new_string(s)
        .map(|j| j.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

/// `SafNative.init(): String`. Empty when the bridge is ready, else what went wrong.
#[no_mangle]
pub extern "system" fn Java_app_shadow_android_SafNative_init(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let msg = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| bridge::init(&mut env))) {
        Ok(Ok(())) => String::new(),
        Ok(Err(e)) => e,
        Err(_) => "panicked".to_string(),
    };
    to_java(&mut env, &msg)
}

/// `SafNative.runContract(tree, base): String`: runs every contract case, each in a
/// new empty folder `base/<case>` inside the picked tree, on a Rust thread of its
/// own (so the JNI calls come from a thread Java didn't start). Returns a JSON
/// array of `{"case", "ok", "msg", "ms"}`, or `{"error": ...}` if it couldn't start.
#[no_mangle]
pub extern "system" fn Java_app_shadow_android_SafNative_runContract(
    mut env: JNIEnv,
    _class: JClass,
    tree: JString,
    base: JString,
) -> jstring {
    let tree: String = match env.get_string(&tree) {
        Ok(s) => s.into(),
        Err(e) => return to_java(&mut env, &serde_json::json!({ "error": e.to_string() }).to_string()),
    };
    let base: String = match env.get_string(&base) {
        Ok(s) => s.into(),
        Err(e) => return to_java(&mut env, &serde_json::json!({ "error": e.to_string() }).to_string()),
    };
    let worker = std::thread::Builder::new()
        .name("shadow-contract".into())
        .spawn(move || run(&tree, &base));
    let out = match worker.map(|h| h.join()) {
        Ok(Ok(v)) => v,
        Ok(Err(_)) => serde_json::json!({ "error": "the contract thread panicked" }),
        Err(e) => serde_json::json!({ "error": format!("no thread: {e}") }),
    };
    to_java(&mut env, &out.to_string())
}

fn run(tree: &str, base: &str) -> serde_json::Value {
    let root = match SafStorage::new(tree, "") {
        Ok(s) => s,
        Err(e) => return serde_json::json!({ "error": format!("open the picked folder: {e}") }),
    };
    if let Err(e) = ensure_dirs(&root, base) {
        return serde_json::json!({ "error": format!("create {base}: {e}") });
    }
    let mut results = Vec::new();
    for (name, case) in CASES {
        let started = Instant::now();
        let dir = join(base, name);
        let outcome = (|| -> Result<(), String> {
            if root.stat(&dir).map_err(|e| e.to_string())?.is_some() {
                root.delete(&dir).map_err(|e| format!("clear {dir}: {e}"))?;
            }
            let got = root.create_dir(base, name).map_err(|e| format!("create {dir}: {e}"))?;
            if got != *name {
                return Err(format!("created {got} instead of {name}"));
            }
            let s = SafStorage::new(tree, &dir).map_err(|e| e.to_string())?;
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(&s))) {
                Ok(r) => r,
                Err(_) => Err("panicked".to_string()),
            }
        })();
        results.push(serde_json::json!({
            "case": name,
            "ok": outcome.is_ok(),
            "msg": outcome.err().unwrap_or_default(),
            "ms": started.elapsed().as_millis() as u64,
        }));
    }
    serde_json::Value::Array(results)
}
