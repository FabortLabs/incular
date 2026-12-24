package dev.incular

import android.app.Activity
import android.content.res.Configuration
import android.graphics.Rect
import android.os.Build
import android.view.RoundedCorner
import android.view.Surface
import android.view.View
import android.view.WindowInsets
import java.util.function.Consumer

/**
 * What covers or splits the view: system bars, cutouts, the keyboard, gesture areas, rounded
 * corners, folds and hinges. Everything goes to Rust as one array, laid out as
 * `ViewportReport::from_values` in `activity_reports.rs` reads it.
 */
internal class Viewport(
    private val activity: Activity,
    private val view: View,
    private val isShown: () -> Boolean,
) {
    private var fixed = IntArray(FIXED)
    private var cutouts = emptyList<IntArray>()
    private var folds = emptyList<IntArray>()
    private var stopFolds: (() -> Unit)? = null

    fun observeFolds() {
        stopFolds = observeFolds(activity) { features ->
            activity.runOnUiThread {
                folds = features
                send()
            }
        }
    }

    fun stopObserving() {
        stopFolds?.invoke()
        stopFolds = null
    }

    /** Sends what it last read, unless Rust draws into another activity. */
    fun send() {
        if (!isShown()) return
        val features = folds + cutouts
        val values = fixed.copyOf(FIXED + features.size * FEATURE)
        features.forEachIndexed { at, feature -> feature.copyInto(values, FIXED + at * FEATURE) }
        IncularNative.nativeViewport(values)
    }

    /** Reads new insets as Flutter's `FlutterView.onApplyWindowInsets` does. */
    @Suppress("DEPRECATION")
    fun update(insets: WindowInsets) {
        val padding: IntArray
        val keyboard: Int
        var gestures = IntArray(4)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val bars = insets.getInsets(WindowInsets.Type.systemBars())
            padding = intArrayOf(bars.left, bars.top, bars.right, bars.bottom)
            insets.displayCutout?.let {
                val curved = it.waterfallInsets
                padding[0] = maxOf(padding[0], curved.left, it.safeInsetLeft)
                padding[1] = maxOf(padding[1], curved.top, it.safeInsetTop)
                padding[2] = maxOf(padding[2], curved.right, it.safeInsetRight)
                padding[3] = maxOf(padding[3], curved.bottom, it.safeInsetBottom)
            }
            keyboard = insets.getInsets(WindowInsets.Type.ime()).bottom
            gestures = insets.getInsets(WindowInsets.Type.systemGestures())
                .let { intArrayOf(it.left, it.top, it.right, it.bottom) }
        } else {
            val flags = view.windowSystemUiVisibility
            val showsNavigation = flags and View.SYSTEM_UI_FLAG_HIDE_NAVIGATION == 0
            // Before Android 11 a tall bottom inset can only be the keyboard.
            keyboard = insets.systemWindowInsetBottom
                .takeIf { it >= view.rootView.height * KEYBOARD_SHARE } ?: 0
            val (freeLeft, freeRight) = if (showsNavigation) false to false else sidesWithoutBar()
            padding = intArrayOf(
                if (freeLeft) 0 else insets.systemWindowInsetLeft,
                if (flags and View.SYSTEM_UI_FLAG_FULLSCREEN == 0) insets.systemWindowInsetTop else 0,
                if (freeRight) 0 else insets.systemWindowInsetRight,
                if (showsNavigation && keyboard == 0) insets.systemWindowInsetBottom else 0,
            )
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                gestures = insets.systemGestureInsets.let { intArrayOf(it.left, it.top, it.right, it.bottom) }
            }
        }
        val corners = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            CORNERS.map { insets.getRoundedCorner(it)?.radius ?: 0 }
        } else {
            listOf(-1, -1, -1, -1)
        }
        fixed = padding + keyboard + gestures + corners
        cutouts = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            insets.displayCutout?.boundingRects.orEmpty().map { feature(it, KIND_CUTOUT, STATE_UNKNOWN) }
        } else {
            emptyList()
        }
        send()
    }

    /** With the navigation bar hidden in landscape, the side it used to be on is free. */
    @Suppress("DEPRECATION")
    private fun sidesWithoutBar(): Pair<Boolean, Boolean> {
        if (activity.resources.configuration.orientation != Configuration.ORIENTATION_LANDSCAPE) return false to false
        return when (activity.windowManager.defaultDisplay.rotation) {
            Surface.ROTATION_90 -> false to true
            Surface.ROTATION_270 -> true to false
            else -> true to true
        }
    }

    private companion object {
        const val FIXED = 13
        const val FEATURE = 6

        /** The share of the window Flutter takes for a keyboard when Android does not say. */
        const val KEYBOARD_SHARE = 0.18

        const val KIND_FOLD = 1
        const val KIND_HINGE = 2
        const val KIND_CUTOUT = 3
        const val STATE_UNKNOWN = 0

        val CORNERS = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            listOf(
                RoundedCorner.POSITION_TOP_LEFT, RoundedCorner.POSITION_TOP_RIGHT,
                RoundedCorner.POSITION_BOTTOM_LEFT, RoundedCorner.POSITION_BOTTOM_RIGHT,
            )
        } else {
            emptyList()
        }

        fun feature(bounds: Rect, kind: Int, state: Int) =
            intArrayOf(bounds.left, bounds.top, bounds.right, bounds.bottom, kind, state)

        /**
         * Asks the device maker's window extensions for folds and hinges, which Jetpack's
         * WindowManager wraps. Devices without them have no such library, so it is looked up by
         * name. Returns how to stop, or null where nothing folds.
         */
        fun observeFolds(activity: Activity, changed: (List<IntArray>) -> Unit): (() -> Unit)? = runCatching {
            val extensions = Class.forName("$EXTENSIONS.WindowExtensionsProvider")
                .getMethod("getWindowExtensions").invoke(null)
            val component = Class.forName("$EXTENSIONS.WindowExtensions")
                .getMethod("getWindowLayoutComponent").invoke(extensions) ?: return null
            val listener = Consumer<Any> { layout -> runCatching { changed(folds(layout)) } }
            val type = Class.forName("$EXTENSIONS.layout.WindowLayoutComponent")
            type.getMethod("addWindowLayoutInfoListener", Activity::class.java, Consumer::class.java)
                .invoke(component, activity, listener)
            val remove = type.getMethod("removeWindowLayoutInfoListener", Consumer::class.java);
            { runCatching { remove.invoke(component, listener) }; Unit }
        }.getOrNull()

        private fun folds(layout: Any): List<IntArray> {
            val folding = Class.forName("$EXTENSIONS.layout.FoldingFeature")
            val features = Class.forName("$EXTENSIONS.layout.WindowLayoutInfo")
                .getMethod("getDisplayFeatures").invoke(layout) as List<*>
            return features.filter(folding::isInstance).map {
                val bounds = folding.getMethod("getBounds").invoke(it) as Rect
                val state = folding.getMethod("getState").invoke(it) as Int
                // Flutter calls it a hinge when it hides part of the content.
                val hides = bounds.width() != 0 && bounds.height() != 0
                feature(bounds, if (hides) KIND_HINGE else KIND_FOLD, state)
            }
        }

        const val EXTENSIONS = "androidx.window.extensions"
    }
}
