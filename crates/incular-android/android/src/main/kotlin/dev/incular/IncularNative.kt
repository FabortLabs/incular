package dev.incular

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.graphics.Rect
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.Vibrator
import android.util.Log
import android.view.HapticFeedbackConstants
import android.view.SoundEffectConstants
import android.view.Surface
import android.view.SurfaceHolder
import android.view.autofill.AutofillManager
import android.view.inputmethod.InputMethodManager

/**
 * JNI entry points implemented by `incular-android` (`src/shell.rs`), and the static methods
 * Rust calls back (`src/shell/text_input.rs`). Main thread only. Text offsets are UTF-16.
 */
internal object IncularNative {
    /** The view the soft keyboard edits, while an activity shows one. */
    internal var input: IncularInputView? = null
        set(view) {
            field = view
            keepScreenOn()
        }
    /** A video with a picture plays. */
    internal var videoKeepsScreenOn = false
        set(on) {
            field = on
            keepScreenOn()
        }
    private var appKeepsScreenOn = false
    /** The activity that owns the system bars, while one is shown. */
    internal var activity: IncularActivity? = null
    /** The surface Rust draws into, which may outlive its activity for a moment. */
    internal var surface: SurfaceHolder? = null
    /** Icon brightness values `setSystemUiOverlayStyle` takes: unset, light icons, dark icons. */
    internal const val ICON_UNSET = -1
    internal const val ICON_DARK = 1
    private const val DEFAULT_LIBRARY = "incular_app"
    private var context: Context? = null
    /** The app's `main` has run in this process. */
    private var runs = false
    private val frameWakeHandler = Handler(Looper.getMainLooper())
    private val frameWake = Runnable { nativeWakeFrame() }

    @JvmStatic private external fun nativeWakeFrame()

    @JvmStatic fun setFrameWakeDelay(millis: Int) {
        frameWakeHandler.removeCallbacks(frameWake)
        if (millis >= 0) frameWakeHandler.postDelayed(frameWake, millis.toLong())
    }

    @JvmStatic fun supportsFrameRateHint(): Boolean = Build.VERSION.SDK_INT >= 30

    /** A surface frame-rate vote, not a mode switch guarantee. Zero releases it. */
    @JvmStatic fun setFrameRateHint(hz: Int) {
        if (Build.VERSION.SDK_INT < 30) return
        val target = surface?.surface ?: return
        if (!target.isValid) return
        try {
            target.setFrameRate(hz.toFloat(), Surface.FRAME_RATE_COMPATIBILITY_DEFAULT)
        } catch (error: IllegalArgumentException) {
            Log.w("Incular", "Surface rejected its frame-rate preference", error)
        } catch (error: IllegalStateException) {
            Log.w("Incular", "Surface no longer accepts a frame-rate preference", error)
        }
    }

    /**
     * Starts the app. [context] is the application context, published to Rust through
     * `ndk-context`; [filesDir] is `Context.getFilesDir()`, the app's private data root.
     * [endedBySystem] tells whether Android ended the app before and brings it back now.
     */
    fun create(context: Context, filesDir: String, endedBySystem: Boolean): Boolean {
        this.context = context
        runs = nativeCreate(context, filesDir, true, endedBySystem)
        return runs
    }

    /**
     * Starts the app for a background task, unless it runs already. An activity may still come and
     * show it. [context] is the application context.
     */
    fun startWithoutActivity(context: Context): Boolean {
        if (runs) return true
        val launcher = context.packageManager.getLaunchIntentForPackage(context.packageName)?.component
        System.loadLibrary(launcher?.let { libraryName(context, it) } ?: DEFAULT_LIBRARY)
        this.context = context
        runs = nativeCreate(context, context.filesDir.absolutePath, false, false)
        return runs
    }

    /** The app's native library, as the manifest names it for [activity]. */
    fun activityInfo(context: Context, activity: ComponentName): ActivityInfo =
        context.packageManager.getActivityInfo(activity, PackageManager.GET_META_DATA)

    fun libraryName(info: ActivityInfo): String =
        info.metaData?.getString("dev.incular.lib_name") ?: DEFAULT_LIBRARY

    fun libraryName(context: Context, activity: ComponentName): String =
        libraryName(activityInfo(context, activity))

    @JvmStatic private external fun nativeCreate(
        context: Context,
        filesDir: String,
        hasActivity: Boolean,
        endedBySystem: Boolean,
    ): Boolean

    /** Runs a background task; [BackgroundTasks.finished] tells of its end. */
    @JvmStatic external fun nativeRunTask(name: String)

    /** Android wants the time of the task [name] back. */
    @JvmStatic external fun nativeStopTask(name: String)

    /** The user or Android stops the work [id] of [BackgroundWorkService]. */
    @JvmStatic external fun nativeStopWork(id: Long)

    @JvmStatic external fun nativeSurfaceCreated(surface: Surface, width: Int, height: Int, density: Float)

    @JvmStatic external fun nativeSurfaceChanged(width: Int, height: Int, density: Float)

    @JvmStatic external fun nativeSurfaceDestroyed()

    /**
     * `action`: 0 down, 1 move, 2 up, 3 cancel, 4 hover enter, 5 hover exit. Physical pixels.
     * [buttons] is the pressed-button mask and [changedButton] the button that went down or up
     * (0 when none), both in Incular's pointer-button bits. [ageNanos] is how long ago the
     * platform recorded the sample. [tilt] and [orientation] are stylus axes in radians, NaN
     * when the tool is not a stylus. [event] comes back with [touchPlatformView], 0 for none.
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
        event: Long,
    )

    /** A wheel or trackpad scroll at ([x], [y]); [dx] and [dy] are physical pixels, positive down and right. */
    @JvmStatic external fun nativeScroll(x: Float, y: Float, dx: Float, dy: Float, ageNanos: Long)

    /** What covers or splits the view, in physical pixels; [Viewport] builds the array. */
    @JvmStatic external fun nativeViewport(values: IntArray)

    /**
     * The user's settings: the bits [SystemSettings] sets, the font scale, how far a finger may
     * drift before it drags, and the locale tags in preference order, joined with commas.
     */
    @JvmStatic external fun nativeSettings(flags: Int, textScale: Float, touchSlop: Int, locales: String)

    /** The user brought the system bars back, or they hid again. */
    @JvmStatic external fun nativeSystemUiChanged(visible: Boolean)

    /** Other apps' text actions, as [TextServices] encodes them. */
    @JvmStatic external fun nativeProcessTextActions(actions: String)

    /** The app opened for [token] answered; a null [text] means it changed nothing. */
    @JvmStatic external fun nativeProcessTextResult(token: Long, succeeded: Boolean, text: String?)

    /** The prompt for the permission [code] closed, or never will. */
    @JvmStatic external fun nativePermissionResult(code: Int)

    /** What Android knows about a permission; see [Permissions] for these three. */
    @JvmStatic fun permissionFlags(code: Int): Int =
        (activity ?: context)?.let { Permissions.flags(it, activity, code) } ?: 0

    @JvmStatic fun requestPermission(code: Int): Boolean =
        activity?.let { Permissions.request(it, code) } ?: false

    @JvmStatic fun openAppSettings(): Boolean = activity?.let(Permissions::openSettings) ?: false

    /** Opens [address] in another app; false when none takes it or no activity is there to ask. */
    @JvmStatic fun setIconShortcuts(lines: String): Boolean = context?.let { IconShortcuts.set(it, lines) } ?: false

    @JvmStatic fun openLink(address: String): Boolean {
        val intent = Intent(Intent.ACTION_VIEW, Uri.parse(address))
            // Only what apps offer to links from anywhere, as browsers do.
            .addCategory(Intent.CATEGORY_BROWSABLE)
        return try {
            activity?.startActivity(intent) != null
        } catch (_: ActivityNotFoundException) {
            false
        } catch (error: SecurityException) {
            Log.w("Incular", error)
            false
        }
    }

    @JvmStatic fun openWebAuth(address: String, redirect: String, state: String): Boolean =
        activity?.let { WebAuth.open(it, address, redirect, state) } ?: false
    @JvmStatic fun cancelWebAuth(state: String): Boolean {
        activity?.let { WebAuth.cancel(it, state) } ?: return false
        return true
    }
    @JvmStatic external fun nativeWebAuthResult(address: String, redirect: String, state: String): Boolean
    @JvmStatic external fun nativeWebAuthCancelled(state: String)

    @JvmStatic external fun nativeSpellCheckerAvailable(available: Boolean)

    /** The misspelled words of the last checked text, as [TextServices] encodes them. */
    @JvmStatic external fun nativeSpellingResults(results: String?)

    /** A picture from the keyboard; returns whether the field took it. */
    @JvmStatic external fun nativeKeyboardContent(client: Long, mimeType: String, uri: String, data: ByteArray): Boolean

    /** Names the fields a password manager may fill, through [addAutofillField]. */
    @JvmStatic external fun nativeAutofillFields()

    /** Fills one of those fields. */
    @JvmStatic external fun nativeAutofill(field: Long, text: String)

    @JvmStatic fun addAutofillField(id: Long, active: Boolean, hints: String, placeholder: String?, text: String, left: Int, top: Int, right: Int, bottom: Int) {
        input?.autofill?.add(id, active, hints, placeholder, text, Rect(left, top, right, bottom))
    }

    /** Whether anything listens to accessibility events, and whether a finger explores the screen. */
    @JvmStatic external fun nativeAccessibilityState(enabled: Boolean, exploresTouch: Boolean)

    /** Describes a virtual view for [AccessibilityBridge]; null when there is none. */
    @JvmStatic external fun nativeAccessibilityNode(id: Int): ByteArray?

    /** The virtual view with the input focus or the screen reader's focus, or -1. */
    @JvmStatic external fun nativeAccessibilityFocus(input: Boolean): Int

    /** An `AccessibilityNodeInfo` action; a selection of -1 means none came with it. */
    @JvmStatic external fun nativeAccessibilityAction(
        id: Int, action: Int, selectionStart: Int, selectionEnd: Int, granularity: Int,
        extendSelection: Boolean, text: String?,
    ): Boolean

    /** The exploring finger moved, or [left] the screen. */
    @JvmStatic external fun nativeAccessibilityHover(x: Float, y: Float, left: Boolean)

    @JvmStatic fun sendAccessibilityEvents(events: ByteArray) {
        input?.accessibility?.send(events)
    }

    /** Returns why the view could not be made, or null; see [PlatformViewHost] for the rest too. */
    @JvmStatic fun createPlatformView(id: Long, viewType: String, params: ByteArray, direction: Int): String? =
        PlatformViewHost.create(id, viewType, params, direction)

    @JvmStatic fun placePlatformView(
        id: Long, left: Int, top: Int, right: Int, bottom: Int,
        visibleLeft: Int, visibleTop: Int, visibleRight: Int, visibleBottom: Int,
    ) {
        PlatformViewHost.place(
            id, Rect(left, top, right, bottom), Rect(visibleLeft, visibleTop, visibleRight, visibleBottom),
        )
    }

    @JvmStatic fun setPlatformViewDirection(id: Long, direction: Int) = PlatformViewHost.setDirection(id, direction)

    @JvmStatic fun touchPlatformView(id: Long, event: Long, cancelled: Boolean) =
        PlatformViewHost.touch(id, event, cancelled)

    @JvmStatic fun rejectPlatformViewGesture(id: Long) = PlatformViewHost.rejectGesture(id)

    @JvmStatic fun clearPlatformViewFocus(id: Long) = PlatformViewHost.clearFocus(id)

    @JvmStatic fun closePlatformViewToReaders(id: Long) = PlatformViewHost.closeToReaders(id)

    @JvmStatic fun disposePlatformView(id: Long) = PlatformViewHost.dispose(id)

    /** A native view, or something in it, took the input focus. */
    @JvmStatic external fun nativePlatformViewFocused(id: Long)

    /** The activity Rust gives to Android's API. */
    @JvmStatic fun currentActivity(): Activity? = activity

    /** An activity that [ActivityResults] opened has closed. */
    @JvmStatic external fun nativeActivityResult(request: Int, result: Int, data: Intent?)

    /** No result will come for [request]. */
    @JvmStatic external fun nativeActivityAbandoned(request: Int)

    /** [intent] opened the app or reached it. */
    @JvmStatic external fun nativeIntent(intent: Intent)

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

    /** The activity's surface shows the app now, so the launch screen may go. */
    @JvmStatic fun firstFrameShown() {
        activity?.firstFrameShown()
    }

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

    @JvmStatic fun setAppKeepsScreenOn(on: Boolean) {
        appKeepsScreenOn = on
        keepScreenOn()
    }

    /** The view may be a new one, such as after the activity was made again. */
    private fun keepScreenOn() {
        input?.keepScreenOn = appKeepsScreenOn || videoKeepsScreenOn
    }

    @JvmStatic fun hasVibrator(): Boolean = context?.getSystemService(Vibrator::class.java)?.hasVibrator() == true

    /**
     * Ordinals are defined by the Rust JNI bridge, not by the SDK constants. Returns whether
     * Android plays the effect: not while the user has haptics turned off.
     */
    @JvmStatic fun performFrameworkHaptic(kind: Int): Boolean {
        val effect = when (kind) {
            0 -> HapticFeedbackConstants.LONG_PRESS
            1 -> HapticFeedbackConstants.VIRTUAL_KEY
            2 -> HapticFeedbackConstants.KEYBOARD_TAP
            3 -> HapticFeedbackConstants.CONTEXT_CLICK
            4 -> HapticFeedbackConstants.CLOCK_TICK
            5 -> if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.CONFIRM else return false
            6 -> if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.KEYBOARD_TAP else return false
            7 -> if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.REJECT else return false
            else -> return false
        }
        return activity?.window?.decorView?.performHapticFeedback(effect) == true
    }

    @JvmStatic fun setSystemUiOverlayStyle(statusIcons: Int, navIcons: Int, statusColor: Int, navColor: Int, flags: Int) {
        activity?.systemBars?.setStyle(SystemBars.Style(statusIcons, navIcons, statusColor, navColor, flags))
    }

    /** One of [SystemBars]' modes. */
    @JvmStatic fun setSystemUiMode(mode: Int) {
        activity?.systemBars?.setMode(mode)
    }

    @JvmStatic fun setSystemUiOverlays(top: Boolean, bottom: Boolean) {
        activity?.systemBars?.setOverlays(top, bottom)
    }

    @JvmStatic fun restoreSystemUi() {
        activity?.systemBars?.restore()
    }

    /** An `ActivityInfo.SCREEN_ORIENTATION_*` value. */
    @JvmStatic fun setRequestedOrientation(orientation: Int) {
        activity?.systemBars?.setOrientation(orientation)
    }

    @JvmStatic fun setTaskDescription(label: String?, color: Int) {
        activity?.systemBars?.setTaskDescription(label, color)
    }

    @JvmStatic fun contentSensitivity(): Int = activity?.systemBars?.contentSensitivity ?: -1

    @JvmStatic fun setContentSensitivity(sensitivity: Int) {
        activity?.systemBars?.contentSensitivity = sensitivity
    }

    @JvmStatic fun setPointerIcon(type: Int) {
        activity?.systemBars?.setPointerIcon(type)
    }

    /** Starts a spell check; `nativeSpellingResults` answers. False when there is no checker. */
    @JvmStatic fun checkSpelling(locale: String, text: String): Boolean =
        activity?.textServices?.checkSpelling(locale, text) == true

    @JvmStatic fun processText(token: Long, id: String, text: String, readOnly: Boolean) {
        activity?.textServices?.processText(token, id, text, readOnly)
            ?: nativeProcessTextResult(token, false, null)
    }

    @JvmStatic fun shareText(text: String) {
        activity?.textServices?.share(text)
    }

    @JvmStatic fun finishAfterDeferredBack() {
        activity?.finish()
    }

    internal fun isCurrentInput(view: IncularInputView): Boolean = input === view

    @JvmStatic fun showTextInput(client: Long, inputType: Int, imeOptions: Int, text: String, selStart: Int, selEnd: Int, compStart: Int, compEnd: Int, languageTags: String?, contentTypes: String?) {
        input?.attach(client, inputType, imeOptions, text, selStart, selEnd, compStart, compEnd, languageTags, contentTypes)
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

    /** The clipboard has new contents; see [SystemClipboard.watch]. */
    @JvmStatic external fun nativeClipboardChanged()

    /** The device uses another network, or none; see [NetworkWatcher]. */
    @JvmStatic external fun nativeNetworkChanged(isOnline: Boolean, kind: Int, isMetered: Boolean)
}
