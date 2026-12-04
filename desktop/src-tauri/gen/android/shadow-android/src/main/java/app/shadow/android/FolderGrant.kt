package app.shadow.android

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract

/**
 * The notes folder the person picked, and Android's lasting permission to use it.
 *
 * The picker opens at Documents (EXTRA_INITIAL_URI). Right after it returns we take
 * a persistable read+write grant (plan risk C3) and remember the tree URI in the
 * app's private settings, never in the shared folder.
 *
 * The grant can disappear: the person revokes it, reinstalls, or deletes or moves
 * the folder. [state] checks both the grant and that the folder is still there, and
 * the app calls it on every resume and in the background sync worker.
 */
object FolderGrant {
    enum class State {
        /** Granted, and the folder is there. */
        OK,
        /** Nothing picked yet. */
        NONE,
        /** Picked once, but the grant or the folder is gone. */
        LOST,
    }

    private const val PREFS = "shadow-folder"
    private const val KEY = "tree"
    private const val FLAGS = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION

    /** Documents on the phone's shared storage, where the picker starts. */
    val documents: Uri = DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", "primary:Documents")

    /** The folder picker, opening at Documents. */
    fun pickIntent(): Intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
        .putExtra(DocumentsContract.EXTRA_INITIAL_URI, documents)
        .addFlags(FLAGS or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION or Intent.FLAG_GRANT_PREFIX_URI_PERMISSION)

    /**
     * What the picker returned. Takes the lasting grant at once, lets go of an older
     * folder's grant, and remembers the new one. True if the folder is usable.
     */
    fun picked(ctx: Context, tree: Uri?): Boolean {
        if (tree == null) return false
        val cr = ctx.contentResolver
        try {
            cr.takePersistableUriPermission(tree, FLAGS)
        } catch (e: SecurityException) {
            return false
        }
        for (p in cr.persistedUriPermissions) {
            if (p.uri != tree) {
                try { cr.releasePersistableUriPermission(p.uri, FLAGS) } catch (e: SecurityException) { /* already gone */ }
            }
        }
        prefs(ctx).edit().putString(KEY, tree.toString()).apply()
        return state(ctx) == State.OK
    }

    /** The picked folder's tree URI, if it is still granted. */
    fun tree(ctx: Context): Uri? {
        val saved = prefs(ctx).getString(KEY, null)?.let(Uri::parse) ?: return null
        val held = ctx.contentResolver.persistedUriPermissions.any {
            it.uri == saved && it.isReadPermission && it.isWritePermission
        }
        return if (held) saved else null
    }

    fun state(ctx: Context): State {
        if (prefs(ctx).getString(KEY, null) == null) return State.NONE
        val tree = tree(ctx) ?: return State.LOST
        return try {
            val doc = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
            ctx.contentResolver.query(doc, arrayOf(DocumentsContract.Document.COLUMN_MIME_TYPE), null, null, null)?.use { c ->
                if (c.moveToFirst() && c.getString(0) == DocumentsContract.Document.MIME_TYPE_DIR) State.OK else State.LOST
            } ?: State.LOST
        } catch (e: Exception) {
            // FileNotFoundException when the folder was deleted or moved,
            // SecurityException when the grant went away underneath us.
            State.LOST
        }
    }

    /** Lets go of the grant (Change folder, and the access-lost test in M3). */
    fun release(ctx: Context) {
        tree(ctx)?.let {
            try { ctx.contentResolver.releasePersistableUriPermission(it, FLAGS) } catch (e: SecurityException) { /* already gone */ }
        }
    }

    private fun prefs(ctx: Context) = ctx.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}
