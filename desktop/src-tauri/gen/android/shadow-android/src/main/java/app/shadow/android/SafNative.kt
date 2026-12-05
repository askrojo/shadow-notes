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
     * The share sheet (plan M7, shadow-android/src/share.rs). Call from a worker
     * thread. Each answers JSON, `{"error": ...}` when something went wrong.
     *
     * shareSlot: the empty file in Attachments/YYYY-MM/ a shared file is copied
     * into, `{"path"}`. shareSave: `{"text","subject","offset","files":[{"path","kind"}]}`
     * in, `{"note","created","before","added","skipped","url","host"}` out.
     * shareUndo: what shareSave answered plus `"files"` (and `"origin"` once the
     * note was moved), `{"undone": true}` out. shareFolders: `{"folders":
     * [{"path","notes","newest"}]}`, Inbox first, then newest. shareMove:
     * `{"note","folder"}` in, `{"note"}` (its new path) out.
     */
    @JvmStatic external fun shareSlot(tree: String, name: String): String
    @JvmStatic external fun shareSave(tree: String, request: String): String
    @JvmStatic external fun shareUndo(tree: String, request: String): String
    @JvmStatic external fun shareFolders(tree: String): String
    @JvmStatic external fun shareMove(tree: String, request: String): String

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
