package app.shadow.notepad

import android.content.Context
import android.content.Intent
import android.content.pm.LauncherApps
import android.content.pm.ShortcutInfo
import android.graphics.drawable.AdaptiveIconDrawable
import android.os.Process
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.BySelector
import androidx.test.uiautomator.Configurator
import androidx.test.uiautomator.Direction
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
 * Plan milestone M9 (icon, shortcuts, splash) on a device or emulator, in order.
 * verify.sh installs the app fresh with a few notes in Documents/Shadow, then runs
 * the cold-start shortcut checks itself (a test runs inside the app's process, so
 * it can't start the app cold).
 *
 * 1. Fresh install: pick Documents/Shadow, Home lists the notes.
 * 2. The icon as Android loads it: an adaptive icon with a monochrome layer, for
 *    the icon and the round icon alike.
 * 3. Warm start, the app in the background: the New note shortcut's intent opens a
 *    new note; the Search shortcut's intent opens search, also over an open note.
 * 4. The launcher: the app in the app list (screenshot), long-press shows New note
 *    and Search (screenshot), and tapping Search opens search; New note likewise.
 *
 * The page reports what it shows through WebShell.Last.ui (see PhoneApp.tsx).
 * Screenshots go to /data/local/tmp/shadow-m9/ (verify.sh pulls them).
 */
@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class M9ShortcutTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)
    private val ctx: Context = instrumentation.targetContext
    private val label = InstrumentationRegistry.getArguments().getString("device") ?: "phone"
    private val docsui = By.pkg(Pattern.compile(".*documentsui.*"))
    private val root = "/sdcard/Documents/Shadow"

    init {
        // Anything moving (the caret, the snack) keeps UiAutomator from ever seeing idle.
        Configurator.getInstance().waitForIdleTimeout = 300
    }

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

    private fun expect(what: String, timeout: Long = 10_000, check: () -> Boolean) {
        if (!waitUntil(timeout, check)) {
            shot("failed-${what.replace(Regex("[^A-Za-z0-9]+"), "-").take(40)}")
            fail("$what (ui: ${WebShell.Last.ui}; in front: ${resumed()})")
        }
    }

    private fun resumed(): String =
        sh("dumpsys activity activities").lines()
            .firstOrNull { it.contains("topResumedActivity") || it.contains("mResumedActivity") || it.contains("ResumedActivity:") }
            ?.trim() ?: ""

    private fun ui(key: String): Any? = WebShell.Last.ui?.opt(key)?.takeIf { it != org.json.JSONObject.NULL }
    private fun uiString(key: String): String? = (ui(key) as? String)?.takeIf { it.isNotEmpty() }
    private fun uiInt(key: String): Int? = WebShell.Last.ui?.let { if (it.isNull(key)) null else it.optInt(key) }

    /** Starts an intent the way the launcher does: from outside the app, which may be in the background. */
    private fun startFromOutside(i: Intent) {
        val ua = instrumentation.uiAutomation
        ua.adoptShellPermissionIdentity("android.permission.START_ACTIVITIES_FROM_BACKGROUND")
        try {
            ctx.startActivity(i)
        } finally {
            ua.dropShellPermissionIdentity()
        }
    }

    private fun launchApp() {
        WebShell.Last.ui = null
        startFromOutside(
            Intent().setClassName(ctx, "${ctx.packageName}.AccessActivity")
                .setAction(Intent.ACTION_MAIN)
                .addCategory(Intent.CATEGORY_LAUNCHER)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        )
    }

    /**
     * A shortcut's intent as res/xml/shortcuts.xml declares it, with the flags Android
     * adds to a manifest shortcut (a new task, cleared).
     */
    private fun shortcut(action: String) {
        Log.i(TAG, "shortcut intent: $action")
        startFromOutside(
            Intent(action).setClassName(ctx.packageName, "${ctx.packageName}.AccessActivity")
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
        )
    }

    private fun waitForHome(what: String) {
        if (!waitUntil(40_000) { resumed().let { it.contains("MainActivity") || it.contains(".AccessActivity") } }) {
            shot("no-home-$what")
            fail("Home did not open after $what (in front: ${resumed()})")
        }
        expect("Home did not list the notes after $what", 60_000) {
            WebShell.Last.ui?.optString("screen") == "home" && (uiInt("notes") ?: -1) >= 0 && ui("row") is String
        }
        Thread.sleep(1_000)
    }

    /** Back until Home shows, with nothing over it (an open note takes two: keyboard, then note). */
    private fun backToHome() {
        repeat(6) {
            val u = WebShell.Last.ui
            if (u?.optString("screen") == "home" && u.isNull("search") && u.isNull("open") && !u.optBoolean("drawer") && u.isNull("sheet")) return
            device.pressBack()
            Thread.sleep(800)
        }
    }

    private fun ensureHome() {
        if (!resumed().let { it.contains("MainActivity") || it.contains(".AccessActivity") }) {
            launchApp()
            waitForHome("relaunch")
        }
        backToHome()
    }

    private fun notes(): List<String> =
        sh("find $root -name *.md").lines().map { it.trim().removePrefix("$root/") }
            .filter { it.isNotEmpty() && !it.startsWith(".trash") && !it.startsWith(".shadow-tmp") }.sorted()

    /** A new, untitled note is open (and not one that was open already). */
    private fun expectNewNote(before: List<String>, how: String) {
        expect("$how did not open a new note", 20_000) {
            val open = uiString("open")
            open != null && open !in before && open.contains("Untitled")
        }
        Log.i(TAG, "  new note open: ${uiString("open")} (screen ${WebShell.Last.ui?.optString("screen")})")
    }

    private fun expectSearch(how: String) {
        expect("$how did not open search", 20_000) {
            ui("search") != null && (WebShell.Last.ui?.optString("screen") != "note")
        }
    }

    @Test
    fun test1_pickFolder() {
        sh("settings put system accelerometer_rotation 0")
        sh("settings put system user_rotation 0")
        sh("cmd uimode night no")
        sh("rm -rf $SHOTS")
        assertEquals("not a fresh install: a folder is already picked", FolderGrant.State.NONE, FolderGrant.state(ctx))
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
        shot("1-home")
        Log.i(TAG, "PASS picked: home lists ${uiInt("notes")} notes")
    }

    @Test
    fun test2_iconIsAdaptiveWithMonochrome() {
        val pm = ctx.packageManager
        val info = pm.getApplicationInfo(ctx.packageName, 0)
        val res = pm.getResourcesForApplication(info)
        val names = mutableListOf<String>()
        for ((what, id) in listOf("icon" to info.icon, "roundIcon" to res.getIdentifier("ic_launcher_round", "mipmap", ctx.packageName))) {
            val name = res.getResourceName(id)
            val d = res.getDrawable(id, ctx.theme)
            assertTrue("$what ($name) is not an adaptive icon: ${d.javaClass.name}", d is AdaptiveIconDrawable)
            val a = d as AdaptiveIconDrawable
            assertTrue("$what ($name) has no foreground", a.foreground != null)
            assertTrue("$what ($name) has no background", a.background != null)
            // getMonochrome() is Android 13 (API 33) on; older Androids ignore the layer.
            if (android.os.Build.VERSION.SDK_INT >= 33) {
                assertTrue("$what ($name) has no monochrome layer", a.monochrome != null)
            }
            names += "$what=$name"
        }
        // What the launcher is handed for this app.
        val launcher = pm.getActivityIcon(android.content.ComponentName(ctx.packageName, "${ctx.packageName}.AccessActivity"))
        assertTrue("the launcher activity's icon is not adaptive", launcher is AdaptiveIconDrawable)
        Log.i(TAG, "PASS icon: adaptive with foreground, background${if (android.os.Build.VERSION.SDK_INT >= 33) " and monochrome" else " (monochrome is read on Android 13+)"} (${names.joinToString()})")
    }

    @Test
    fun test3_shortcutIntentsWarm() {
        ensureHome()
        // The app in the background, as when the person goes to the launcher.
        device.pressHome()
        Thread.sleep(1_500)
        val before = notes()
        shortcut(MainActivity.ACTION_NEW_NOTE)
        expectNewNote(before, "New note (warm start)")
        Thread.sleep(1_200)
        shot("2-new-note-warm")
        Log.i(TAG, "PASS warm new note: ${uiString("open")}")

        // Search, with that note still open.
        device.pressHome()
        Thread.sleep(1_500)
        shortcut(MainActivity.ACTION_SEARCH)
        expectSearch("Search (warm start, a note open)")
        Thread.sleep(1_200)
        shot("3-search-warm")
        Log.i(TAG, "PASS warm search: search open (ui search \"${ui("search")}\")")

        // The intents go no further than the app: once acted on, Home is plain again.
        backToHome()
        expect("Back from search did not return to Home") { ui("search") == null && WebShell.Last.ui?.optString("screen") == "home" }
    }

    @Test
    fun test4_launcher() {
        // The shortcuts as the launcher sees them.
        val apps = ctx.getSystemService(LauncherApps::class.java)
        val shortcuts = try {
            val q = LauncherApps.ShortcutQuery().setPackage(ctx.packageName).setQueryFlags(LauncherApps.ShortcutQuery.FLAG_MATCH_MANIFEST)
            instrumentation.uiAutomation.adoptShellPermissionIdentity()
            apps.getShortcuts(q, Process.myUserHandle()) ?: emptyList<ShortcutInfo>()
        } catch (e: Exception) {
            Log.i(TAG, "  can't list shortcuts here: $e")
            null
        } finally {
            instrumentation.uiAutomation.dropShellPermissionIdentity()
        }
        if (shortcuts != null) {
            val ids = shortcuts.map { it.id }.sorted()
            Log.i(TAG, "  manifest shortcuts: ${shortcuts.map { "${it.id} (${it.shortLabel}) -> ${it.intent?.action}" }}")
            assertEquals("manifest shortcuts", listOf("new_note", "search"), ids)
        }

        ensureHome()
        device.pressHome()
        Thread.sleep(1_500)
        val icon = findInAppList()
        Thread.sleep(800)
        shot("4-launcher")
        Log.i(TAG, "PASS launcher: the app is in the app list")

        // Long-press: New note and Search.
        openMenu(icon)
        val search = waitFor("Search in the shortcut menu", By.text("Search").pkg(launcherPkg()), By.text("Search notes").pkg(launcherPkg()), timeout = 10_000)
        waitFor("New note in the shortcut menu", By.text("New note"), timeout = 5_000)
        Thread.sleep(800)
        shot("5-launcher-shortcuts")
        Log.i(TAG, "PASS long-press shows New note and Search")
        search.click()
        expectSearch("Search from the launcher")
        Thread.sleep(1_000)
        shot("6-search-from-launcher")
        Log.i(TAG, "PASS launcher Search opens search")

        // New note, the same way.
        device.pressHome()
        Thread.sleep(1_500)
        val before = notes()
        openMenu(findInAppList())
        waitFor("New note in the shortcut menu", By.text("New note"), timeout = 10_000).click()
        expectNewNote(before, "New note from the launcher")
        Thread.sleep(1_000)
        shot("7-new-note-from-launcher")
        Log.i(TAG, "PASS launcher New note opens a new note")
        backToHome()
    }

    /**
     * The launcher's package. UiDevice.launcherPackageName can name Settings' FallbackHome
     * (it does on the API 30 image), so ask which activity answers HOME, and keep to
     * anything but this app if that fails too.
     */
    private fun launcherPkg(): Pattern {
        val home = ctx.packageManager.resolveActivity(
            Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME),
            android.content.pm.PackageManager.MATCH_DEFAULT_ONLY
        )?.activityInfo?.packageName
        val pkg = home?.takeIf { it != "android" && it != "com.android.settings" }
        return if (pkg != null) Pattern.compile(Pattern.quote(pkg)) else Pattern.compile("^(?!" + Pattern.quote(ctx.packageName) + "$).*")
    }

    /**
     * Holds a finger on the icon for about a second and a half. UiObject2.longClick lifts too
     * soon for the Pixel launcher's shortcut menu on Android 16.
     */
    /**
     * Long-presses the icon until the shortcut menu (New note) shows: UiObject2's long click
     * first, then a finger held for about a second and a half.
     */
    private fun openMenu(o: UiObject2) {
        var icon = o
        for (attempt in 1..4) {
            // Let the app list finish opening first: a press while it still moves is taken
            // as a scroll and shows nothing.
            Thread.sleep(1_500)
            if (attempt == 1) {
                icon.longClick()
            } else {
                // A finger held still for 1.5 s: down, wait, up, with no move in between
                // (a swipe that goes nowhere still sends moves, which the launcher can take
                // as the start of a drag).
                val c = icon.visibleCenter
                hold(c.x.toFloat(), c.y.toFloat(), 1_500)
            }
            if (device.wait(Until.hasObject(By.text("New note")), 4_000)) return
            Log.i(TAG, "  long press $attempt showed no menu; again")
            val seen = device.findObjects(By.textStartsWith("")).mapNotNull { it.text }.filter { it.isNotBlank() }.take(40)
            Log.i(TAG, "  on screen: $seen")
            icon = findInAppList()
        }
    }

    private fun hold(x: Float, y: Float, ms: Long) {
        val ui = instrumentation.uiAutomation
        val down = android.os.SystemClock.uptimeMillis()
        fun ev(action: Int, t: Long) = android.view.MotionEvent.obtain(down, t, action, x, y, 0).apply {
            source = android.view.InputDevice.SOURCE_TOUCHSCREEN
        }
        val d = ev(android.view.MotionEvent.ACTION_DOWN, down)
        ui.injectInputEvent(d, true); d.recycle()
        Thread.sleep(ms)
        val u = ev(android.view.MotionEvent.ACTION_UP, android.os.SystemClock.uptimeMillis())
        ui.injectInputEvent(u, true); u.recycle()
    }

    /**
     * The app's icon in the launcher's app list: swipe up from Home, scroll if need be. Not
     * the one on Home's bottom row: the Pixel launcher puts predicted apps there, and those
     * have no shortcut menu. In the list, the lowest match (the predictions row is on top).
     */
    private fun findInAppList(): UiObject2 {
        val pkg = launcherPkg()
        val me = By.text("shadow notes").pkg(pkg)
        Log.i(TAG, "  launcher: $pkg")
        val w = device.displayWidth
        val h = device.displayHeight
        // The list is open once an app that isn't on Home shows (Camera, on every test image).
        val listOpen = By.text("Camera").pkg(pkg)
        for (from in listOf(0.7, 0.9, 0.8)) {
            device.pressHome()
            Thread.sleep(1_000)
            device.swipe(w / 2, (h * from).toInt(), w / 2, (h * 0.15).toInt(), 20)
            if (device.wait(Until.hasObject(listOpen), 3_000)) break
            Log.i(TAG, "  the app list did not open (swipe from ${(from * 100).toInt()}% down); again")
        }
        Thread.sleep(800)
        // On the tablet the list floats over Home, and Home's bottom row (a predicted icon,
        // no shortcut menu) can hold the app too, lower on screen but under the list: skip
        // icons that sit in Home's rows, and prefer one inside the app list itself.
        fun lowest(): UiObject2? {
            val all = device.findObjects(me)
            val where = all.associateWith { ancestors(it) }
            for ((o, a) in where) Log.i(TAG, "  match at ${o.visibleCenter} in ${a.take(4)}")
            val notHome = all.filter { o -> where[o]!!.none { it.contains("hotseat") || it.contains("workspace") } }
            val inList = notHome.filter { o -> where[o]!!.any { it.contains("apps") } }
            return inList.ifEmpty { notHome }.ifEmpty { all }.maxByOrNull { it.visibleCenter.y }
        }
        lowest()?.let { return it }
        // Down the list, a page at a time.
        repeat(6) {
            device.findObject(By.scrollable(true).pkg(pkg))?.scroll(Direction.DOWN, 0.8f)
            Thread.sleep(700)
            lowest()?.let { return it }
        }
        shot("missing-app-in-launcher")
        fail("shadow notes is not in the launcher's app list (launcher ${launcherPkg()}, UiDevice says ${device.launcherPackageName})")
        throw IllegalStateException()
    }

    private fun ancestors(o: UiObject2): List<String> {
        val ids = mutableListOf<String>()
        var p: UiObject2? = try { o.parent } catch (e: Exception) { null }
        while (p != null && ids.size < 20) {
            p.resourceName?.let { ids += it.substringAfter(":id/") }
            p = try { p.parent } catch (e: Exception) { null }
        }
        return ids
    }

    companion object {
        const val TAG = "shadow-m9"
        const val SHOTS = "/data/local/tmp/shadow-m9"
    }
}
