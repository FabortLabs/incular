package dev.incular

import android.app.Activity
import android.content.MutableContextWrapper
import android.graphics.Rect
import android.os.Build
import android.os.SystemClock
import android.util.Log
import android.view.Gravity
import android.view.MotionEvent
import android.view.SurfaceView
import android.view.View
import android.view.ViewTreeObserver
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inputmethod.InputMethodManager
import android.widget.FrameLayout
import java.lang.reflect.InvocationTargetException

/**
 * Shows the native views of `AndroidView` widgets above the surface Incular draws into.
 *
 * Like the engine it outlives the activity: when Android recreates one, the same views move into
 * the new [Layer]. As in Flutter, a touch on a view goes to the engine first, and the view gets the
 * original events once Incular's gesture arena gave the gesture to it.
 */
internal object PlatformViewHost {
    private const val TAG = "Incular"

    private val frames = LinkedHashMap<Long, Frame>()
    private var layer: Layer? = null
    private var focused: Long? = null
    private val focusListener = ViewTreeObserver.OnGlobalFocusChangeListener { _, _ -> focusChanged() }

    /** Whether the keyboard belongs to one of the views rather than to a text field of the app. */
    val hasFocus: Boolean get() = focused != null

    fun backOwner(): Long? = focused?.takeIf { frames[it]?.platformView?.canHandleBack() == true }
    fun handleBack(owner: Long? = backOwner()): Boolean =
        owner != null && owner == focused && frames[owner]?.platformView?.handleBack() == true
    fun backAvailabilityChanged() {
        (layer?.activity as? IncularActivity)?.updateBackCallback()
    }

    fun attach(layer: Layer) {
        this.layer?.let(::detach)
        this.layer = layer
        for (frame in frames.values) {
            frame.baseContext.baseContext = layer.activity
            layer.addView(frame)
        }
        layer.viewTreeObserver.addOnGlobalFocusChangeListener(focusListener)
    }

    fun detach(layer: Layer) {
        if (this.layer !== layer) return
        layer.viewTreeObserver.removeOnGlobalFocusChangeListener(focusListener)
        layer.removeAllViews()
        this.layer = null
        focused = null
        // Views that wait for the next activity must not keep the last one alive.
        for (frame in frames.values) frame.baseContext.baseContext = layer.activity.applicationContext
    }

    /** Makes a view, hidden until it is placed. Returns what went wrong, or null. */
    fun create(id: Long, viewType: String, params: ByteArray, direction: Int): String? {
        val layer = layer ?: return "there is no activity to show the view in"
        if (id in frames) return null
        val context = MutableContextWrapper(layer.activity)
        val made = try {
            val factory = PlatformViewFactory.find(viewType)
                ?: return "no factory is registered for the native view type \"$viewType\""
            factory.create(context, id, params)
        } catch (error: InvocationTargetException) {
            return failure(viewType, error.targetException)
        } catch (error: Exception) {
            return failure(viewType, error)
        }
        if (made.view.parent != null) return "the native view of type \"$viewType\" already has a parent"
        val frame = Frame(context, made)
        made.view.layoutDirection = direction
        frames[id] = frame
        layer.addView(frame)
        return null
    }

    private fun failure(viewType: String, error: Throwable): String {
        Log.e(TAG, "cannot create the native view of type \"$viewType\"", error)
        return error.toString()
    }

    /** Moves a view, or hides it when [visible] is empty. Both rectangles are pixels of the window. */
    fun place(id: Long, bounds: Rect, visible: Rect) {
        frames[id]?.place(bounds, visible)
    }

    fun setDirection(id: Long, direction: Int) {
        frames[id]?.platformView?.view?.layoutDirection = direction
    }

    /** Gives a view the event the engine got as [event]; without one, a [cancelled] gesture ends. */
    fun touch(id: Long, event: Long, cancelled: Boolean) {
        frames[id]?.replay(event, cancelled)
    }

    fun rejectGesture(id: Long) {
        frames[id]?.isLost = true
    }

    fun clearFocus(id: Long) {
        frames[id]?.platformView?.view?.clearFocus()
    }

    fun dispose(id: Long) {
        val frame = frames.remove(id) ?: return
        frame.removeAllViews()
        frame.forgetTouches()
        layer?.removeView(frame)
        // Nothing takes the focus from a view that is gone, and its keyboard would stay.
        focusChanged()
        try {
            frame.platformView.dispose()
        } catch (error: RuntimeException) {
            Log.e(TAG, "disposing a native view failed", error)
        }
    }

    /**
     * The view for a screen reader, which reaches it only through the widget's semantics:
     * [virtualParent] among the virtual views of [surface].
     */
    fun accessibleView(id: Long, surface: View, virtualParent: Int): View? {
        val view = frames[id]?.platformView?.view ?: return null
        view.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
        // Without its place in the tree a reader takes the view for the end of the list it is in.
        if (Build.VERSION.SDK_INT >= 29) {
            when (val delegate = view.accessibilityDelegate) {
                null -> view.accessibilityDelegate = Placement(surface, virtualParent)
                is Placement -> {
                    delegate.surface = surface
                    delegate.virtualParent = virtualParent
                }
            }
        }
        return view
    }

    /** Hangs a view into the virtual tree, unless it has a delegate of its own. */
    private class Placement(var surface: View, var virtualParent: Int) : View.AccessibilityDelegate() {
        override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(host, info)
            info.setParent(surface, virtualParent)
        }
    }

    fun closeToReaders(id: Long) {
        frames[id]?.platformView?.view?.importantForAccessibility =
            View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
    }

    private fun focusChanged() {
        val layer = layer ?: return
        val now = frames.entries.firstOrNull { it.value.hasFocus() }?.key
        if (now == focused) return
        focused = now
        backAvailabilityChanged()
        if (now != null) {
            IncularNative.nativePlatformViewFocused(now)
        } else if (IncularNative.input?.onCheckIsTextEditor() != true) {
            val keyboard = layer.context.getSystemService(InputMethodManager::class.java)
            keyboard?.hideSoftInputFromWindow(layer.windowToken, 0)
        }
    }

    /** What covers the Incular surface; the views are its only children. */
    class Layer(val activity: Activity, private val forward: (MotionEvent, Long) -> Boolean) :
        FrameLayout(activity) {
        fun forwardTouch(event: MotionEvent, id: Long): Boolean = forward(event, id)

        /** A reader finds the views among the app's own elements; see `accessibleView`. */
        override fun addChildrenForAccessibility(outChildren: ArrayList<View>) {}
    }

    /** Holds one view, clips it, and takes its touches first. */
    private class Frame(val baseContext: MutableContextWrapper, val platformView: PlatformView) :
        FrameLayout(baseContext) {
        /** Copies of the touches the engine is still deciding about, by the number it knows them by. */
        private val touches = LinkedHashMap<Long, MotionEvent>()
        private var isTouched = false

        /** Incular took the current gesture, so the view gets none of it. */
        var isLost = false

        init {
            visibility = INVISIBLE
            val view = platformView.view
            // Shown to readers once the widget's semantics refer to it.
            view.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            // Its surface would otherwise be behind Incular's.
            if (view is SurfaceView) view.setZOrderMediaOverlay(true)
            addView(view, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        }

        fun place(bounds: Rect, visible: Rect) {
            if (visible.isEmpty) {
                visibility = INVISIBLE
                return
            }
            val params = layoutParams as LayoutParams
            if (params.width != bounds.width() || params.height != bounds.height() ||
                params.leftMargin != bounds.left || params.topMargin != bounds.top
            ) {
                params.width = bounds.width()
                params.height = bounds.height()
                params.leftMargin = bounds.left
                params.topMargin = bounds.top
                // Margins are pixels from the left in either direction.
                params.gravity = Gravity.LEFT or Gravity.TOP
                layoutParams = params
            }
            clipBounds = Rect(visible).apply { offset(-bounds.left, -bounds.top) }.takeIf { visible != bounds }
            visibility = VISIBLE
        }

        override fun generateDefaultLayoutParams() = LayoutParams(0, 0)

        override fun onInterceptTouchEvent(event: MotionEvent): Boolean = true

        // The view decides what a tap means, once it gets one.
        @Suppress("ClickableViewAccessibility")
        override fun onTouchEvent(event: MotionEvent): Boolean {
            val layer = parent as? Layer ?: return false
            if (event.actionMasked == MotionEvent.ACTION_DOWN) {
                isLost = false
            } else if (isLost && event.actionMasked == MotionEvent.ACTION_MOVE) {
                // Incular scrolls smoother with the samples as they come.
                requestUnbufferedDispatch(event)
            }
            val id = ++lastTouch
            touches[id] = MotionEvent.obtain(event)
            if (touches.size > MAXIMUM_TOUCHES) touches.remove(touches.keys.first())?.recycle()
            val inWindow = MotionEvent.obtain(event)
            inWindow.offsetLocation(left.toFloat(), top.toFloat())
            val taken = layer.forwardTouch(inWindow, id)
            inWindow.recycle()
            return taken
        }

        fun forgetTouches() {
            touches.values.forEach(MotionEvent::recycle)
            touches.clear()
        }

        fun replay(id: Long, cancelled: Boolean) {
            // Every pointer of an event arrives with the same number; the first one brings all.
            val event = touches.remove(id) ?: if (cancelled && isTouched) {
                val now = SystemClock.uptimeMillis()
                MotionEvent.obtain(now, now, MotionEvent.ACTION_CANCEL, 0f, 0f, 0)
            } else {
                return
            }
            isTouched = event.actionMasked != MotionEvent.ACTION_UP &&
                event.actionMasked != MotionEvent.ACTION_CANCEL
            platformView.view.dispatchTouchEvent(event)
            event.recycle()
        }
    }

    private var lastTouch = 0L

    /** More than any gesture the arena leaves undecided. */
    private const val MAXIMUM_TOUCHES = 512
}
