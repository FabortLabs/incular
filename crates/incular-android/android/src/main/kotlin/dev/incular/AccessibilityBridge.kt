package dev.incular

import android.content.Context
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.text.SpannableString
import android.text.Spanned
import android.text.style.LocaleSpan
import android.text.style.TtsSpan
import android.text.style.URLSpan
import android.view.MotionEvent
import android.view.View
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction
import android.view.accessibility.AccessibilityNodeProvider
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Locale

/**
 * The views inside [view] that a screen reader walks through. Rust describes each of them
 * (`src/accessibility.rs`) when Android asks for it; this class copies the description into an
 * [AccessibilityNodeInfo] and sends the events Rust reports.
 */
internal class AccessibilityBridge(private val view: View) : AccessibilityNodeProvider() {
    private val manager = view.context.getSystemService(Context.ACCESSIBILITY_SERVICE) as AccessibilityManager
    private val enabledListener = AccessibilityManager.AccessibilityStateChangeListener { sendState() }
    private val touchListener = AccessibilityManager.TouchExplorationStateChangeListener { sendState() }

    val isEnabled: Boolean get() = manager.isEnabled

    fun observe() {
        manager.addAccessibilityStateChangeListener(enabledListener)
        manager.addTouchExplorationStateChangeListener(touchListener)
        sendState()
    }

    fun stopObserving() {
        manager.removeAccessibilityStateChangeListener(enabledListener)
        manager.removeTouchExplorationStateChangeListener(touchListener)
    }

    private fun sendState() =
        IncularNative.nativeAccessibilityState(manager.isEnabled, manager.isTouchExplorationEnabled)

    /** Follows the finger of a user who explores the screen; false when it should press instead. */
    fun onHover(event: MotionEvent): Boolean {
        if (!manager.isTouchExplorationEnabled) return false
        val left = event.actionMasked == MotionEvent.ACTION_HOVER_EXIT
        IncularNative.nativeAccessibilityHover(event.x, event.y, left)
        return true
    }

    override fun createAccessibilityNodeInfo(virtualViewId: Int): AccessibilityNodeInfo? {
        if (virtualViewId == View.NO_ID) return hostNode()
        val packet = IncularNative.nativeAccessibilityNode(virtualViewId) ?: return null
        return Packet(packet).readNode()
    }

    @Suppress("DEPRECATION")
    private fun hostNode(): AccessibilityNodeInfo {
        val info = AccessibilityNodeInfo.obtain(view)
        view.onInitializeAccessibilityNodeInfo(info)
        // The view itself has nothing to say; its virtual views do.
        info.isImportantForAccessibility = false
        if (IncularNative.nativeAccessibilityNode(ROOT) != null) info.addChild(view, ROOT)
        return info
    }

    override fun findFocus(focus: Int): AccessibilityNodeInfo? {
        val id = IncularNative.nativeAccessibilityFocus(focus == AccessibilityNodeInfo.FOCUS_INPUT)
        return if (id < 0) null else createAccessibilityNodeInfo(id)
    }

    override fun performAction(virtualViewId: Int, action: Int, arguments: Bundle?): Boolean {
        if (virtualViewId == View.NO_ID) return view.performAccessibilityAction(action, arguments)
        val start = arguments?.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, -1) ?: -1
        val end = arguments?.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, -1) ?: -1
        return IncularNative.nativeAccessibilityAction(
            virtualViewId, action, start, end,
            arguments?.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_MOVEMENT_GRANULARITY_INT) ?: 0,
            arguments?.getBoolean(AccessibilityNodeInfo.ACTION_ARGUMENT_EXTEND_SELECTION_BOOLEAN) ?: false,
            arguments?.getCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE)?.toString(),
        )
    }

    /** Reports what `encode_events` in `src/accessibility/events.rs` packed. */
    fun send(packed: ByteArray) {
        if (!manager.isEnabled) return
        val packet = Packet(packed)
        repeat(packet.int()) { packet.sendEvent() }
    }

    private fun send(event: AccessibilityEvent) {
        view.parent?.requestSendAccessibilityEvent(view, event)
    }

    /** Reads what `Packet` in `src/accessibility/packet.rs` wrote. */
    private inner class Packet(bytes: ByteArray) {
        private val buffer = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)

        fun int(): Int = buffer.int

        private fun text(): String? {
            val length = int()
            if (length < 0) return null
            return String(CharArray(length) { buffer.char })
        }

        private fun rect() = Rect(int(), int(), int(), int())

        private fun spoken(): CharSequence? {
            val text = text() ?: return null
            val spans = int()
            if (spans == 0) return text
            val spoken = SpannableString(text)
            repeat(spans) {
                val start = int()
                val end = int()
                val span = when (val kind = int()) {
                    SPAN_SPELL_OUT -> TtsSpan.Builder<TtsSpan.Builder<*>>(TtsSpan.TYPE_VERBATIM).build().also { text() }
                    SPAN_LOCALE -> LocaleSpan(Locale.forLanguageTag(text().orEmpty()))
                    SPAN_LINK -> URLSpan(text())
                    else -> error("unknown span $kind")
                }
                spoken.setSpan(span, start, end.coerceAtMost(text.length), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
            return spoken
        }

        /** The fields come in the order of `VirtualNode::encode`. */
        @Suppress("DEPRECATION")
        fun readNode(): AccessibilityNodeInfo {
            val id = int()
            val info = AccessibilityNodeInfo.obtain(view, id)
            info.packageName = view.context.packageName
            val parent = int()
            if (parent < 0) info.setParent(view) else info.setParent(view, parent)
            val traversalAfter = int()
            if (traversalAfter >= 0) info.setTraversalAfter(view, traversalAfter)
            val bounds = rect()
            val location = IntArray(2)
            view.getLocationOnScreen(location)
            bounds.offset(location[0], location[1])
            info.setBoundsInScreen(bounds)
            val parentBounds = rect().apply { offset(location[0], location[1]) }
            info.setBoundsInParent(Rect(bounds).apply { offset(-parentBounds.left, -parentBounds.top) })
            info.isVisibleToUser = true
            repeat(int()) { info.addChild(view, int()) }
            PlatformViewHost.accessibleView(buffer.long, view, id)?.let(info::addChild)
            info.className = text()
            readFlags(info, int())
            readStates(info, checked = int(), expanded = int())
            repeat(int()) { readAction(info) }
            spoken()?.let { info.text = it }
            spoken()?.let { info.hintText = it }
            val description = spoken()
            val tooltip = text()
            // Before Android 9 a tooltip is a second line of what the view says.
            info.contentDescription = when {
                tooltip == null || Build.VERSION.SDK_INT >= 28 -> description
                description == null || description.toString() == tooltip -> tooltip
                else -> "$description\n$tooltip"
            }
            if (tooltip != null && Build.VERSION.SDK_INT >= 28) info.tooltipText = tooltip
            val selectionStart = int()
            val selectionEnd = int()
            if (selectionStart >= 0) info.setTextSelection(selectionStart, selectionEnd)
            info.movementGranularities = int()
            val maximumLength = int()
            if (maximumLength >= 0) info.maxTextLength = maximumLength
            readCollection(info)
            readRange(info)
            text()?.let { info.viewIdResourceName = it }
            return info
        }

        private fun readFlags(info: AccessibilityNodeInfo, flags: Int) {
            fun has(bit: Int) = flags and (1 shl bit) != 0
            info.isImportantForAccessibility = has(0)
            info.isEnabled = has(1)
            info.isFocusable = has(2)
            info.isFocused = has(3)
            info.isAccessibilityFocused = has(4)
            info.isClickable = has(5)
            info.isLongClickable = has(6)
            info.isDismissable = has(7)
            info.isScrollable = has(8)
            info.isSelected = has(9)
            if (Build.VERSION.SDK_INT >= 28) info.isHeading = has(10)
            if (has(11)) info.liveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
            info.isPassword = has(12)
            info.isEditable = has(13)
            info.setCanOpenPopup(has(14))
        }

        @Suppress("DEPRECATION")
        private fun readStates(info: AccessibilityNodeInfo, checked: Int, expanded: Int) {
            info.isCheckable = checked >= 0
            val setChecked = Android16.setChecked
            when {
                checked < 0 -> {}
                setChecked != null -> setChecked.invoke(info, checked)
                else -> info.isChecked = checked == CHECKED_ON
            }
            if (expanded >= 0) {
                Android16.setExpandedState?.invoke(
                    info, if (expanded == 0) Android16.COLLAPSED else Android16.FULLY_EXPANDED,
                )
            }
        }

        private fun readAction(info: AccessibilityNodeInfo) {
            val id = int()
            val label = text()
            val isExpansion = id == AccessibilityNodeInfo.ACTION_EXPAND || id == AccessibilityNodeInfo.ACTION_COLLAPSE
            // Older systems have no expanded state these would change.
            if (isExpansion && Android16.setExpandedState == null) return
            info.addAction(AccessibilityAction(id, label))
        }

        @Suppress("DEPRECATION")
        private fun readCollection(info: AccessibilityNodeInfo) {
            val rows = int()
            val columns = int()
            if (rows > 0) {
                info.collectionInfo = AccessibilityNodeInfo.CollectionInfo.obtain(rows, columns, false)
            }
            val row = int()
            val column = int()
            val heading = int()
            if (row >= 0) {
                info.collectionItemInfo =
                    AccessibilityNodeInfo.CollectionItemInfo.obtain(row, 1, column, 1, heading == 1)
            }
        }

        @Suppress("DEPRECATION")
        private fun readRange(info: AccessibilityNodeInfo) {
            info.rangeInfo = when (int()) {
                RANGE_KNOWN -> AccessibilityNodeInfo.RangeInfo.obtain(
                    AccessibilityNodeInfo.RangeInfo.RANGE_TYPE_FLOAT, buffer.float, buffer.float, buffer.float,
                )
                RANGE_UNKNOWN -> AccessibilityNodeInfo.RangeInfo.obtain(
                    if (Build.VERSION.SDK_INT >= 36) Android16.RANGE_TYPE_INDETERMINATE
                    else AccessibilityNodeInfo.RangeInfo.RANGE_TYPE_FLOAT,
                    0f, 0f, 0f,
                )
                else -> null
            }
        }

        /** The fields come in the order of `encode_events`. */
        @Suppress("DEPRECATION")
        fun sendEvent() {
            val id = int()
            val type = int()
            val event = AccessibilityEvent.obtain(if (type > 0) type else AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
            event.setSource(view, id)
            event.packageName = view.context.packageName
            val change = int()
            if (change != 0) event.contentChangeTypes = change
            event.fromIndex = int()
            event.toIndex = int()
            event.itemCount = int()
            event.addedCount = int()
            event.removedCount = int()
            val scrollX = int()
            val maximumX = int()
            val scrollY = int()
            val maximumY = int()
            if (scrollX >= 0) event.scrollX = scrollX
            if (maximumX >= 0) event.maxScrollX = maximumX
            if (scrollY >= 0) event.scrollY = scrollY
            if (maximumY >= 0) event.maxScrollY = maximumY
            val text = text()
            event.beforeText = text()
            when (type) {
                PANE_TITLE -> showPane(id, text.orEmpty())
                ANNOUNCEMENT -> text?.let(view::announceForAccessibility)
                AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED -> {
                    if (Build.VERSION.SDK_INT >= 28) return
                    event.text.add(text)
                    send(event)
                }
                else -> {
                    // Since Android 16 the checked and expanded states are parts of their own.
                    if (change >= Android16.CONTENT_CHANGE_CHECKED && Build.VERSION.SDK_INT < 36) return
                    if (text != null) event.text.add(text)
                    send(event)
                    // Android draws its frame around the focused view the next time it draws.
                    if (type == AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED) view.invalidate()
                }
            }
        }

        @Suppress("DEPRECATION")
        private fun showPane(id: Int, title: String) {
            if (Build.VERSION.SDK_INT >= 28) {
                view.accessibilityPaneTitle = title
                return
            }
            val event = AccessibilityEvent.obtain(AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED)
            event.setSource(view, id)
            event.packageName = view.context.packageName
            event.text.add(title)
            send(event)
        }
    }

    /**
     * What Android 16 added. Apps still compile against Android 15, so the two setters are looked
     * up by name; both are public API.
     */
    private object Android16 {
        const val COLLAPSED = 1
        const val FULLY_EXPANDED = 3
        const val RANGE_TYPE_INDETERMINATE = 3
        const val CONTENT_CHANGE_CHECKED = 1 shl 13

        val setChecked = setter("setChecked")
        val setExpandedState = setter("setExpandedState")

        private fun setter(name: String) = if (Build.VERSION.SDK_INT < 36) null else runCatching {
            AccessibilityNodeInfo::class.java.getMethod(name, Int::class.javaPrimitiveType)
        }.getOrNull()
    }

    private companion object {
        /** The root of the virtual views, `ROOT` in Rust. */
        const val ROOT = 0

        const val SPAN_SPELL_OUT = 0
        const val SPAN_LOCALE = 1
        const val SPAN_LINK = 2

        const val CHECKED_ON = 1

        const val RANGE_KNOWN = 1
        const val RANGE_UNKNOWN = 2

        /** Codes of `events.rs` that are not event types. */
        const val PANE_TITLE = 0
        const val ANNOUNCEMENT = -1
    }
}
