# Rust calls these by name over JNI (shadow-android/src/bridge.rs), and owns the
# native methods' names: keep both exactly as written.
-keep class app.shadow.android.SafBridge { *; }
-keep class app.shadow.android.SafNative { *; }
-keepclasseswithmembernames class app.shadow.android.** { native <methods>; }
