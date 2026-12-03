package app.shadow.android

import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import org.json.JSONArray
import org.json.JSONObject
import java.io.FileNotFoundException
import java.util.concurrent.ConcurrentHashMap

/**
 * SafStorage's Kotlin half. Rust (shadow-android/src/saf.rs) calls these static
 * methods over JNI with the picked tree URI and a path inside it ("Work/a.md", ""
 * for the folder itself). Each returns JSON: {"ok": value} or {"err": code, "msg": text},
 * and never throws, so no Java exception ever reaches a Rust thread.
 *
 * Listing a folder is one DocumentsContract query that returns id, name, type,
 * size and last-modified together (never DocumentFile.listFiles(), which asks
 * again for every file). File contents don't come through here: open() hands
 * Rust a file descriptor (detachFd) and Rust reads or writes it directly.
 */
object SafBridge {
    @Volatile private var resolver: ContentResolver? = null

    /**
     * Document ids by path, filled in by every listing, so a path the app has seen
     * is found with one single-row query instead of a listing per folder on the way
     * (reading 2,000 notes in one folder would otherwise list that folder 2,000
     * times). A hit is used only if the document still has that name; the app's own
     * renames, moves and deletes drop what they touch.
     */
    private val ids = ConcurrentHashMap<String, String>()
    private fun key(tree: Uri, path: String) = "$tree\n$path"

    private fun forget(tree: Uri, path: String) {
        val k = key(tree, path)
        ids.keys.removeIf { it == k || it.startsWith("$k/") }
    }

    /** Called by [SafNative.start] before Rust can call in. */
    fun start(ctx: Context) {
        resolver = ctx.applicationContext.contentResolver
    }

    private const val FILE_TYPE = "application/octet-stream"
    private val COLUMNS = arrayOf(
        Document.COLUMN_DOCUMENT_ID,
        Document.COLUMN_DISPLAY_NAME,
        Document.COLUMN_MIME_TYPE,
        Document.COLUMN_SIZE,
        Document.COLUMN_LAST_MODIFIED,
    )

    private class Fail(val code: String, msg: String) : Exception(msg)

    private class Doc(val id: String, val name: String, val dir: Boolean, val size: Long, val modified: Long) {
        fun json(): JSONObject = JSONObject()
            .put("name", name).put("dir", dir).put("size", size).put("modified", modified)
    }

    private fun cr(): ContentResolver = resolver ?: throw Fail("io", "the storage bridge was not started")

    private fun reply(block: () -> Any?): String = try {
        JSONObject().put("ok", block() ?: JSONObject.NULL).toString()
    } catch (e: Fail) {
        err(e.code, e.message)
    } catch (e: FileNotFoundException) {
        err("not_found", e.message)
    } catch (e: SecurityException) {
        err("io", "no access to the notes folder (${e.message})")
    } catch (e: IllegalStateException) {
        // ExternalStorageProvider's "Already exists" on a move.
        if (e.message?.contains("exists", ignoreCase = true) == true) err("exists", e.message) else err("io", e.toString())
    } catch (e: Throwable) {
        err("io", e.toString())
    }

    private fun err(code: String, msg: String?): String =
        JSONObject().put("err", code).put("msg", msg ?: code).toString()

    private fun parts(path: String): List<String> {
        if (path.isEmpty()) return emptyList()
        val p = path.split('/')
        if (path.startsWith("/") || p.any { it.isEmpty() || it == "." || it == ".." }) {
            throw Fail("invalid", "not a path inside the notes folder: $path")
        }
        return p
    }

    private fun docUri(tree: Uri, id: String): Uri = DocumentsContract.buildDocumentUriUsingTree(tree, id)

    private fun row(c: android.database.Cursor): Doc = Doc(
        id = c.getString(0),
        name = c.getString(1) ?: "",
        dir = c.getString(2) == Document.MIME_TYPE_DIR,
        size = if (c.isNull(3)) 0 else c.getLong(3),
        modified = if (c.isNull(4)) 0 else c.getLong(4),
    )

    private fun query(uri: Uri): List<Doc> {
        val out = ArrayList<Doc>()
        cr().query(uri, COLUMNS, null, null, null)?.use { c ->
            while (c.moveToNext()) out.add(row(c))
        } ?: throw Fail("io", "the provider did not answer for $uri")
        return out
    }

    private fun root(tree: Uri): Doc =
        query(docUri(tree, DocumentsContract.getTreeDocumentId(tree))).firstOrNull()
            ?: throw Fail("not_found", "the notes folder is gone")

    /** The documents in `parent`; with `path` (the parent's path) their ids are remembered. */
    /**
     * Folder listings of the last moment, so the few lookups in a row that a save,
     * the start-up recovery or a rescan make don't list the same big folder again
     * and again. Any change through the bridge empties it, and it forgets after 2 s.
     */
    private class Listing(val at: Long, val docs: List<Doc>)
    private val recent = ConcurrentHashMap<String, Listing>()
    private const val RECENT_MS = 2_000L
    private fun changed() = recent.clear()

    private fun children(tree: Uri, parent: Doc, path: String? = null): List<Doc> {
        val k = "$tree\n${parent.id}"
        val now = android.os.SystemClock.elapsedRealtime()
        val list = recent[k]?.takeIf { now - it.at < RECENT_MS }?.docs
            ?: query(DocumentsContract.buildChildDocumentsUriUsingTree(tree, parent.id)).also { recent[k] = Listing(now, it) }
        if (path != null) for (d in list) ids[key(tree, if (path.isEmpty()) d.name else "$path/${d.name}")] = d.id
        return list
    }

    /** The document at `path`, or null. Names match exactly. */
    private fun find(tree: Uri, path: String): Doc? {
        val ps = parts(path)
        if (ps.isNotEmpty()) {
            ids[key(tree, path)]?.let { id ->
                val hit = try { query(docUri(tree, id)).firstOrNull() } catch (e: Exception) { null }
                if (hit != null && hit.name == ps.last()) return hit
                ids.remove(key(tree, path))
            }
        }
        var at = root(tree)
        var walked = ""
        for (part in ps) {
            if (!at.dir) return null
            at = children(tree, at, walked).firstOrNull { it.name == part } ?: return null
            walked = if (walked.isEmpty()) part else "$walked/$part"
        }
        return at
    }

    private fun need(tree: Uri, path: String): Doc = find(tree, path) ?: throw Fail("not_found", "not found: $path")

    private fun needDir(tree: Uri, path: String): Doc {
        val d = need(tree, path)
        if (!d.dir) throw Fail("invalid", "not a folder: $path")
        return d
    }

    private fun parentOf(path: String): String = path.substringBeforeLast('/', "")

    private fun nameOf(tree: Uri, uri: Uri): String {
        val id = DocumentsContract.getDocumentId(uri)
        return query(docUri(tree, id)).firstOrNull()?.name ?: throw Fail("io", "the new document has no name")
    }

    @JvmStatic
    fun list(tree: String, path: String): String = reply {
        val t = Uri.parse(tree)
        JSONArray().apply { children(t, needDir(t, path), path).forEach { put(it.json()) } }
    }

    @JvmStatic
    fun stat(tree: String, path: String): String = reply {
        find(Uri.parse(tree), path)?.json()
    }

    /** A file descriptor Rust takes over: mode "r" to read, "wt" to replace (never "w"). */
    @JvmStatic
    fun open(tree: String, path: String, mode: String): String = reply {
        if (mode != "r" && mode != "wt") throw Fail("invalid", "mode $mode")
        val t = Uri.parse(tree)
        val d = need(t, path)
        if (d.dir) throw Fail("invalid", "a folder, not a file: $path")
        if (mode != "r") changed()
        val pfd = cr().openFileDescriptor(docUri(t, d.id), mode) ?: throw Fail("io", "could not open $path")
        pfd.detachFd()
    }

    /**
     * Writes a file that is already there (one shareSlot made) from Kotlin, for
     * copies too big to hand Rust in one piece: a shared video streams straight
     * from the other app into the notes folder. Throws if it can't be opened.
     */
    fun outputStream(tree: String, path: String): java.io.OutputStream {
        val t = Uri.parse(tree)
        val d = find(t, path) ?: throw FileNotFoundException("not found: $path")
        if (d.dir) throw FileNotFoundException("a folder, not a file: $path")
        changed()
        return cr().openOutputStream(docUri(t, d.id), "wt") ?: throw FileNotFoundException("could not open $path")
    }

    /** Creates an empty file; Rust writes it next. Returns the name the provider used. */
    @JvmStatic
    fun createFile(tree: String, dir: String, name: String): String = reply {
        create(tree, dir, name, FILE_TYPE)
    }

    @JvmStatic
    fun createDir(tree: String, dir: String, name: String): String = reply {
        create(tree, dir, name, Document.MIME_TYPE_DIR)
    }

    private fun create(tree: String, dir: String, name: String, type: String): String {
        changed()
        if (name.isEmpty() || name.contains('/')) throw Fail("invalid", "not a name: $name")
        val t = Uri.parse(tree)
        val parent = needDir(t, dir)
        // application/octet-stream keeps the name exactly as given: a known type
        // could make the provider add or change the extension.
        val uri = DocumentsContract.createDocument(cr(), docUri(t, parent.id), type, name)
            ?: throw Fail("io", "could not create $name")
        return nameOf(t, uri)
    }

    /** Returns the name the provider used. */
    @JvmStatic
    fun rename(tree: String, path: String, newName: String): String = reply {
        if (newName.isEmpty() || newName.contains('/')) throw Fail("invalid", "not a name: $newName")
        val t = Uri.parse(tree)
        val d = need(t, path)
        if (newName == d.name) return@reply d.name
        forget(t, path)
        changed()
        var uri = docUri(t, d.id)
        // Shared storage ignores letter case, so "a.md" -> "A.md" would look taken and
        // come back as "A (1).md". Go through a temporary name instead.
        if (newName.equals(d.name, ignoreCase = true)) {
            uri = DocumentsContract.renameDocument(cr(), uri, "$newName.shadow-case") ?: uri
        }
        val renamed = DocumentsContract.renameDocument(cr(), uri, newName) ?: uri
        nameOf(t, renamed)
    }

    @JvmStatic
    fun moveTo(tree: String, path: String, newDir: String): String = reply {
        val t = Uri.parse(tree)
        val d = need(t, path)
        val from = needDir(t, parentOf(path))
        val to = needDir(t, newDir)
        if (children(t, to).any { it.name == d.name }) throw Fail("exists", "already exists: $newDir/${d.name}")
        forget(t, path)
        changed()
        DocumentsContract.moveDocument(cr(), docUri(t, d.id), docUri(t, from.id), docUri(t, to.id))
            ?: throw Fail("io", "could not move $path")
        null
    }

    @JvmStatic
    fun delete(tree: String, path: String): String = reply {
        if (path.isEmpty()) throw Fail("invalid", "can't delete the notes folder")
        val t = Uri.parse(tree)
        val d = need(t, path)
        forget(t, path)
        changed()
        if (!DocumentsContract.deleteDocument(cr(), docUri(t, d.id))) throw Fail("io", "could not delete $path")
        null
    }
}
