//! The JNI link to `app.shadow.android.SafBridge` (Kotlin).
//!
//! `SafNative.init` runs once on the main thread and caches a global reference to
//! the bridge class and the ids of its methods. After that any thread can call the
//! bridge: [`call`] attaches the current thread to the JVM first (once per thread,
//! it stays attached), so Tokio and other Rust worker threads work too.
//!
//! Every bridge method takes strings and returns one JSON string:
//! `{"ok": value}` or `{"err": "not_found" | "exists" | "invalid" | "io", "msg": "..."}`.
//! Kotlin never lets an exception escape; if one does, it becomes an `Io` error here.

use jni::objects::{GlobalRef, JClass, JObject, JStaticMethodID, JString, JValueOwned};
use jni::signature::ReturnType;
use jni::sys::jvalue;
use jni::{JNIEnv, JavaVM};
use shadow_core::{Error, Result};
use std::sync::OnceLock;

const CLASS: &str = "app/shadow/android/SafBridge";

/// The bridge methods Rust calls, with how many string arguments each takes.
/// (`String` arguments, `String` result.)
pub const METHODS: &[(&str, usize)] = &[
    ("list", 2),
    ("stat", 2),
    ("open", 3),
    ("createFile", 3),
    ("createDir", 3),
    ("rename", 3),
    ("moveTo", 3),
    ("delete", 2),
];

struct Bridge {
    vm: JavaVM,
    class: GlobalRef,
    methods: Vec<JStaticMethodID>,
}

static BRIDGE: OnceLock<Bridge> = OnceLock::new();

fn signature(args: usize) -> String {
    format!("({})Ljava/lang/String;", "Ljava/lang/String;".repeat(args))
}

/// Caches the bridge. Called from Kotlin (`SafNative.init`) on the main thread,
/// where `FindClass` sees the app's classes. Calling it again does nothing.
pub fn init(env: &mut JNIEnv) -> std::result::Result<(), String> {
    if BRIDGE.get().is_some() {
        return Ok(());
    }
    let vm = env.get_java_vm().map_err(|e| format!("no JavaVM: {e}"))?;
    let class = env
        .find_class(CLASS)
        .map_err(|e| format!("can't find {CLASS}: {e}"))?;
    let mut methods = Vec::new();
    for (name, args) in METHODS {
        let id = env
            .get_static_method_id(&class, *name, signature(*args))
            .map_err(|e| format!("can't find SafBridge.{name}: {e}"))?;
        methods.push(id);
    }
    let class = env
        .new_global_ref(class)
        .map_err(|e| format!("global ref: {e}"))?;
    let _ = BRIDGE.set(Bridge { vm, class, methods });
    Ok(())
}

pub fn ready() -> bool {
    BRIDGE.get().is_some()
}

/// Calls `SafBridge.<name>(args...)` and returns the `ok` value.
pub fn call(name: &str, args: &[&str]) -> Result<serde_json::Value> {
    let bridge = BRIDGE
        .get()
        .ok_or_else(|| Error::Io("the Android storage bridge was not started".into()))?;
    let index = METHODS
        .iter()
        .position(|(n, a)| *n == name && *a == args.len())
        .ok_or_else(|| Error::Io(format!("no bridge method {name}/{}", args.len())))?;
    let method = bridge.methods[index];
    // Stays attached: worker threads call again and again.
    let mut env = bridge
        .vm
        .attach_current_thread_permanently()
        .map_err(|e| Error::Io(format!("attach thread: {e}")))?;
    let reply: String = env
        .with_local_frame(8 + args.len() as i32, |env| -> std::result::Result<String, Frame> {
        let mut jargs: Vec<JObject> = Vec::with_capacity(args.len());
        for a in args {
            jargs.push(
                env.new_string(a)
                    .map_err(|e| jni_err(env, "string", e))?
                    .into(),
            );
        }
        let values: Vec<jvalue> = jargs.iter().map(|o| jvalue { l: o.as_raw() }).collect();
        let class: &JClass = bridge.class.as_obj().into();
        // SAFETY: the id was looked up on this class with this signature: `args.len()`
        // strings in, a string out.
        let out: JValueOwned = unsafe {
            env.call_static_method_unchecked(class, method, ReturnType::Object, &values)
        }
        .map_err(|e| jni_err(env, name, e))?;
        let obj = out.l().map_err(|e| jni_err(env, name, e))?;
        if obj.is_null() {
            return Err(Frame(Error::Io(format!("SafBridge.{name} returned nothing"))));
        }
        let s: JString = obj.into();
        let text: String = env
            .get_string(&s)
            .map_err(|e| jni_err(env, name, e))?
            .into();
        Ok(text)
    })
        .map_err(|f| f.0)?;
    decode(&reply)
}

/// A JNI failure, clearing any pending Java exception so the thread can go on.
fn jni_err(env: &mut JNIEnv, what: &str, e: jni::errors::Error) -> Error {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    Error::Io(format!("{what}: {e}"))
}

/// An error inside a local frame (which wants `From<jni::errors::Error>`).
struct Frame(Error);

impl From<jni::errors::Error> for Frame {
    fn from(e: jni::errors::Error) -> Self {
        Frame(Error::Io(e.to_string()))
    }
}

impl From<Error> for Frame {
    fn from(e: Error) -> Self {
        Frame(e)
    }
}

pub fn decode(reply: &str) -> Result<serde_json::Value> {
    let v: serde_json::Value =
        serde_json::from_str(reply).map_err(|e| Error::Io(format!("bad bridge reply: {e}")))?;
    if let Some(ok) = v.get("ok") {
        return Ok(ok.clone());
    }
    let msg = v
        .get("msg")
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .to_string();
    Err(match v.get("err").and_then(|e| e.as_str()) {
        Some("not_found") => Error::NotFound(msg),
        Some("exists") => Error::Exists(msg),
        Some("invalid") => Error::Invalid(msg),
        _ => Error::Io(msg),
    })
}
