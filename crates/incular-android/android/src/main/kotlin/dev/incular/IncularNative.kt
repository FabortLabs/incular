package dev.incular

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.HapticFeedbackConstants
import android.view.SoundEffectConstants
import android.view.Surface
import android.view.autofill.AutofillManager
import android.view.inputmethod.InputMethodManager

/**
 * JNI entry points implemented by `incular-android` (`src/shell.rs`), and the static methods
 * Rust calls back (`src/shell/text_input.rs`). Main thread only. Text offsets are UTF-16.
 */
internal object IncularNative {
    /** The view the soft keyboard edits, while an activity shows one. */
    internal var input: IncularInputView? = null
    /** The activity that owns the system bars, while one is shown. */
    internal var activity: IncularActivity? = null
    /** Icon brightness values `setSystemUiOverlayStyle` takes: unset, light icons, dark icons. */
    internal const val ICON_UNSET = -1
    internal const val ICON_DARK = 1
    private var context: Context? = null
    private val frameWakeHandler = Handler(Looper.getMainLooper())
    private val frameWake = Runnable { nativeWakeFrame() }

    @JvmStatic private external fun nativeWakeFrame()

    @JvmStatic fun setFrameWakeDelay(millis: Int) {
        frameWakeHandler.removeCallbacks(frameWake)
        if (millis >= 0) frameWakeHandler.postDelayed(frameWake, millis.toLong())
    }

    /**
     * Starts the app. [context] is the application context, published to Rust through
     * `ndk-context`; [filesDir] is `Context.getFilesDir()`, the app's private data root.
     */
    fun create(context: Context, filesDir: String): Boolean {
        this.context = context
        return nativeCreate(context, filesDir)
    }

    @JvmStatic private external fun nativeCreate(context: Context, filesDir: String): Boolean

    @JvmStatic external fun nativeSurfaceCreated(surface: Surface, width: Int, height: Int, density: Float)

    @JvmStatic external fun nativeSurfaceChanged(width: Int, height: Int, density: Float)

    @JvmStatic external fun nativeSurfaceDestroyed()

    /**
     * `action`: 0 down, 1 move, 2 up, 3 cancel, 4 hover enter, 5 hover exit. Physical pixels.
     * [buttons] is the pressed-button mask and [changedButton] the button that went down or up
     * (0 when none), both in Incular's pointer-button bits. [ageNanos] is how long ago the
     * platform recorded the sample. [tilt] and [orientation] are stylus axes in radians, NaN
     * when the tool is not a stylus.
     */
    @JvmStatic external fun nativeTouch(
        pointer: Int,
        device: Int,
        action: Int,
        x: Float,
        y: Float,
        pressure: Float,
        toolType: Int,
        buttons: Int,
        changedButton: Int,
        ageNanos: Long,
        tilt: Float,
        orientation: Float,
    )

    /** A wheel or trackpad scroll at ([x], [y]); [dx] and [dy] are physical pixels, positive down and right. */
    @JvmStatic external fun nativeScroll(x: Float, y: Float, dx: Float, dy: Float, ageNanos: Long)

    /** Physical-pixel system bar/cutout insets, then the soft keyboard's bottom inset. */
    @JvmStatic external fun nativeInsets(left: Int, top: Int, right: Int, bottom: Int, imeBottom: Int)

    /**
     * The system settings Flutter reports: dark mode, font scale, bold text, reduced motion (animator
     * transition scale 0) and the locale tags in preference order, joined with commas.
     */
    @JvmStatic external fun nativeSettings(
        dark: Boolean, textScale: Float, boldText: Boolean, reducedMotion: Boolean,
        brieflyShowPassword: Boolean, locales: String,
    )

    @JvmStatic external fun nativeMemoryWarning()

    /** 0 resumed, 1 paused, 2 stopped, 3 detached. */
    @JvmStatic external fun nativeLifecycle(state: Int)

    /** Whether the activity's window has the input focus. */
    @JvmStatic external fun nativeWindowFocus(focused: Boolean)

    /** The keyboard's mirror after an edit; a composing start of -1 means none. */
    @JvmStatic external fun nativeEditingState(client: Long, text: String, selStart: Int, selEnd: Int, compStart: Int, compEnd: Int)

    /** The keyboard's action key, an `EditorInfo.IME_ACTION_*` value. */
    @JvmStatic external fun nativeEditorAction(client: Long, action: Int)

    /** A hardware key; returns whether Incular took it. */
    @JvmStatic external fun nativeKey(
        down: Boolean, keyCode: Int, unicode: Int, metaState: Int, repeat: Boolean,
        flags: Int, deviceId: Int,
    ): Boolean

    /** Horizontal key from the current IME, before adapter-local editing. */
    @JvmStatic external fun nativeImeHorizontalKey(
        client: Long, left: Boolean, down: Boolean, metaState: Int, repeat: Boolean,
    ): Boolean

    /** The back button; returns false when the app did not use it and the activity should finish. */
    @JvmStatic external fun nativeBack(): Boolean

    /** Predictive Back stage from Android 14+: start, progress, commit or cancel. */
    @JvmStatic external fun nativeBackGesture(
        phase: Int, x: Float, y: Float, progress: Float, swipeEdge: Int,
    ): Boolean

    /** Updates the Activity's native Back registration after Rust commits a frame. */
    @JvmStatic fun setFrameworkHandlesBack(handles: Boolean) {
        activity?.setFrameworkHandlesBack(handles)
    }

    /** Scribe's safe capability query exists on Android 14 and later. */
    @JvmStatic fun isScribeAvailable(): Boolean {
        if (Build.VERSION.SDK_INT < 34) return false
        val view = input ?: return false
        val manager = view.context.getSystemService(InputMethodManager::class.java)
        return manager?.isStylusHandwritingAvailable == true
    }

    /** Run only after Rust has sent the editor's current input commands. */
    @JvmStatic fun startScribe() {
        if (Build.VERSION.SDK_INT < 33) return
        val view = input ?: return
        view.context.getSystemService(InputMethodManager::class.java)?.startStylusHandwriting(view)
    }

    @JvmStatic fun playSystemClick() {
        activity?.window?.decorView?.playSoundEffect(SoundEffectConstants.CLICK)
    }

    /** Ordinals are defined by the Rust JNI bridge, not by the SDK constants. */
    @JvmStatic fun performFrameworkHaptic(kind: Int) {
        val effect = when (kind) {
            0 -> HapticFeedbackConstants.LONG_PRESS
            1 -> HapticFeedbackConstants.VIRTUAL_KEY
            2 -> HapticFeedbackConstants.KEYBOARD_TAP
            3 -> HapticFeedbackConstants.CONTEXT_CLICK
            4 -> HapticFeedbackConstants.CLOCK_TICK
            5 -> if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.CONFIRM else return
            6 -> if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.KEYBOARD_TAP else return
            7 -> if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.REJECT else return
            else -> return
        }
        activity?.window?.decorView?.performHapticFeedback(effect)
    }

    /** Applies the style Rust asked for; see `IncularActivity.applySystemUiOverlayStyle`. */
    @JvmStatic fun setSystemUiOverlayStyle(statusIcons: Int, navIcons: Int, statusColor: Int, navColor: Int, flags: Int) {
        activity?.applySystemUiOverlayStyle(statusIcons, navIcons, statusColor, navColor, flags)
    }

    @JvmStatic fun finishAfterDeferredBack() {
        activity?.finish()
    }

    internal fun isCurrentInput(view: IncularInputView): Boolean = input === view

    @JvmStatic fun showTextInput(client: Long, inputType: Int, imeOptions: Int, text: String, selStart: Int, selEnd: Int, compStart: Int, compEnd: Int, languageTags: String?) {
        input?.attach(client, inputType, imeOptions, text, selStart, selEnd, compStart, compEnd, languageTags)
    }

    @JvmStatic fun updateTextInput(text: String, selStart: Int, selEnd: Int, compStart: Int, compEnd: Int) {
        input?.update(text, selStart, selEnd, compStart, compEnd)
    }

    @JvmStatic fun showSoftInput() {
        input?.showKeyboard()
    }

    @JvmStatic fun hideTextInput(detach: Boolean) {
        input?.hide(detach)
    }

    @JvmStatic fun finishAutofillContext(shouldSave: Boolean) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = activity?.getSystemService(AutofillManager::class.java) ?: return
        if (shouldSave) manager.commit() else manager.cancel()
    }

    private fun clipboard(): ClipboardManager? = context?.getSystemService(ClipboardManager::class.java)

    @JvmStatic fun clipboardText(): String? {
        val clip = clipboard()?.primaryClip ?: return null
        if (clip.itemCount == 0) return null
        return clip.getItemAt(0).coerceToText(context).toString()
    }

    @JvmStatic fun setClipboardText(text: String) {
        clipboard()?.setPrimaryClip(ClipData.newPlainText("text", text))
    }

    /** `Clipboard.hasStrings`: checks without reading, which Android 12+ would announce. */
    @JvmStatic fun clipboardHasText(): Boolean {
        val clipboard = clipboard() ?: return false
        return clipboard.hasPrimaryClip() && clipboard.primaryClipDescription?.hasMimeType("text/*") == true
    }
}
