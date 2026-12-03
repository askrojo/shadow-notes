package app.shadow.notepad

import android.content.Context
import android.content.Intent
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.By
import app.shadow.android.FolderGrant
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Test
import org.junit.runner.RunWith
import java.util.regex.Pattern

/**
 * Plan M7's last check: with the grant revoked, the sheet shows the error and
 * writes nothing. verify.sh runs it on its own, after M7ShareTest and the adb
 * share, on the same install (the folder still granted until this lets it go).
 */
@RunWith(AndroidJUnit4::class)
class M7RevokedGrantTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)
    private val ctx: Context = instrumentation.targetContext
    private val label = InstrumentationRegistry.getArguments().getString("device") ?: "phone"
    private val root = "/sdcard/Documents/Shadow"

    private fun sh(cmd: String): String {
        val pfd = instrumentation.uiAutomation.executeShellCommand(cmd)
        return android.os.ParcelFileDescriptor.AutoCloseInputStream(pfd).use { it.readBytes().toString(Charsets.UTF_8) }
    }

    /** Everything under the notes folder, hidden folders too, with sizes. */
    private fun everything(): String = sh("find $root -exec stat -c '%n %s' {} +").lines().sorted().joinToString("\n")

    @Test
    fun revokedGrantShowsTheErrorAndWritesNothing() {
        assertEquals("the folder should still be granted before this test", FolderGrant.State.OK, FolderGrant.state(ctx))
        FolderGrant.release(ctx)
        assertEquals("the grant is still there after releasePersistableUriPermission", FolderGrant.State.LOST, FolderGrant.state(ctx))
        Log.i(TAG, "grant released (releasePersistableUriPermission)")
        val before = everything()
        ctx.startActivity(
            Intent(ctx, ShareActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .setAction(Intent.ACTION_SEND).setType("text/plain")
                .putExtra(Intent.EXTRA_TEXT, "\"Should not be saved\" https://example.com/revoked")
                .putExtra(Intent.EXTRA_SUBJECT, "Revoked")
        )
        val title = device.wait(androidx.test.uiautomator.Until.findObject(By.text("Choose a notes folder first")), 20_000)
        assertNotNull("the sheet did not say \"Choose a notes folder first\"", title)
        assertNotNull("no Open button", device.findObject(By.text("Open")))
        Thread.sleep(800)
        sh("mkdir -p $SHOTS")
        sh("screencap -p $SHOTS/$label-10-no-folder.png")
        Log.i(TAG, "screenshot $label-10-no-folder.png")
        Thread.sleep(2_000)
        val after = everything()
        assertEquals("something was written with the grant revoked", before, after)
        Log.i(TAG, "PASS revoked grant: the sheet shows \"Choose a notes folder first\" with Open, and the folder is unchanged (${before.lines().size} entries)")
        device.findObject(By.text(Pattern.compile("Not now")))?.click()
    }

    companion object {
        const val TAG = "shadow-m7"
        const val SHOTS = "/data/local/tmp/shadow-m7"
    }
}
