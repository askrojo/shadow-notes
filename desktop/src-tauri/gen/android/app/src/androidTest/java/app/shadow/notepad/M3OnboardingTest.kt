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
 * Plan milestone M3, onboarding and access, on a device or emulator, in order.
 * verify.sh installs the app fresh and prepares two folders first: no
 * Documents/Shadow, and Documents/Existing holding one note, Groceries.md.
 *
 * 1. Fresh install: Welcome, Get started, Folder access, a cancelled pick (the
 *    "needs a folder" state), then Choose folder, make Documents/Shadow, Use this
 *    folder, Allow, and Home opens. The empty folder gets the starter note.
 * 2. The grant is revoked (releasePersistableUriPermission, called from this
 *    debug-only test: Android has no reliable shell command for it), the app is
 *    relaunched, and it opens on Folder access saying the folder moved or access
 *    was removed.
 * 3. From there, picking Documents/Existing, which already has a note, opens Home
 *    and adds no starter note.
 *
 * Screenshots go to /data/local/tmp/shadow-m3/ (verify.sh pulls them), named
 * after the `device` instrumentation argument (phone, tablet, api30).
 */
@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class M3OnboardingTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)
    private val ctx: Context = instrumentation.targetContext
    private val label = InstrumentationRegistry.getArguments().getString("device") ?: "phone"
    private val docsui = By.pkg(Pattern.compile(".*documentsui.*"))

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
    private fun desc(regex: String): BySelector = By.desc(Pattern.compile(regex, Pattern.CASE_INSENSITIVE))

    private fun waitFor(what: String, vararg selectors: BySelector, timeout: Long = 15_000): UiObject2 {
        val end = System.currentTimeMillis() + timeout
        while (System.currentTimeMillis() < end) {
            for (s in selectors) device.findObject(s)?.let { return it }
            // The tablet emulator's Gboard sometimes opens its own Settings over the
            // picker while the folder name is typed: close it and keep looking.
            if (device.currentPackageName == "com.google.android.inputmethod.latin") {
                Log.i(TAG, "Gboard Settings came up in front of the picker: Back")
                device.pressBack()
                Thread.sleep(500)
            }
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
            Thread.sleep(250)
        }
        return check()
    }

    private fun launchApp() {
        ctx.startActivity(
            Intent(ctx, AccessActivity::class.java)
                .setAction(Intent.ACTION_MAIN)
                .addCategory(Intent.CATEGORY_LAUNCHER)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
        )
    }

    /** The activity Android has in front, as dumpsys names it. */
    private fun resumed(): String =
        sh("dumpsys activity activities").lines()
            .firstOrNull { it.contains("topResumedActivity") || it.contains("mResumedActivity") || it.contains("ResumedActivity:") }
            ?.trim() ?: ""

    /** Home: MainActivity in front, and the page drawn inside the insets. */
    private fun waitForHome(what: String) {
        if (!waitUntil(30_000) { resumed().contains("MainActivity") }) {
            shot("no-home-$what")
            fail("Home did not open after $what (in front: ${resumed()})")
        }
        val shown = waitUntil(40_000) {
            val i = WebShell.Last.insets
            i != null && WebShell.Last.applied?.startsWith("${i.top}px ${i.right}px ${i.bottom}px ${i.left}px ${i.ime}px page |") == true
        }
        if (!shown) Log.w(TAG, "the page did not report its insets after $what")
        Thread.sleep(4_000)
    }

    /** In the picker: open a folder by name inside the one it shows. */
    private fun openInPicker(name: String) {
        val item = waitFor("$name in the picker", By.text(name).pkg(Pattern.compile(".*documentsui.*")))
        item.click()
        device.waitForIdle()
        Thread.sleep(1_500)
    }

    private fun useThisFolderAndAllow(shotName: String) {
        waitFor("Use this folder", text("use this folder")).click()
        Thread.sleep(800)
        shot(shotName)
        waitFor("Allow", text("allow")).click()
    }

    private fun waitForPicker() {
        assertTrue("the folder picker did not open", device.wait(Until.hasObject(docsui), 15_000))
        device.waitForIdle()
        Thread.sleep(1_500)
    }

    private fun ls(dir: String): List<String> =
        sh("ls $dir").lines().map { it.trim() }.filter { it.isNotEmpty() && !it.contains("No such file") }

    @Test
    fun test1_freshInstallWelcomeFolderAccessPickerHome() {
        sh("settings put system accelerometer_rotation 0")
        sh("settings put system user_rotation 0")
        sh("cmd uimode night no")
        sh("rm -rf $SHOTS")
        assertEquals("not a fresh install: a folder is already picked", FolderGrant.State.NONE, FolderGrant.state(ctx))
        assertTrue("Documents/Shadow should not exist yet", ls("/sdcard/Documents").none { it == "Shadow" })

        // 1 · Welcome, in portrait, landscape and dark.
        launchApp()
        waitFor("Welcome", text("get started"))
        assertTrue("no computer link on Welcome", device.hasObject(text("i use shadow notes on my computer")))
        Thread.sleep(800)
        shot("1-welcome")
        sh("settings put system user_rotation 1")
        waitUntil(10_000) { device.displayRotation == 1 }
        waitFor("Welcome in landscape", text("get started"))
        Thread.sleep(1_500)
        shot("1-welcome-landscape")
        sh("settings put system user_rotation 0")
        waitUntil(10_000) { device.displayRotation == 0 }
        sh("cmd uimode night yes")
        Thread.sleep(2_000)
        waitFor("Welcome in dark mode", text("get started"))
        shot("1-welcome-dark")
        sh("cmd uimode night no")
        Thread.sleep(2_000)

        // 2 · Folder access.
        waitFor("Get started", text("get started")).click()
        waitFor("Folder access", text("choose your notes folder"))
        assertTrue("no Choose folder button", device.hasObject(text("choose folder")))
        Thread.sleep(800)
        shot("2-folder-access")
        sh("settings put system user_rotation 1")
        waitUntil(10_000) { device.displayRotation == 1 }
        waitFor("Folder access in landscape (kept across the turn)", text("choose your notes folder"))
        Thread.sleep(1_500)
        shot("2-folder-access-landscape")
        sh("settings put system user_rotation 0")
        waitUntil(10_000) { device.displayRotation == 0 }
        Thread.sleep(1_500)

        // Cancel the picker: the screen says why a folder is needed, and stays.
        waitFor("Choose folder", text("choose folder")).click()
        waitForPicker()
        var backs = 0
        while (device.hasObject(docsui) && backs < 5) {
            device.pressBack()
            backs++
            Thread.sleep(1_000)
        }
        waitFor("the cancelled message", text(".*needs a folder to keep your notes in.*"))
        assertEquals("a cancelled pick must not grant anything", FolderGrant.State.NONE, FolderGrant.state(ctx))
        shot("2-cancelled")
        Log.i(TAG, "PASS cancelled pick: Folder access says a folder is needed")

        // Now pick for real: make Documents/Shadow.
        waitFor("Choose folder", text("choose folder")).click()
        waitForPicker()
        shot("3-picker-documents")
        val newFolder = listOf(desc("(create )?new folder"), text("(create )?new folder"))
        val button = newFolder.firstNotNullOfOrNull { device.findObject(it) } ?: run {
            waitFor("More options", desc("more options")).click()
            waitFor("New folder", *newFolder.toTypedArray())
        }
        button.click()
        waitFor("folder name field", By.clazz("android.widget.EditText")).text = "Shadow"
        waitFor("OK", text("ok|create")).click()
        device.waitForIdle()
        Thread.sleep(1_500)
        if (device.findObject(text("no items.*")) == null) {
            device.findObject(By.text("Shadow"))?.click()
            device.waitForIdle()
            Thread.sleep(1_000)
        }
        useThisFolderAndAllow("3-picker-allow")

        assertTrue("no lasting grant after Allow", waitUntil(15_000) { FolderGrant.state(ctx) == FolderGrant.State.OK })
        assertEquals("primary:Documents/Shadow", DocumentsContract.getTreeDocumentId(FolderGrant.tree(ctx)!!))
        waitForHome("the first pick")
        shot("4-home")
        // The native onboarding replaces the web page's old welcome tour.
        assertTrue("the old welcome tour shows over Home", !device.hasObject(text("your notes are plain files")))
        Log.i(TAG, "PASS fresh install: Welcome, Folder access, picker, Home")

        val files = ls("/sdcard/Documents/Shadow")
        Log.i(TAG, "Documents/Shadow after the first pick: $files")
        assertTrue("no starter note in the empty folder: $files", files.contains("Welcome to shadow notes.md"))
        Log.i(TAG, "PASS starter note in the empty folder")
    }

    @Test
    fun test2_revokedGrantRelaunchShowsFolderAccess() {
        assertEquals("no folder granted (test1 must pass first)", FolderGrant.State.OK, FolderGrant.state(ctx))
        // The debug-only hook: let go of the grant the way revoking it would.
        FolderGrant.release(ctx)
        assertEquals(FolderGrant.State.LOST, FolderGrant.state(ctx))
        device.pressHome()
        Thread.sleep(1_500)

        launchApp()
        waitFor("the access-lost message", text(".*moved or access was removed.*"))
        assertTrue("no way to choose the folder again", device.hasObject(text("choose folder again")))
        assertTrue("not on AccessActivity: ${resumed()}", resumed().contains("AccessActivity"))
        assertTrue("Welcome shown again after the grant was lost", !device.hasObject(text("get started")))
        Thread.sleep(800)
        shot("5-access-lost")
        Log.i(TAG, "PASS revoked grant, relaunch: Folder access with the access-lost message")
    }

    @Test
    fun test3_folderWithNotesGetsNoStarter() {
        val before = ls("/sdcard/Documents/Existing")
        assertEquals("verify.sh should have put one note in Documents/Existing", listOf("Groceries.md"), before)

        if (!device.hasObject(text("choose folder( again)?"))) launchApp()
        waitFor("Choose folder again", text("choose folder( again)?")).click()
        waitForPicker()
        openInPicker("Existing")
        shot("6-picker-existing")
        useThisFolderAndAllow("6-picker-existing-allow")

        assertTrue("no lasting grant after Allow", waitUntil(15_000) { FolderGrant.state(ctx) == FolderGrant.State.OK })
        assertEquals("primary:Documents/Existing", DocumentsContract.getTreeDocumentId(FolderGrant.tree(ctx)!!))
        waitForHome("picking Documents/Existing")
        shot("7-home-existing")

        val after = ls("/sdcard/Documents/Existing")
        Log.i(TAG, "Documents/Existing after the pick: $after")
        assertEquals("picking a folder with notes changed it", listOf("Groceries.md"), after)
        Log.i(TAG, "PASS folder with notes: no starter note")
    }

    companion object {
        const val TAG = "shadow-m3"
        const val SHOTS = "/data/local/tmp/shadow-m3"
    }
}
