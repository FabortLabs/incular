package dev.incular

import android.view.inputmethod.InputConnection.GET_EXTRACTED_TEXT_MONITOR

/** Fullscreen keyboards request a snapshot and can subscribe under a token. */
internal class ExtractedTextUpdates(
    private val ownsConnection: () -> Boolean,
    private val snapshot: (withStyles: Boolean) -> ExtractedTextSnapshot,
    private val publish: (token: Int, ExtractedTextSnapshot) -> Unit,
) {
    private var monitored: ExtractedTextQuery? = null

    fun request(query: ExtractedTextQuery?, flags: Int): ExtractedTextSnapshot? {
        if (!ownsConnection()) return null
        monitored = query.takeIf { flags and GET_EXTRACTED_TEXT_MONITOR != 0 }
        return snapshot(query?.withStyles == true)
    }

    fun editingStateChanged() {
        val query = monitored ?: return
        if (ownsConnection()) publish(query.token, snapshot(query.withStyles))
    }
}

internal data class ExtractedTextQuery(val token: Int, val withStyles: Boolean)

internal data class ExtractedTextSnapshot(
    val text: CharSequence,
    val selectionStart: Int,
    val selectionEnd: Int,
)
