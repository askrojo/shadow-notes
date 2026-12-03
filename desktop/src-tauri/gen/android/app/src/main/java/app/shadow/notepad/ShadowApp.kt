package app.shadow.notepad

import android.app.Application
import android.os.SystemClock
import app.shadow.android.WebShell
import androidx.work.Configuration

/**
 * Starts WorkManager (background sync) only when it is first used, instead of at
 * every app start, so a cold start doesn't spend time on it before Home draws.
 * Its automatic start-up is removed in AndroidManifest.xml.
 */
class ShadowApp : Application(), Configuration.Provider {
    override fun onCreate() {
        // The cold-start check times Home's first row from here: the app's own code.
        WebShell.Last.appStart = SystemClock.elapsedRealtime()
        super.onCreate()
    }

    override val workManagerConfiguration: Configuration
        get() = Configuration.Builder().build()
}
