package app.shadow.notepad

import android.content.Context
import app.shadow.android.Multicast
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import java.util.concurrent.TimeUnit

/** The sync engine in the Rust library (lib.rs). */
object SyncNative {
    /** One sync with every paired device it can reach; how many, or -1 if it couldn't run. */
    @JvmStatic external fun syncOnce(): Int

    /** The phone joined (true) or left (false) Wi-Fi or a cable (see WifiWatch). */
    @JvmStatic external fun network(on: Boolean)
}

/**
 * Background sync: about every 15 minutes while the phone is on Wi-Fi (Android
 * decides the exact moment), even with the app closed, so notes are already there
 * when it opens. With the app open, sync runs in the app itself.
 */
class SyncWorker(ctx: Context, params: WorkerParameters) : Worker(ctx, params) {
    override fun doWork(): Result {
        val ctx = applicationContext
        // No folder, or it went away (plan C3): nothing to sync until the app asks again.
        if (!Storage.granted(ctx)) return Result.success()
        Storage.setEnv(ctx)
        // The storage bridge, if the app itself isn't running in this process.
        try {
            app.shadow.android.SafNative.start(ctx)
        } catch (e: Throwable) {
            android.util.Log.w("shadow-sync", "background sync: no storage bridge", e)
            return Result.success()
        }
        // Android drops multicast (how devices find each other) unless asked.
        try {
            Multicast(ctx, "shadow-sync-background").holding {
                System.loadLibrary("shadow_lib")
                val n = SyncNative.syncOnce()
                android.util.Log.i("shadow-sync", "background sync reached $n device(s)")
            }
        } catch (e: Throwable) {
            android.util.Log.w("shadow", "background sync failed", e)
        }
        return Result.success()
    }

    companion object {
        fun schedule(ctx: Context) {
            val request = PeriodicWorkRequestBuilder<SyncWorker>(15, TimeUnit.MINUTES)
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.UNMETERED).build())
                .build()
            WorkManager.getInstance(ctx).enqueueUniquePeriodicWork("shadow-sync", ExistingPeriodicWorkPolicy.KEEP, request)
        }
    }
}
