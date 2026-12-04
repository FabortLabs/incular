package dev.incular

import android.view.inputmethod.InputConnection.CURSOR_UPDATE_IMMEDIATE
import android.view.inputmethod.InputConnection.CURSOR_UPDATE_MONITOR

/** Runs on the JVM with the same subscription used by IncularInputConnection. */
fun main() {
    immediateAndMonitorUseTheCurrentUtf16Mirror()
    aRetiredConnectionCannotPublishOrReadTheNewEditor()
}

private fun immediateAndMonitorUseTheCurrentUtf16Mirror() {
    val output = mutableListOf<CursorAnchorSnapshot>()
    var state = MirrorState("a😀z", 3, 1, 1, 3)
    val updates = CursorAnchorUpdates({ true }, { state }, output::add)

    updates.editingStateChanged()
    check(output.isEmpty())

    check(updates.request(CURSOR_UPDATE_IMMEDIATE))
    check(output.single() == CursorAnchorSnapshot(3, 1, 1, "😀"))
    updates.editingStateChanged()
    check(output.size == 1)

    check(updates.request(CURSOR_UPDATE_MONITOR))
    check(output.size == 1)
    state = MirrorState("a😀z", 4, 4, -1, -1)
    updates.editingStateChanged()
    check(output.last() == CursorAnchorSnapshot(4, 4, -1, ""))
    check(output.size == 2)

    check(updates.request(CURSOR_UPDATE_MONITOR or CURSOR_UPDATE_IMMEDIATE))
    check(output.size == 3)
    state = MirrorState("a😀z", 0, 0, 1, 9)
    updates.editingStateChanged()
    check(output.last() == CursorAnchorSnapshot(0, 0, -1, ""))
    check(output.size == 4)

    // An immediate request without the monitor bit replaces monitoring.
    check(updates.request(CURSOR_UPDATE_IMMEDIATE))
    check(output.size == 5)
    updates.editingStateChanged()
    check(output.size == 5)

    check(updates.request(CURSOR_UPDATE_MONITOR))
    check(updates.request(0))
    updates.editingStateChanged()
    check(output.size == 5)
}

private fun aRetiredConnectionCannotPublishOrReadTheNewEditor() {
    val output = mutableListOf<CursorAnchorSnapshot>()
    var oldActive = true
    var readsFromOld = 0
    val old = CursorAnchorUpdates({ oldActive }, {
        ++readsFromOld
        MirrorState("old", 1, 1, -1, -1)
    }, output::add)
    check(old.request(CURSOR_UPDATE_IMMEDIATE or CURSOR_UPDATE_MONITOR))

    oldActive = false
    val replacement = CursorAnchorUpdates({ !oldActive }, {
        MirrorState("new", 3, 3, -1, -1)
    }, output::add)
    old.editingStateChanged()
    check(!old.request(CURSOR_UPDATE_IMMEDIATE or CURSOR_UPDATE_MONITOR))
    replacement.editingStateChanged()
    check(readsFromOld == 1)
    check(output.size == 1)

    check(replacement.request(CURSOR_UPDATE_IMMEDIATE))
    check(output == listOf(
        CursorAnchorSnapshot(1, 1, -1, ""),
        CursorAnchorSnapshot(3, 3, -1, ""),
    ))
}
