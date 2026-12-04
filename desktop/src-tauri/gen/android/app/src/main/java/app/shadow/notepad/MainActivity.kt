package app.shadow.notepad

import android.Manifest
import android.annotation.SuppressLint
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.os.Bundle
import android.util.Log
import androidx.activity.result.contract.ActivityResultContracts
import android.webkit.WebView
import app.shadow.android.FolderGrant
import app.shadow.android.Multicast
import app.shadow.android.SafNative
import app.shadow.android.WebShell
import androidx.webkit.WebViewCompat
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import androidx.webkit.WebViewFeature
import org.json.JSONObject
import java.util.concurrent.ConcurrentLinkedQueue

class MainActivity : TauriActivity() {
    private var web: WebView? = null
    private val shell = WebShell(this)
    private val multicast by lazy { Multicast(this, "shadow-sync") }
    private val wifi by lazy { WifiWatch(this) }

    /** Notes the share sheet asked to open, waiting for the page to ask (see android.ts). */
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

    /**
     * Sync › Scan (plan M8): a pairing QR code, read on the phone by ZXing. No Google
     * services and no network (plan C8: Play's Data safety says no data collected).
     * The camera permission is asked here first, so a refusal comes straight back
     * and the page offers typing the code instead. The page hears the outcome as a
     * shadow-qr event: {text} scanned, {cancelled}, or {denied}.
     */
    private val askCamera = registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) startScan() else tellQr(JSONObject().put("denied", true))
    }
    private val scanQr = registerForActivityResult(ScanContract()) { result ->
        val text = result.contents
        when {
            !text.isNullOrEmpty() -> tellQr(JSONObject().put("text", text))
            result.originalIntent?.hasExtra(com.google.zxing.client.android.Intents.Scan.MISSING_CAMERA_PERMISSION) == true ->
                tellQr(JSONObject().put("denied", true))
            else -> tellQr(JSONObject().put("cancelled", true))
        }
    }

    private fun startScan() {
        try {
            scanQr.launch(
                ScanOptions()
                    .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                    .setPrompt(getString(R.string.scan_prompt))
                    .setBeepEnabled(false)
                    .setOrientationLocked(false)
            )
        } catch (e: Exception) {
            Log.w(TAG, "QR scanner not started", e)
            tellQr(JSONObject().put("error", e.message ?: "The camera could not start"))
        }
    }

    private fun tellQr(outcome: JSONObject) {
        Log.i(TAG, "scan: ${outcome.keys().asSequence().joinToString()}")
        web?.evaluateJavascript("window.dispatchEvent(new CustomEvent('shadow-qr', { detail: $outcome }))", null)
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
        // The splash (plan M9): the icon on the app's own paper colour, light or dark.
        // Android 12+ draws it from the launcher icon; the compat call there only held
        // the first frame back (tablet cold start 1.6 s instead of 1.4 s), so it runs
        // on Android 11 alone.
        if (android.os.Build.VERSION.SDK_INT < 31) installSplashScreen()
        // Another app can start the launcher alias: only our own screens may ask
        // to open a note or pairing.
        dropOutsideExtras(intent)
        // The cold-start check times Home's first row from here: the app's screen
        // starting (Rohit's call in M4).
        WebShell.Last.appStart = android.os.SystemClock.elapsedRealtime()
        // Started without folder access (from Recents, say): ask first.
        val ok = Storage.granted(this)
        if (!ok) {
            startActivity(Intent(intent).setClass(this, OnboardActivity::class.java))
            quietly()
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
            startActivity(Intent(this, OnboardActivity::class.java).putExtra(OnboardActivity.LOST, true))
            finish()
            quietly()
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
        if (!isFinishing) wifi.start()
    }

    override fun onStop() {
        wifi.stop()
        multicast.release()
        super.onStop()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        shell.onConfigurationChanged()
    }

    override fun onNewIntent(intent: Intent) {
        dropOutsideExtras(intent)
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
            if (type == "scanQr") {
                if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) startScan()
                else askCamera.launch(Manifest.permission.CAMERA)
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

    /**
     * The share sheet's Open (ShareActivity, plan M7): the note it saved opens once
     * the page asks (android.ts onShare).
     */
    private fun take(intent: Intent?) {
        if (intent == null) return
        // The launcher's shortcuts (plan M9, res/xml/shortcuts.xml): New note or
        // Search, from a cold or a warm start. Not again when Recents brings back a
        // task a shortcut started: that isn't the person asking for another note.
        val action = when (intent.action) {
            ACTION_NEW_NOTE -> "new"
            ACTION_SEARCH -> "search"
            else -> null
        }
        if (action != null) {
            intent.action = Intent.ACTION_MAIN
            if ((intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) return
            Log.i(TAG, "shortcut: $action")
            shares.add(JSONObject().put("action", action))
            web?.evaluateJavascript("window.dispatchEvent(new Event('shadow-share'))", null)
            return
        }
        val note = intent.getStringExtra(OPEN_NOTE)?.takeIf { it.isNotEmpty() } ?: return
        intent.removeExtra(OPEN_NOTE)
        Log.i(TAG, "open $note (from the share sheet)")
        shares.add(JSONObject().put("open", note))
        web?.evaluateJavascript("window.dispatchEvent(new Event('shadow-share'))", null)
    }

    /** Intents through the exported launcher alias: no OPEN_NOTE or PAIR (see onCreate). */
    private fun dropOutsideExtras(intent: Intent?) {
        if (intent?.component?.className != "$packageName.AccessActivity") return
        intent.removeExtra(OPEN_NOTE)
        intent.removeExtra(PAIR)
    }

    /** No animation between this screen and onboarding. */
    private fun quietly() {
        if (android.os.Build.VERSION.SDK_INT >= 34) {
            overrideActivityTransition(OVERRIDE_TRANSITION_OPEN, 0, 0)
            overrideActivityTransition(OVERRIDE_TRANSITION_CLOSE, 0, 0)
        } else {
            @Suppress("DEPRECATION")
            overridePendingTransition(0, 0)
        }
    }

    companion object {
        /** Extra from onboarding: open "Pair a device" once Home is up. */
        const val PAIR = "app.shadow.notepad.PAIR"
        /** Extra from the share sheet's Open: the note to show (its path in the notes folder). */
        const val OPEN_NOTE = "app.shadow.notepad.OPEN_NOTE"
        /** The launcher shortcuts' actions (res/xml/shortcuts.xml). */
        const val ACTION_NEW_NOTE = "app.shadow.notepad.NEW_NOTE"
        const val ACTION_SEARCH = "app.shadow.notepad.SEARCH"
        private const val TAG = "shadow-settings"
    }
}
