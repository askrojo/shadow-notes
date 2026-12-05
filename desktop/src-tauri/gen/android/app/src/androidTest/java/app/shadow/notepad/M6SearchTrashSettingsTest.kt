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
import java.util.regex.Pattern

/**
 * Plan milestone M6 (search, Trash, Settings) on a device or emulator, in order.
 * The plan's own checks are cargo test (the search index) and Playwright; this
 * runs the same screens in the real app, through the picked folder, for the
 * screenshots and to show they work there. verify.sh installs the app fresh and
 * puts a few notes in Documents/Shadow, and one in Documents/Other.
 *
 * 1. Fresh install: pick Documents/Shadow, Home lists the notes.
 * 2. Search: a match, a note another app adds (found by the next search), no
 *    results, and a result opens its note; Back returns to the results, then Home.
 * 3. Trash: a note swiped to Trash is listed and Restore puts it back; Empty trash
 *    asks first, then deletes everything in .trash/.
 * 4. Settings: Theme (Dark, then System), and Change folder: the picker, then Home
 *    lists Documents/Other and the old folder's grant is let go.
 *
 * The page reports what it shows through WebShell.Last.ui (see PhoneApp.tsx).
 * Screenshots go to /data/local/tmp/shadow-m6/ (verify.sh pulls them).
 */
@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class M6SearchTrashSettingsTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)
    private val ctx: Context = instrumentation.targetContext
    private val label = InstrumentationRegistry.getArguments().getString("device") ?: "phone"
    private val docsui = By.pkg(Pattern.compile(".*documentsui.*"))
    private val density get() = ctx.resources.displayMetrics.density
    private val root = "/sdcard/Documents/Shadow"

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
            Thread.sleep(150)
        }
        return check()
    }

    /** Waits for `check`, or fails with a screenshot and what the page reported. */
    private fun expect(what: String, timeout: Long = 10_000, check: () -> Boolean) {
        if (!waitUntil(timeout, check)) {
            shot("failed-${what.replace(Regex("[^A-Za-z0-9]+"), "-").take(40)}")
            fail("$what (ui: ${WebShell.Last.ui})")
        }
    }

    private fun launchApp() {
        WebShell.Last.ui = null
        ctx.startActivity(
            Intent(ctx, AccessActivity::class.java)
                .setAction(Intent.ACTION_MAIN)
                .addCategory(Intent.CATEGORY_LAUNCHER)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        )
    }

    private fun resumed(): String =
        sh("dumpsys activity activities").lines()
            .firstOrNull { it.contains("topResumedActivity") || it.contains("mResumedActivity") || it.contains("ResumedActivity:") }
            ?.trim() ?: ""

    /** What the page reported for `key`; Kotlin null for a JSON null. */
    private fun ui(key: String): Any? = WebShell.Last.ui?.opt(key)?.takeIf { it != org.json.JSONObject.NULL }
    private fun uiString(key: String): String? = (ui(key) as? String)?.takeIf { it.isNotEmpty() }
    private fun uiInt(key: String): Int? = WebShell.Last.ui?.let { if (it.isNull(key)) null else it.optInt(key) }

    /** Where the page said `key` is, in screen pixels. */
    private fun point(key: String): Pair<Int, Int> {
        waitUntil(10_000) { ui(key) is String }
        val at = (ui(key) as? String)?.split(',')?.map { it.toFloat() }
            ?: run { shot("no-$key"); fail("the page did not report where $key is (ui: ${WebShell.Last.ui})"); listOf(0f, 0f) }
        return Pair((at[0] * density).toInt(), (at[1] * density).toInt())
    }

    private fun tapCss(key: String) {
        val (x, y) = point(key)
        device.click(x, y)
    }

    /** Types through the keyboard's input path ("%s" is a space). */
    private fun type(s: String) {
        sh("input text ${s.replace(" ", "%s")}")
    }

    private fun waitForHome(what: String) {
        if (!waitUntil(40_000) { resumed().contains("MainActivity") }) {
            shot("no-home-$what")
            fail("Home did not open after $what (in front: ${resumed()})")
        }
        expect("Home did not list the notes after $what", 60_000) {
            WebShell.Last.ui?.optString("screen") == "home" && (uiInt("notes") ?: -1) >= 0 && ui("row") is String
        }
        Thread.sleep(1_000)
    }

    /**
     * The test runner finishes every activity after each test, so a test starts with the app
     * in the background (its last page report is stale): open it again, then Back to Home.
     */
    private fun ensureHome() {
        val front = resumed()
        Log.i(TAG, "in front: $front")
        if (!front.contains("MainActivity")) {
            launchApp()
            waitForHome("relaunch")
        }
        backToHome()
    }

    /** Back until Home shows, with nothing over it. */
    private fun backToHome() {
        repeat(4) {
            val u = WebShell.Last.ui
            if (u?.optString("screen") == "home" && u.isNull("search") && !u.optBoolean("drawer") && u.isNull("sheet")) return
            device.pressBack()
            Thread.sleep(800)
        }
    }

    /** Every note in the folder (not Trash or in-flight saves), sorted. */
    private fun notes(dir: String = root): List<String> =
        sh("find $dir -name *.md").lines().map { it.trim().removePrefix("$dir/") }
            .filter { it.isNotEmpty() && !it.startsWith(".trash") && !it.startsWith(".shadow-tmp") }.sorted()

    /** Writes a new note through the granted folder, as another app would (the shell can't quote names with spaces). */
    private fun writeOutside(dir: String, name: String, body: String) {
        val tree = FolderGrant.tree(ctx)!!
        val parent = DocumentsContract.buildDocumentUriUsingTree(tree, "primary:Documents/Shadow/$dir")
        val doc = DocumentsContract.createDocument(ctx.contentResolver, parent, "text/markdown", name)!!
        ctx.contentResolver.openOutputStream(doc, "wt")!!.use { it.write(body.toByteArray()) }
    }

    /** Opens the search field and types `q` (after clearing what is there). */
    private fun search(q: String) {
        if (ui("search") == null) {
            tapCss("searchAt")
            if (!waitUntil(4_000) { ui("search") != null }) {
                // A tap while the page is still settling can be lost: once more, as a person would.
                Log.i(TAG, "search again: the first tap did not open it (in front: ${resumed()})")
                tapCss("searchAt")
            }
            expect("search did not open") { ui("search") != null }
            Thread.sleep(800)
        } else if (!uiString("search").isNullOrEmpty()) {
            tapCss("clear")
            expect("Clear did not empty the field") { ui("search") == "" }
        }
        type(q)
        expect("the words did not reach the search field") { ui("search") == q }
    }

    private fun drawer(item: String) {
        tapCss("menu")
        if (!waitUntil(4_000) { ui("drawer") == true }) {
            Log.i(TAG, "☰ again: the first tap did not open the drawer (in front: ${resumed()})")
            tapCss("menu")
        }
        expect("the drawer did not open") { ui("drawer") == true }
        Thread.sleep(600)
        tapCss(item)
    }

    /** Swipes Home's first row to the right (to Trash). Returns its path. */
    private fun swipeFirstRow(): String {
        val path = uiString("rowPath") ?: run { fail("no row on Home (ui: ${WebShell.Last.ui})"); "" }
        val (x, y) = point("row")
        val w = ctx.resources.displayMetrics.widthPixels
        // Clear of the left edge, where Android's Back gesture starts.
        val from = maxOf((48 * density).toInt(), (x * 0.3).toInt())
        device.swipe(from, y, minOf(w - (8 * density).toInt(), from + (w * 0.7).toInt()), y, 40)
        expect("swiping $path right did not send it to Trash", 8_000) { uiString("snack")?.contains("to Trash") == true }
        Thread.sleep(800)
        return path
    }

    @Test
    fun test1_pickFolderHomeListsTheNotes() {
        sh("settings put system accelerometer_rotation 0")
        sh("settings put system user_rotation 0")
        sh("cmd uimode night no")
        sh("rm -rf $SHOTS")
        assertEquals("not a fresh install: a folder is already picked", FolderGrant.State.NONE, FolderGrant.state(ctx))
        Log.i(TAG, "Documents/Shadow holds ${notes()}")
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
        waitForHome("the pick")
        Log.i(TAG, "PASS home lists ${uiInt("notes")} notes")
    }

    @Test
    fun test2_search() {
        ensureHome()
        search("launch")
        expect("searching launch did not find Work/Client call.md") { uiInt("hits") == 1 }
        Thread.sleep(800)
        shot("1-search")
        Log.i(TAG, "PASS search finds a note by a word in its text, marked (ui hits ${uiInt("hits")})")

        // Another app adds a note: the next search finds it (the index reads new notes).
        writeOutside("Ideas", "Saffron rice.md", "Soak the saffron first\n")
        Thread.sleep(2_500)
        search("saffron")
        expect("a note another app added was not found") { uiInt("hits") == 1 }
        Log.i(TAG, "PASS search finds a note another app just added")

        search("zzqxv")
        expect("no results state did not show") { ui("noResults") == true }
        Thread.sleep(600)
        shot("2-no-results")
        Log.i(TAG, "PASS no results state")

        // A result opens its note; Back returns to the results, then to Home.
        search("launch")
        expect("no result to open") { ui("hit") is String && uiInt("hits") == 1 }
        tapCss("hit")
        expect("tapping a result did not open the note") { uiString("open") == "Work/Client call.md" }
        Thread.sleep(1_000)
        shot("3-result-open")
        if (WebShell.Last.ui?.optString("screen") == "note") {
            device.pressBack()
            // The note opens ready to type: the first Back may only put the keyboard away.
            if (!waitUntil(2_000) { WebShell.Last.ui?.optString("screen") != "note" }) device.pressBack()
            expect("Back from the note did not return to the results") { ui("search") == "launch" && uiInt("hits") == 1 }
        }
        device.pressBack()
        // Two panes: the note beside the results has the keyboard up, which Back puts away first.
        if (!waitUntil(2_000) { ui("search") == null }) device.pressBack()
        expect("Back did not close search") { ui("search") == null && WebShell.Last.ui?.optString("screen") == "home" }
        Log.i(TAG, "PASS a result opens its note; Back returns to the results, then Home")
    }

    @Test
    fun test3_trashRestoreAndEmpty() {
        ensureHome()
        val first = swipeFirstRow()
        assertTrue("$first is still in the folder after going to Trash", first !in notes())
        drawer("dTrash")
        expect("Trash did not list the note") { WebShell.Last.ui?.optString("panel") == "trash" && (uiInt("trashRows") ?: 0) >= 1 }
        Thread.sleep(800)
        shot("4-trash")
        tapCss("restore")
        expect("Restore did not put $first back", 10_000) { first in notes() && uiInt("trashRows") == 0 }
        Thread.sleep(800)
        shot("5-restored")
        Log.i(TAG, "PASS restore: $first is back where it was")

        backToHome()
        val a = swipeFirstRow()
        val b = swipeFirstRow()
        drawer("dTrash")
        expect("Trash did not list both notes") { (uiInt("trashRows") ?: 0) >= 2 }
        tapCss("emptyTrash")
        expect("Empty trash did not ask first") { ui("sheet") == "emptyTrash" && ui("confirm") is String }
        Thread.sleep(600)
        shot("6-empty-trash-ask")
        tapCss("confirm")
        expect("Trash is not empty after Empty trash") { uiInt("trashRows") == 0 }
        // Only .cleared stays: the list of what left the Trash, for a paired device (sync).
        val left = sh("ls -A $root/.trash").lines().map { it.trim() }.filter { it.isNotEmpty() && !it.contains("No such file") && it != ".cleared" }
        assertEquals("things left in .trash/ after Empty trash", emptyList<String>(), left)
        assertTrue("Empty trash noted nothing for a paired device", sh("cat $root/.trash/.cleared").contains(a.substringAfterLast('/').removeSuffix(".md")))
        assertTrue("$a or $b came back", a !in notes() && b !in notes())
        Thread.sleep(800)
        shot("7-trash-empty")
        Log.i(TAG, "PASS empty trash: asked first, then .trash/ is empty")
        backToHome()
    }

    @Test
    fun test4_settingsThemeAndChangeFolder() {
        ensureHome()
        drawer("dSettings")
        expect("Settings did not open") { WebShell.Last.ui?.optString("panel") == "settings" && uiString("folder")?.contains("Shadow") == true }
        Thread.sleep(800)
        shot("8-settings")
        tapCss("dark")
        expect("Dark did not turn the app dark") { ui("theme") == "dark" }
        Thread.sleep(800)
        shot("9-settings-dark")
        tapCss("system")
        expect("System did not go back to the phone's theme") { WebShell.Last.ui?.isNull("theme") == true }
        Log.i(TAG, "PASS theme: Dark, then System")

        // Change folder: the picker, Documents/Other, Use this folder, Allow.
        tapCss("change")
        assertTrue("the folder picker did not open", device.wait(Until.hasObject(docsui), 15_000))
        Thread.sleep(1_500)
        waitFor("Other in the picker", By.text("Other").pkg(Pattern.compile(".*documentsui.*")), timeout = 30_000).click()
        Thread.sleep(2_000)
        waitFor("Use this folder", text("use this folder"), timeout = 30_000).click()
        Thread.sleep(800)
        waitFor("Allow", text("allow")).click()
        expect("Settings does not show the new folder", 30_000) { uiString("folder")?.contains("Other") == true }
        assertEquals("primary:Documents/Other", DocumentsContract.getTreeDocumentId(FolderGrant.tree(ctx)!!))
        val held = ctx.contentResolver.persistedUriPermissions.map { it.uri.toString() }
        assertEquals("the old folder's grant was not let go: $held", 1, held.size)
        Thread.sleep(800)
        shot("10-folder-changed")
        backToHome()
        expect("Home does not list Documents/Other's note", 20_000) { uiString("rowPath") == "From the PC.md" }
        Thread.sleep(800)
        shot("11-home-other-folder")
        search("basil")
        expect("search does not read the new folder") { uiInt("hits") == 1 }
        backToHome()
        Log.i(TAG, "PASS change folder: Documents/Other listed and searched, the old grant let go")
    }

    companion object {
        const val TAG = "shadow-m6"
        const val SHOTS = "/data/local/tmp/shadow-m6"
    }
}
