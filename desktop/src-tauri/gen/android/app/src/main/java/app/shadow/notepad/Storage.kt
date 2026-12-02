package app.shadow.notepad

import android.content.Context
import android.os.Build
import android.os.Environment
import android.provider.Settings
import android.system.Os
import app.shadow.android.FolderGrant
import java.io.File

/**
 * The notes folder is one the person picks with Android's folder picker (see
 * FolderGrant in the shadow-android plugin); the app holds a lasting grant to it
 * and needs no storage permission.
 */
object Storage {
    /** A folder is picked, still granted, and still there. */
    fun granted(ctx: Context): Boolean = FolderGrant.state(ctx) == FolderGrant.State.OK

    // TODO(plan M3+): the Rust app still opens Documents/Shadow by path here. It moves
    // to SafStorage (the picked tree, SHADOW_TREE) when the notes screens are rebuilt.
    fun root(): File = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOCUMENTS), "Shadow")

    /** Where shared pictures wait until the app has copied them into the notes folder. */
    fun shareDir(ctx: Context): File = File(ctx.cacheDir, "share").apply { mkdirs() }

    /** What other devices see this phone as, until the person renames it. */
    fun deviceName(ctx: Context): String =
        Settings.Global.getString(ctx.contentResolver, "device_name")?.takeIf { it.isNotBlank() }
            ?: listOf(Build.MANUFACTURER.replaceFirstChar { it.uppercase() }, Build.MODEL)
                .distinct()
                .joinToString(" ")
                .let { if (Build.MODEL.startsWith(Build.MANUFACTURER, ignoreCase = true)) Build.MODEL else it }

    /** Tells the Rust side (lib.rs) where everything is. Set before it starts. */
    fun setEnv(ctx: Context) {
        Os.setenv("SHADOW_DIR", root().absolutePath, true)
        Os.setenv("SHADOW_TREE", FolderGrant.tree(ctx)?.toString() ?: "", true)
        Os.setenv("SHADOW_DATA", ctx.filesDir.absolutePath, true)
        Os.setenv("SHADOW_SHARE", shareDir(ctx).absolutePath, true)
        Os.setenv("SHADOW_DEVICE", deviceName(ctx), true)
    }
}
