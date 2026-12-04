package app.shadow.notepad

import android.content.Context
import android.content.Intent
import android.provider.DocumentsContract
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.BySelector
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import app.shadow.android.FolderGrant
import app.shadow.android.WebShell
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.FixMethodOrder
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.MethodSorters
import java.io.File
import java.util.regex.Pattern

/**
 * Plan milestone M4, Home and the drawer, on a device or emulator, in order.
 * verify.sh installs the app fresh and fills Documents/Shadow with 2,000 notes
 * first; it measures the cold starts itself afterwards (a test can't kill its own
 * process), so it keeps the app installed and granted.
 *
 * 1. Fresh install: Welcome, Folder access, pick Documents/Shadow, Home lists the
 *    notes (the first start, with no index yet, is logged). Waits until every
 *    preview line is read and the index is saved.
 * 2. The drawer opens from ☰; KEYCODE_BACK closes it and the app stays resumed.
 * 3. An edge swipe on Home doesn't open the drawer (from the very edge, where
 *    gesture navigation turns it into Back, and from just inside it).
 * 4. Screenshots: Home, the drawer, a note, landscape, dark.
 *
 * The page reports what it shows through WebShell.Last.ui ({"drawer", "screen",
 * "menu": "x,y", "row": "x,y"} in CSS pixels). Screenshots go to
 * /data/local/tmp/shadow-m4/ (verify.sh pulls them).
 */
@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class M4HomeTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)
    private val ctx: Context = instrumentation.targetContext
    private val label = InstrumentationRegistry.getArguments().getString("device") ?: "phone"
    private val docsui = By.pkg(Pattern.compile(".*documentsui.*"))
    private val density get() = ctx.resources.displayMetrics.density

    private fun sh(cmd: String): String {
        val pfd = instrumentation.uiAutomation.executeShellCommand(cmd)
        return android.os.ParcelFileDescriptor.AutoCloseInputStream(pfd).use { it.readBytes().toString(Charsets.UTF_8) }
    }

    private fun shot(name: String) {
        sh("mkdir -p $SHOTS")
        device.waitForIdle()
        sh("screencap -p $SHOTS/$label-$name.png")
        Log.i(TAG, "screenshot $label-$name.png")
    }

    private fun text(regex: String): BySelector = By.text(Pattern.compile(regex, Pattern.CASE_INSENSITIVE or Pattern.DOTALL))

    private fun waitFor(what: String, vararg selectors: BySelector, timeout: Long = 20_000): UiObject2 {
        val end = System.currentTimeMillis() + timeout
        while (System.currentTimeMillis() < end) {
            for (s in selectors) device.findObject(s)?.let { return it }
            Thread.sleep(250)
        }
        shot("missing-${what.replace(Regex("[^A-Za-z0-9]+"), "-")}")
        fail("not on screen: $what")
        throw IllegalStateException()
    }

    private fun waitUntil(timeout: Long, check: () -> Boolean): Boolean {
        val end = System.currentTimeMillis() + timeout
        while (System.currentTimeMillis() < end) {
            if (check()) return true
            Thread.sleep(200)
        }
        return check()
    }

    private fun launchApp() {
        // What the last page reported is not what the new one shows.
        WebShell.Last.ui = null
        ctx.startActivity(
            Intent().setClassName(ctx, "${ctx.packageName}.AccessActivity")
                .setAction(Intent.ACTION_MAIN)
                .addCategory(Intent.CATEGORY_LAUNCHER)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        )
    }

    private fun resumed(): String =
        sh("dumpsys activity activities").lines()
            .firstOrNull { it.contains("topResumedActivity") || it.contains("mResumedActivity") || it.contains("ResumedActivity:") }
            ?.trim() ?: ""

    private fun ui(key: String): Any? = WebShell.Last.ui?.opt(key)
    private fun drawerOpen(): Boolean = WebShell.Last.ui?.optBoolean("drawer") == true

    /** Taps a point the page reported ("x,y" in CSS pixels). */
    private fun tapCss(key: String) {
        // The page reports again as it redraws; wait for a report that has the point.
        waitUntil(10_000) { ui(key) is String }
        val at = (ui(key) as? String)?.split(',')?.map { it.toFloat() }
            ?: run { shot("no-$key"); fail("the page did not report where $key is (ui: ${WebShell.Last.ui})"); return }
        device.click((at[0] * density).toInt(), (at[1] * density).toInt())
    }

    private fun waitForHome(what: String) {
        if (!waitUntil(40_000) { resumed().let { it.contains("MainActivity") || it.contains(".AccessActivity") } }) {
            shot("no-home-$what")
            fail("Home did not open after $what (in front: ${resumed()})")
        }
        if (!waitUntil(120_000) { WebShell.Last.ui?.optString("screen") == "home" && (WebShell.Last.ui?.optInt("notes") ?: -1) >= 0 && WebShell.Last.ui?.opt("menu") is String }) {
            shot("no-list-$what")
            fail("Home did not list the notes after $what (ui: ${WebShell.Last.ui})")
        }
        Thread.sleep(1_500)
    }

    private fun rotate(r: Int) {
        sh("settings put system user_rotation $r")
        waitUntil(10_000) { device.displayRotation == r }
        Thread.sleep(2_500)
    }

    @Test
    fun test1_pickFolderWith2000NotesHomeListsThem() {
        sh("settings put system accelerometer_rotation 0")
        sh("settings put system user_rotation 0")
        sh("cmd uimode night no")
        sh("rm -rf $SHOTS")
        assertEquals("not a fresh install: a folder is already picked", FolderGrant.State.NONE, FolderGrant.state(ctx))
        val count = sh("ls /sdcard/Documents/Shadow").lines().count { it.trim().endsWith(".md") }
        Log.i(TAG, "Documents/Shadow holds $count notes at the top (plus folders)")

        launchApp()
        waitFor("Get started", text("get started")).click()
        waitFor("Choose folder", text("choose folder")).click()
        assertTrue("the folder picker did not open", device.wait(Until.hasObject(docsui), 15_000))
        Thread.sleep(1_500)
        waitFor("Shadow in the picker", By.text("Shadow").pkg(Pattern.compile(".*documentsui.*")), timeout = 30_000).click()
        Thread.sleep(2_500)
        waitFor("Use this folder", text("use this folder"), timeout = 30_000).click()
        Thread.sleep(800)
        waitFor("Allow", text("allow")).click()
        assertTrue("no lasting grant after Allow", waitUntil(15_000) { FolderGrant.state(ctx) == FolderGrant.State.OK })
        assertEquals("primary:Documents/Shadow", DocumentsContract.getTreeDocumentId(FolderGrant.tree(ctx)!!))

        waitForHome("the pick")
        assertTrue("no first row reported", waitUntil(30_000) { WebShell.Last.firstRowMs != null })
        val notes = WebShell.Last.ui?.optInt("notes") ?: -1
        Log.i(TAG, "first start (no index yet): first row after ${WebShell.Last.firstRowMs} ms, Home lists $notes notes")
        assertTrue("Home lists $notes notes, expected at least 2000", notes >= 2000)
        Log.i(TAG, "PASS home lists $notes notes")

        // The preview lines are read after the list is on screen; wait until the
        // index holds them all, so the cold starts verify.sh measures use it.
        // Named by the folder since M6 (home-index-<folder>.json), so each folder keeps its own.
        fun indexFile() = ctx.filesDir.listFiles()?.firstOrNull { it.name.startsWith("home-index") && it.name.endsWith(".json") }
            ?: File(ctx.filesDir, "home-index.json")
        val filled = waitUntil(240_000) { indexFile().let { it.exists() && Regex("\"m\":").findAll(it.readText()).count() >= notes } }
        val index = indexFile()
        Log.i(TAG, "index ${if (filled) "complete" else "NOT complete"}: ${if (index.exists()) index.length() else 0} bytes")
        assertTrue("the preview index was not complete after 4 minutes", filled)
        Thread.sleep(1_500)
        shot("1-home")
        Log.i(TAG, "PASS index saved with every preview")
    }

    @Test
    fun test2_backClosesTheDrawerAndTheAppStaysResumed() {
        if (!resumed().let { it.contains("MainActivity") || it.contains(".AccessActivity") }) {
            launchApp()
            waitForHome("relaunch")
        }
        assertTrue("the drawer is open before the test", !drawerOpen())
        tapCss("menu")
        // A tap while the page is still starting can be lost; one more is what a person would do.
        if (!waitUntil(3_000) { drawerOpen() }) {
            Log.i(TAG, "☰ again: the first tap did not open the drawer (ui: ${WebShell.Last.ui})")
            tapCss("menu")
        }
        assertTrue("☰ did not open the drawer (ui: ${WebShell.Last.ui})", waitUntil(5_000) { drawerOpen() })
        Thread.sleep(600)
        shot("2-drawer")
        device.pressKeyCode(android.view.KeyEvent.KEYCODE_BACK)
        assertTrue("KEYCODE_BACK did not close the drawer (ui: ${WebShell.Last.ui})", waitUntil(5_000) { !drawerOpen() })
        Thread.sleep(1_500)
        val front = resumed()
        Log.i(TAG, "after Back with the drawer open: drawer closed, in front: $front")
        assertTrue("the app did not stay resumed after Back (in front: $front)", (front.contains("MainActivity") || front.contains(".AccessActivity")))
        assertEquals("home", WebShell.Last.ui?.optString("screen"))
        Log.i(TAG, "PASS KEYCODE_BACK with the drawer open closes the drawer and the app stays resumed")
    }

    @Test
    fun test3_edgeSwipeOnHomeDoesNotOpenTheDrawer() {
        if (!resumed().let { it.contains("MainActivity") || it.contains(".AccessActivity") }) {
            launchApp()
            waitForHome("relaunch")
        }
        val w = device.displayWidth
        val h = device.displayHeight
        // From the very edge: with gesture navigation this is the system's Back.
        device.swipe(0, h / 2, (w * 0.6).toInt(), h / 2, 25)
        Thread.sleep(1_500)
        val afterEdge = resumed()
        assertTrue("a swipe from the very edge opened the drawer (ui: ${WebShell.Last.ui})", !drawerOpen())
        Log.i(TAG, "swipe from the very edge: drawer stays closed; in front afterwards: $afterEdge")
        if (!afterEdge.contains("MainActivity")) {
            launchApp()
            waitForHome("the edge swipe (Back took the app to the background)")
        }
        // From just inside the edge, where an app drawer would usually listen.
        val x = (48 * density).toInt()
        device.swipe(x, h / 2, (w * 0.7).toInt(), h / 2, 25)
        Thread.sleep(1_500)
        assertTrue("a swipe from the edge of Home opened the drawer (ui: ${WebShell.Last.ui})", !drawerOpen())
        assertTrue("the app left the screen after a swipe on Home (${resumed()})", resumed().let { it.contains("MainActivity") || it.contains(".AccessActivity") })
        shot("3-after-edge-swipe")
        Log.i(TAG, "PASS edge swipe on Home doesn't open the drawer")
    }

    @Test
    fun test4_screenshots() {
        if (!resumed().let { it.contains("MainActivity") || it.contains(".AccessActivity") }) {
            launchApp()
            waitForHome("relaunch")
        }
        // A note: on a phone it fills the screen; on a wide window it opens beside the list.
        assertTrue("Home reported no note to tap (ui: ${WebShell.Last.ui})", waitUntil(60_000) { ui("row") is String })
        Thread.sleep(1_000)
        tapCss("row")
        assertTrue("tapping a note did not open it (ui: ${WebShell.Last.ui})", waitUntil(8_000) { (ui("open") as? String)?.isNotEmpty() == true })
        Thread.sleep(2_000)
        shot("4-note")
        Log.i(TAG, "note opened: ${ui("open")} on a ${ui("width")} window (${ui("screen")})")
        if (WebShell.Last.ui?.optString("screen") == "note") {
            device.pressBack()
            // The first Back may only close the keyboard (the editor has focus), as anywhere on Android.
            if (!waitUntil(3_000) { WebShell.Last.ui?.optString("screen") == "home" }) device.pressBack()
            assertTrue("Back from the note did not return to Home (ui: ${WebShell.Last.ui})", waitUntil(5_000) { WebShell.Last.ui?.optString("screen") == "home" })
            assertTrue("Back from the note left the app", resumed().let { it.contains("MainActivity") || it.contains(".AccessActivity") })
            Log.i(TAG, "PASS Back from a note returns to Home")
        }
        rotate(1)
        shot("5-home-landscape")
        Log.i(TAG, "landscape: a ${ui("width")} window")
        rotate(0)
        sh("cmd uimode night yes")
        Thread.sleep(3_000)
        shot("6-home-dark")
        sh("cmd uimode night no")
        Thread.sleep(2_000)
        Log.i(TAG, "PASS screenshots")
    }

    companion object {
        const val TAG = "shadow-m4"
        const val SHOTS = "/data/local/tmp/shadow-m4"
    }
}
