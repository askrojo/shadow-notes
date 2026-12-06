package app.shadow.notepad

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.net.Uri
import android.os.Handler
import android.provider.DocumentsContract
import android.os.Looper
import android.os.StrictMode
import android.os.SystemClock
import android.util.Log
import androidx.core.content.FileProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Configurator
import androidx.test.uiautomator.BySelector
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
import java.io.File
import java.io.RandomAccessFile
import java.util.Calendar
import java.util.TimeZone
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import java.util.regex.Pattern

/**
 * Plan milestone M7 (the share sheet) on a device or emulator, in order. The plan's
 * own checks run in verify.sh (the adb share, MainActivity not started, no ANR,
 * the revoked grant in M7RevokedGrantTest); this drives the sheet itself, for the
 * screenshots and to show each state works:
 *
 * 1. Fresh install: pick Documents/Shadow.
 * 2. A shared link: "Saved to Inbox", the note is in Inbox; Undo removes it.
 * 3. A highlight, Open: the app opens on that note. A second highlight from the
 *    same page goes into the same note.
 * 4. Two pictures (SEND_MULTIPLE): copied into Attachments/YYYY-MM/ and linked from
 *    one note. The sheet in dark mode and in landscape.
 * 5. A 200 MB video: copied off the main thread (the main thread's longest stall
 *    is measured), byte for byte.
 *
 * 7. Files from the app's own storage (a file:// path, its own FileProvider) are
 *    refused: only files another app provides are copied.
 * 8. The folder chip: a shared picture moved from Inbox to Work, then through All
 *    folders (search) to Work/Clients; its picture link is fixed for the depth, and
 *    Open opens it there.
 * 9. The same page shared again goes into its note in Work/Clients (not a second
 *    note in Inbox); moved to Inbox and undone, it is back in Work/Clients as it was.
 * 9b. (Not "test10": the runner sorts names, so test10 would run straight after
 *    test1.) Closing the sheet while picking leaves the note in Inbox; a folder deleted
 *    while the list is up is reported and the note stays put. Dark mode list.
 *
 * Shared files come from Android's external storage provider (a hidden folder in
 * the granted tree), as another app's would.
 * Screenshots go to /data/local/tmp/shadow-m7/ (verify.sh pulls them).
 */
@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class M7ShareTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)
    private val ctx: Context = instrumentation.targetContext
    private val label = InstrumentationRegistry.getArguments().getString("device") ?: "phone"
    private val docsui = By.pkg(Pattern.compile(".*documentsui.*"))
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
            Thread.sleep(150)
        }
        shot("missing-${what.replace(Regex("[^A-Za-z0-9]+"), "-")}")
        val windows = instrumentation.uiAutomation.windows.joinToString { "${it.title}" }
        fail("not on screen: $what (windows: $windows; in front: ${resumed()})")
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

    private fun resumed(): String =
        sh("dumpsys activity activities").lines()
            .firstOrNull { it.contains("topResumedActivity") || it.contains("mResumedActivity") || it.contains("ResumedActivity:") }
            ?.trim() ?: ""

    /** Every file under the notes folder (not Trash or in-flight saves), sorted. */
    private fun files(): List<String> =
        sh("find $root -type f").lines().map { it.trim().removePrefix("$root/") }
            .filter { it.isNotEmpty() && !it.startsWith(".trash") && !it.startsWith(".shadow-tmp") && !it.startsWith(SHARED) }.sorted()

    // Through the granted folder: the test's shell commands get no shell, so a name
    // with a space can't be quoted for them.
    private fun doc(path: String): Uri =
        DocumentsContract.buildDocumentUriUsingTree(FolderGrant.tree(ctx)!!, "primary:Documents/Shadow" + if (path.isEmpty()) "" else "/$path")

    private fun read(path: String): String = try {
        ctx.contentResolver.openInputStream(doc(path))!!.use { it.readBytes().toString(Charsets.UTF_8) }
    } catch (e: Exception) {
        ""
    }

    private fun size(path: String): Long =
        ctx.contentResolver.query(doc(path), arrayOf(DocumentsContract.Document.COLUMN_SIZE), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getLong(0) else -1L
        } ?: -1L

    private fun month(): String {
        val c = Calendar.getInstance(TimeZone.getTimeZone("UTC"))
        return "%04d-%02d".format(c.get(Calendar.YEAR), c.get(Calendar.MONTH) + 1)
    }

    private fun share(build: Intent.() -> Unit) {
        val i = Intent(ctx, ShareActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_MULTIPLE_TASK)
        i.build()
        // The test's app is in the background between shares, and Android starts a
        // background app's activity behind the launcher. Another app sharing is in
        // front, so the test borrows the shell's right to start activities from the
        // background (as `adb shell am start` does).
        val ua = instrumentation.uiAutomation
        ua.adoptShellPermissionIdentity("android.permission.START_ACTIVITIES_FROM_BACKGROUND")
        try {
            ctx.startActivity(i)
        } finally {
            ua.dropShellPermissionIdentity()
        }
    }

    private fun shareText(text: String, subject: String) = share {
        action = Intent.ACTION_SEND
        type = "text/plain"
        putExtra(Intent.EXTRA_TEXT, text)
        putExtra(Intent.EXTRA_SUBJECT, subject)
    }

    /**
     * A file as another app would hand it over: a content:// link from another app's
     * provider (Android's external storage provider), not this app's own, which the
     * share sheet refuses. It sits in a hidden folder of the granted tree.
     */
    private fun provided(file: File): Uri {
        val r = ctx.contentResolver
        val dir = doc(SHARED)
        // A missing document throws here (FileNotFoundException over the binder) rather than returning nothing.
        val there = try {
            r.query(dir, arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID), null, null, null)?.use { it.moveToFirst() } ?: false
        } catch (e: Exception) {
            false
        }
        if (!there) DocumentsContract.createDocument(r, doc(""), DocumentsContract.Document.MIME_TYPE_DIR, SHARED)
        try {
            DocumentsContract.deleteDocument(r, doc("$SHARED/${file.name}"))
        } catch (e: Exception) {
            // Not there yet.
        }
        val mime = android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: "application/octet-stream"
        val uri = DocumentsContract.createDocument(r, dir, mime, file.name)!!
        r.openOutputStream(uri)!!.use { out -> file.inputStream().use { it.copyTo(out, 1 shl 20) } }
        return uri
    }

    /** A file in the app's own cache, through the app's own FileProvider. */
    private fun ownProvided(file: File): Uri = FileProvider.getUriForFile(ctx, "${ctx.packageName}.fileprovider", file)

    private fun picture(name: String, color: Int): File {
        val dir = File(ctx.cacheDir, "m7").apply { mkdirs() }
        val f = File(dir, name)
        val bmp = Bitmap.createBitmap(480, 320, Bitmap.Config.ARGB_8888)
        Canvas(bmp).drawColor(color)
        f.outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
        return f
    }

    private fun waitSaved(what: String, timeout: Long = 20_000) {
        waitFor("Saved to Inbox after $what", text("saved to inbox"), text("already in .+"), timeout = timeout)
        Thread.sleep(400)
    }

    /** Tests 2 to 4 hold the sheet open (see [ShareActivity.closeAfterMs]) and close it
     *  with Back; test 5 leaves the 6 s countdown on and checks the sheet closes itself. */
    private fun waitSheetGone(byItself: Boolean = false) {
        val sheet = text("saved to .+|added to .+|moved to .+|already in .+|removed")
        if (!byItself && device.hasObject(sheet)) device.pressBack()
        assertTrue("the sheet did not close", device.wait(Until.gone(sheet), 12_000))
        Thread.sleep(300)
    }

    /** Long enough for the slowest emulator to get through a test's checks. */
    private fun holdSheet() { ShareActivity.closeAfterMs = 120_000 }

    // The sheet's countdown bar and the copy's progress bar move every 50 to 100 ms, so
    // the screen is never idle while a sheet is up, and each UiAutomator lookup would
    // first wait out its 10 s idle timeout.
    @Before
    fun shortIdleWait() {
        Configurator.getInstance().waitForIdleTimeout = 300
    }

    @Test
    fun test1_pickFolder() {
        sh("settings put system accelerometer_rotation 0")
        sh("settings put system user_rotation 0")
        sh("cmd uimode night no")
        sh("rm -rf $SHOTS")
        assertEquals("not a fresh install: a folder is already picked", FolderGrant.State.NONE, FolderGrant.state(ctx))
        ctx.startActivity(
            Intent(ctx, AccessActivity::class.java).setAction(Intent.ACTION_MAIN)
                .addCategory(Intent.CATEGORY_LAUNCHER).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        )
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
        assertTrue("Home did not open", waitUntil(40_000) { resumed().contains("MainActivity") })
        // No Home press here: after one, Android holds back activity starts from apps
        // for about 5 s (seen on API 30), which would swallow the next share.
        Thread.sleep(2_000)
        Log.i(TAG, "PASS picked Documents/Shadow (${files().size} files)")
    }

    @Test
    fun test2_sharedLinkThenUndo() {
        holdSheet()
        val before = files()
        shareText("https://youtube.com/watch?v=undo", "Undo me")
        waitSaved("a shared link")
        val note = "Inbox/Undo me.md"
        assertTrue("$note was not written (files: ${files()})", waitUntil(5_000) { note in files() })
        assertTrue("the note doesn't hold the link: ${read(note)}", read(note).contains("Source: [https://youtube.com/watch?v=undo]"))
        assertTrue("the video's link is not on a line of its own (the player): ${read(note)}", read(note).startsWith("https://youtube.com/watch?v=undo\n\nSource:"))
        waitFor("the note's name on the sheet", By.text("Undo me"))
        waitFor("what was saved", text("youtube\\.com · link and title"))
        shot("1-saved")
        Log.i(TAG, "PASS a shared link: Saved to Inbox, $note written (${read(note).trim()})")
        waitFor("Undo", By.text("Undo")).click()
        waitFor("Removed", text("removed"))
        shot("2-undone")
        assertTrue("Undo left $note behind", waitUntil(5_000) { files() == before })
        Log.i(TAG, "PASS Undo: $note removed, the folder is as it was")
        waitSheetGone()
    }

    @Test
    fun test3_highlightOpenThenSamePage() {
        holdSheet()
        shareText("“Quiet tools last longer than loud ones.” https://example.com/quiet-tools#:~:text=Quiet", "Quiet tools")
        waitSaved("a highlight")
        val note = "Inbox/Quiet tools.md"
        assertTrue("$note was not written", waitUntil(5_000) { note in files() })
        waitFor("highlight and link", text("example\\.com · highlight and link"))
        shot("3-highlight")
        WebShell.Last.ui = null
        waitFor("Open", By.text("Open")).click()
        assertTrue("Open did not open the app (in front: ${resumed()})", waitUntil(40_000) { resumed().contains("MainActivity") })
        if (!waitUntil(40_000) { WebShell.Last.ui?.optString("open") == note }) {
            shot("failed-open")
            fail("the app did not open $note (ui: ${WebShell.Last.ui})")
        }
        Thread.sleep(1_500)
        shot("4-opened")
        Log.i(TAG, "PASS Open: the app shows $note")

        // A second highlight from the same page, shared over the app: the same note.
        shareText("\"Second highlight\"\nhttps://example.com/quiet-tools?utm_source=share#:~:text=Second", "Quiet tools")
        // It went into the earlier note, and the sheet says so.
        waitFor("Added to Inbox after a second highlight", text("added to inbox"), timeout = 20_000)
        assertTrue("no line saying it went into the earlier note", device.hasObject(text(".*added to your note from this page")))
        Thread.sleep(400)
        val text = read(note)
        assertTrue("the second highlight is not in $note: $text", text.contains("Quiet tools last longer") && text.contains("---\n\nSecond highlight"))
        assertEquals("a second note was made", 1, files().count { it.startsWith("Inbox/Quiet tools") })
        Log.i(TAG, "PASS same page, same note: $note holds both highlights")
        waitSheetGone()
    }

    @Test
    fun test4_picturesDarkAndLandscape() {
        holdSheet()
        val a = picture("Red square.png", Color.rgb(227, 66, 52))
        val b = picture("Blue square.png", Color.rgb(52, 120, 227))
        share {
            action = Intent.ACTION_SEND_MULTIPLE
            type = "image/png"
            val uris = arrayListOf(provided(a), provided(b))
            putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
            clipData = ClipData.newRawUri("", uris[0]).apply { addItem(ClipData.Item(uris[1])) }
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        waitSaved("two pictures")
        waitFor("2 pictures", text("2 pictures"))
        shot("5-pictures")
        val dir = "Attachments/${month()}"
        val got = files()
        assertTrue("the pictures are not in $dir: $got", "$dir/Red square.png" in got && "$dir/Blue square.png" in got)
        val note = got.firstOrNull { it.startsWith("Inbox/") && read(it).contains("Red square") }
            ?: run { fail("no Inbox note links the pictures: $got"); "" }
        val text = read(note)
        assertTrue("the note's links: $text", text.contains("![Red square](<../$dir/Red square.png>)") && text.contains("![Blue square](<../$dir/Blue square.png>)"))
        assertEquals("a picture changed on the way", a.length(), size("$dir/Red square.png"))
        Log.i(TAG, "PASS two pictures (SEND_MULTIPLE) in $dir, linked from $note")
        waitSheetGone()

        sh("cmd uimode night yes")
        Thread.sleep(1_500)
        shareText("Dark mode check", "")
        waitSaved("dark mode")
        shot("6-dark")
        waitSheetGone()
        sh("cmd uimode night no")
        Thread.sleep(1_000)

        sh("settings put system user_rotation 1")
        Thread.sleep(1_500)
        shareText("Landscape check https://example.com/landscape", "Landscape check")
        waitSaved("landscape")
        shot("7-landscape")
        waitSheetGone()
        sh("settings put system user_rotation 0")
        Thread.sleep(1_000)
        Log.i(TAG, "PASS screenshots: dark and landscape")
    }

    @Test
    fun test5_bigVideoOffTheMainThread() {
        holdSheet()
        val dir = File(ctx.cacheDir, "m7").apply { mkdirs() }
        val big = File(dir, "Big video.mp4")
        // 200 MB with something in every block, so the copy is real work.
        RandomAccessFile(big, "rw").use { f ->
            f.setLength(0)
            val block = ByteArray(1 shl 20) { (it * 31 + 7).toByte() }
            repeat(200) { i -> block[0] = i.toByte(); f.write(block) }
        }
        assertEquals(200L * 1024 * 1024, big.length())
        // How late the main thread runs a tick posted every 50 ms while the copy goes on.
        val main = Handler(Looper.getMainLooper())
        val running = AtomicBoolean(true)
        val worstMs = AtomicLong(0)
        val watcher = Thread {
            while (running.get()) {
                val posted = SystemClock.uptimeMillis()
                val done = java.util.concurrent.CountDownLatch(1)
                main.post { worstMs.accumulateAndGet(SystemClock.uptimeMillis() - posted) { x, y -> maxOf(x, y) }; done.countDown() }
                done.await()
                Thread.sleep(50)
            }
        }.apply { start() }
        val started = SystemClock.elapsedRealtime()
        share {
            action = Intent.ACTION_SEND
            type = "video/mp4"
            val uri = provided(big)
            putExtra(Intent.EXTRA_STREAM, uri)
            clipData = ClipData.newRawUri("", uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        waitFor("Saving…", text("saving…|saved to inbox"), timeout = 60_000)
        if (device.hasObject(text("saving…"))) {
            device.wait(Until.hasObject(text("[0-9]+ MB of 200 MB")), 10_000)
            shot("8-saving-video")
        }
        waitSaved("a 200 MB video", timeout = 180_000)
        val ms = SystemClock.elapsedRealtime() - started
        running.set(false)
        watcher.join()
        val worst = worstMs.get()
        waitFor("video", text("^video$"))
        shot("9-video-saved")
        val path = "Attachments/${month()}/Big video.mp4"
        assertEquals("the copy's size", 200L * 1024 * 1024, size(path))
        val note = files().firstOrNull { it.startsWith("Inbox/") && read(it).contains("Big video") }
        assertTrue("no Inbox note links the video", note != null)
        Log.i(TAG, "big video: copied 200 MB in $ms ms; the main thread's longest stall was $worst ms")
        assertTrue("the main thread stalled $worst ms during the copy", worst < 2_000)
        Log.i(TAG, "PASS 200 MB video copied to $path off the main thread ($ms ms, longest main-thread stall $worst ms), linked from $note")
        waitSheetGone()
        big.delete()
        DocumentsContract.deleteDocument(ctx.contentResolver, doc(path))
        DocumentsContract.deleteDocument(ctx.contentResolver, doc("$SHARED/Big video.mp4"))
    }

    @Test
    fun test6_sheetClosesByItself() {
        ShareActivity.closeAfterMs = ShareActivity.CLOSE_AFTER_MS
        shareText("Closes by itself https://example.com/closes", "Closes by itself")
        waitSaved("a link, with the 6 s countdown on")
        val shown = SystemClock.elapsedRealtime()
        waitSheetGone(byItself = true)
        Log.i(TAG, "PASS the saved sheet closed by itself (${SystemClock.elapsedRealtime() - shown} ms after the test saw it)")
    }

    @Test
    fun test7_refusesTheAppsOwnFiles() {
        holdSheet()
        // A private file of the app's, as the sync key is.
        val secret = File(ctx.filesDir, "m7-private.txt").apply { writeText("not for the notes folder") }
        val cached = File(File(ctx.cacheDir, "m7").apply { mkdirs() }, "m7-cached.txt").apply { writeText("not either") }
        // A harmful app turns off Android's file:// check in its own process; so does this test.
        val policy = StrictMode.getVmPolicy()
        StrictMode.setVmPolicy(StrictMode.VmPolicy.Builder().build())
        // Not "logcat -c": verify.sh reads every test's PASS line from logcat afterwards.
        // logcat -T takes seconds since 1970 too (the shell call has no quoting for a date).
        val since = System.currentTimeMillis().let { "%d.%03d".format(it / 1000 - 1, it % 1000) }
        try {
            share {
                action = Intent.ACTION_SEND_MULTIPLE
                type = "*/*"
                val uris = arrayListOf(Uri.fromFile(secret), ownProvided(cached))
                putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
                putExtra(Intent.EXTRA_TEXT, "Refused files https://example.com/refused")
                putExtra(Intent.EXTRA_SUBJECT, "Refused files")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            waitSaved("a link with two of the app's own files")
        } finally {
            StrictMode.setVmPolicy(policy)
        }
        val got = files()
        assertTrue("an app-private file was copied: $got", got.none { it.contains("m7-private") || it.contains("m7-cached") })
        val note = got.firstOrNull { it.startsWith("Inbox/Refused files") } ?: run { fail("the link was not saved: $got"); "" }
        assertTrue("the note links a refused file: ${read(note)}", !read(note).contains("m7-"))
        val log = sh("logcat -d -T $since -s shadow-share:W")
        assertTrue("no refusal logged: $log", log.contains("refused a file link") && log.contains("refused a file from this app's own storage"))
        Log.i(TAG, "PASS refused the app's own files: a file:// path and the app's FileProvider; only the link was saved ($note)")
        waitSheetGone()
        secret.delete()
        cached.delete()
    }

    /** A folder in the notes folder, made as the app (or a computer) would. */
    private fun mkdir(path: String) {
        val (parent, name) = if (path.contains('/')) path.substringBeforeLast('/') to path.substringAfterLast('/') else "" to path
        // A missing document throws rather than returning nothing (see provided()).
        val there = try {
            ctx.contentResolver.query(doc(path), arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID), null, null, null)?.use { it.moveToFirst() } ?: false
        } catch (e: Exception) {
            false
        }
        if (!there) DocumentsContract.createDocument(ctx.contentResolver, doc(parent), DocumentsContract.Document.MIME_TYPE_DIR, name)
    }

    private fun chip(folder: String) = waitFor("the $folder chip", text("^" + Pattern.quote(folder) + "\\s+▾$"))

    @Test
    fun test8_folderChipMovesTheNote() {
        holdSheet()
        mkdir("Work")
        mkdir("Work/Clients")
        val pic = picture("Green square.png", Color.rgb(46, 158, 91))
        share {
            action = Intent.ACTION_SEND
            type = "image/png"
            val uri = provided(pic)
            putExtra(Intent.EXTRA_STREAM, uri)
            putExtra(Intent.EXTRA_TEXT, "Field notes https://example.com/field-notes")
            putExtra(Intent.EXTRA_SUBJECT, "Field notes")
            clipData = ClipData.newRawUri("", uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        waitSaved("a picture and a link")
        val inbox = "Inbox/Field notes.md"
        assertTrue("$inbox was not written", waitUntil(5_000) { inbox in files() })
        shot("8-folder-chip")
        chip("Inbox").click()
        waitFor("Work in the list", By.text("Work")).also { shot("9-folder-list") }.click()
        waitFor("Moved to Work", text("moved to work"))
        val work = "Work/Field notes.md"
        assertTrue("the note did not move to $work: ${files()}", waitUntil(5_000) { work in files() && inbox !in files() })
        val dir = "Attachments/${month()}"
        assertTrue("the link changed at the same depth: ${read(work)}", read(work).contains("![Green square](<../$dir/Green square.png>)"))
        Log.i(TAG, "PASS chip: moved $inbox to $work")

        chip("Work").click()
        waitFor("All folders", text("all folders")).click()
        val search = waitFor("the search box", By.clazz("android.widget.EditText"))
        search.text = "clie"
        waitFor("Work / Clients", By.text("Work / Clients"))
        shot("10-all-folders")
        device.findObject(By.text("Work / Clients")).click()
        waitFor("Moved to Work / Clients", text("moved to work / clients"))
        val deep = "Work/Clients/Field notes.md"
        assertTrue("the note did not move to $deep: ${files()}", waitUntil(5_000) { deep in files() && work !in files() })
        assertTrue("the picture link was not fixed: ${read(deep)}", read(deep).contains("![Green square](<../../$dir/Green square.png>)"))
        shot("11-moved")
        Log.i(TAG, "PASS All folders search: moved to $deep, link now ../../$dir")

        WebShell.Last.ui = null
        waitFor("Open", By.text("Open")).click()
        assertTrue("Open did not open the app (in front: ${resumed()})", waitUntil(40_000) { resumed().contains("MainActivity") })
        if (!waitUntil(40_000) { WebShell.Last.ui?.optString("open") == deep }) {
            shot("failed-open-moved")
            fail("the app did not open $deep (ui: ${WebShell.Last.ui})")
        }
        Thread.sleep(1_000)
        Log.i(TAG, "PASS Open after a move: the app shows $deep")
    }

    @Test
    fun test9_samePageFindsTheMovedNoteAndUndoPutsItBack() {
        holdSheet()
        val deep = "Work/Clients/Field notes.md"
        val before = read(deep)
        assertTrue("test 8 left no $deep", before.isNotEmpty())
        shareText("\"A second look\"\nhttps://example.com/field-notes#:~:text=A%20second", "Field notes")
        waitFor("Added to Work / Clients", text("added to work / clients"))
        assertTrue("no line saying it went into the earlier note", device.hasObject(text(".*added to your note from this page")))
        shot("12-added-to")
        val text = read(deep)
        assertTrue("the second share is not in $deep: $text", text.contains("A second look"))
        assertTrue("a second note was made in Inbox: ${files()}", files().none { it.startsWith("Inbox/Field notes") })
        chip("Work / Clients").click()
        waitFor("Inbox in the list", By.text("Inbox")).click()
        waitFor("Moved to Inbox", text("moved to inbox"))
        assertTrue("not moved to Inbox: ${files()}", waitUntil(5_000) { "Inbox/Field notes.md" in files() })
        waitFor("Undo", By.text("Undo")).click()
        waitFor("Removed", text("removed"))
        assertTrue("Undo did not put it back in Work/Clients: ${files()}", waitUntil(5_000) { deep in files() && "Inbox/Field notes.md" !in files() })
        assertEquals("Undo did not restore the text", before, read(deep))
        Log.i(TAG, "PASS same page found in Work/Clients; moved and undone, it is back as it was")
        waitSheetGone()
    }

    @Test
    fun test9b_closingWhilePickingAndAFolderThatWent() {
        holdSheet()
        shareText("Left alone https://example.com/left-alone", "Left alone")
        waitSaved("a link")
        chip("Inbox").click()
        waitFor("Work in the list", By.text("Work"))
        device.pressBack()
        assertTrue("the sheet did not close", device.wait(Until.gone(text("saved to .+")), 12_000))
        assertTrue("the note left Inbox: ${files()}", "Inbox/Left alone.md" in files())
        Log.i(TAG, "PASS closed while picking: the note stays in Inbox")

        mkdir("Temp")
        sh("cmd uimode night yes")
        Thread.sleep(1_500)
        shareText("Gone folder https://example.com/gone-folder", "Gone folder")
        waitSaved("a link")
        chip("Inbox").click()
        waitFor("Temp in the list", By.text("Temp"))
        shot("12-folder-list-dark")
        DocumentsContract.deleteDocument(ctx.contentResolver, doc("Temp"))
        device.findObject(By.text("Temp")).click()
        waitFor("the folder is gone", text("that folder is gone.*"))
        shot("13-folder-gone")
        assertTrue("the note left Inbox: ${files()}", "Inbox/Gone folder.md" in files())
        Log.i(TAG, "PASS a folder deleted meanwhile: reported, the note stays in Inbox")
        waitSheetGone()
        sh("cmd uimode night no")
        Thread.sleep(1_000)
    }

    companion object {
        const val TAG = "shadow-m7"
        /** The hidden folder the test's "other app" shares files from (sync and the app skip hidden names). */
        const val SHARED = ".m7-share"
        const val SHOTS = "/data/local/tmp/shadow-m7"
    }
}
