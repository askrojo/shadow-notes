fn main() {
    // 16 KB pages (Google Play, Android 15+): the app library's LOAD segments aligned
    // to 0x4000 on every Android ABI. NDK r28+ does this for the 64-bit ABIs only, and
    // Tauri's Android build sets RUSTFLAGS, which overrides .cargo/config.toml, so the
    // flag goes here. Plan M10: llvm-readelf -l on each .so shows Align 0x4000.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-z,max-page-size=16384");
    }
    tauri_build::build()
}
