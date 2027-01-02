package dev.incular.gamepad

import android.app.Activity
import android.content.Context
import android.hardware.input.InputManager
import android.os.Handler
import android.os.Looper
import java.lang.ref.WeakReference
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.Window

/** Optional, activity-local observer. It does not consume ordinary key events. */
object Gamepads {
    private const val LIMIT = 32
    private var owner = WeakReference<Activity>(null)
    private var generation = 0L
    private var callback = WeakReference<Observer>(null)
    private val handler = Handler(Looper.getMainLooper())
    private var failed = false
    private var installed = false
    private var manager: InputManager? = null
    private var listener: InputManager.InputDeviceListener? = null
    private data class Slot(val key: Long, val descriptor: String, val name: String)
    private val slots = HashMap<Int, Slot>()
    private val states = HashMap<Long, State>()
    private var nextKey = 1L
    private var dirty = true
    private fun supported(device: InputDevice) = device.supportsSource(InputDevice.SOURCE_GAMEPAD)

    private fun key(device: InputDevice): Long? {
        val existing = slots[device.id]
        if (existing?.descriptor == device.descriptor) return existing.key
        if (existing != null) states.remove(existing.key)
        if (slots.size >= LIMIT && existing == null) return null
        val slot = Slot(nextKey++, device.descriptor, device.name)
        slots[device.id] = slot
        return slot.key
    }
    private fun refresh() {
        val devices = InputDevice.getDeviceIds().asSequence().mapNotNull { InputDevice.getDevice(it) }
            .filter { supported(it) }.toList()
        val present = devices.map { it.id }.toHashSet()
        slots.entries.removeAll { (id, slot) ->
            if (id in present) false else { states.remove(slot.key); true }
        }
        for (device in devices) key(device)
        dirty = false
    }

    class Snapshot(val key: Long, val name: String, val values: FloatArray,
                   val pressed: Int, val baseline: Int, val observedPress: Int)

    private class State {
        val keys = FloatArray(17) { Float.NaN }
        val motion = FloatArray(17) { Float.NaN }
        val axes = FloatArray(4) { Float.NaN }
        var firstMotion = true
        var baseline = 0
        var observedPress = 0
        fun snapshot(key: Long, name: String): Snapshot {
            val values = FloatArray(21)
            var pressed = 0
            for (i in 0..16) {
                val k = keys[i]
                val m = motion[i]
                values[i] = if (k.isNaN()) m else if (m.isNaN()) k else maxOf(k, m)
                if (values[i] >= 0.5f) pressed = pressed or (1 shl i)
            }
            axes.copyInto(values, 17)
            val copy = Snapshot(key, name, values, pressed, baseline, observedPress)
            baseline = 0
            observedPress = 0
            return copy
        }
    }

    private class Observer(val previous: Window.Callback, val epoch: Long) : Window.Callback by previous {
        override fun dispatchKeyEvent(event: KeyEvent): Boolean {
            observe(epoch) { key(event) }
            return previous.dispatchKeyEvent(event)
        }
        override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean {
            observe(epoch) { motion(event) }
            return previous.dispatchGenericMotionEvent(event)
        }
        override fun onWindowFocusChanged(hasFocus: Boolean) {
            if (!hasFocus) observe(epoch) { states.clear() }
            previous.onWindowFocusChanged(hasFocus)
        }
    }

    private fun observe(epoch: Long, block: () -> Unit) = synchronized(Gamepads) {
        if (epoch != generation || failed) return@synchronized
        // A device disappearing or a failed Android API call must not steal
        // ordinary key/motion dispatch or crash the activity.
        try { block() } catch (_: RuntimeException) { failed = true }
    }

    private fun install(view: Activity, epoch: Long) = synchronized(Gamepads) {
        if (owner.get() !== view || generation != epoch) return@synchronized
        try {
            val input = view.getSystemService(Context.INPUT_SERVICE) as? InputManager
                ?: run { failed = true; return@synchronized }
            val previous = view.window.callback ?: run { failed = true; return@synchronized }
            val observer = object : InputManager.InputDeviceListener {
                override fun onInputDeviceAdded(deviceId: Int) = changed(deviceId, false)
                override fun onInputDeviceChanged(deviceId: Int) = changed(deviceId, false)
                override fun onInputDeviceRemoved(deviceId: Int) = changed(deviceId, true)
                private fun changed(id: Int, removed: Boolean) = synchronized(Gamepads) {
                    if (listener !== this || generation != epoch) return@synchronized
                    if (removed) slots.remove(id)?.let { states.remove(it.key) }
                    dirty = true
                }
            }
            manager = input
            listener = observer
            input.registerInputDeviceListener(observer, handler)
            val installed = Observer(previous, epoch)
            view.window.callback = installed
            callback = WeakReference(installed)
            this.installed = true
            dirty = true
        } catch (_: RuntimeException) {
            failed = true
            listener?.let { manager?.unregisterInputDeviceListener(it) }
            listener = null
            manager = null
        }
    }

    @JvmStatic @Synchronized fun snapshot(activity: Activity): Array<Snapshot>? {
        if (owner.get() !== activity) {
            pause()
            owner = WeakReference(activity)
            val epoch = generation
            val view = WeakReference(activity)
            handler.post { view.get()?.let { install(it, epoch) } }
        }
        if (failed) return null
        // Only read the Window callback, never mutate it off the main looper.
        // If the app replaced our callback, stop instead of serving stale
        // button values or overwriting another component's callback.
        if (installed && (callback.get() == null || activity.window.callback !== callback.get())) return null
        if (dirty) refresh()
        return slots.values.map { slot ->
            states.getOrPut(slot.key) { State() }.snapshot(slot.key, slot.name)
        }.toTypedArray()
    }

    @JvmStatic @Synchronized fun pause() {
        generation++
        val view = WeakReference(owner.get())
        val installed = callback
        val oldManager = manager
        val oldListener = listener
        if (oldListener != null || installed.get() != null) handler.post {
            try {
                if (oldListener != null) oldManager?.unregisterInputDeviceListener(oldListener)
                val window = view.get()?.window
                val observer = installed.get()
                if (window != null && observer != null && window.callback === observer)
                    window.callback = observer.previous
            } catch (_: RuntimeException) { /* the activity may already be gone */ }
        }
        callback = WeakReference(null)
        listener = null
        manager = null
        owner.clear()
        states.clear()
        dirty = true
        failed = false
        this.installed = false
    }

    @JvmStatic @Synchronized fun stop() {
        pause()
        slots.clear()
    }

    private fun key(event: KeyEvent) {
        if (owner.get()?.hasWindowFocus() != true) return
        val device = event.device ?: return
        if (!supported(device) || !(event.isFromSource(InputDevice.SOURCE_GAMEPAD) ||
                event.isFromSource(InputDevice.SOURCE_DPAD))) return
        if (event.action != KeyEvent.ACTION_DOWN && event.action != KeyEvent.ACTION_UP) return
        val button = when (event.keyCode) {
            KeyEvent.KEYCODE_BUTTON_A -> 0
            KeyEvent.KEYCODE_BUTTON_B -> 1
            KeyEvent.KEYCODE_BUTTON_X -> 2
            KeyEvent.KEYCODE_BUTTON_Y -> 3
            KeyEvent.KEYCODE_BUTTON_L1 -> 4
            KeyEvent.KEYCODE_BUTTON_R1 -> 5
            KeyEvent.KEYCODE_BUTTON_L2 -> 6
            KeyEvent.KEYCODE_BUTTON_R2 -> 7
            KeyEvent.KEYCODE_BUTTON_SELECT -> 8
            KeyEvent.KEYCODE_BUTTON_START -> 9
            KeyEvent.KEYCODE_BUTTON_THUMBL -> 10
            KeyEvent.KEYCODE_BUTTON_THUMBR -> 11
            KeyEvent.KEYCODE_DPAD_UP -> 12
            KeyEvent.KEYCODE_DPAD_DOWN -> 13
            KeyEvent.KEYCODE_DPAD_LEFT -> 14
            KeyEvent.KEYCODE_DPAD_RIGHT -> 15
            KeyEvent.KEYCODE_BUTTON_MODE -> 16
            else -> return
        }
        val id = key(device) ?: return
        val state = states.getOrPut(id) { State() }
        val down = event.action == KeyEvent.ACTION_DOWN
        if (down && event.repeatCount == 0 && state.keys[button] != 1f)
            state.observedPress = state.observedPress or (1 shl button)
        if (down && event.repeatCount > 0 && state.keys[button] != 1f)
            state.baseline = state.baseline or (1 shl button)
        state.keys[button] = if (down) 1f else 0f
    }

    private fun motion(event: MotionEvent) {
        if (owner.get()?.hasWindowFocus() != true) return
        val device = event.device ?: return
        if (!event.isFromSource(InputDevice.SOURCE_JOYSTICK) || !supported(device) ||
            event.actionMasked != MotionEvent.ACTION_MOVE) return
        val id = key(device) ?: return
        val state = states.getOrPut(id) { State() }
        fun range(axis: Int) = device.getMotionRange(axis, InputDevice.SOURCE_JOYSTICK)
        fun stick(axis: Int): Float {
            val r = range(axis) ?: return Float.NaN
            val v = event.getAxisValue(axis)
            val span = if (v < 0f) -r.min else r.max
            return if (span > 0f) (v / span).coerceIn(-1f, 1f) else Float.NaN
        }
        fun trigger(primary: Int, alternate: Int): Float {
            val r = range(primary) ?: range(alternate) ?: return Float.NaN
            val span = r.max - r.min
            return if (span > 0f) ((event.getAxisValue(r.axis) - r.min) / span).coerceIn(0f, 1f)
                   else Float.NaN
        }
        state.axes[0] = stick(MotionEvent.AXIS_X)
        state.axes[1] = stick(MotionEvent.AXIS_Y)
        // Android's standard right stick is Z/RZ; RX/RY is a driver variant.
        val z = range(MotionEvent.AXIS_Z) != null && range(MotionEvent.AXIS_RZ) != null
        state.axes[2] = stick(if (z) MotionEvent.AXIS_Z else MotionEvent.AXIS_RX)
        state.axes[3] = stick(if (z) MotionEvent.AXIS_RZ else MotionEvent.AXIS_RY)
        state.motion[6] = trigger(MotionEvent.AXIS_LTRIGGER, MotionEvent.AXIS_BRAKE)
        state.motion[7] = trigger(MotionEvent.AXIS_RTRIGGER, MotionEvent.AXIS_GAS)
        val x = stick(MotionEvent.AXIS_HAT_X)
        val y = stick(MotionEvent.AXIS_HAT_Y)
        fun hat(value: Float, negative: Boolean): Float =
            if (value.isNaN()) Float.NaN else if (if (negative) value <= -0.5f else value >= 0.5f) 1f else 0f
        state.motion[12] = hat(y, true)
        state.motion[13] = hat(y, false)
        state.motion[14] = hat(x, true)
        state.motion[15] = hat(x, false)
        if (state.firstMotion) {
            state.baseline = state.baseline or ((1 shl 6) or (1 shl 7) or (15 shl 12))
            state.firstMotion = false
        }
    }
}
