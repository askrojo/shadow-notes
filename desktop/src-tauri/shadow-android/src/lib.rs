//! shadow notes on Android: the Rust half of the `shadow-android` plugin.
//!
//! The notes folder on the phone is one the person picked with Android's folder
//! picker (the Storage Access Framework). It has no file path, so
//! [`saf::SafStorage`] implements shadow-core's `Storage` trait by calling the
//! Kotlin side (`app.shadow.android.SafBridge`, `DocumentsContract`) over JNI.
//!
//! The Kotlin side calls `SafNative.init(context)` once, on the main thread, when
//! the plugin starts. That caches global references to the bridge class and its
//! methods (plan risk C2: `FindClass` on a Rust worker thread uses the system class
//! loader and can't find app classes), and every Rust thread that touches storage
//! attaches itself to the JVM before its first call.
//!
//! On the computer this crate is empty, so `cargo test --workspace` still builds.

#[cfg(target_os = "android")]
pub mod bridge;
#[cfg(target_os = "android")]
pub mod contract;
#[cfg(target_os = "android")]
pub mod onboard;
#[cfg(target_os = "android")]
pub mod saf;
#[cfg(target_os = "android")]
pub mod share;

/// Splits a tree-relative path for the bridge; shared with tests on the computer.
pub fn full_path(base: &str, path: &str) -> String {
    match (base.is_empty(), path.is_empty()) {
        (true, _) => path.to_string(),
        (false, true) => base.to_string(),
        (false, false) => format!("{base}/{path}"),
    }
}

#[cfg(test)]
mod tests {
    use super::full_path;

    #[test]
    fn paths_under_a_base() {
        assert_eq!(full_path("", "a.md"), "a.md");
        assert_eq!(full_path("", ""), "");
        assert_eq!(full_path("contract/x", ""), "contract/x");
        assert_eq!(full_path("contract/x", "Work/a.md"), "contract/x/Work/a.md");
    }
}
