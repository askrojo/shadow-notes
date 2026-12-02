package app.shadow.notepad

import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.view.Gravity
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import app.shadow.android.FolderGrant

/**
 * The app's front door, and where shares from other apps arrive. With a usable
 * notes folder it hands straight over to MainActivity (passing on anything
 * shared); without one, it asks the person to pick a folder with Android's
 * folder picker, which opens at Documents.
 *
 * (The full onboarding, Welcome then Folder access, is plan milestone M3.)
 */
class AccessActivity : ComponentActivity() {
    private var note: TextView? = null

    private val pick = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        if (FolderGrant.picked(this, result.data?.data)) {
            open()
        } else {
            note?.setText(R.string.access_cancelled)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (Storage.granted(this)) {
            open()
            return
        }
        setContentView(screen())
        val lost = intent.getBooleanExtra(LOST, false) || FolderGrant.state(this) == FolderGrant.State.LOST
        if (lost) note?.setText(R.string.access_lost)
    }

    private fun open() {
        val next = Intent(intent).setClass(this, MainActivity::class.java)
        next.removeExtra(LOST)
        next.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        startActivity(next)
        finish()
        @Suppress("DEPRECATION")
        overridePendingTransition(0, 0)
    }

    private fun ask() {
        pick.launch(FolderGrant.pickIntent())
    }

    /** One calm screen in the app's own colours, light or dark like the phone. */
    private fun screen(): LinearLayout {
        val dark = (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES
        val bg = if (dark) Color.parseColor("#1c1c1c") else Color.parseColor("#ffffff")
        val text = if (dark) Color.parseColor("#e8e8e4") else Color.parseColor("#1c1c1c")
        val muted = if (dark) Color.parseColor("#9a9a95") else Color.parseColor("#6b6b68")
        val accent = Color.parseColor("#e34234")
        val dp = resources.displayMetrics.density
        fun px(v: Int) = (v * dp).toInt()

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(bg)
            setPadding(px(28), px(48), px(28), px(48))
        }
        root.addView(TextView(this).apply {
            setText(R.string.access_title)
            setTextColor(text)
            textSize = 24f
            typeface = Typeface.DEFAULT_BOLD
        })
        root.addView(TextView(this).apply {
            setText(R.string.access_text)
            setTextColor(muted)
            textSize = 16f
            setLineSpacing(0f, 1.3f)
            setPadding(0, px(14), 0, px(10))
        })
        root.addView(TextView(this).apply {
            setText(R.string.access_how)
            setTextColor(muted)
            textSize = 14f
            setLineSpacing(0f, 1.3f)
            setPadding(0, 0, 0, px(28))
        })
        root.addView(Button(this).apply {
            setText(R.string.access_button)
            isAllCaps = false
            textSize = 16f
            setTextColor(Color.WHITE)
            background = GradientDrawable().apply {
                cornerRadius = px(8).toFloat()
                setColor(accent)
            }
            stateListAnimator = null
            setPadding(px(20), px(12), px(20), px(12))
            setOnClickListener { ask() }
        }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        root.addView(TextView(this).apply {
            setTextColor(accent)
            textSize = 14f
            setLineSpacing(0f, 1.3f)
            setPadding(0, px(18), 0, 0)
            note = this
        })
        return root
    }

    companion object {
        /** Set when the folder or its grant went away while the app was open. */
        const val LOST = "app.shadow.notepad.FOLDER_LOST"
    }
}
