package app.shadow.android

import android.content.Context
import android.net.wifi.WifiManager

/**
 * Android drops multicast packets, which is how devices find each other (mDNS),
 * unless an app holds a multicast lock. Hold one only while looking for devices:
 * while the app is in front, and during a background sync.
 */
class Multicast(ctx: Context, tag: String) {
    private val lock: WifiManager.MulticastLock? =
        (ctx.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager)
            ?.createMulticastLock(tag)
            ?.apply { setReferenceCounted(false) }

    val held: Boolean get() = lock?.isHeld == true

    fun hold() {
        lock?.let { if (!it.isHeld) it.acquire() }
    }

    fun release() {
        lock?.let { if (it.isHeld) it.release() }
    }

    /** Runs `block` with the lock held. */
    fun <T> holding(block: () -> T): T {
        hold()
        try {
            return block()
        } finally {
            release()
        }
    }
}
