package app.shadow.android

import android.content.Context

/** The Rust side of the storage bridge (shadow-android/src/contract.rs). */
object SafNative {
    @Volatile private var started = false

    /** Caches the bridge class and its methods. "" when ready, else what went wrong. */
    @JvmStatic external fun init(): String

    /**
     * Runs shadow-core's storage contract suite on the picked tree, each case in a
     * new folder `base/<case>`, on a Rust thread. JSON: [{"case","ok","msg","ms"}].
     */
    @JvmStatic external fun runContract(tree: String, base: String): String

    /**
     * Puts the starter note in the picked folder if it is empty (shadow-core
     * `starter`). JSON: {"created": name or null} or {"error": ...}.
     */
    @JvmStatic external fun starter(tree: String): String

    /**
     * Starts the bridge. Call on the main thread (plan risk C2): that's where the
     * app's class loader is, so Rust can cache the bridge class for its own threads.
     */
    @Synchronized
    fun start(ctx: Context) {
        if (started) return
        SafBridge.start(ctx)
        System.loadLibrary("shadow_lib")
        val problem = init()
        check(problem.isEmpty()) { "storage bridge: $problem" }
        started = true
    }
}
