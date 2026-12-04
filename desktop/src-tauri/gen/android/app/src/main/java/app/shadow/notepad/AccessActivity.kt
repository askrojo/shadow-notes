package app.shadow.notepad

import android.content.Intent
import android.os.Bundle
import android.util.Log
import android.view.View
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.updatePadding
import app.shadow.android.FolderGrant
import app.shadow.android.SafNative
import com.google.android.material.button.MaterialButton
import org.json.JSONObject

/**
 * The app's front door, and where shares from other apps arrive. With a usable
 * notes folder it hands straight over to MainActivity (passing on anything
 * shared). Without one it shows the onboarding (plan milestone M3):
 *
 * 1. Welcome, the first time only (nothing picked yet).
 * 2. Folder access: Choose folder opens Android's folder picker at Documents. A
 *    cancelled or refused pick says why a folder is needed and lets the person try
 *    again. When the folder or its grant went away (plan C3), the app comes
 *    straight here, saying so.
 *
 * After a pick, the starter note goes into the folder if it is empty
 * (shadow-core `starter`, through SafStorage), then Home opens.
 */
class AccessActivity : ComponentActivity() {
    private enum class Page { WELCOME, FOLDER }

    private var page = Page.WELCOME
    private var message: Int = 0
    /** Came from "I use shadow notes on my computer": pair right after the pick. */
    private var pair = false
    private var busy = false

    private val pick = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        if (FolderGrant.picked(this, result.data?.data)) {
            setUp()
        } else {
            message = R.string.access_cancelled
            show(Page.FOLDER)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        // The splash (plan M9): the icon on the app's own paper colour, light or dark.
        // Only here, the launcher's way in: MainActivity keeps its plain paper theme so
        // its cold start (Home's saved first screen) is as it was. Android 12+ draws its
        // own splash from the icon; the compat call there only held the first frame back
        // (tablet cold start 1.6 s instead of 1.4 s), so it runs on Android 11 alone.
        if (android.os.Build.VERSION.SDK_INT < 31) installSplashScreen()
        super.onCreate(savedInstanceState)
        if (Storage.granted(this)) {
            open()
            return
        }
        enableEdgeToEdge()
        val lost = intent.getBooleanExtra(LOST, false) || FolderGrant.state(this) == FolderGrant.State.LOST
        page = Page.WELCOME
        if (lost) {
            page = Page.FOLDER
            message = R.string.access_lost
        }
        savedInstanceState?.let {
            page = Page.valueOf(it.getString(STATE_PAGE, page.name))
            message = it.getInt(STATE_MESSAGE, message)
            pair = it.getBoolean(STATE_PAIR, pair)
        }
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if (page == Page.FOLDER && message != R.string.access_lost) {
                    message = 0
                    show(Page.WELCOME)
                } else {
                    isEnabled = false
                    onBackPressedDispatcher.onBackPressed()
                }
            }
        })
        show(page)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString(STATE_PAGE, page.name)
        outState.putInt(STATE_MESSAGE, message)
        outState.putBoolean(STATE_PAIR, pair)
    }

    private fun show(next: Page) {
        page = next
        when (next) {
            Page.WELCOME -> {
                setContentView(R.layout.onboard_welcome)
                findViewById<View>(R.id.welcome_start).setOnClickListener { pair = false; show(Page.FOLDER) }
                findViewById<View>(R.id.welcome_computer).setOnClickListener { pair = true; show(Page.FOLDER) }
                dots(0)
            }
            Page.FOLDER -> {
                setContentView(R.layout.onboard_folder)
                point(R.id.access_point_files, R.drawable.ic_onboard_file, R.string.access_files, R.string.access_files_more)
                point(R.id.access_point_only, R.drawable.ic_onboard_lock, R.string.access_only, R.string.access_only_more)
                findViewById<TextView>(R.id.access_text).setText(if (pair) R.string.access_text_computer else R.string.access_text)
                val lost = message == R.string.access_lost
                val button = findViewById<MaterialButton>(R.id.access_choose)
                button.setText(if (lost) R.string.access_lost_button else R.string.access_button)
                button.setOnClickListener { if (!busy) pick.launch(FolderGrant.pickIntent()) }
                if (message != 0) {
                    findViewById<View>(R.id.access_message_box).visibility = View.VISIBLE
                    findViewById<TextView>(R.id.access_message).setText(message)
                }
                // Coming back after losing the folder isn't a step in a tour.
                if (lost) findViewById<View>(R.id.onboard_dots).visibility = View.GONE else dots(1)
            }
        }
        fit()
    }

    /** One point on the Folder access screen. */
    private fun point(id: Int, icon: Int, title: Int, text: Int) {
        val v = findViewById<View>(id)
        v.findViewById<ImageView>(R.id.point_icon).setImageResource(icon)
        v.findViewById<TextView>(R.id.point_title).setText(title)
        v.findViewById<TextView>(R.id.point_text).setText(text)
    }

    /** The page dots: a long one for the step you're on. */
    private fun dots(at: Int) {
        val row = findViewById<LinearLayout>(R.id.onboard_dots)
        row.removeAllViews()
        row.contentDescription = getString(R.string.welcome_dots, at + 1, 2)
        val dp = resources.displayMetrics.density
        for (i in 0 until 2) {
            // Sized here: a plain View asked to wrap its content takes all the room it's offered.
            row.addView(View(this).apply {
                setBackgroundResource(if (i == at) R.drawable.bg_dot_on else R.drawable.bg_dot_off)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            }, LinearLayout.LayoutParams(((if (i == at) 28 else 8) * dp).toInt(), (8 * dp).toInt()).apply {
                marginStart = if (i == 0) 0 else (6 * dp).toInt()
            })
        }
    }

    /**
     * Keeps the page clear of the status bar, navigation bar and any cutout, and
     * one comfortable column wide on tablets and in landscape (plan W4: at most
     * 640dp from 600dp up; this screen reads best narrower still).
     */
    private fun fit() {
        val root = findViewById<View>(R.id.onboard_root)
        val column = findViewById<View>(R.id.onboard_column)
        val widthDp = resources.configuration.screenWidthDp
        val maxDp = 480
        if (widthDp > maxDp + 48) {
            column.layoutParams = (column.layoutParams as FrameLayout.LayoutParams).apply {
                width = (maxDp * resources.displayMetrics.density).toInt()
            }
        }
        // A phone on its side has about 360dp of height: tighten Welcome so its
        // buttons fit without scrolling (the page still scrolls if they don't).
        if (resources.configuration.screenHeightDp < 480) {
            val dp = resources.displayMetrics.density
            column.updatePadding(top = (8 * dp).toInt())
            findViewById<View>(R.id.welcome_logo)?.layoutParams?.let { it.width = (56 * dp).toInt(); it.height = (56 * dp).toInt() }
            findViewById<View>(R.id.onboard_dots).visibility = View.GONE
        }
        ViewCompat.setOnApplyWindowInsetsListener(root) { v, insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
            v.updatePadding(left = bars.left, top = bars.top, right = bars.right, bottom = bars.bottom)
            insets
        }
        ViewCompat.requestApplyInsets(root)
    }

    /**
     * The folder is picked and granted: the starter note goes in if the folder is
     * empty, then Home. The storage bridge starts on the main thread (plan C2); the
     * folder work runs off it.
     */
    private fun setUp() {
        busy = true
        (findViewById<View>(R.id.access_choose) as? MaterialButton)?.apply {
            isEnabled = false
            setText(R.string.access_opening)
        }
        val tree = FolderGrant.tree(this)
        try {
            SafNative.start(this)
        } catch (e: Throwable) {
            Log.e(TAG, "storage bridge did not start", e)
            open()
            return
        }
        Thread {
            val out = try {
                if (tree == null) "{\"error\":\"no folder\"}" else SafNative.starter(tree.toString())
            } catch (e: Throwable) {
                "{\"error\":\"${e.message}\"}"
            }
            val created = try { JSONObject(out).optString("created", "") } catch (e: Exception) { "" }
            if (out.contains("\"error\"")) Log.w(TAG, "starter note: $out")
            else Log.i(TAG, if (created.isNotEmpty() && created != "null") "starter note: created $created" else "starter note: folder has notes, none added")
            runOnUiThread { open() }
        }.start()
    }

    private fun open() {
        val next = Intent(intent).setClass(this, MainActivity::class.java)
        next.removeExtra(LOST)
        if (pair) next.putExtra(MainActivity.PAIR, true)
        next.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        startActivity(next)
        // A quick fade from the splash into the app, not the system's slide between
        // two screens (Rohit: the slide on opening felt abrupt). Set right after
        // startActivity, where every Android version takes it; Android 14+ also
        // takes it from MainActivity (overrideActivityTransition).
        @Suppress("DEPRECATION")
        overridePendingTransition(R.anim.shadow_fade_in, R.anim.shadow_hold)
        finish()
    }

    companion object {
        /** Set when the folder or its grant went away while the app was open. */
        const val LOST = "app.shadow.notepad.FOLDER_LOST"
        private const val TAG = "shadow-onboard"
        private const val STATE_PAGE = "page"
        private const val STATE_MESSAGE = "message"
        private const val STATE_PAIR = "pair"
    }
}
