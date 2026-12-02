package app.shadow.notepad

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.Environment
import android.provider.Settings
import android.system.Os
import androidx.core.content.ContextCompat
import java.io.File

/**
 * The Shadow folder lives in the phone's Documents, where agents, sync apps and the
 * person can all reach it as plain files. That takes Android's "All files access"
 * (or, before Android 11, the storage permission).
 */
object Storage {
    fun granted(ctx: Context): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            ContextCompat.checkSelfPermission(ctx, Manifest.permission.WRITE_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED
        }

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
        Os.setenv("SHADOW_DATA", ctx.filesDir.absolutePath, true)
        Os.setenv("SHADOW_SHARE", shareDir(ctx).absolutePath, true)
        Os.setenv("SHADOW_DEVICE", deviceName(ctx), true)
    }
}
