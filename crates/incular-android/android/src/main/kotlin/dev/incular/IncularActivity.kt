package dev.incular

import android.app.Activity
import android.content.ComponentCallbacks2
import android.content.Intent
import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import android.os.Looper
import android.util.SparseIntArray
import android.view.InputDevice
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.ViewConfiguration
import android.view.ViewTreeObserver
import android.widget.FrameLayout
import android.window.BackEvent
import android.window.OnBackAnimationCallback
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher

/**
 * Full-screen host for an Incular application.
 *
 * Loads the app's native library (manifest meta-data `dev.incular.lib_name`,
 * default `incular_app`), draws edge to edge into a [SurfaceView], and forwards
 * surface, touch, inset and lifecycle callbacks to the Rust engine. All policy
 * lives in Rust; this class only translates.
 */
open class IncularActivity : Activity(), SurfaceHolder.Callback {
    private lateinit var surfaceView: IncularInputView
    private lateinit var nativeViews: PlatformViewHost.Layer
    private var started = false
    /** The density Rust last heard of with the surface. */
    private var surfaceDensity = 0f
    internal lateinit var systemBars: SystemBars
        private set
    internal lateinit var textServices: TextServices
        private set
    private lateinit var viewport: Viewport
    private lateinit var settings: SystemSettings
    private var frameworkHandlesBack = false
    private var nativeBackGestureActive = false
    private var backCallback: OnBackInvokedCallback? = null
    /**
     * Android takes the launch screen away once the window has drawn, so the window waits until
     * there is a frame to see. The surface is made ready before the window draws.
     */
    private val firstDraw = ViewTreeObserver.OnPreDrawListener { false }
    private val mouseButtons = SparseIntArray()

    private companion object {
        /** Incular's pointer-button bits, the same values as incular-core's `*_POINTER_BUTTON` constants. */
        const val BUTTON_PRIMARY = 1
        const val BUTTON_SECONDARY = 2
        const val BUTTON_TERTIARY = 4
        const val BUTTON_BACK = 8
        const val BUTTON_FORWARD = 16

        /** Sample actions, the codes `IncularNative.nativeTouch` documents. */
        const val PHASE_DOWN = 0
        const val PHASE_MOVE = 1
        const val PHASE_UP = 2
        const val PHASE_CANCEL = 3
        const val PHASE_HOVER_ENTER = 4
        const val PHASE_HOVER_EXIT = 5

        private const val BACK_START = 0
        private const val BACK_PROGRESS = 1
        private const val BACK_COMMIT = 2
        private const val BACK_CANCEL = 3

        private const val LIFECYCLE_RESUMED = 0
        private const val LIFECYCLE_PAUSED = 1
        private const val LIFECYCLE_STOPPED = 2
        private const val LIFECYCLE_DETACHED = 3

        /** Passed as a history index to mean the event's current sample rather than a historical one. */
        const val CURRENT_SAMPLE = -1
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        System.loadLibrary(IncularNative.libraryName(this, componentName))
        surfaceView = IncularInputView(this)
        systemBars = SystemBars(this, surfaceView)
        textServices = TextServices(this)
        viewport = Viewport(this, surfaceView) { isShown }
        settings = SystemSettings(this) { if (isShown) sendSettings(resources.configuration) }
        surfaceView.holder.addCallback(this)
        surfaceView.setOnTouchListener { _, event -> forwardTouch(event) }
        surfaceView.setOnHoverListener { _, event -> forwardHover(event) }
        surfaceView.setOnGenericMotionListener { _, event -> forwardGenericMotion(event) }
        val keyboardInsets = KeyboardInsets(surfaceView, viewport::update)
        surfaceView.setOnApplyWindowInsetsListener { view, insets ->
            keyboardInsets.apply(insets)
            view.onApplyWindowInsets(insets)
        }
        nativeViews = PlatformViewHost.Layer(this, ::forwardTouch)
        setContentView(
            FrameLayout(this).apply {
                addView(surfaceView)
                addView(nativeViews)
            },
        )
        // Android keeps the saved state only until someone closes the app. The app's own is in
        // its files, saved when it stops.
        started = attach(savedInstanceState != null)
        if (!started) {
            finish()
            return
        }
        if (savedInstanceState == null) sendIntent(intent)
        else if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0) WebAuth.consume(this, intent)
        surfaceView.viewTreeObserver.addOnPreDrawListener(firstDraw)
        sendSettings(resources.configuration)
        settings.observe()
        viewport.observeFolds()
        surfaceView.accessibility.observe()
        // Asking the package manager takes a while; nothing needs it before the first frame.
        Looper.myQueue().addIdleHandler {
            if (isShown) textServices.sendProcessTextActions()
            Notifications.restore(applicationContext)
            false
        }
    }

    /** Android repeats the intent when it restores the activity or opens it from the recent apps. */
    private fun sendIntent(intent: Intent) {
        if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0 && !WebAuth.consume(this, intent)) IncularNative.nativeIntent(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (started) sendIntent(intent)
    }

    internal fun firstFrameShown() {
        surfaceView.viewTreeObserver.removeOnPreDrawListener(firstDraw)
        surfaceView.invalidate()
    }

    /** Makes this the activity Rust draws into. Returns whether the app runs. */
    private fun attach(endedBySystem: Boolean = false): Boolean {
        IncularNative.input = surfaceView
        IncularNative.activity = this
        PlatformViewHost.attach(nativeViews)
        return IncularNative.create(applicationContext, filesDir.absolutePath, endedBySystem)
    }

    /**
     * Another activity of the app, such as one opened from a link in another task, may have taken
     * the engine over since this one was last seen.
     */
    private fun takeBack() {
        if (!started || isShown) return
        setFrameworkHandlesBack(false)
        attach()
        sendSettings(resources.configuration)
        viewport.send()
        surfaceView.accessibility.sendState()
        systemBars.restore()
        val holder = surfaceView.holder
        if (holder.surface.isValid) reportSurface(holder)
    }

    /** Whether the app runs and this is the activity Rust draws into. */
    private val isShown: Boolean get() = started && IncularNative.activity === this

    @Deprecated("Android's own result API needs no library")
    @Suppress("DEPRECATION")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (!textServices.onActivityResult(requestCode, resultCode, data) &&
            !ActivityResults.onResult(requestCode, resultCode, data)
        ) {
            super.onActivityResult(requestCode, resultCode, data)
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        if (!Permissions.onResult(this, requestCode, grantResults)) {
            super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        }
    }

    /**
     * Claim the Android callback only while a committed route or PopScope
     * consumes Back. At an unguarded root, Android keeps its own cross-
     * activity or back-to-home predictive animation.
     */
    internal fun setFrameworkHandlesBack(handles: Boolean) {
        frameworkHandlesBack = handles
        updateBackCallback()
    }

    internal fun updateBackCallback() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        if ((frameworkHandlesBack || nativeBackGestureActive || PlatformViewHost.backOwner() != null) && started) {
            if (backCallback != null) return
            val callback = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                createAnimatedBackCallback()
            } else {
                OnBackInvokedCallback { if (!PlatformViewHost.handleBack() && !IncularNative.nativeBack()) finish() }
            }
            onBackInvokedDispatcher.registerOnBackInvokedCallback(
                OnBackInvokedDispatcher.PRIORITY_DEFAULT,
                callback,
            )
            backCallback = callback
        } else {
            backCallback?.let(onBackInvokedDispatcher::unregisterOnBackInvokedCallback)
            backCallback = null
        }
    }

    private fun createAnimatedBackCallback(): OnBackInvokedCallback = object : OnBackAnimationCallback {
        private var owner: Long? = null
        private var gesture = false
        override fun onBackStarted(event: BackEvent) {
            gesture = true
            owner = PlatformViewHost.backOwner()
            nativeBackGestureActive = owner != null
            if (owner != null) return
            IncularNative.nativeBackGesture(BACK_START, event.touchX, event.touchY, event.progress, event.swipeEdge)
        }

        override fun onBackProgressed(event: BackEvent) {
            if (owner != null) return
            IncularNative.nativeBackGesture(BACK_PROGRESS, event.touchX, event.touchY, event.progress, event.swipeEdge)
        }

        override fun onBackInvoked() {
            val nativeOwner = owner
            val hadGesture = gesture
            owner = null
            gesture = false
            nativeBackGestureActive = false
            if (!hadGesture && PlatformViewHost.handleBack()) {
                updateBackCallback()
                return
            }
            if (nativeOwner != null) {
                // If ownership changed while the gesture was in flight, do not
                // send Back into a different view or commit an unstarted route.
                PlatformViewHost.handleBack(nativeOwner)
                updateBackCallback()
                return
            }
            if (!IncularNative.nativeBackGesture(BACK_COMMIT, 0f, 0f, 0f, 0)) finish()
        }

        override fun onBackCancelled() {
            gesture = false
            nativeBackGestureActive = false
            if (owner != null) { owner = null; updateBackCallback(); return }
            IncularNative.nativeBackGesture(BACK_CANCEL, 0f, 0f, 0f, 0)
        }
    }

    @Deprecated("Android 13+ uses the mounted OnBackInvokedCallback")
    @Suppress("DEPRECATION")
    override fun onBackPressed() {
        if (started && (PlatformViewHost.handleBack() || IncularNative.nativeBack())) return
        super.onBackPressed()
    }

    @Suppress("DEPRECATION", "OVERRIDE_DEPRECATION")
    override fun onLowMemory() {
        super.onLowMemory()
        if (isShown) IncularNative.nativeMemoryWarning()
    }

    @Suppress("DEPRECATION")
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        // This includes UI_HIDDEN: since Android 14 it is often the only level an app gets before
        // the system ends it.
        if (isShown && level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW) {
            IncularNative.nativeMemoryWarning()
        }
    }

    override fun onDestroy() {
        if (started) {
            settings.stopObserving()
            viewport.stopObserving()
            surfaceView.accessibility.stopObserving()
        }
        PlatformViewHost.detach(nativeViews)
        textServices.close()
        if (IncularNative.activity === this) {
            if (started) IncularNative.nativeLifecycle(LIFECYCLE_DETACHED)
            IncularNative.activity = null
        }
        Permissions.detach(this)
        ActivityResults.detach(this)
        started = false
        nativeBackGestureActive = false
        setFrameworkHandlesBack(false)
        if (IncularNative.input === surfaceView) IncularNative.input = null
        super.onDestroy()
    }

    private val density: Float get() = resources.displayMetrics.density

    override fun surfaceCreated(holder: SurfaceHolder) {}

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        if (isShown) reportSurface(holder)
    }

    private fun reportSurface(holder: SurfaceHolder) {
        val size = holder.surfaceFrame
        surfaceDensity = density
        if (IncularNative.surface === holder) {
            IncularNative.nativeSurfaceChanged(size.width(), size.height(), density)
        } else {
            IncularNative.setFrameRateHint(0)
            IncularNative.surface = holder
            IncularNative.nativeSurfaceCreated(holder.surface, size.width(), size.height(), density)
        }
    }

    /**
     * Rust must let go of the surface before this returns, even when the activity is gone already.
     * The surface of a newer activity is not this one's to take away.
     */
    override fun surfaceDestroyed(holder: SurfaceHolder) {
        if (IncularNative.surface !== holder) return
        IncularNative.setFrameRateHint(0)
        IncularNative.surface = null
        IncularNative.nativeSurfaceDestroyed()
    }

    /** Touch contacts, stylus contacts and mouse drags; [id] names [event] to [PlatformViewHost]. */
    private fun forwardTouch(event: MotionEvent, id: Long = 0): Boolean {
        if (!started) return false
        val index = event.actionIndex
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN,
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> {
                if (event.getToolType(index) == MotionEvent.TOOL_TYPE_MOUSE) {
                    forwardMouseButtons(event, index, id)
                } else {
                    val down = event.actionMasked == MotionEvent.ACTION_DOWN ||
                        event.actionMasked == MotionEvent.ACTION_POINTER_DOWN
                    send(event, index, if (down) PHASE_DOWN else PHASE_UP, changed = BUTTON_PRIMARY, id = id)
                }
            }
            MotionEvent.ACTION_MOVE -> {
                // Historical samples come first, each stamped with the time it was recorded.
                for (h in 0 until event.historySize) {
                    for (i in 0 until event.pointerCount) send(event, i, PHASE_MOVE, h, id = id)
                }
                for (i in 0 until event.pointerCount) send(event, i, PHASE_MOVE, id = id)
            }
            MotionEvent.ACTION_CANCEL -> {
                mouseButtons.delete(event.deviceId)
                for (i in 0 until event.pointerCount) send(event, i, PHASE_CANCEL, id = id)
            }
            else -> return false
        }
        return true
    }

    /** Hover follows Android's separate hover dispatch path. */
    private fun forwardHover(event: MotionEvent): Boolean {
        if (!started) return false
        if (surfaceView.accessibility.onHover(event)) return true
        when (event.actionMasked) {
            MotionEvent.ACTION_HOVER_ENTER -> {
                // The runtime takes no position from an entry, and a mouse may rest where it came in.
                send(event, 0, PHASE_HOVER_ENTER)
                send(event, 0, PHASE_MOVE)
            }
            MotionEvent.ACTION_HOVER_MOVE -> {
                for (h in 0 until event.historySize) send(event, 0, PHASE_MOVE, h)
                send(event, 0, PHASE_MOVE)
            }
            MotionEvent.ACTION_HOVER_EXIT -> send(event, 0, PHASE_HOVER_EXIT)
            else -> return false
        }
        return true
    }

    private fun forwardGenericMotion(event: MotionEvent): Boolean {
        if (!started || !event.isFromSource(InputDevice.SOURCE_CLASS_POINTER)) return false
        when (event.actionMasked) {
            MotionEvent.ACTION_BUTTON_PRESS, MotionEvent.ACTION_BUTTON_RELEASE -> {
                val index = event.actionIndex
                if (event.getToolType(index) != MotionEvent.TOOL_TYPE_MOUSE) return false
                forwardMouseButtons(event, index)
            }
            MotionEvent.ACTION_SCROLL -> {
                // Positive axis values scroll up and left; Incular's scroll deltas point down and right.
                val config = ViewConfiguration.get(this)
                IncularNative.nativeScroll(
                    event.x, event.y,
                    -event.getAxisValue(MotionEvent.AXIS_HSCROLL) * config.scaledHorizontalScrollFactor,
                    -event.getAxisValue(MotionEvent.AXIS_VSCROLL) * config.scaledVerticalScrollFactor,
                    ageNanos(eventTimeNanos(event, CURRENT_SAMPLE)),
                )
            }
            else -> return false
        }
        return true
    }

    /** Android sends both touch and generic events for the first press and last release. */
    private fun forwardMouseButtons(event: MotionEvent, index: Int, id: Long = 0) {
        val device = event.deviceId
        val previous = mouseButtons.get(device)
        val buttons = buttonMask(event.buttonState)
        if (buttons == 0) mouseButtons.delete(device) else mouseButtons.put(device, buttons)
        var changed = previous xor buttons
        while (changed != 0) {
            val button = Integer.lowestOneBit(changed)
            val phase = if (buttons and button != 0) PHASE_DOWN else PHASE_UP
            send(event, index, phase, changed = button, id = id)
            changed = changed xor button
        }
    }

    /**
     * Sends pointer [index] of [event] as sample [history] (or the current sample for
     * [CURRENT_SAMPLE]) with a `PHASE_*` action.
     */
    private fun send(
        event: MotionEvent, index: Int, action: Int, history: Int = CURRENT_SAMPLE, changed: Int = 0, id: Long = 0,
    ) {
        val current = history == CURRENT_SAMPLE
        val tool = event.getToolType(index)
        val stylus = tool == MotionEvent.TOOL_TYPE_STYLUS || tool == MotionEvent.TOOL_TYPE_ERASER
        val hovering = event.actionMasked == MotionEvent.ACTION_HOVER_ENTER ||
            event.actionMasked == MotionEvent.ACTION_HOVER_MOVE ||
            event.actionMasked == MotionEvent.ACTION_HOVER_EXIT
        val buttons = when {
            action == PHASE_CANCEL || action == PHASE_HOVER_EXIT -> 0
            tool == MotionEvent.TOOL_TYPE_MOUSE -> buttonMask(event.buttonState)
            // Only the tip presses primary; a stylus can report its barrel button in hover as well.
            else -> (if (!hovering && (action == PHASE_DOWN || action == PHASE_MOVE)) BUTTON_PRIMARY else 0) or
                (if (stylus) buttonMask(event.buttonState) else 0)
        }
        IncularNative.nativeTouch(
            event.getPointerId(index), event.deviceId, action,
            if (current) event.getX(index) else event.getHistoricalX(index, history),
            if (current) event.getY(index) else event.getHistoricalY(index, history),
            if (current) event.getPressure(index) else event.getHistoricalPressure(index, history),
            tool, buttons, changed,
            ageNanos(eventTimeNanos(event, history)),
            if (stylus) axis(event, MotionEvent.AXIS_TILT, index, history) else Float.NaN,
            if (stylus) axis(event, MotionEvent.AXIS_ORIENTATION, index, history) else Float.NaN,
            id,
        )
    }

    private fun axis(event: MotionEvent, axis: Int, index: Int, history: Int): Float =
        if (history == CURRENT_SAMPLE) event.getAxisValue(axis, index)
        else event.getHistoricalAxisValue(axis, index, history)

    /**
     * When a sample was recorded, on the `System.nanoTime` clock: both are CLOCK_MONOTONIC.
     * Before API 34 the event times are milliseconds.
     */
    private fun eventTimeNanos(event: MotionEvent, history: Int): Long {
        if (Build.VERSION.SDK_INT >= 34) {
            return if (history == CURRENT_SAMPLE) event.eventTimeNanos else event.getHistoricalEventTimeNanos(history)
        }
        val millis = if (history == CURRENT_SAMPLE) event.eventTime else event.getHistoricalEventTime(history)
        return millis * 1_000_000L
    }

    /** How long ago a sample recorded at [eventNanos] was taken, never negative. */
    private fun ageNanos(eventNanos: Long): Long = (System.nanoTime() - eventNanos).coerceAtLeast(0L)

    /** Incular's pointer-button mask for Android's `MotionEvent.BUTTON_*` bits, as Flutter maps them. */
    private fun buttonMask(androidButtons: Int): Int {
        var mask = 0
        if (androidButtons and MotionEvent.BUTTON_PRIMARY != 0) mask = mask or BUTTON_PRIMARY
        if (androidButtons and (MotionEvent.BUTTON_SECONDARY or MotionEvent.BUTTON_STYLUS_PRIMARY) != 0) {
            mask = mask or BUTTON_SECONDARY
        }
        if (androidButtons and (MotionEvent.BUTTON_TERTIARY or MotionEvent.BUTTON_STYLUS_SECONDARY) != 0) {
            mask = mask or BUTTON_TERTIARY
        }
        if (androidButtons and MotionEvent.BUTTON_BACK != 0) mask = mask or BUTTON_BACK
        if (androidButtons and MotionEvent.BUTTON_FORWARD != 0) mask = mask or BUTTON_FORWARD
        return mask
    }

    override fun onStart() {
        super.onStart()
        takeBack()
    }

    override fun onResume() {
        super.onResume()
        WebAuth.onResume(this)
        takeBack()
        if (isShown) {
            systemBars.restore()
            // Settings changes do not necessarily recreate the activity.
            sendSettings(resources.configuration)
            IncularNative.nativeLifecycle(LIFECYCLE_RESUMED)
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (isShown) IncularNative.nativeWindowFocus(hasFocus)
        if (hasFocus) {
            WebAuth.onResume(this)
            SystemClipboard.check(applicationContext)
        }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        if (!isShown) return
        sendSettings(newConfig)
        // Android reports no surface change when only the density changed.
        if (IncularNative.surface === surfaceView.holder && surfaceDensity != density) {
            reportSurface(surfaceView.holder)
        }
    }

    private fun sendSettings(config: Configuration) {
        settings.send(config)
        IncularNative.nativeSpellCheckerAvailable(textServices.isSpellCheckerAvailable())
    }

    override fun onPause() {
        if (isShown) IncularNative.nativeLifecycle(LIFECYCLE_PAUSED)
        WebAuth.onPause()
        super.onPause()
    }

    override fun onStop() {
        if (isShown) IncularNative.nativeLifecycle(LIFECYCLE_STOPPED)
        super.onStop()
    }
}
