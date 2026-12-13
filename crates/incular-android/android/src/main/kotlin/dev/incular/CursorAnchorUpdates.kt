package dev.incular

import android.view.inputmethod.InputConnection.CURSOR_UPDATE_IMMEDIATE
import android.view.inputmethod.InputConnection.CURSOR_UPDATE_MONITOR

/** One input connection's subscription; a replacement does not inherit it. */
internal class CursorAnchorUpdates(
    private val ownsConnection: () -> Boolean,
    private val snapshot: () -> MirrorState,
    private val publish: (CursorAnchorSnapshot) -> Unit,
) {
    private var monitoring = false

    fun request(mode: Int): Boolean {
        if (!ownsConnection()) return false
        if (mode and CURSOR_UPDATE_IMMEDIATE != 0) send()
        monitoring = mode and CURSOR_UPDATE_MONITOR != 0
        return true
    }

    fun editingStateChanged() {
        if (monitoring && ownsConnection()) send()
    }

    private fun send() {
        val state = snapshot()
        val composing = if (state.compStart >= 0 &&
            state.compStart < state.compEnd && state.compEnd <= state.text.length
        ) {
            state.text.substring(state.compStart, state.compEnd)
        } else {
            null
        }
        publish(CursorAnchorSnapshot(
            state.selStart,
            state.selEnd,
            if (composing == null) -1 else state.compStart,
            composing.orEmpty(),
        ))
    }
}

internal data class CursorAnchorSnapshot(
    val selectionStart: Int,
    val selectionEnd: Int,
    val composingStart: Int,
    val composingText: String,
)

/** The mirror state is compared before sending redundant IME or Rust updates. */
internal data class MirrorState(
    val text: String,
    val selStart: Int,
    val selEnd: Int,
    val compStart: Int,
    val compEnd: Int,
)
