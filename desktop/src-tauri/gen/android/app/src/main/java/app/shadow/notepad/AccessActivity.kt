package app.shadow.notepad

import android.Manifest
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.Gravity
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts

/**
 * The app's front door, and where shares from other apps arrive. With access to
 * the Shadow folder it hands straight over to MainActivity (passing on anything
 * shared); without it, it explains why the app needs it and asks once.
 */
class AccessActivity : ComponentActivity() {
    private val askOld = registerForActivityResult(ActivityResultContracts.RequestPermission()) { proceed() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (Storage.granted(this)) {
            open()
            return
        }
        setContentView(screen())
    }

    override fun onResume() {
        super.onResume()
        // Back from the system settings page.
        if (Storage.granted(this) && !isFinishing) open()
    }

    private fun proceed() {
        if (Storage.granted(this)) open()
    }

    private fun open() {
        val next = Intent(intent).setClass(this, MainActivity::class.java)
        next.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        startActivity(next)
        finish()
        overridePendingTransition(0, 0)
    }

    private fun ask() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val app = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:$packageName"))
            try {
                startActivity(app)
            } catch (e: Exception) {
                startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
            }
        } else {
            askOld.launch(Manifest.permission.WRITE_EXTERNAL_STORAGE)
        }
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
            setText(if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) R.string.access_how else R.string.access_how_old)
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
        window.statusBarColor = bg
        window.navigationBarColor = bg
        return root
    }
}
