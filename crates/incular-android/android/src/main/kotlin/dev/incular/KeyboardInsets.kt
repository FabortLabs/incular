package dev.incular

import android.graphics.Insets
import android.os.Build
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsAnimation

/**
 * Follows the soft keyboard while it slides, as Flutter's `ImeSyncDeferringInsetsCallback`.
 *
 * Android tells the end state first and then animates towards it. The end state waits here, and
 * [changed] gets the insets with the keyboard's height in each frame, so the page moves with it.
 */
internal class KeyboardInsets(view: View, private val changed: (WindowInsets) -> Unit) {
    private var sliding = false
    private var end: WindowInsets? = null

    init {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) Slide.follow(view, this)
    }

    fun apply(insets: WindowInsets) {
        end = insets
        if (!sliding) changed(insets)
    }

    /** Apart, so that older systems never load the animation classes. */
    private object Slide {
        @android.annotation.TargetApi(Build.VERSION_CODES.R)
        fun follow(view: View, insets: KeyboardInsets) {
            view.setWindowInsetsAnimationCallback(
                object : WindowInsetsAnimation.Callback(DISPATCH_MODE_CONTINUE_ON_SUBTREE) {
                    override fun onPrepare(animation: WindowInsetsAnimation) {
                        if (animation.slidesKeyboard()) insets.sliding = true
                    }

                    override fun onProgress(
                        current: WindowInsets, running: MutableList<WindowInsetsAnimation>,
                    ): WindowInsets {
                        val end = insets.end
                        if (end != null && insets.sliding && running.any { it.slidesKeyboard() }) {
                            insets.changed(end.withKeyboard(current))
                        }
                        return current
                    }

                    override fun onEnd(animation: WindowInsetsAnimation) {
                        if (!insets.sliding || !animation.slidesKeyboard()) return
                        insets.sliding = false
                        insets.end?.let(insets.changed)
                    }
                },
            )
        }

        private fun WindowInsetsAnimation.slidesKeyboard() = typeMask and WindowInsets.Type.ime() != 0

        private fun WindowInsets.withKeyboard(current: WindowInsets): WindowInsets {
            fun WindowInsets.bottom(type: Int) = getInsets(type).bottom
            // [current] measures from the bottom of the window. When the view ends above the
            // navigation bar, its own insets have none.
            val bar = WindowInsets.Type.navigationBars()
            val outside = (current.bottom(bar) - bottom(bar)).coerceAtLeast(0)
            val height = (current.bottom(WindowInsets.Type.ime()) - outside).coerceAtLeast(0)
            return WindowInsets.Builder(this)
                .setInsets(WindowInsets.Type.ime(), Insets.of(0, 0, 0, height))
                .build()
        }
    }
}
