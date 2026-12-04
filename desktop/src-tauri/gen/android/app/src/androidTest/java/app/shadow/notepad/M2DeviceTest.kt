package app.shadow.notepad

import android.content.Context
import android.content.Intent
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.BySelector
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import app.shadow.android.FolderGrant
import app.shadow.android.SafNative
import app.shadow.android.WebShell
import org.json.JSONArray
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.FixMethodOrder
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.MethodSorters
import java.util.regex.Pattern

/**
 * Plan milestone M2, on a device or emulator, in order:
 *
 * 1. The folder picker, driven like a person would: Choose folder, make a folder
 *    called Shadow in Documents, Use this folder, Allow. The app must then hold a
 *    lasting read+write grant to Documents/Shadow.
 * 2. shadow-core's storage contract suite, run through JNI against that folder.
 * 3. The page's insets in portrait, landscape and dark mode, with screenshots.
 *
 * Screenshots go to /data/local/tmp/shadow-m2/ (verify.sh pulls them); their names
 * start with the `device` instrumentation argument (phone, tablet, api30).
 */
@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class M2DeviceTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)
    private val ctx: Context = instrumentation.targetContext
    private val label = InstrumentationRegistry.getArguments().getString("device") ?: "phone"

    private fun sh(cmd: String): String {
        val pfd = instrumentation.uiAutomation.executeShellCommand(cmd)
        return android.os.ParcelFileDescriptor.AutoCloseInputStream(pfd).use { it.readBytes().toString(Charsets.UTF_8) }
    }

    private fun shot(name: String) {
        sh("mkdir -p $SHOTS")
        sh("screencap -p $SHOTS/$label-$name.png")
        Log.i(TAG, "screenshot $label-$name.png")
    }

    private fun text(regex: String): BySelector = By.text(Pattern.compile(regex, Pattern.CASE_INSENSITIVE))
    private fun desc(regex: String): BySelector = By.desc(Pattern.compile(regex, Pattern.CASE_INSENSITIVE))

    private fun waitFor(what: String, vararg selectors: BySelector, timeout: Long = 15_000): UiObject2 {
        val end = System.currentTimeMillis() + timeout
        while (System.currentTimeMillis() < end) {
            for (s in selectors) device.findObject(s)?.let { return it }
            Thread.sleep(250)
        }
        shot("missing-${what.replace(' ', '-')}")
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
            Intent().setClassName(ctx, "${ctx.packageName}.AccessActivity").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
        )
    }

    @Test
    fun test1_pickerGrantsDocumentsShadow() {
        sh("settings put system accelerometer_rotation 0")
        sh("settings put system user_rotation 0")
        sh("cmd uimode night no")
        sh("rm -rf /sdcard/Documents/Shadow")
        sh("mkdir -p /sdcard/Documents")
        sh("rm -rf $SHOTS")
        FolderGrant.release(ctx)

        launchApp()
        // From M3 a fresh start shows Welcome first.
        val first = waitFor("Get started or Choose folder", text("get started"), text("choose folder( again)?"))
        if (first.text.equals("Get started", ignoreCase = true)) {
            first.click()
            waitFor("Choose folder", text("choose folder( again)?")).click()
        } else {
            first.click()
        }

        // The picker, opened at Documents. Make the Shadow folder there.
        val docsui = By.pkg(Pattern.compile(".*documentsui.*"))
        assertTrue("the folder picker did not open", device.wait(Until.hasObject(docsui), 15_000))
        device.waitForIdle()
        Thread.sleep(1_500)
        shot("picker-1-documents")
        val newFolder = listOf(desc("(create )?new folder"), text("(create )?new folder"))
        val button = newFolder.firstNotNullOfOrNull { device.findObject(it) } ?: run {
            waitFor("More options", desc("more options")).click()
            waitFor("New folder", *newFolder.toTypedArray())
        }
        button.click()
        val field = waitFor("folder name field", By.clazz("android.widget.EditText"))
        field.text = "Shadow"
        waitFor("OK", text("ok|create")).click()
        device.waitForIdle()
        Thread.sleep(1_500)
        // Some versions open the new folder, others stay in Documents: open it if not.
        if (device.findObject(text("no items.*")) == null) {
            device.findObject(By.text("Shadow"))?.click()
            device.waitForIdle()
            Thread.sleep(1_000)
        }
        shot("picker-2-shadow")

        waitFor("Use this folder", text("use this folder")).click()
        Thread.sleep(800)
        shot("picker-3-allow")
        waitFor("Allow", text("allow")).click()

        assertTrue(
            "no lasting grant after Allow",
            waitUntil(15_000) { FolderGrant.state(ctx) == FolderGrant.State.OK },
        )
        val tree = FolderGrant.tree(ctx)!!
        assertEquals("primary:Documents/Shadow", android.provider.DocumentsContract.getTreeDocumentId(tree))
        val grant = ctx.contentResolver.persistedUriPermissions.single { it.uri == tree }
        assertTrue("grant is not read+write", grant.isReadPermission && grant.isWritePermission)
        Thread.sleep(8_000)
        shot("after-allow")
        Log.i(TAG, "PASS picker: lasting read+write grant to $tree")
    }

    @Test
    fun test2_contractSuiteThroughJni() {
        val tree = FolderGrant.tree(ctx) ?: run { fail("no folder granted (test1 must pass first)"); return }
        instrumentation.runOnMainSync { SafNative.start(ctx) }
        val out = SafNative.runContract(tree.toString(), "contract")
        if (!out.trim().startsWith("[")) {
            Log.e(TAG, "FAIL contract suite did not run: $out")
            fail("contract suite did not run: $out")
        }
        val results = JSONArray(out)
        val failed = mutableListOf<String>()
        for (i in 0 until results.length()) {
            val r = results.getJSONObject(i)
            val case = r.getString("case")
            if (r.getBoolean("ok")) {
                Log.i(TAG, "PASS contract $case (${r.getLong("ms")} ms)")
            } else {
                Log.e(TAG, "FAIL contract $case: ${r.getString("msg")}")
                failed.add("$case: ${r.getString("msg")}")
            }
        }
        assertTrue("no contract cases ran", results.length() > 0)
        assertTrue("contract cases failed:\n" + failed.joinToString("\n"), failed.isEmpty())
    }

    @Test
    fun test3_insetsReachThePage() {
        assertNotNull("no folder granted (test1 must pass first)", FolderGrant.tree(ctx))
        WebShell.Last.insets = null
        WebShell.Last.applied = null
        launchApp()
        fun applied(): Boolean {
            val i = WebShell.Last.insets ?: return false
            return WebShell.Last.applied?.startsWith("${i.top}px ${i.right}px ${i.bottom}px ${i.left}px ${i.ime}px page |") == true
        }
        if (!waitUntil(40_000) { applied() }) {
            shot("no-insets")
            Log.e(TAG, "FAIL insets never reached the page: ${WebShell.Last.insets} vs ${WebShell.Last.applied}")
            fail("the page never got the insets (${WebShell.Last.insets} vs ${WebShell.Last.applied})")
        }
        Thread.sleep(4_000)
        val portrait = WebShell.Last.insets!!
        Log.i(TAG, "portrait insets $portrait")
        assertTrue("no status bar inset in portrait: $portrait", portrait.top > 0)
        assertTrue("no navigation bar inset in portrait: $portrait", portrait.bottom > 0)
        assertEquals("light page, but light bar icons", true, WebShell.Last.lightBars)
        shot("portrait")

        sh("settings put system user_rotation 1")
        assertTrue("did not turn", waitUntil(10_000) { device.displayRotation == 1 })
        Thread.sleep(1_500)
        assertTrue("the page did not get the turned insets", waitUntil(10_000) { applied() })
        Thread.sleep(3_000)
        Log.i(TAG, "landscape insets ${WebShell.Last.insets}")
        shot("landscape")
        sh("settings put system user_rotation 0")
        waitUntil(10_000) { device.displayRotation == 0 }
        waitUntil(10_000) { applied() }
        Thread.sleep(2_000)

        sh("cmd uimode night yes")
        assertTrue("bar icons did not turn light in dark mode", waitUntil(10_000) { WebShell.Last.lightBars == false })
        Thread.sleep(3_000)
        shot("dark")
        sh("cmd uimode night no")
        Log.i(TAG, "PASS insets: portrait $portrait")
    }

    companion object {
        const val TAG = "shadow-m2"
        const val SHOTS = "/data/local/tmp/shadow-m2"
    }
}
