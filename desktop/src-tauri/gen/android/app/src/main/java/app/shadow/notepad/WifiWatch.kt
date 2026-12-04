package app.shadow.notepad

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.util.Log

/**
 * Tells the sync engine when the phone joins or leaves a network sync can use:
 * Wi-Fi (a hotspot counts) or a cable. Sync only ever talks to the person's own
 * devices on the same network, so without one it doesn't try, and the status dot
 * says why (plan M8: "svc wifi disable → the dot shows error").
 *
 * Listens while the app is in front (MainActivity onStart/onStop).
 */
class WifiWatch(ctx: Context) {
    private val cm = ctx.applicationContext.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
    private val up = java.util.Collections.synchronizedSet(HashSet<Network>())
    private var last: Boolean? = null
    private var registered = false

    private val callback = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            up.add(network)
            tell()
        }

        override fun onLost(network: Network) {
            up.remove(network)
            tell()
        }
    }

    @Synchronized
    private fun tell() {
        val on = up.isNotEmpty()
        if (on == last) return
        last = on
        Log.i(TAG, if (on) "on Wi-Fi: sync can run" else "no Wi-Fi: sync waits")
        try {
            SyncNative.network(on)
        } catch (e: Throwable) {
            Log.w(TAG, "could not tell sync about Wi-Fi", e)
        }
    }

    fun start() {
        if (registered) return
        // What is there now; the callback then follows the changes.
        @Suppress("DEPRECATION")
        for (n in cm.allNetworks) {
            if (usable(cm.getNetworkCapabilities(n))) up.add(n)
        }
        tell()
        val request = NetworkRequest.Builder()
            .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .addTransportType(NetworkCapabilities.TRANSPORT_ETHERNET)
            // A home network without internet is still fine for sync.
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .build()
        try {
            cm.registerNetworkCallback(request, callback)
            registered = true
        } catch (e: Exception) {
            Log.w(TAG, "can't follow Wi-Fi changes", e)
        }
    }

    fun stop() {
        if (!registered) return
        registered = false
        try {
            cm.unregisterNetworkCallback(callback)
        } catch (e: Exception) {
        }
        up.clear()
        last = null
    }

    companion object {
        private const val TAG = "shadow-sync"

        fun usable(caps: NetworkCapabilities?): Boolean =
            caps != null && (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) || caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET))
    }
}
