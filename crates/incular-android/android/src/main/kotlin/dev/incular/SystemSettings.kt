package dev.incular

import android.app.Activity
import android.app.UiModeManager
import android.content.res.Configuration
import android.database.ContentObserver
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.text.format.DateFormat
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityManager

/**
 * The user's settings, as Flutter reads them in `FlutterView.sendUserSettingsToFlutter`,
 * `AccessibilityBridge` and `LocalizationPlugin`, sent to Rust when they change.
 */
internal class SystemSettings(private val activity: Activity, private val changed: () -> Unit) {
    private val resolver = activity.contentResolver
    private val accessibility = activity.getSystemService(AccessibilityManager::class.java)
    private val touchExploration = AccessibilityManager.TouchExplorationStateChangeListener { changed() }
    private val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
        override fun onChange(selfChange: Boolean) = changed()
    }
    /** Typed as `Any` because the class does not exist before Android 14. */
    private var contrastListener: Any? = null

    fun observe() {
        for (setting in listOf(
            Settings.System.getUriFor(Settings.System.TEXT_SHOW_PASSWORD),
            Settings.System.getUriFor(Settings.System.TIME_12_24),
            Settings.Global.getUriFor(Settings.Global.TRANSITION_ANIMATION_SCALE),
            Settings.Secure.getUriFor(Settings.Secure.ACCESSIBILITY_DISPLAY_INVERSION_ENABLED),
        )) {
            resolver.registerContentObserver(setting, false, observer)
        }
        accessibility?.addTouchExplorationStateChangeListener(touchExploration)
        if (Build.VERSION.SDK_INT >= 34) contrastListener = Contrast.observe(activity, changed)
    }

    fun stopObserving() {
        resolver.unregisterContentObserver(observer)
        accessibility?.removeTouchExplorationStateChangeListener(touchExploration)
        if (Build.VERSION.SDK_INT >= 34) contrastListener?.let { Contrast.stopObserving(activity, it) }
        contrastListener = null
    }

    fun send(config: Configuration) {
        var flags = 0
        fun set(flag: Int, isSet: Boolean) {
            if (isSet) flags = flags or flag
        }
        set(DARK, config.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES)
        set(
            BOLD_TEXT,
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
                config.fontWeightAdjustment != Configuration.FONT_WEIGHT_ADJUSTMENT_UNDEFINED &&
                config.fontWeightAdjustment >= BOLD_TEXT_WEIGHT_ADJUSTMENT,
        )
        set(NO_ANIMATIONS, Settings.Global.getFloat(resolver, Settings.Global.TRANSITION_ANIMATION_SCALE, 1f) == 0f)
        set(SHOW_PASSWORD, Settings.System.getInt(resolver, Settings.System.TEXT_SHOW_PASSWORD, 1) == 1)
        set(USE_24_HOURS, DateFormat.is24HourFormat(activity))
        set(TOUCH_EXPLORATION, accessibility?.isTouchExplorationEnabled == true)
        set(
            INVERT_COLORS,
            Settings.Secure.getInt(resolver, Settings.Secure.ACCESSIBILITY_DISPLAY_INVERSION_ENABLED, 0) == 1,
        )
        set(HIGH_CONTRAST, Build.VERSION.SDK_INT >= 34 && Contrast.isHigh(activity))
        IncularNative.nativeSettings(
            flags, config.fontScale, ViewConfiguration.get(activity).scaledTouchSlop, config.locales.toLanguageTags(),
        )
    }

    /** Apart, so that older systems never load the contrast classes. */
    private object Contrast {
        fun observe(activity: Activity, changed: () -> Unit): Any? {
            val manager = activity.getSystemService(UiModeManager::class.java) ?: return null
            val listener = UiModeManager.ContrastChangeListener { changed() }
            manager.addContrastChangeListener(activity.mainExecutor, listener)
            return listener
        }

        fun stopObserving(activity: Activity, listener: Any) {
            activity.getSystemService(UiModeManager::class.java)
                ?.removeContrastChangeListener(listener as UiModeManager.ContrastChangeListener)
        }

        /** Anything above the standard contrast counts, as in Flutter. */
        fun isHigh(activity: Activity): Boolean =
            (activity.getSystemService(UiModeManager::class.java)?.contrast ?: 0f) > 0f
    }

    private companion object {
        /** FontWeight.Bold - FontWeight.Normal, as Flutter's AccessibilityBridge defines it. */
        const val BOLD_TEXT_WEIGHT_ADJUSTMENT = 300

        /** The bits `activity_reports.rs` reads. */
        const val DARK = 1
        const val BOLD_TEXT = 1 shl 1
        const val NO_ANIMATIONS = 1 shl 2
        const val SHOW_PASSWORD = 1 shl 3
        const val USE_24_HOURS = 1 shl 4
        const val TOUCH_EXPLORATION = 1 shl 5
        const val INVERT_COLORS = 1 shl 6
        const val HIGH_CONTRAST = 1 shl 7
    }
}
