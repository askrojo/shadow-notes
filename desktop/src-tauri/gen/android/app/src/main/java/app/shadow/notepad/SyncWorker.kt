package app.shadow.notepad

import android.content.Context
import android.net.wifi.WifiManager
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
}

/**
 * Background sync: about every 15 minutes while the phone is on Wi-Fi (Android
 * decides the exact moment), even with the app closed, so notes are already there
 * when it opens. With the app open, sync runs in the app itself.
 */
class SyncWorker(ctx: Context, params: WorkerParameters) : Worker(ctx, params) {
    override fun doWork(): Result {
        val ctx = applicationContext
        if (!Storage.granted(ctx)) return Result.success()
        Storage.setEnv(ctx)
        val wifi = ctx.getSystemService(Context.WIFI_SERVICE) as WifiManager
        // Android drops multicast (how devices find each other) unless asked.
        val lock = wifi.createMulticastLock("shadow-sync-background").apply { setReferenceCounted(false) }
        try {
            lock.acquire()
            System.loadLibrary("shadow_lib")
            SyncNative.syncOnce()
        } catch (e: Throwable) {
            android.util.Log.w("shadow", "background sync failed", e)
        } finally {
            if (lock.isHeld) lock.release()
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
