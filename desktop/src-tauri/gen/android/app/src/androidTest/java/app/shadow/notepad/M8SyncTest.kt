package app.shadow.notepad

import android.content.Context
import android.content.Intent
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.BySelector
import androidx.test.uiautomator.Configurator
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import app.shadow.android.FolderGrant
import app.shadow.android.WebShell
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Before
import org.junit.FixMethodOrder
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.MethodSorters
import java.util.regex.Pattern

/**
 * Plan milestone M8 (sync) on a device or emulator, in order, against the host
 * peer (`cargo run -p shadow-core --bin peer -- --dir /tmp/peer`), which verify.sh
 * starts first and whose pairing code it passes in (`code`), with its address as
 * the emulator sees the host (`addr`, 10.0.2.2:<port>: mDNS can't cross the
 * emulator's network, so this is the IP fallback).
 *
 * 1. Fresh install: pick Documents/Shadow. Nothing paired: the dot is hollow.
 * 2. Pairing: Scan with the camera refused falls back to typing the code; the code
 *    and the peer's address typed in pair the two.
 * 3. Sync: the peer's notes arrive in the picked folder, the phone's go to the
 *    peer (verify.sh checks /tmp/peer), the dot shows synced.
 * 4. Background sync: WorkManager's job is in `dumpsys jobscheduler`.
 * 5. `svc wifi disable`: the dot shows the error, Sync devices says why, nothing
 *    crashes; Wi-Fi back, the error goes.
 *
 * The page reports what it shows through WebShell.Last.ui (see PhoneApp.tsx).
 * Screenshots go to /data/local/tmp/shadow-m8/ (verify.sh pulls them).
 */
@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class M8SyncTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)
    private val ctx: Context = instrumentation.targetContext
    private val args = InstrumentationRegistry.getArguments()
    private val label = args.getString("device") ?: "phone"
    private val docsui = By.pkg(Pattern.compile(".*documentsui.*"))
    private val density get() = ctx.resources.displayMetrics.density
    private val root = "/sdcard/Documents/Shadow"

    @Before
    fun quickIdle() {
        // The dot pulses while syncing, and UiAutomator would wait for that to stop.
        Configurator.getInstance().waitForIdleTimeout = 300
    }

    private fun sh(cmd: String): String {
        val pfd = instrumentation.uiAutomation.executeShellCommand(cmd)
        return android.os.ParcelFileDescriptor.AutoCloseInputStream(pfd).use { it.readBytes().toString(Charsets.UTF_8) }
    }

    private fun shot(name: String) {
        sh("mkdir -p $SHOTS")
        Thread.sleep(300)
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

    private fun ui(key: String): Any? = WebShell.Last.ui?.opt(key)?.takeIf { it != org.json.JSONObject.NULL }
    private fun uiString(key: String): String? = (ui(key) as? String)?.takeIf { it.isNotEmpty() }
    private fun uiInt(key: String): Int? = WebShell.Last.ui?.let { if (it.isNull(key)) null else it.optInt(key) }

    private fun point(key: String): Pair<Int, Int> {
        waitUntil(10_000) { ui(key) is String }
        // Sync devices moves when the keyboard comes or goes (centred, or at the top
        // while typing), and the page reports every 400 ms: wait until the spot holds
        // still, or the tap lands where it was, outside the panel, and closes it.
        waitUntil(4_000) {
            val a = ui(key) as? String
            Thread.sleep(600)
            a != null && a == ui(key) as? String
        }
        val at = (ui(key) as? String)?.split(',')?.map { it.toFloat() }
            ?: run { shot("no-$key"); fail("the page did not report where $key is (ui: ${WebShell.Last.ui})"); listOf(0f, 0f) }
        return Pair((at[0] * density).toInt(), (at[1] * density).toInt())
    }

    private fun tapCss(key: String) {
        val (x, y) = point(key)
        device.click(x, y)
    }

    /** Types through the keyboard's input path. */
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

    /** The test runner finishes every activity after each test: open the app again, then Back to Home. */
    private fun ensureHome() {
        if (!resumed().contains("MainActivity")) {
            launchApp()
            waitForHome("relaunch")
        }
        backToHome()
    }

    private fun backToHome() {
        repeat(4) {
            val u = WebShell.Last.ui
            if (u?.optString("screen") == "home" && u.isNull("search") && !u.optBoolean("drawer") && u.isNull("sheet") && u.isNull("panel")) return
            device.pressBack()
            Thread.sleep(800)
        }
    }

    /** Every note in the folder (not Trash or in-flight saves), sorted. */
    private fun notes(dir: String = root): List<String> =
        sh("find $dir -name *.md").lines().map { it.trim().removePrefix("$dir/") }
            .filter { it.isNotEmpty() && !it.startsWith(".trash") && !it.startsWith(".shadow-tmp") }.sorted()

    private fun openSync() {
        tapCss("syncDot")
        if (!waitUntil(4_000) { ui("panel") == "sync" }) tapCss("syncDot")
        expect("Sync devices did not open") { ui("panel") == "sync" }
        Thread.sleep(800)
    }

    @Test
    fun test1_pickFolder() {
        sh("settings put system accelerometer_rotation 0")
        sh("settings put system user_rotation 0")
        sh("cmd uimode night no")
        sh("svc wifi enable")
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
        expect("the dot should be hollow with nothing paired") { ui("syncTone") == "none" }
        shot("1-home-not-paired")
        Log.i(TAG, "PASS picked: Home lists ${uiInt("notes")} notes, the dot shows not paired")
    }

    @Test
    fun test2_pairOverTheIpFallback() {
        val code = args.getString("code") ?: run { fail("no pairing code: verify.sh passes the peer's (code=...)"); "" }
        val addr = args.getString("addr") ?: "10.0.2.2:47821"
        ensureHome()
        openSync()
        shot("2-sync-devices")

        // The camera refused: typing the code takes over (plan M8's manual-code fallback).
        tapCss("scan")
        val deny = device.wait(Until.findObject(text("don.t allow|deny")), 15_000)
        if (deny != null) {
            shot("3-camera-ask")
            deny.click()
            expect("refusing the camera did not offer typing the code", 10_000) { ui("codeInput") is String }
            Thread.sleep(600)
            shot("4-camera-denied")
            Log.i(TAG, "PASS camera denied: the code can be typed instead (${uiString("problem")})")
        } else {
            shot("3-no-camera-ask")
            Log.i(TAG, "FAIL camera denied: no camera permission prompt (in front: ${resumed()})")
            device.pressBack()
            Thread.sleep(1_000)
            if (ui("codeInput") !is String) tapCss("typeCode")
        }

        // The code and the peer's address, typed in.
        expect("no code field") { ui("codeInput") is String }
        tapCss("codeInput")
        Thread.sleep(500)
        type(code)
        Thread.sleep(500)
        // Back hides the keyboard, but only while it is up: with it already down
        // (Android 11 is slow to show it), Back closes Sync devices instead.
        if (ui("ime") == true) device.pressBack()
        Thread.sleep(500)
        tapCss("askAddr")
        expect("no address field") { ui("addrInput") is String }
        tapCss("addrInput")
        Thread.sleep(500)
        type(addr)
        Thread.sleep(500)
        if (ui("ime") == true) device.pressBack()
        Thread.sleep(800)
        shot("5-code-typed")
        tapCss("pair")
        expect("pairing with the peer at $addr did not finish (problem: ${uiString("problem")})", 40_000) { uiString("joined")?.contains("Paired with") == true }
        Thread.sleep(800)
        shot("6-paired")
        Log.i(TAG, "PASS paired over the IP fallback ($addr): ${uiString("joined")}")
    }

    @Test
    fun test3_syncs() {
        ensureHome()
        // The peer's notes arrive in the picked folder.
        if (!waitUntil(90_000) { notes().containsAll(listOf("From the PC.md", "Work/Plan from the PC.md")) }) {
            shot("failed-no-notes-from-the-peer")
            fail("the peer's notes did not arrive: ${notes()}")
        }
        Log.i(TAG, "PASS synced: the folder now holds ${notes()}")
        expect("Home does not list the peer's notes", 30_000) { (uiInt("notes") ?: 0) >= 4 }
        expect("the dot does not show synced", 60_000) { ui("syncTone") == "ok" }
        Thread.sleep(800)
        shot("7-home-synced")
        Log.i(TAG, "PASS dot synced: ${uiString("syncLine")}")
        openSync()
        expect("Sync devices does not show the last sync", 20_000) { uiString("peerLine")?.startsWith("Synced") == true }
        shot("8-sync-devices-synced")
        Log.i(TAG, "peer line: ${uiString("peerLine")}")
        backToHome()
    }

    @Test
    fun test4_backgroundJob() {
        ensureHome()
        // MainActivity schedules it 5 s after it starts.
        var lines = emptyList<String>()
        waitUntil(30_000) {
            lines = sh("dumpsys jobscheduler").lines().filter { it.contains(ctx.packageName) }
            lines.any { it.contains("SystemJobService") }
        }
        lines.take(6).forEach { Log.i(TAG, "  job: ${it.trim()}") }
        if (lines.any { it.contains("SystemJobService") }) Log.i(TAG, "PASS job: dumpsys jobscheduler | grep ${ctx.packageName} shows ${lines.size} lines")
        else Log.i(TAG, "FAIL job: dumpsys jobscheduler shows no job for ${ctx.packageName}")
    }

    @Test
    fun test5_wifiOff() {
        ensureHome()
        expect("not synced before turning Wi-Fi off", 30_000) { ui("syncTone") == "ok" || ui("syncTone") == "stale" }
        val pid = sh("pidof ${ctx.packageName}").trim()
        sh("svc wifi disable")
        try {
            expect("the dot does not show an error without Wi-Fi", 30_000) { ui("syncTone") == "error" && ui("syncLine") == "Not on Wi-Fi" }
            Thread.sleep(800)
            shot("9-home-no-wifi")
            openSync()
            expect("Sync devices does not say why", 10_000) { ui("offline") == true }
            shot("10-sync-devices-no-wifi")
            // Sync now with no Wi-Fi: nothing to try, nothing breaks.
            ui("syncNow")?.let { tapCss("syncNow") }
            Thread.sleep(4_000)
            backToHome()
            assertTrue("the app is no longer in front: ${resumed()}", resumed().contains("MainActivity"))
            assertEquals("the app's process changed (a crash?)", pid, sh("pidof ${ctx.packageName}").trim())
            Log.i(TAG, "PASS wifi off: the dot shows error (${uiString("syncLine")}), nothing crashed (pid $pid)")
        } finally {
            sh("svc wifi enable")
        }
        expect("the error did not go when Wi-Fi came back", 90_000) { ui("syncTone") != "error" }
        Thread.sleep(800)
        shot("11-home-wifi-back")
        Log.i(TAG, "PASS wifi back: ${uiString("syncLine")}")
    }

    /**
     * Round 3: the Trash follows. A note sent to Trash here reaches the peer's Trash
     * by sync; Empty Trash here then empties the peer's too at the next sync
     * (verify.sh looks in the peer's folder for the path this logs).
     */
    /** When the app's last sync ended (ms since 1970), from Home's ui state. */
    private fun lastSync(): Long = WebShell.Last.ui?.optLong("syncLast") ?: 0L

    @Test
    fun test6_trashFollows() {
        ensureHome()
        expect("not synced before the Trash check", 90_000) { ui("syncTone") == "ok" }
        val path = uiString("rowPath") ?: run { fail("no row on Home (ui: ${WebShell.Last.ui})"); "" }
        val (x, y) = point("row")
        val w = ctx.resources.displayMetrics.widthPixels
        val from = maxOf((48 * density).toInt(), (x * 0.3).toInt())
        device.swipe(from, y, minOf(w - (8 * density).toInt(), from + (w * 0.7).toInt()), y, 40)
        expect("swiping $path did not send it to Trash", 8_000) { uiString("snack")?.contains("to Trash") == true }
        val deleted = System.currentTimeMillis()
        Log.i(TAG, "trash: $path sent to Trash")
        // The delete reaches the peer (its own Trash) at the next sync: one that ended
        // after it (the dot already said "ok" before, so that alone proves nothing).
        expect("no sync after the delete", 90_000) { ui("syncTone") == "ok" && lastSync() > deleted }
        Thread.sleep(2_000)
        // Trash > Empty Trash > Empty Trash.
        tapCss("menu")
        expect("the drawer did not open") { ui("drawer") == true }
        Thread.sleep(600)
        tapCss("dTrash")
        expect("Trash did not open") { ui("panel") == "trash" }
        Thread.sleep(800)
        expect("Trash does not list $path", 10_000) { (uiInt("trashRows") ?: 0) >= 1 }
        tapCss("emptyTrash")
        expect("Empty Trash did not ask", 5_000) { ui("sheet") == "emptyTrash" }
        Thread.sleep(400)
        shot("12-empty-trash-dialog")
        tapCss("confirm")
        expect("the Trash did not empty", 10_000) { (uiInt("trashRows") ?: -1) == 0 }
        val emptied = System.currentTimeMillis()
        expect("no sync after emptying the Trash", 90_000) { ui("syncTone") == "ok" && lastSync() > emptied }
        Thread.sleep(2_000)
        backToHome()
        Log.i(TAG, "PASS trash emptied path=$path")
    }

    companion object {
        const val TAG = "shadow-m8"
        const val SHOTS = "/data/local/tmp/shadow-m8"
    }
}
