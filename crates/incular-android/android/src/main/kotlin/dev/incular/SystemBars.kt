package dev.incular

import android.app.Activity
import android.app.ActivityManager
import android.graphics.Color
import android.os.Build
import android.view.PointerIcon
import android.view.View
import android.view.WindowInsetsController
import android.view.WindowManager.LayoutParams.FLAG_SECURE

/**
 * The status and navigation bars and what else the system shows around the app, following
 * Flutter's `PlatformPlugin`. Which bars show uses the `systemUiVisibility` flags, as Flutter
 * does, so immersive modes behave the same.
 *
 * What the app chose outlives the activity, as the app does, and applies to the next one.
 */
@Suppress("DEPRECATION")
internal class SystemBars(private val activity: Activity, private val view: View) {
    private val window = activity.window
    private val decor = window.decorView

    /** Icon brightness (unset, light or dark) and the bar colours that [flags] names. */
    data class Style(
        val statusIcons: Int, val navIcons: Int, val statusColor: Int, val navColor: Int, val flags: Int,
    )

    init {
        window.statusBarColor = Color.TRANSPARENT
        window.navigationBarColor = Color.TRANSPARENT
        if (edgeToEdge) drawEdgeToEdge() else decor.systemUiVisibility = visibility
        decor.setOnSystemUiVisibilityChangeListener { flags ->
            val visible = flags and View.SYSTEM_UI_FLAG_FULLSCREEN == 0
            decor.post { IncularNative.nativeSystemUiChanged(visible) }
        }
        orientation?.let { activity.requestedOrientation = it }
        description?.let { (label, color) -> setTaskDescription(label, color) }
        pointer?.let(::setPointerIcon)
        sensitivity?.let { contentSensitivity = it }
    }

    private fun drawEdgeToEdge() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            decor.systemUiVisibility = 0
            window.setDecorFitsSystemWindows(false)
        } else {
            decor.systemUiVisibility = SHOW_ALL or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
        }
    }

    private fun leaveEdgeToEdge() {
        if (!edgeToEdge) return
        edgeToEdge = false
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) window.setDecorFitsSystemWindows(true)
    }

    /** `SystemChrome.setEnabledSystemUIMode`, by the codes of `activity_reports::system_ui_mode`. */
    fun setMode(mode: Int) {
        if (mode == MODE_EDGE_TO_EDGE) {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return
            edgeToEdge = true
        } else {
            leaveEdgeToEdge()
            visibility = HIDE_ALL or when (mode) {
                MODE_IMMERSIVE -> View.SYSTEM_UI_FLAG_IMMERSIVE
                MODE_IMMERSIVE_STICKY -> View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                else -> 0
            }
        }
        restore()
    }

    /** Shows exactly these bars. */
    fun setOverlays(top: Boolean, bottom: Boolean) {
        leaveEdgeToEdge()
        visibility = HIDE_ALL
        if (!top && !bottom) visibility = visibility or View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
        if (top) visibility = visibility and View.SYSTEM_UI_FLAG_FULLSCREEN.inv()
        if (bottom) {
            visibility = visibility and
                (View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION).inv()
        }
        restore()
    }

    /** Applies the app's choice again: Android forgets it when the user leaves or opens a dialog. */
    fun restore() {
        if (edgeToEdge) drawEdgeToEdge() else decor.systemUiVisibility = visibility
        chosenStyle?.let(::apply)
    }

    fun setStyle(style: Style) {
        chosenStyle = style
        apply(style)
    }

    /** Colours apply only below API 35, where edge-to-edge forces the bars transparent. */
    private fun apply(style: Style) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            var mask = 0
            var appearance = 0
            fun set(icons: Int, flag: Int) {
                if (icons == IncularNative.ICON_UNSET) return
                mask = mask or flag
                if (icons == IncularNative.ICON_DARK) appearance = appearance or flag
            }
            set(style.statusIcons, WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS)
            set(style.navIcons, WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS)
            if (mask != 0) window.insetsController?.setSystemBarsAppearance(appearance, mask)
        } else {
            val flags = withFlag(decor.systemUiVisibility, View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR, style.statusIcons)
            decor.systemUiVisibility = withFlag(flags, View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR, style.navIcons)
        }
        if (Build.VERSION.SDK_INT < 35) {
            if ((style.flags and 1) != 0) window.statusBarColor = style.statusColor
            if ((style.flags and 2) != 0) window.navigationBarColor = style.navColor
        }
    }

    /** Sets or clears [flag] in [visibility] for dark icons, leaving it alone when [icons] is unset. */
    private fun withFlag(visibility: Int, flag: Int, icons: Int): Int = when (icons) {
        IncularNative.ICON_UNSET -> visibility
        IncularNative.ICON_DARK -> visibility or flag
        else -> visibility and flag.inv()
    }

    /** An `ActivityInfo.SCREEN_ORIENTATION_*` value. */
    fun setOrientation(value: Int) {
        orientation = value
        activity.requestedOrientation = value
    }

    /** The app's name and colour on the recents screen. */
    fun setTaskDescription(label: String?, color: Int) {
        description = label to color
        // Android accepts only opaque colours; 0 keeps the theme's.
        val opaque = if (color == 0) 0 else color or Color.BLACK
        activity.setTaskDescription(
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                ActivityManager.TaskDescription(label, 0, opaque)
            } else {
                ActivityManager.TaskDescription(label, null, opaque)
            },
        )
    }

    /** A `PointerIcon.TYPE_*` value. */
    fun setPointerIcon(type: Int) {
        pointer = type
        view.pointerIcon = PointerIcon.getSystemIcon(activity, type)
    }

    /**
     * The view's `CONTENT_SENSITIVITY_*`. Before Android 15 the view has none, and only the window
     * can hide. Android 15 hides a sensitive view from shared screens alone, so the window hides
     * there too.
     */
    var contentSensitivity: Int
        get() = when {
            window.attributes.flags and FLAG_SECURE != 0 -> SENSITIVE
            Build.VERSION.SDK_INT >= 35 -> view.contentSensitivity
            else -> NOT_SENSITIVE
        }
        set(value) {
            sensitivity = value
            window.setFlags(if (value == SENSITIVE) FLAG_SECURE else 0, FLAG_SECURE)
            if (Build.VERSION.SDK_INT >= 35 && view.contentSensitivity != value) {
                view.contentSensitivity = value
                // The change shows with the next frame.
                view.invalidate()
            }
        }

    private companion object {
        private var edgeToEdge = true
        private var visibility = SHOW_ALL
        private var chosenStyle: Style? = null
        private var orientation: Int? = null
        private var description: Pair<String?, Int>? = null
        private var pointer: Int? = null
        private var sensitivity: Int? = null

        // `View.CONTENT_SENSITIVITY_*`, which are new in Android 15.
        const val SENSITIVE = 1
        const val NOT_SENSITIVE = 2

        const val MODE_IMMERSIVE = 1
        const val MODE_IMMERSIVE_STICKY = 2
        const val MODE_EDGE_TO_EDGE = 3

        const val SHOW_ALL = View.SYSTEM_UI_FLAG_LAYOUT_STABLE or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
        const val HIDE_ALL = SHOW_ALL or View.SYSTEM_UI_FLAG_FULLSCREEN or
            View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
    }
}
