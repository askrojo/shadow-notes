package app.shadow.notepad

import android.annotation.SuppressLint
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.util.Log
import androidx.activity.result.contract.ActivityResultContracts
import android.webkit.WebView
import app.shadow.android.FolderGrant
import app.shadow.android.Multicast
import app.shadow.android.SafNative
import app.shadow.android.WebShell
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.ConcurrentLinkedQueue

class MainActivity : TauriActivity() {
    private var web: WebView? = null
    private val shell = WebShell(this)
    private val multicast by lazy { Multicast(this, "shadow-sync") }

    /** Shares waiting for the page to ask for them (see android.ts). */
    private val shares = ConcurrentLinkedQueue<JSONObject>()

    /**
     * Settings › Change folder (plan M6): Android's folder picker. Another folder
     * takes the old one's place (its grant is let go, see FolderGrant.picked), gets
     * the starter note if it is empty (as in onboarding), and the page is told; it
     * then asks the Rust side to open the new folder (reopen_folder in lib.rs). The
     * same folder again, or a cancelled pick, changes nothing.
     */
    private val changeFolder = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val picked = result.data?.data
        val old = FolderGrant.tree(this)
        when {
            result.resultCode != RESULT_OK || picked == null -> tellFolder("cancelled")
            old != null && picked == old -> tellFolder("same")
            !FolderGrant.picked(this, picked) -> tellFolder("cancelled")
            else -> {
                Log.i(TAG, "notes folder changed: $old -> $picked")
                Storage.setEnv(this)
                Thread({
                    try {
                        Log.i(TAG, "starter note: ${SafNative.starter(picked.toString())}")
                    } catch (e: Throwable) {
                        Log.w(TAG, "starter note not added", e)
                    }
                    runOnUiThread { tellFolder("changed") }
                }, "shadow-change-folder").start()
            }
        }
    }

    private fun tellFolder(how: String) {
        Log.i(TAG, "change folder: $how")
        web?.evaluateJavascript("window.dispatchEvent(new CustomEvent('shadow-folder', { detail: '$how' }))", null)
    }

    /** Onboarding's "I use shadow notes on my computer": open pairing once the page asks. */
    @Volatile private var pairPending = false

    // Back is handled by WebShell: it closes the drawer or a dialog first.
    override val handleBackNavigation: Boolean = false

    override fun onCreate(savedInstanceState: Bundle?) {
        // The cold-start check times Home's first row from here: the app's screen
        // starting (Rohit's call in M4).
        WebShell.Last.appStart = android.os.SystemClock.elapsedRealtime()
        // Started without folder access (from Recents, say): ask first.
        val ok = Storage.granted(this)
        if (!ok) {
            startActivity(Intent(intent).setClass(this, AccessActivity::class.java))
        }
        Storage.setEnv(this)
        // The storage bridge for Rust, started here on the main thread (plan C2), and
        // before the Rust app starts: it opens the picked folder through it.
        if (ok) SafNative.start(this)
        super.onCreate(savedInstanceState)
        if (!ok) {
            finish()
            return
        }
        shell.onCreate()
        // Background sync can be scheduled once Home is up; it needn't hold up the start.
        val app = applicationContext
        android.os.Handler(mainLooper).postDelayed({
            Thread({ SyncWorker.schedule(app) }, "shadow-schedule").start()
        }, 5000)
        take(intent)
        takePair(intent)
    }

    /** Notes a pairing request from onboarding, and nudges the page to ask for it. */
    private fun takePair(intent: Intent?) {
        if (intent?.getBooleanExtra(PAIR, false) != true) return
        intent.removeExtra(PAIR)
        pairPending = true
        web?.evaluateJavascript("window.dispatchEvent(new Event('shadow-share'))", null)
    }

    override fun onResume() {
        super.onResume()
        // The folder can go away while the app is in the background (plan C3).
        if (!isFinishing && FolderGrant.state(this) != FolderGrant.State.OK) {
            startActivity(Intent(this, AccessActivity::class.java).putExtra(AccessActivity.LOST, true))
            finish()
        }
    }

    override fun onPause() {
        // The open note saves now (plan M5): Android may close this screen, or the
        // whole app, any time after this without another word.
        web?.evaluateJavascript("window.dispatchEvent(new Event('shadow-pause'))", null)
        super.onPause()
    }

    override fun onStart() {
        super.onStart()
        multicast.hold()
    }

    override fun onStop() {
        multicast.release()
        super.onStop()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        shell.onConfigurationChanged()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        take(intent)
        takePair(intent)
    }

    @SuppressLint("RequiresFeature")
    override fun onWebViewCreate(webView: WebView) {
        web = webView
        shell.attach(webView) { moveTaskToBack(true) }
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) return
        // Only the app's own page can use it: never a YouTube player inside a note.
        val origins = setOf("http://tauri.localhost", "https://tauri.localhost")
        WebViewCompat.addWebMessageListener(webView, "ShadowAndroid", origins) { _, message, _, isMainFrame, reply ->
            if (!isMainFrame) return@addWebMessageListener
            val msg = try { JSONObject(message.data ?: "") } catch (e: Exception) { JSONObject() }
            val type = msg.optString("type")
            if (shell.handle(msg)) return@addWebMessageListener
            if (type == "changeFolder") {
                try {
                    changeFolder.launch(FolderGrant.pickIntent())
                } catch (e: Exception) {
                    tellFolder("cancelled")
                }
                return@addWebMessageListener
            }
            if (type == "takeShare") {
                val share: Any = shares.poll() ?: JSONObject.NULL
                val pair = pairPending
                pairPending = false
                reply.postMessage(JSONObject().put("type", "share").put("share", share).put("pair", pair).toString())
            }
        }
    }

    /** Picks up what another app shared, copies any files, and tells the page. */
    private fun take(intent: Intent?) {
        if (intent == null || (intent.action != Intent.ACTION_SEND && intent.action != Intent.ACTION_SEND_MULTIPLE)) return
        val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString() ?: ""
        val subject = intent.getStringExtra(Intent.EXTRA_SUBJECT) ?: intent.getStringExtra(Intent.EXTRA_TITLE) ?: ""
        val uris = streams(intent)
        // So a rotation or coming back doesn't save it twice.
        intent.action = Intent.ACTION_MAIN
        Thread {
            val files = JSONArray()
            for (uri in uris) copy(uri)?.let { files.put(JSONArray().put(it.first).put(it.second)) }
            if (text.isBlank() && files.length() == 0) return@Thread
            shares.add(JSONObject().put("text", text).put("subject", subject).put("files", files))
            runOnUiThread { web?.evaluateJavascript("window.dispatchEvent(new Event('shadow-share'))", null) }
        }.start()
    }

    @Suppress("DEPRECATION")
    private fun streams(intent: Intent): List<Uri> {
        val out = mutableListOf<Uri>()
        if (intent.action == Intent.ACTION_SEND_MULTIPLE) {
            val list = if (Build.VERSION.SDK_INT >= 33) intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
                       else intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM)
            list?.let { out.addAll(it) }
        } else {
            val one = if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                      else intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)
            one?.let { out.add(it) }
        }
        return out.take(20)
    }

    /** Copies a shared file into the share folder: (its path, its type), or null. */
    private fun copy(uri: Uri): Pair<String, String>? = try {
        val mime = contentResolver.getType(uri) ?: "application/octet-stream"
        if (!(mime.startsWith("image/") || mime.startsWith("video/") || mime.startsWith("audio/"))) {
            null
        } else {
            var name = "Shared"
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0)?.let { name = it }
            }
            name = name.replace(Regex("[\\\\/:*?\"<>|]"), "-").take(120)
            val dir = Storage.shareDir(this)
            val dest = File(dir, "${System.currentTimeMillis()}-$name")
            val limit = 200L * 1024 * 1024
            var size = 0L
            contentResolver.openInputStream(uri)?.use { input ->
                dest.outputStream().use { output ->
                    val buf = ByteArray(64 * 1024)
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        size += n
                        if (size > limit) throw IllegalStateException("too big")
                        output.write(buf, 0, n)
                    }
                }
            }
            if (size == 0L) null else Pair(dest.absolutePath, mime)
        }
    } catch (e: Exception) {
        null
    }

    companion object {
        /** Extra from onboarding: open "Pair a device" once Home is up. */
        const val PAIR = "app.shadow.notepad.PAIR"
        private const val TAG = "shadow-settings"
    }
}
