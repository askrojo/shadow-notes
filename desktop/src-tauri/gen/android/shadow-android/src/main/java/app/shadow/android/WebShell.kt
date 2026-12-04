package app.shadow.android

import android.content.res.Configuration
import android.os.Process
import android.os.SystemClock
import android.util.Log
import android.view.HapticFeedbackConstants
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewFeature
import org.json.JSONObject

/**
 * What the page needs from the phone around it:
 *
 * - Edge-to-edge on every Android version (enableEdgeToEdge(); Android 15+ forces
 *   it, 11-14 don't), with the bars' and keyboard's sizes handed to the page as CSS
 *   variables on <html>: --inset-top, --inset-right, --inset-bottom, --inset-left
 *   (status bar, navigation bar, display cutout) and --inset-ime (the keyboard),
 *   in CSS pixels.
 * - Status and navigation bar icons dark on a light page and light on a dark one.
 * - Back: the page closes what is open first (drawer, sheet, dialog), else the app
 *   goes to the background.
 * - Haptics on request.
 *
 * The page talks to it through the ShadowAndroid message channel MainActivity sets
 * up: {"type": "insets"} (send them again), {"type": "bars", "dark": bool},
 * {"type": "haptic", "kind": "tick" | "confirm" | "reject" | "long"}.
 */
class WebShell(private val activity: ComponentActivity) {
    private var web: WebView? = null
    private var insets = Insets(0, 0, 0, 0, 0)
    private var pageDark: Boolean? = null

    data class Insets(val top: Int, val right: Int, val bottom: Int, val left: Int, val ime: Int) {
        fun css(): String = "{\"--inset-top\":\"${top}px\",\"--inset-right\":\"${right}px\"," +
            "\"--inset-bottom\":\"${bottom}px\",\"--inset-left\":\"${left}px\",\"--inset-ime\":\"${ime}px\"}"
    }

    /** Call in onCreate, right after super.onCreate(). */
    fun onCreate() {
        Log.i(HOME_TAG, "mark activity at ${SystemClock.elapsedRealtime() - Process.getStartElapsedRealtime()} ms")
        activity.enableEdgeToEdge()
        applyBars()
    }

    /** Call once the WebView exists. */
    fun attach(view: WebView, back: () -> Unit) {
        web = view
        Log.i(HOME_TAG, "mark webview at ${SystemClock.elapsedRealtime() - Process.getStartElapsedRealtime()} ms")
        applyWebDark()
        ViewCompat.setOnApplyWindowInsetsListener(view) { _, all ->
            take(all)
            all
        }
        ViewCompat.requestApplyInsets(view)
        view.postDelayed({ Log.i(TAG, "page after 10 s: ${view.url} (${view.progress}%)") }, 10_000)
        activity.onBackPressedDispatcher.addCallback(activity, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                val w = web
                if (w == null) {
                    back()
                    return
                }
                w.evaluateJavascript("(window.__shadowBack && window.__shadowBack()) === true") { handled ->
                    if (handled != "true") back()
                }
            }
        })
    }

    /** The phone switched between light and dark (the activity keeps running). */
    fun onConfigurationChanged() {
        applyBars()
        applyWebDark()
        // Let the page check its theme again (its bar colours follow it), now and once
        // the WebView has passed the new colour scheme to the page.
        web?.let { w ->
            val again = Runnable { w.evaluateJavascript("window.dispatchEvent(new Event('shadow-theme'))", null) }
            w.post(again)
            w.postDelayed(again, 500)
        }
    }

    /**
     * Older WebViews (before algorithmic darkening, such as the one an API 30 phone
     * ships with) keep prefers-color-scheme light unless force dark is on. Turn it on
     * with the page's own dark theme only (no darkening of a light page), following
     * the system. Newer WebViews follow the app's DayNight theme by themselves.
     */
    @Suppress("DEPRECATION")
    private fun applyWebDark() {
        val w = web ?: return
        if (WebViewFeature.isFeatureSupported(WebViewFeature.ALGORITHMIC_DARKENING)) return
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.FORCE_DARK)) return
        if (WebViewFeature.isFeatureSupported(WebViewFeature.FORCE_DARK_STRATEGY)) {
            WebSettingsCompat.setForceDarkStrategy(w.settings, WebSettingsCompat.DARK_STRATEGY_WEB_THEME_DARKENING_ONLY)
        }
        val mode = if (systemDark()) WebSettingsCompat.FORCE_DARK_ON else WebSettingsCompat.FORCE_DARK_OFF
        WebSettingsCompat.setForceDark(w.settings, mode)
        Log.i(TAG, "old WebView: force dark ${if (mode == WebSettingsCompat.FORCE_DARK_ON) "on" else "off"} (page theme only)")
    }

    /** A message from the page. True if it was one of ours. */
    fun handle(msg: JSONObject): Boolean {
        when (msg.optString("type")) {
            "insets" -> push()
            "bars" -> {
                pageDark = if (msg.has("dark")) msg.optBoolean("dark") else null
                applyBars()
            }
            "haptic" -> haptic(msg.optString("kind"))
            // Home's first row is on screen: how long since the process started, and
            // since the app's screen started (the plan's cold-start check reads the
            // second, Rohit's call in M4: a CI emulator's process start varies by a second).
            "firstRow" -> {
                val now = SystemClock.elapsedRealtime()
                val ms = now - Process.getStartElapsedRealtime()
                val app = Last.appStart?.let { now - it }
                Last.firstRowMs = ms
                Log.i(HOME_TAG, "first row after $ms ms (cold start, ${msg.optInt("notes")} notes${if (msg.optBoolean("saved")) ", saved first screen" else ""})" +
                    (app?.let { "; $it ms from app start" } ?: ""))
            }
            // Start-up steps of the page, timed from the process start (cold-start logs).
            "mark" -> Log.i(HOME_TAG, "mark ${msg.optString("name")} at ${SystemClock.elapsedRealtime() - Process.getStartElapsedRealtime()} ms")
            // What the screen shows (drawer open, which screen), for the device tests.
            "ui" -> {
                Last.ui = msg
                Log.i(HOME_TAG, "ui $msg")
            }
            else -> return false
        }
        return true
    }

    private fun take(all: WindowInsetsCompat) {
        val density = activity.resources.displayMetrics.density
        val bars = all.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
        // The keyboard counts only while it is really showing.
        val ime = if (all.isVisible(WindowInsetsCompat.Type.ime())) all.getInsets(WindowInsetsCompat.Type.ime()) else androidx.core.graphics.Insets.NONE
        fun css(px: Int) = Math.round(px / density)
        val next = Insets(css(bars.top), css(bars.right), css(bars.bottom), css(bars.left), css(ime.bottom))
        if (next != insets) {
            insets = next
            Last.insets = next
            push()
        }
    }

    /**
     * Reads the insets again. Coming back from another screen (the photo picker,
     * say) Android can skip telling the page that the keyboard went away, and the
     * formatting bar stayed where the keyboard had been (Rohit's recording, Dec
     * 2026). MainActivity calls this when its window gets focus back.
     */
    fun refreshInsets() {
        val w = web ?: return
        w.post { ViewCompat.getRootWindowInsets(w)?.let { take(it) } }
        w.postDelayed({ ViewCompat.getRootWindowInsets(w)?.let { take(it) } }, 350)
    }

    /** Sets the CSS variables, and notes what the page then reports back. */
    private fun push() {
        val w = web ?: return
        val js = "(function(v){var s=document.documentElement.style;for(var k in v)s.setProperty(k,v[k]);" +
            "window.dispatchEvent(new Event('shadow-insets'));" +
            "var c=getComputedStyle(document.documentElement);" +
            "return ['top','right','bottom','left','ime'].map(function(k){return c.getPropertyValue('--inset-'+k).trim()}).join(' ')" +
            "+(document.documentElement.classList.contains('android')?' page':' no-page')" +
            "+' | '+document.readyState+' root:'+((document.getElementById('root')||{}).childElementCount)+' err:'+(window.__shadowErr||'none')})(" +
            insets.css() + ")"
        w.post {
            w.evaluateJavascript(js) { applied ->
                Last.applied = applied?.trim('"')
                Log.i(TAG, "insets $insets, page has ${Last.applied}")
            }
        }
    }

    private fun systemDark(): Boolean =
        (activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES

    private fun applyBars() {
        val dark = pageDark ?: systemDark()
        val window = activity.window
        WindowCompat.getInsetsController(window, window.decorView).apply {
            isAppearanceLightStatusBars = !dark
            isAppearanceLightNavigationBars = !dark
        }
        Last.lightBars = !dark
    }

    private fun haptic(kind: String) {
        val view = web ?: activity.window.decorView
        val constant = when (kind) {
            "tick" -> HapticFeedbackConstants.CLOCK_TICK
            "confirm" -> HapticFeedbackConstants.CONFIRM
            "reject" -> HapticFeedbackConstants.REJECT
            "long" -> HapticFeedbackConstants.LONG_PRESS
            else -> HapticFeedbackConstants.VIRTUAL_KEY
        }
        view.performHapticFeedback(constant)
    }

    /** What was last applied, for the instrumented tests. */
    object Last {
        @Volatile var insets: Insets? = null
        /** What the page's <html> holds after the last push ("24px 0px 48px 0px 0px page"). */
        @Volatile var applied: String? = null
        @Volatile var lightBars: Boolean? = null
        /** When the app's screen started (MainActivity.onCreate), in elapsedRealtime. */
        @Volatile var appStart: Long? = null
        /** Milliseconds from process start to Home's first row, for this process. */
        @Volatile var firstRowMs: Long? = null
        /** The page's last report of what it shows: {"drawer": bool, "screen": "home"|"note"|..., ...}. */
        @Volatile var ui: JSONObject? = null
    }

    companion object {
        const val TAG = "shadow-shell"
        const val HOME_TAG = "shadow-home"
    }
}
