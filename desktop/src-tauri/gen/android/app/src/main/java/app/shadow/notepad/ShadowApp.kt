package app.shadow.notepad

import android.app.Application
import androidx.work.Configuration

/**
 * Starts WorkManager (background sync) only when it is first used, instead of at
 * every app start, so a cold start doesn't spend time on it before Home draws.
 * Its automatic start-up is removed in AndroidManifest.xml.
 */
class ShadowApp : Application(), Configuration.Provider {
    override val workManagerConfiguration: Configuration
        get() = Configuration.Builder().build()
}
