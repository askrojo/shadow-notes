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
 * Plan milestone M5, the editor, on a device or emulator, in order. verify.sh
 * installs the app fresh and puts a few notes in Documents/Shadow first; the kill
 * check (always_finish_activities, Home, am kill) runs from verify.sh afterwards,
 * since a test can't kill its own process.
 *
 * 1. Fresh install: pick Documents/Shadow, Home lists the notes.
 * 2. Rotating mid-edit keeps the cursor and the text (screenshots before and after).
 * 3. A phone on its side with the keyboard up: the folder line goes, the bar stays.
 * 4. Changing the title renames exactly one file: after 3 seconds without title
 *    edits, and again when the note closes; never per keystroke.
 * 5. A new note left empty is discarded.
 *
 * The page reports what it shows through WebShell.Last.ui (see PhoneApp.tsx):
 * where to tap ("x,y" in CSS pixels), the open note, the cursor and the text.
 * Screenshots go to /data/local/tmp/shadow-m5/ (verify.sh pulls them).
 */
@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class M5EditorTest {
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

    private fun launchApp() {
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
    private fun uiString(key: String): String? = (ui(key) as? String)?.takeIf { it.isNotEmpty() }
    private fun uiInt(key: String): Int? = WebShell.Last.ui?.let { if (it.isNull(key)) null else it.optInt(key) }

    /** Taps a point the page reported ("x,y" in CSS pixels). */
    private fun tapCss(key: String) {
        waitUntil(10_000) { ui(key) is String }
        val at = (ui(key) as? String)?.split(',')?.map { it.toFloat() }
            ?: run { shot("no-$key"); fail("the page did not report where $key is (ui: ${WebShell.Last.ui})"); return }
        device.click((at[0] * density).toInt(), (at[1] * density).toInt())
    }

    /** Types through the keyboard's input path, as a person would ("%s" is a space). */
    private fun type(s: String) {
        sh("input text ${s.replace(" ", "%s")}")
    }

    private fun key(code: String) {
        sh("input keyevent $code")
    }

    private fun waitForHome(what: String) {
        if (!waitUntil(40_000) { resumed().let { it.contains("MainActivity") || it.contains(".AccessActivity") } }) {
            shot("no-home-$what")
            fail("Home did not open after $what (in front: ${resumed()})")
        }
        if (!waitUntil(60_000) { WebShell.Last.ui?.optString("screen") == "home" && (WebShell.Last.ui?.optInt("notes") ?: -1) >= 0 && ui("row") is String }) {
            shot("no-list-$what")
            fail("Home did not list the notes after $what (ui: ${WebShell.Last.ui})")
        }
        Thread.sleep(1_000)
    }

    private fun ensureHome() {
        if (!resumed().let { it.contains("MainActivity") || it.contains(".AccessActivity") }) {
            launchApp()
            waitForHome("relaunch")
        }
        // Let a page that is still starting (after a relaunch) report what it shows.
        Thread.sleep(1_500)
        closeNote()
    }

    /** One pane: Back until Home. Two panes: the note stays beside the list. */
    private fun closeNote() {
        repeat(3) {
            if (WebShell.Last.ui?.optString("screen") == "note") {
                device.pressBack()
                waitUntil(2_000) { WebShell.Last.ui?.optString("screen") != "note" }
            }
        }
    }

    private fun rotate(r: Int) {
        sh("settings put system user_rotation $r")
        waitUntil(10_000) { device.displayRotation == r }
        Thread.sleep(3_000)
    }

    /** Every note in the folder (not Trash or in-flight saves), sorted. */
    private fun notes(): List<String> =
        sh("find $root -name *.md").lines().map { it.trim().removePrefix("$root/") }
            .filter { it.isNotEmpty() && !it.startsWith(".trash") && !it.startsWith(".shadow-tmp") }.sorted()

    /** A note's text, read through the granted folder (the shell can't quote names with spaces). */
    private fun read(path: String): String = try {
        val tree = FolderGrant.tree(ctx)!!
        val uri = DocumentsContract.buildDocumentUriUsingTree(tree, "primary:Documents/Shadow/$path")
        ctx.contentResolver.openInputStream(uri)!!.use { it.readBytes().toString(Charsets.UTF_8) }
    } catch (e: Exception) {
        ""
    }

    private fun diff(before: List<String>, after: List<String>): String =
        "gone ${before.filter { it !in after }}, added ${after.filter { it !in before }}"

    /** Opens the note at a Home row ("row" or "row2") and waits until it is on screen. */
    private fun openRow(key: String): String {
        val path = uiString("${key}Path") ?: run { fail("no $key on Home (ui: ${WebShell.Last.ui})"); "" }
        // Home may still be settling (a rescan moving the rows) when it first shows:
        // tap again, at the row's new place, if the first tap didn't open the note.
        var opened = false
        for (attempt in 1..3) {
            if (uiString("${key}Path") != path && uiString("open") != path) break
            if (uiString("open") != path) tapCss(key)
            opened = waitUntil(4_000) { uiString("open") == path && ui("body") is String }
            // Still open a moment later: not a report from a page that was just replaced
            // (a relaunch whose new page is only now mounting).
            if (opened) {
                Thread.sleep(1_500)
                opened = uiString("open") == path && ui("body") is String
            }
            if (opened) break
            waitUntil(5_000) { uiString("${key}Path") == path }
            Log.i(TAG, "tap $attempt on $path did not open it (ui: ${WebShell.Last.ui})")
        }
        assertTrue("tapping $path did not open it (ui: ${WebShell.Last.ui})", opened)
        Thread.sleep(1_000)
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
    fun test2_rotatingMidEditKeepsTheCursorAndText() {
        ensureHome()
        val path = openRow("row")
        tapCss("body")
        Thread.sleep(800)
        key("KEYCODE_MOVE_END")
        type(" rotation check")
        assertTrue("the typing did not reach the note (ui: ${WebShell.Last.ui})", waitUntil(5_000) { uiString("text")?.contains("rotation check") == true })
        Thread.sleep(1_500)
        val cursor = uiInt("cursor")
        val chars = uiInt("chars")
        val textBefore = uiString("text")
        Log.i(TAG, "before rotating: $path, cursor $cursor of $chars, keyboard ${ui("ime")}, ${ui("width")} window")
        shot("1-before-rotate")
        try {
            checkRotation(path, cursor, chars, textBefore)
        } finally {
            rotate(0)
        }
    }

    private fun checkRotation(path: String, cursor: Int?, chars: Int?, textBefore: String?) {
        rotate(1)
        // The page reports again every 400 ms with a note open.
        Thread.sleep(1_000)
        val after = WebShell.Last.ui
        Log.i(TAG, "after rotating: ${after?.optString("open")}, cursor ${uiInt("cursor")} of ${uiInt("chars")}, keyboard ${ui("ime")}, ${ui("width")} window")
        shot("2-after-rotate")
        assertEquals("the note on screen changed when rotating", path, uiString("open"))
        assertEquals("the cursor moved when rotating", cursor, uiInt("cursor"))
        assertEquals("the text changed when rotating", chars, uiInt("chars"))
        assertEquals("the text changed when rotating", textBefore, uiString("text"))
        // The cursor still types where it was.
        type(" kept")
        assertTrue("typing after the rotation did not land after the earlier text (ui: ${WebShell.Last.ui})",
            waitUntil(5_000) { uiString("text")?.contains("rotation check kept") == true })
        Thread.sleep(1_500)
        assertTrue("the edit is not in the file", read(path).contains("rotation check kept"))
        Log.i(TAG, "PASS rotation keeps the cursor and text")
    }

    @Test
    fun test3_landscapeKeyboardKeepsTheBar() {
        ensureHome()
        openRow("row")
        try {
            rotate(1)
            tapCss("body")
            // The keyboard up, as the page sees it.
            if (!waitUntil(6_000) { ui("ime") == true }) {
                tapCss("body")
                waitUntil(6_000) { ui("ime") == true }
            }
            Thread.sleep(1_500)
            shot("3-landscape-keyboard")
            val short = ui("short") == true
            Log.i(TAG, "landscape with the keyboard: keyboard ${ui("ime")}, short window $short, folder line shown ${ui("whereShown")}, bar at ${ui("bar")}, ${ui("width")} window")
            assertTrue("the keyboard did not come up (ui: ${WebShell.Last.ui})", ui("ime") == true)
            assertTrue("the formatting bar is gone with the keyboard up", ui("bar") is String)
            if (short) assertTrue("the folder line still shows on a short window with the keyboard up", ui("whereShown") == false)
            Log.i(TAG, "PASS landscape keyboard keeps the bar${if (short) " and hides the folder line" else " (a tall window: the folder line stays)"}")
            key("KEYCODE_ESCAPE")
        } finally {
            rotate(0)
        }
    }

    @Test
    fun test4_changingTheTitleRenamesExactlyOneFile() {
        ensureHome()
        tapCss("fab")
        assertTrue("New note did not open a note (ui: ${WebShell.Last.ui})", waitUntil(8_000) { uiString("open")?.endsWith(".md") == true && ui("title") is String })
        val made = uiString("open")!!
        Thread.sleep(1_200)
        val before = notes()
        Log.i(TAG, "new note: $made; ls: $before")
        assertTrue("the new note is not in the folder", made in before)
        // The title is selected: typing replaces it.
        type("Trip plan")
        Thread.sleep(1_500)
        assertEquals("renamed while the title was being typed: ${diff(before, notes())}", before, notes())
        val renamed = made.substringBeforeLast('/', "").let { if (it.isEmpty()) "Trip plan.md" else "$it/Trip plan.md" }
        assertTrue("no rename 3 s after the title stopped changing: ${diff(before, notes())}", waitUntil(6_000) { renamed in notes() })
        Thread.sleep(800)
        val afterIdle = notes()
        Log.i(TAG, "after 3 s: ${diff(before, afterIdle)}")
        sh("ls -R $root").lines().forEach { Log.i(TAG, "  ls: $it") }
        assertEquals("not exactly one file renamed: ${diff(before, afterIdle)}", listOf(made), before.filter { it !in afterIdle })
        assertEquals("not exactly one file renamed: ${diff(before, afterIdle)}", listOf(renamed), afterIdle.filter { it !in before })
        Log.i(TAG, "PASS rename after 3 s renames exactly one file ($made to $renamed)")
        shot("4-renamed")

        // Text after the rename goes to the new name.
        tapCss("body")
        Thread.sleep(600)
        type("Pack light")
        assertTrue("the note's text did not reach the renamed file", waitUntil(5_000) { read(renamed).contains("Pack light") })
        Thread.sleep(800)
        assertEquals("a save brought back a file: ${diff(afterIdle, notes())}", afterIdle, notes())

        // Changed just before closing: renamed when the note closes.
        tapCss("title")
        Thread.sleep(500)
        key("KEYCODE_MOVE_END")
        type(" v2")
        val closing = System.currentTimeMillis()
        if (WebShell.Last.ui?.optString("screen") == "note") closeNote()
        else tapCss("row2") // Two panes: opening another note closes this one.
        val v2 = renamed.replace("Trip plan.md", "Trip plan v2.md")
        assertTrue("closing the note did not rename it: ${diff(afterIdle, notes())}", waitUntil(6_000) { v2 in notes() })
        Thread.sleep(800)
        val afterClose = notes()
        Log.i(TAG, "closed ${System.currentTimeMillis() - closing} ms after the title edit: ${diff(afterIdle, afterClose)}")
        assertEquals("not exactly one file renamed on close: ${diff(afterIdle, afterClose)}", listOf(renamed), afterIdle.filter { it !in afterClose })
        assertEquals("not exactly one file renamed on close: ${diff(afterIdle, afterClose)}", listOf(v2), afterClose.filter { it !in afterIdle })
        assertTrue("the renamed note lost its text", read(v2).contains("Pack light"))
        Log.i(TAG, "PASS rename on close renames exactly one file ($renamed to $v2)")
    }

    @Test
    fun test5_emptyNewNoteIsDiscarded() {
        ensureHome()
        val before = notes()
        tapCss("fab")
        assertTrue("New note did not open a note", waitUntil(8_000) { uiString("open")?.endsWith(".md") == true && ui("title") is String })
        val made = uiString("open")!!
        Thread.sleep(1_000)
        assertTrue("the new note is not in the folder", made in notes())
        if (WebShell.Last.ui?.optString("screen") == "note") closeNote() else tapCss("row2")
        assertTrue("the empty note was kept: ${diff(before, notes())}", waitUntil(6_000) { notes() == before })
        Log.i(TAG, "PASS an empty new note is discarded ($made)")
    }

    @Test
    fun test6_insertedPictureRendersAndIsInAttachments() {
        ensureHome()
        val path = openRow("row")
        tapCss("body")
        Thread.sleep(800)
        key("KEYCODE_MOVE_END")
        key("KEYCODE_ENTER")
        Thread.sleep(500)
        val before = sh("find $root/Attachments -type f").lines().filter { it.isNotBlank() }
        tapCss("pic")
        // Android's own picker: the files app (DocumentsUI) or, on newer versions, the photo picker.
        val photos = By.pkg(Pattern.compile(".*(photopicker|providers\\.media|mediaprovider).*"))
        val file = By.text(Pattern.compile("shadow-test.*", Pattern.CASE_INSENSITIVE))
        assertTrue("no picker opened", waitUntil(15_000) { device.hasObject(docsui) || device.hasObject(photos) })
        Thread.sleep(2_000)
        shot("7-picker")
        var picked = false
        val end = System.currentTimeMillis() + 30_000
        var triedRoots = false
        var triedList = false
        var triedBrowse = false
        val named = By.desc(Pattern.compile("shadow-test.*", Pattern.CASE_INSENSITIVE))
        while (!picked && System.currentTimeMillis() < end) {
            val hit = device.findObject(file) ?: device.findObject(named)
            if (hit == null && device.hasObject(docsui) && !triedList) {
                // A grid of pictures shows no names: switch the files app to its list.
                val list = device.findObject(By.desc(Pattern.compile("List view", Pattern.CASE_INSENSITIVE)))
                if (list != null) {
                    triedList = true
                    list.click()
                    Thread.sleep(1_500)
                    continue
                }
            }
            if (hit != null) {
                Log.i(TAG, "files app: tapping '${hit.text ?: hit.contentDescription}' at ${hit.visibleBounds}")
                hit.click()
                picked = true
                break
            }
            if (device.hasObject(photos) && !triedBrowse) {
                // The photo picker hands over a picture the emulator just added that the
                // app sometimes can't read (NotReadableError, still syncing). Its menu's
                // "Browse" opens the files app instead, the same picker as Android 11's.
                triedBrowse = true
                val more = device.findObject(By.desc(Pattern.compile("More options|More", Pattern.CASE_INSENSITIVE)))
                if (more != null) {
                    more.click()
                    Thread.sleep(1_000)
                    val browse = device.findObject(By.text(Pattern.compile("^Browse.*", Pattern.CASE_INSENSITIVE)))
                    if (browse != null) {
                        Log.i(TAG, "photo picker: opening the files app with '${browse.text}'")
                        browse.click()
                        Thread.sleep(2_000)
                        continue
                    }
                    device.pressBack()
                    Thread.sleep(500)
                }
                Log.i(TAG, "photo picker: no Browse in its menu, picking from the grid")
            }
            if (device.hasObject(photos)) {
                // The newest picture first in the grid (verify.sh just added it).
                // A grid cell: "Photo taken on …", never the "Photos" tab or the banner's icon.
                val all = device.findObjects(photos)
                val described = all.filter { (it.contentDescription ?: "").matches(Regex("(?i)^(photo|image)\\b.*\\S.*(taken|on|,|\\d).*")) }
                val squares = all.filter {
                    val b = it.visibleBounds
                    b.width() > device.displayWidth / 5 && kotlin.math.abs(b.width() - b.height()) < b.width() / 10
                }
                val cell = (described.ifEmpty { squares }).minWithOrNull(compareBy({ it.visibleBounds.top }, { it.visibleBounds.left }))
                if (cell != null) {
                    Log.i(TAG, "photo picker: tapping '${cell.contentDescription}' at ${cell.visibleBounds} (${described.size} described, ${squares.size} square)")
                    cell.click()
                    picked = true
                    break
                }
            } else if (device.hasObject(docsui) && !triedRoots) {
                // Not in Recent: open Downloads from the side list.
                triedRoots = true
                Log.i(TAG, "files app: the test picture is not here, opening Downloads")
                device.findObject(By.desc(Pattern.compile("Show roots|Open navigation drawer", Pattern.CASE_INSENSITIVE)))?.click()
                Thread.sleep(1_200)
                device.findObject(By.text(Pattern.compile("Downloads?", Pattern.CASE_INSENSITIVE)))?.click()
                Thread.sleep(2_000)
                continue
            }
            Thread.sleep(500)
        }
        if (!picked) {
            shot("missing-test-picture")
            fail("the test picture was not in the picker")
        }
        // Some photo pickers want a confirm after a tap.
        // The photo picker in its several-at-once mode wants "Add" (or "Add (1)", "Done").
        val confirm = Pattern.compile("^(Add|Done|Select|Allow)\\b.*", Pattern.CASE_INSENSITIVE)
        waitUntil(8_000) {
            if (resumed().let { it.contains("MainActivity") || it.contains(".AccessActivity") }) return@waitUntil true
            val button = device.findObject(By.text(confirm)) ?: device.findObject(By.desc(confirm))
            if (button != null) {
                Log.i(TAG, "picker: confirming with '${button.text ?: button.contentDescription}'")
                button.click()
                Thread.sleep(1_000)
            }
            false
        }
        if (!resumed().let { it.contains("MainActivity") || it.contains(".AccessActivity") }) shot("7-picker-after-tap")
        assertTrue("the picker did not come back to the app (in front: ${resumed()})", waitUntil(15_000) { resumed().let { it.contains("MainActivity") || it.contains(".AccessActivity") } })
        val rendered = waitUntil(20_000) { (uiInt("images") ?: 0) >= 1 }
        Thread.sleep(1_500)
        shot("8-picture")
        val after = sh("find $root/Attachments -type f").lines().filter { it.isNotBlank() }
        val added = after.filter { it !in before }
        val text = read(path)
        Log.i(TAG, "picture: shown ${uiInt("images")} (src ${ui("imageSrc")}), added in the folder: $added")
        Log.i(TAG, "note now: ${text.replace('\n', ' ').take(300)}")
        assertTrue("the picture did not render in the note (ui: ${WebShell.Last.ui})", rendered)
        assertEquals("not exactly one file added under Attachments: $added", 1, added.size)
        val rel = added[0].removePrefix("$root/")
        assertTrue("not in Attachments/YYYY-MM/: $rel", Regex("^Attachments/\\d{4}-\\d{2}/[^/]+$").matches(rel))
        assertTrue("the note does not link the picture in Attachments: $text", text.contains("Attachments/"))
        assertTrue("shown from the notes folder through shadow:// (${ui("imageSrc")})", (ui("imageSrc") as? String)?.startsWith("http://shadow.localhost/asset/") == true)
        Log.i(TAG, "PASS inserted picture renders and is in $rel")
    }

    companion object {
        const val TAG = "shadow-m5"
        const val SHOTS = "/data/local/tmp/shadow-m5"
    }
}
