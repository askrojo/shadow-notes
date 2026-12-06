package app.shadow.notepad

import android.content.ContentResolver
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.OpenableColumns
import android.util.Log
import android.view.LayoutInflater
import android.text.Editable
import android.text.TextWatcher
import android.util.TypedValue
import android.view.View
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.LinearLayout
import android.webkit.MimeTypeMap
import android.widget.ImageView
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import app.shadow.android.FolderGrant
import app.shadow.android.SafBridge
import app.shadow.android.SafNative
import com.google.android.material.bottomsheet.BottomSheetBehavior
import com.google.android.material.bottomsheet.BottomSheetDialog
import com.google.android.material.button.MaterialButton
import com.google.android.material.progressindicator.CircularProgressIndicator
import com.google.android.material.progressindicator.LinearProgressIndicator
import androidx.core.widget.NestedScrollView
import org.json.JSONArray
import org.json.JSONObject
import java.util.TimeZone

/**
 * Android's Share menu (plan M7): a bottom sheet over the app that shared, never
 * the app's main screen. Text, links, pictures and videos (SEND and SEND_MULTIPLE)
 * go into Inbox; files are copied into Attachments/YYYY-MM/ (Rohit's call in M5)
 * on a worker thread, streaming, so a 200 MB video doesn't hold up the screen.
 * When the sharing app gives no title (Chrome's highlight shares don't), the page
 * is fetched once for its own title (Rohit's call, Dec 2026); offline or blocked,
 * the note is named after the first words instead. Nothing else is fetched.
 *
 * The saved sheet has a folder chip ("Inbox ▾"): tapping it lists Inbox, the five
 * folders with the newest notes and "All folders" (searchable); picking one moves
 * the note there at once (shadow-core share::move_saved, which fixes its picture
 * links). The note is saved before anything is picked, so closing the sheet at
 * any point keeps it wherever it is (Rohit's call, Dec 2026: Inbox by default,
 * the last folder is not remembered).
 *
 * States: saving (with how far a big copy is), saved (Undo and Open, and a bar
 * that runs down before the sheet closes itself), and two errors: no usable notes
 * folder ("Choose a notes folder first", with Open; nothing is written, plan C3)
 * and anything that failed.
 *
 * The writing itself is shadow-core `share` through SafStorage (shadow-android
 * src/share.rs).
 */
class ShareActivity : ComponentActivity() {
    private lateinit var sheet: BottomSheetDialog
    private lateinit var view: View
    private val main = Handler(Looper.getMainLooper())

    /** What shareSave answered, and the files this share copied in (for Undo). */
    private var saved: JSONObject? = null
    private val copied = ArrayList<String>()
    @Volatile private var busy = false
    private var countdown: Runnable? = null
    /** The folders shareFolders listed (read once, when the chip is first tapped). */
    private var folders: List<Pair<String, Int>>? = null
    private var tree: String? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        // Brought back after Android closed the app: this share was already handled.
        if (savedInstanceState != null) {
            finish()
            return
        }
        val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString() ?: ""
        val subject = intent.getStringExtra(Intent.EXTRA_SUBJECT) ?: intent.getStringExtra(Intent.EXTRA_TITLE) ?: ""
        val uris = streams(intent)
        Log.i(TAG, "share: ${intent.action} ${intent.type}, ${text.length} chars of text, ${uris.size} file(s)")
        if (text.isBlank() && uris.isEmpty()) {
            finish()
            return
        }

        view = LayoutInflater.from(this).inflate(R.layout.share_sheet, null)
        sheet = BottomSheetDialog(this, R.style.ShareSheet).apply {
            setContentView(view)
            behavior.state = BottomSheetBehavior.STATE_EXPANDED
            behavior.skipCollapsed = true
            setOnDismissListener { finish() }
        }

        // Plan C3: the grant and the folder are checked before anything is written.
        val tree = if (FolderGrant.state(this) == FolderGrant.State.OK) FolderGrant.tree(this) else null
        if (tree == null) {
            Log.i(TAG, "no notes folder (${FolderGrant.state(this)}): showed the error, wrote nothing")
            showNoFolder()
            sheet.show()
            return
        }
        try {
            SafNative.start(this)
        } catch (e: Throwable) {
            Log.e(TAG, "storage bridge did not start", e)
            showFailed(e.message ?: e.toString())
            sheet.show()
            return
        }
        showSaving(uris.isNotEmpty())
        sheet.show()
        busy = true
        val started = SystemClock.elapsedRealtime()
        this.tree = tree.toString()
        Thread({ save(tree.toString(), text, subject, uris, started) }, "shadow-share").start()
    }

    override fun onDestroy() {
        countdown?.let { main.removeCallbacks(it) }
        if (::sheet.isInitialized && sheet.isShowing) {
            sheet.setOnDismissListener(null)
            sheet.dismiss()
        }
        super.onDestroy()
    }

    // ---- The work, off the main thread ----

    private class Picked(val uri: Uri, val name: String, val size: Long, val mime: String, val kind: String)

    private fun save(tree: String, text: String, subject: String, uris: List<Uri>, started: Long) {
        val files = JSONArray()
        val skipped = ArrayList<String>()
        try {
            val picked = uris.mapNotNull { describe(it) }
            val total = picked.sumOf { maxOf(it.size, 0L) }
            var done = 0L
            for (p in picked) {
                if (p.size > MAX_FILE_BYTES) {
                    skipped.add(getString(R.string.share_too_big, p.name))
                    continue
                }
                val slot = JSONObject(SafNative.shareSlot(tree, p.name))
                if (slot.has("error")) throw IllegalStateException(slot.getString("error"))
                val path = slot.getString("path")
                synchronized(copied) { copied.add(path) }
                val base = done
                val wrote = copy(tree, p, path) { n -> progress(base + n, total) }
                done += wrote
                Log.i(TAG, "copied ${p.name} (${p.mime}, $wrote bytes) to $path")
                files.put(JSONObject().put("path", path).put("kind", p.kind))
            }
            if (text.isBlank() && files.length() == 0) throw IllegalStateException(skipped.firstOrNull() ?: getString(R.string.share_nothing))
            val offset = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000
            val html = if (wantsTitle(subject)) pageHead(pageUrl(text)) else ""
            val req = JSONObject().put("text", text).put("subject", subject).put("html", html).put("offset", offset).put("files", files)
            val res = JSONObject(SafNative.shareSave(tree, req.toString()))
            if (res.has("error")) throw IllegalStateException(res.getString("error"))
            val ms = SystemClock.elapsedRealtime() - started
            Log.i(TAG, "saved ${res.optString("note")} created=${res.optBoolean("created")} added=${res.optInt("added")} files=${files.length()} in $ms ms")
            runOnUiThread {
                busy = false
                saved = res
                if (!isFinishing) showSaved(res, files, text, subject, skipped)
            }
        } catch (e: Throwable) {
            Log.e(TAG, "share not saved", e)
            // Nothing half done stays behind.
            val paths = synchronized(copied) { ArrayList(copied) }
            if (paths.isNotEmpty()) {
                val undo = JSONObject().put("files", JSONArray(paths))
                Log.i(TAG, "removing what was copied: ${SafNative.shareUndo(tree, undo.toString())}")
            }
            runOnUiThread {
                busy = false
                if (!isFinishing) showFailed(e.message ?: e.toString())
            }
        }
    }

    /** The sharing app gave no title of its own: none, only a link, or Chrome's "Including link: ...". */
    private fun wantsTitle(subject: String): Boolean {
        val s = subject.trim().lowercase()
        return s.isEmpty() || s.startsWith("http://") || s.startsWith("https://") || s.startsWith("including link")
    }

    /** The shared page: the link at the end of the text, else Chrome's "Including link:" one. */
    private fun pageUrl(text: String): String {
        val links = Regex("https?://\\S+").findAll(text).map { it.value }.toList()
        val trimmed = text.trimEnd()
        val last = links.lastOrNull { trimmed.endsWith(it) }
        val lead = if (text.trimStart().lowercase().startsWith("including link:")) links.firstOrNull() else null
        return (last ?: lead ?: "").substringBefore("#")
    }

    /**
     * The start of the page's HTML, for its title: one GET, at most 4 s and 512 KB,
     * HTML only. Empty when offline, blocked, or anything else goes wrong.
     */
    private fun pageHead(url: String): String {
        if (!url.startsWith("https://") && !url.startsWith("http://")) return ""
        val started = SystemClock.elapsedRealtime()
        var conn: java.net.HttpURLConnection? = null
        return try {
            conn = (java.net.URL(url).openConnection() as java.net.HttpURLConnection).apply {
                connectTimeout = 2500
                readTimeout = 2500
                instanceFollowRedirects = true
                setRequestProperty("User-Agent", "Mozilla/5.0 (Linux; Android ${Build.VERSION.RELEASE}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome Mobile Safari/537.36")
                setRequestProperty("Accept", "text/html")
            }
            val type = conn.contentType ?: ""
            if (conn.responseCode !in 200..299 || !type.contains("html", ignoreCase = true)) {
                Log.i(TAG, "page title: ${conn.responseCode} $type, not used")
                return ""
            }
            val charset = Regex("charset=([\\w-]+)", RegexOption.IGNORE_CASE).find(type)?.groupValues?.get(1)
            val buf = java.io.ByteArrayOutputStream()
            conn.inputStream.use { inp ->
                val chunk = ByteArray(16 * 1024)
                while (buf.size() < 512 * 1024 && SystemClock.elapsedRealtime() - started < 4000) {
                    val r = inp.read(chunk)
                    if (r < 0) break
                    buf.write(chunk, 0, r)
                    // The title is in <head>; stop once it's over.
                    if (buf.size() > 4096 && buf.toString("ISO-8859-1").contains("</head>", ignoreCase = true)) break
                }
            }
            val cs = try { charset?.let { charset(it) } ?: Charsets.UTF_8 } catch (e: Exception) { Charsets.UTF_8 }
            val html = String(buf.toByteArray(), cs)
            Log.i(TAG, "page title: fetched ${buf.size()} bytes in ${SystemClock.elapsedRealtime() - started} ms")
            html
        } catch (e: Exception) {
            Log.i(TAG, "page title: not fetched (${e.javaClass.simpleName}), using the words")
            ""
        } finally {
            conn?.disconnect()
        }
    }

    private fun describe(uri: Uri): Picked? = try {
        var name: String? = null
        var size = -1L
        contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { c ->
            if (c.moveToFirst()) {
                if (!c.isNull(0)) name = c.getString(0)
                if (!c.isNull(1)) size = c.getLong(1)
            }
        }
        val mime = contentResolver.getType(uri) ?: intent.type?.takeIf { !it.endsWith("/*") } ?: "application/octet-stream"
        var n = name?.takeIf { it.isNotBlank() } ?: uri.lastPathSegment?.substringAfterLast('/')?.takeIf { it.isNotBlank() } ?: "Shared"
        if (!n.contains('.')) MimeTypeMap.getSingleton().getExtensionFromMimeType(mime)?.let { n = "$n.$it" }
        val kind = when {
            mime.startsWith("image/") -> "image"
            mime.startsWith("video/") -> "video"
            mime.startsWith("audio/") -> "audio"
            else -> "file"
        }
        Picked(uri, n, size, mime, kind)
    } catch (e: Exception) {
        Log.w(TAG, "can't read $uri", e)
        null
    }

    /** Streams one shared file into its slot. Returns the bytes written. */
    private fun copy(tree: String, p: Picked, path: String, onProgress: (Long) -> Unit): Long {
        var n = 0L
        val input = contentResolver.openInputStream(p.uri) ?: throw IllegalStateException(getString(R.string.share_unreadable, p.name))
        input.use { inp ->
            SafBridge.outputStream(tree, path).use { out ->
                val buf = ByteArray(1 shl 20)
                var last = 0L
                while (true) {
                    val r = inp.read(buf)
                    if (r < 0) break
                    n += r
                    if (n > MAX_FILE_BYTES) throw IllegalStateException(getString(R.string.share_too_big, p.name))
                    out.write(buf, 0, r)
                    val now = SystemClock.elapsedRealtime()
                    if (now - last > 100) {
                        last = now
                        onProgress(n)
                    }
                }
            }
        }
        onProgress(n)
        return n
    }

    private fun progress(done: Long, total: Long) {
        if (total <= 0) return
        val pct = ((done * 100) / total).toInt().coerceIn(0, 100)
        runOnUiThread {
            if (isFinishing) return@runOnUiThread
            view.findViewById<LinearProgressIndicator>(R.id.share_progress).setProgressCompat(pct, false)
            view.findViewById<TextView>(R.id.share_note_sub).text = getString(R.string.share_copying, mb(done), mb(total))
        }
    }

    private fun mb(bytes: Long) = if (bytes < 1024 * 1024) "${(bytes + 1023) / 1024} KB" else "${bytes / (1024 * 1024)} MB"

    // ---- The sheet's states ----

    private fun views() = object {
        val icon: ImageView = view.findViewById(R.id.share_icon)
        val iconBox: View = view.findViewById(R.id.share_icon_box)
        val spinner: CircularProgressIndicator = view.findViewById(R.id.share_spinner)
        val title: TextView = view.findViewById(R.id.share_title)
        val text: TextView = view.findViewById(R.id.share_text)
        val card: View = view.findViewById(R.id.share_card)
        val noteTitle: TextView = view.findViewById(R.id.share_note_title)
        val noteSub: TextView = view.findViewById(R.id.share_note_sub)
        val progress: LinearProgressIndicator = view.findViewById(R.id.share_progress)
        val buttons: View = view.findViewById(R.id.share_buttons)
        val left: MaterialButton = view.findViewById(R.id.share_undo)
        val right: MaterialButton = view.findViewById(R.id.share_open)
        val timer: LinearProgressIndicator = view.findViewById(R.id.share_timer)
        val folder: MaterialButton = view.findViewById(R.id.share_folder)
        val folders: View = view.findViewById(R.id.share_folders)
        val search: EditText = view.findViewById(R.id.share_folder_search)
        val scroll: NestedScrollView = view.findViewById(R.id.share_folder_scroll)
        val list: LinearLayout = view.findViewById(R.id.share_folder_list)
    }

    private fun showSaving(withFiles: Boolean) {
        val v = views()
        sheet.setCancelable(false)
        v.icon.visibility = View.GONE
        v.spinner.visibility = View.VISIBLE
        v.iconBox.setBackgroundResource(R.drawable.bg_share_icon_tile)
        v.title.setText(R.string.share_saving)
        v.text.visibility = View.GONE
        v.card.visibility = if (withFiles) View.VISIBLE else View.GONE
        v.noteTitle.setText(R.string.share_copying_title)
        v.noteSub.text = ""
        v.progress.setProgressCompat(0, false)
        v.progress.visibility = if (withFiles) View.VISIBLE else View.GONE
        v.buttons.visibility = View.GONE
        v.timer.visibility = View.GONE
        v.folder.visibility = View.GONE
        v.folders.visibility = View.GONE
    }

    private fun showSaved(res: JSONObject, files: JSONArray, text: String, subject: String, skipped: List<String>) {
        val v = views()
        sheet.setCancelable(true)
        v.spinner.visibility = View.GONE
        v.icon.visibility = View.VISIBLE
        v.icon.setImageResource(R.drawable.ic_share_check)
        v.iconBox.setBackgroundResource(R.drawable.bg_share_ok)
        val note = res.optString("note")
        val nothingNew = !res.optBoolean("created") && res.optInt("added") == 0
        showFolder(res)
        v.text.visibility = if (skipped.isEmpty()) View.GONE else View.VISIBLE
        v.text.text = skipped.joinToString("\n")
        v.card.visibility = View.VISIBLE
        v.noteTitle.text = note.substringAfterLast('/').removeSuffix(".md")
        val what = if (addedTo(res)) getString(R.string.share_added_sub) else what(res, files, text, subject)
        v.noteSub.text = listOf(res.optString("host"), what).filter { it.isNotEmpty() }.joinToString(" · ")
        v.progress.visibility = View.GONE
        v.buttons.visibility = View.VISIBLE
        v.left.visibility = if (nothingNew) View.GONE else View.VISIBLE
        v.left.setText(R.string.share_undo)
        v.left.setOnClickListener { undo() }
        v.right.setText(R.string.share_open)
        v.right.setOnClickListener { open(saved?.optString("note")) }
        v.folder.setOnClickListener { toggleFolders() }
        startCountdown()
    }

    // ---- The folder chip ----

    /** "Inbox", "Work / Clients"; the top of the notes folder has a name of its own. */
    private fun folderName(path: String) =
        if (path.isEmpty()) getString(R.string.share_top_folder) else path.split('/').joinToString(" / ")

    /** The title ("Saved to Work") and the chip for where the note is now. */
    private fun showFolder(res: JSONObject) {
        val v = views()
        val folder = res.optString("folder", res.optString("note").substringBeforeLast('/', ""))
        val name = folderName(folder)
        val nothingNew = !res.optBoolean("created") && res.optInt("added") == 0
        val title = when {
            res.optBoolean("moved") -> R.string.share_moved
            nothingNew -> R.string.share_already
            addedTo(res) -> R.string.share_added
            else -> R.string.share_saved
        }
        v.title.text = getString(title, name)
        v.noteTitle.text = res.optString("note").substringAfterLast('/').removeSuffix(".md")
        v.folder.text = getString(R.string.share_folder_chip, name)
        v.folder.contentDescription = getString(R.string.share_folder_desc, name)
        v.folder.visibility = View.VISIBLE
        v.folder.isEnabled = true
    }

    /** The share went into a note that was already there (an earlier share from the same page). */
    private fun addedTo(res: JSONObject) = !res.optBoolean("created") && res.optInt("added") > 0

    private fun toggleFolders() {
        val v = views()
        if (v.folders.visibility == View.VISIBLE) {
            closeFolders()
            startCountdown()
            return
        }
        // Picking takes as long as it takes: the sheet doesn't close meanwhile.
        stopCountdown()
        v.folders.visibility = View.VISIBLE
        v.search.visibility = View.GONE
        val known = folders
        if (known != null) {
            showFolderRows(known, all = false, query = "")
            return
        }
        v.list.removeAllViews()
        v.list.addView(row("…", null, enabled = false) {})
        val t = tree ?: return
        Thread({
            val out = try { JSONObject(SafNative.shareFolders(t)) } catch (e: Throwable) { JSONObject().put("error", e.toString()) }
            val got = out.optJSONArray("folders")?.let { a ->
                (0 until a.length()).map { a.getJSONObject(it).let { f -> f.getString("path") to f.optInt("notes") } }
            }
            Log.i(TAG, "folders: ${got?.size ?: out.optString("error")}")
            runOnUiThread {
                if (isFinishing || v.folders.visibility != View.VISIBLE) return@runOnUiThread
                if (got == null) {
                    closeFolders()
                    v.text.visibility = View.VISIBLE
                    v.text.text = getString(R.string.share_move_failed, out.optString("error"))
                    return@runOnUiThread
                }
                folders = got
                showFolderRows(got, all = false, query = "")
            }
        }, "shadow-share-folders").start()
    }

    private fun closeFolders() {
        val v = views()
        hideKeyboard(v.search)
        v.folders.visibility = View.GONE
        v.search.visibility = View.GONE
        v.search.setText("")
        v.card.visibility = View.VISIBLE
        v.buttons.visibility = View.VISIBLE
    }

    /**
     * The short list (Inbox, then the five folders with the newest notes, then "All
     * folders") or every folder, A to Z, matching what's typed in the search box.
     */
    private fun showFolderRows(list: List<Pair<String, Int>>, all: Boolean, query: String) {
        val v = views()
        val here = saved?.optString("folder") ?: ""
        v.list.removeAllViews()
        val shown = if (all) {
            val q = query.trim().lowercase()
            list.filter { q.isEmpty() || it.first.lowercase().contains(q) }.sortedBy { it.first.lowercase() }
        } else {
            val inbox = list.filter { it.first.equals("Inbox", ignoreCase = true) }
            val rest = list.filter { !it.first.equals("Inbox", ignoreCase = true) }
            // The folder the note is in (Work, if an earlier share went there) is always on the list.
            val recent = rest.take(5).toMutableList()
            if (here.isNotEmpty() && recent.none { it.first == here } && inbox.none { it.first == here }) {
                rest.find { it.first == here }?.let { recent.add(0, it) }
            }
            inbox + recent
        }
        for ((path, count) in shown) {
            val name = folderName(path)
            val isHere = path == here
            v.list.addView(row(name, count.toString(), enabled = !isHere, checked = isHere) { moveTo(path) }.apply {
                contentDescription = if (isHere) getString(R.string.share_folder_here, name) else name
            })
        }
        if (all && shown.isEmpty()) v.list.addView(row(getString(R.string.share_no_folders_found), null, enabled = false) {})
        // Always there, so search is one tap away however few folders there are.
        if (!all) {
            v.list.addView(row(getString(R.string.share_all_folders), "›", enabled = true) { showAllFolders() })
        }
        // The list scrolls inside the sheet: at most about 45% of the screen.
        val max = (resources.displayMetrics.heightPixels * 0.45).toInt()
        v.list.measure(View.MeasureSpec.makeMeasureSpec(if (v.scroll.width > 0) v.scroll.width else resources.displayMetrics.widthPixels, View.MeasureSpec.AT_MOST), View.MeasureSpec.UNSPECIFIED)
        v.scroll.layoutParams = v.scroll.layoutParams.apply { height = if (v.list.measuredHeight > max) max else LinearLayout.LayoutParams.WRAP_CONTENT }
    }

    private fun showAllFolders() {
        val v = views()
        val list = folders ?: return
        // Room for the list and the keyboard: the note card and buttons step aside.
        v.card.visibility = View.GONE
        v.buttons.visibility = View.GONE
        v.search.visibility = View.VISIBLE
        v.search.setText("")
        if (v.search.tag == null) {
            v.search.tag = "watching"
            v.search.addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
                override fun afterTextChanged(s: Editable?) {
                    if (v.search.visibility == View.VISIBLE) folders?.let { showFolderRows(it, all = true, query = s?.toString() ?: "") }
                }
            })
        }
        showFolderRows(list, all = true, query = "")
    }

    private fun hideKeyboard(field: View) {
        (getSystemService(INPUT_METHOD_SERVICE) as? InputMethodManager)?.hideSoftInputFromWindow(field.windowToken, 0)
    }

    /** One row of the folder list: the folder icon, the name, and a count or "›" at the end. */
    private fun row(label: String, end: String?, enabled: Boolean, checked: Boolean = false, onTap: () -> Unit): View {
        val dp = resources.displayMetrics.density
        val line = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = android.view.Gravity.CENTER_VERTICAL
            minimumHeight = (52 * dp).toInt()
            setPadding((4 * dp).toInt(), 0, (8 * dp).toInt(), 0)
            isClickable = enabled
            isFocusable = enabled
            val bg = TypedValue()
            theme.resolveAttribute(android.R.attr.selectableItemBackground, bg, true)
            if (enabled) setBackgroundResource(bg.resourceId)
            if (enabled) setOnClickListener { onTap() }
        }
        val icon = ImageView(this).apply {
            setImageResource(if (checked) R.drawable.ic_share_check else R.drawable.ic_onboard_folder)
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            layoutParams = LinearLayout.LayoutParams((22 * dp).toInt(), (22 * dp).toInt()).apply { marginEnd = (16 * dp).toInt() }
        }
        val name = TextView(this).apply {
            text = label
            setTextColor(getColor(if (enabled || checked) R.color.ink else R.color.muted))
            textSize = 17f
            if (checked) typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.MIDDLE
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
        line.addView(icon)
        line.addView(name)
        if (end != null) {
            line.addView(TextView(this).apply {
                text = end
                setTextColor(getColor(R.color.muted))
                textSize = 15f
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            })
        }
        return line
    }

    /** Moves the saved note into `folder` (shareMove), then shows where it is now. */
    private fun moveTo(folder: String) {
        val res = saved ?: return
        val t = tree ?: return
        if (busy) return
        busy = true
        val v = views()
        hideKeyboard(v.search)
        v.folder.isEnabled = false
        val from = res.optString("note")
        Thread({
            val req = JSONObject().put("note", from).put("folder", folder)
            val out = try { JSONObject(SafNative.shareMove(t, req.toString())) } catch (e: Throwable) { JSONObject().put("error", e.toString()) }
            Log.i(TAG, "move $from to $folder: $out")
            runOnUiThread {
                busy = false
                if (isFinishing) return@runOnUiThread
                closeFolders()
                if (out.has("error")) {
                    v.text.visibility = View.VISIBLE
                    v.text.text = if (out.optBoolean("gone")) getString(R.string.share_folder_gone, folderName(res.optString("folder")))
                                  else getString(R.string.share_move_failed, out.optString("error"))
                    // The list is read again next time: it was out of date.
                    folders = null
                } else {
                    // Undo puts an added-to note back where it was before the share.
                    if (!res.optBoolean("created") && !res.has("origin")) res.put("origin", from)
                    val was = res.optString("folder", from.substringBeforeLast('/', ""))
                    res.put("note", out.getString("note")).put("folder", folder).put("moved", true)
                    v.text.visibility = View.GONE
                    // The counts in the list follow the note.
                    folders = folders?.map { (path, n) ->
                        path to when (path) {
                            was -> maxOf(0, n - 1)
                            folder -> n + 1
                            else -> n
                        }
                    }
                }
                showFolder(res)
                startCountdown()
            }
        }, "shadow-share-move").start()
    }

    /** "link and title", "highlight and link", "2 pictures", "video", ... */
    private fun what(res: JSONObject, files: JSONArray, text: String, subject: String): String {
        val parts = ArrayList<String>()
        val words = res.optInt("added") - files.length() > 0 || res.optInt("skipped") > 0
        val link = res.optString("url").isNotEmpty()
        when {
            words && link -> parts.add(getString(R.string.share_what_highlight))
            words -> parts.add(getString(R.string.share_what_text))
            link && subject.isNotBlank() -> parts.add(getString(R.string.share_what_link_title))
            link -> parts.add(getString(R.string.share_what_link))
        }
        val kinds = (0 until files.length()).map { files.getJSONObject(it).optString("kind") }
        for ((kind, one, many) in listOf(
            Triple("image", R.string.share_what_picture, R.plurals.share_what_pictures),
            Triple("video", R.string.share_what_video, R.plurals.share_what_videos),
            Triple("audio", R.string.share_what_audio, R.plurals.share_what_audios),
            Triple("file", R.string.share_what_file, R.plurals.share_what_files),
        )) {
            val n = kinds.count { it == kind }
            if (n == 1) parts.add(getString(one)) else if (n > 1) parts.add(resources.getQuantityString(many, n, n))
        }
        return parts.joinToString(", ")
    }

    /** The bar under the buttons runs down; the sheet closes when it's empty. */
    private fun startCountdown() {
        val v = views()
        v.timer.visibility = View.VISIBLE
        v.timer.max = 1000
        v.timer.setProgressCompat(1000, false)
        val start = SystemClock.uptimeMillis()
        val tick = object : Runnable {
            override fun run() {
                val left = (1000 - (SystemClock.uptimeMillis() - start) * 1000 / closeAfterMs).toInt()
                if (left <= 0) {
                    Log.i(TAG, "sheet closed by itself")
                    sheet.dismiss()
                    return
                }
                v.timer.setProgressCompat(left, false)
                main.postDelayed(this, 50)
            }
        }
        countdown = tick
        // Not a ValueAnimator: with animations off (as on CI) it would end at once.
        main.postDelayed(tick, 50)
    }

    private fun stopCountdown() {
        countdown?.let { main.removeCallbacks(it) }
        countdown = null
        views().timer.visibility = View.GONE
    }

    private fun undo() {
        val res = saved ?: return
        if (busy) return
        busy = true
        stopCountdown()
        val v = views()
        v.left.isEnabled = false
        v.right.isEnabled = false
        val tree = FolderGrant.tree(this)?.toString()
        val req = JSONObject(res.toString()).put("files", JSONArray(synchronized(copied) { ArrayList(copied) }))
        Thread({
            val out = if (tree == null) "{\"error\":\"no notes folder\"}" else SafNative.shareUndo(tree, req.toString())
            Log.i(TAG, "undo ${res.optString("note")}: $out")
            runOnUiThread {
                busy = false
                if (isFinishing) return@runOnUiThread
                if (out.contains("\"error\"")) {
                    showFailed(JSONObject(out).optString("error"))
                } else {
                    v.icon.setImageResource(R.drawable.ic_share_undo)
                    v.iconBox.setBackgroundResource(R.drawable.bg_share_icon_tile)
                    v.title.setText(R.string.share_undone)
                    v.folder.visibility = View.GONE
                    closeFolders()
                    v.card.visibility = View.GONE
                    v.buttons.visibility = View.GONE
                    main.postDelayed({ sheet.dismiss() }, 1_200)
                }
            }
        }, "shadow-share-undo").start()
    }

    private fun open(note: String?) {
        stopCountdown()
        val next = Intent(this, AccessActivity::class.java)
            .setAction(Intent.ACTION_MAIN)
            .addCategory(Intent.CATEGORY_LAUNCHER)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (!note.isNullOrEmpty()) next.putExtra(MainActivity.OPEN_NOTE, note)
        Log.i(TAG, "open ${note ?: "the app"}")
        startActivity(next)
        sheet.dismiss()
    }

    private fun showNoFolder() {
        val v = views()
        v.spinner.visibility = View.GONE
        v.icon.visibility = View.VISIBLE
        v.icon.setImageResource(R.drawable.ic_onboard_warning)
        v.iconBox.setBackgroundResource(R.drawable.bg_share_warn)
        v.title.setText(R.string.share_no_folder)
        v.text.visibility = View.VISIBLE
        v.text.setText(R.string.share_no_folder_text)
        v.card.visibility = View.GONE
        v.progress.visibility = View.GONE
        v.buttons.visibility = View.VISIBLE
        v.left.visibility = View.VISIBLE
        v.left.setText(R.string.share_not_now)
        v.left.setOnClickListener { sheet.dismiss() }
        v.right.setText(R.string.share_open)
        v.right.setOnClickListener { open(null) }
        v.timer.visibility = View.GONE
    }

    private fun showFailed(why: String) {
        val v = views()
        sheet.setCancelable(true)
        stopCountdown()
        v.spinner.visibility = View.GONE
        v.icon.visibility = View.VISIBLE
        v.icon.setImageResource(R.drawable.ic_onboard_warning)
        v.iconBox.setBackgroundResource(R.drawable.bg_share_warn)
        v.title.setText(R.string.share_failed)
        v.folder.visibility = View.GONE
        v.folders.visibility = View.GONE
        v.text.visibility = View.VISIBLE
        v.text.text = why
        v.card.visibility = View.GONE
        v.progress.visibility = View.GONE
        v.buttons.visibility = View.VISIBLE
        v.left.visibility = View.GONE
        v.right.isEnabled = true
        v.right.setText(R.string.share_close)
        v.right.setOnClickListener { sheet.dismiss() }
    }

    @Suppress("DEPRECATION")
    private fun streams(intent: Intent): List<Uri> {
        val out = mutableListOf<Uri>()
        if (intent.action == Intent.ACTION_SEND_MULTIPLE) {
            val list = if (Build.VERSION.SDK_INT >= 33) intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
                       else intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM)
            list?.let { out.addAll(it) }
        } else if (intent.action == Intent.ACTION_SEND) {
            val one = if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                      else intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)
            one?.let { out.add(it) }
        }
        return out.filter { fromAnotherApp(it) }.take(MAX_FILES)
    }

    /**
     * Only a file another app offers through its own content provider. Never a
     * file:// path or this app's own provider: copying those would run with this
     * app's rights, so another app could have its private files (the sync key)
     * copied into the notes folder.
     */
    private fun fromAnotherApp(uri: Uri): Boolean {
        if (uri.scheme != ContentResolver.SCHEME_CONTENT) {
            Log.w(TAG, "share: refused a ${uri.scheme} link; only files another app provides are saved")
            return false
        }
        val authority = uri.authority ?: return false
        if (authority in ownAuthorities || authority == packageName || authority.startsWith("$packageName.")) {
            Log.w(TAG, "share: refused a file from this app's own storage")
            return false
        }
        return true
    }

    /** Every content provider this app has (its FileProvider, startup, libraries'). */
    private val ownAuthorities: Set<String> by lazy {
        val info = try {
            packageManager.getPackageInfo(packageName, PackageManager.GET_PROVIDERS)
        } catch (e: Exception) {
            null
        }
        val listed = info?.providers.orEmpty().flatMap { it.authority.orEmpty().split(';') }.filter { it.isNotBlank() }
        // The app's own ones are named after it, so they are refused even if the list can't be read.
        (listed + "$packageName.fileprovider").toSet()
    }

    companion object {
        private const val TAG = "shadow-share"
        /** shadow-core share::MAX_FILE_BYTES, the Windows app's attachment limit. */
        const val MAX_FILE_BYTES = 200L * 1024 * 1024
        const val MAX_FILES = 20
        const val CLOSE_AFTER_MS = 6_000L
        /** How long the saved sheet stays up. The share tests make it longer, so a slow
         *  emulator can't run out the clock between their checks. */
        @Volatile var closeAfterMs = CLOSE_AFTER_MS
    }
}
