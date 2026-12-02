package app.shadow.notepad

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.ConcurrentLinkedQueue

class MainActivity : TauriActivity() {
    private var web: WebView? = null
    private var multicast: WifiManager.MulticastLock? = null

    /** Shares waiting for the page to ask for them (see android.ts). */
    private val shares = ConcurrentLinkedQueue<JSONObject>()

    // Back is handled below: it closes the sidebar or a dialog first.
    override val handleBackNavigation: Boolean = false

    override fun onCreate(savedInstanceState: Bundle?) {
        // Started without folder access (from Recents, say): ask first.
        if (!Storage.granted(this)) {
            startActivity(Intent(intent).setClass(this, AccessActivity::class.java))
        }
        Storage.setEnv(this)
        super.onCreate(savedInstanceState)
        if (!Storage.granted(this)) {
            finish()
            return
        }
        val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
        multicast = wifi.createMulticastLock("shadow-sync").apply {
            setReferenceCounted(false)
            acquire()
        }
        SyncWorker.schedule(this)
        take(intent)
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                val view = web
                if (view == null) {
                    moveTaskToBack(true)
                    return
                }
                view.evaluateJavascript("(window.__shadowBack && window.__shadowBack()) === true") { handled ->
                    if (handled != "true") moveTaskToBack(true)
                }
            }
        })
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        take(intent)
    }

    override fun onDestroy() {
        multicast?.let { if (it.isHeld) it.release() }
        super.onDestroy()
    }

    @SuppressLint("RequiresFeature")
    override fun onWebViewCreate(webView: WebView) {
        web = webView
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) return
        // Only the app's own page can use it: never a YouTube player inside a note.
        val origins = setOf("http://tauri.localhost", "https://tauri.localhost")
        WebViewCompat.addWebMessageListener(webView, "ShadowAndroid", origins) { _, message, _, isMainFrame, reply ->
            if (!isMainFrame) return@addWebMessageListener
            val type = try { JSONObject(message.data ?: "").optString("type") } catch (e: Exception) { "" }
            if (type == "takeShare") {
                val share: Any = shares.poll() ?: JSONObject.NULL
                reply.postMessage(JSONObject().put("type", "share").put("share", share).toString())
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
}
