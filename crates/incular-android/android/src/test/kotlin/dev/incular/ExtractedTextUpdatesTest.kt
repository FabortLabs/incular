package dev.incular

import android.view.inputmethod.InputConnection.GET_EXTRACTED_TEXT_MONITOR

fun main() {
    val plain = "a😀b"
    val styled = StringBuilder(plain)
    var state = ExtractedTextSnapshot(plain, 3, 1)
    var active = true
    var reads = 0
    val sent = mutableListOf<Pair<Int, ExtractedTextSnapshot>>()
    val updates = ExtractedTextUpdates({ active }, { withStyles ->
        ++reads
        state.copy(text = if (withStyles) styled else state.text.toString())
    }, { token, payload -> sent += token to payload })

    val first = updates.request(ExtractedTextQuery(21, false), 0)
    check(first == state)
    updates.editingStateChanged()
    check(sent.isEmpty())

    val rich = updates.request(ExtractedTextQuery(21, true), GET_EXTRACTED_TEXT_MONITOR)!!
    check(rich.text === styled)
    check(rich.selectionStart == 3 && rich.selectionEnd == 1)
    check(sent.isEmpty())

    state = ExtractedTextSnapshot("a😀bc", 5, 5)
    styled.append("c")
    updates.editingStateChanged()
    check(sent.single().first == 21)
    check(sent.single().second.text === styled)
    check(sent.single().second.selectionEnd == 5)

    val switched = updates.request(ExtractedTextQuery(84, false), GET_EXTRACTED_TEXT_MONITOR)
    check(switched == state)
    updates.editingStateChanged()
    check(sent.last() == (84 to state))
    check(sent.size == 2)

    check(updates.request(ExtractedTextQuery(84, false), 0) == state)
    updates.editingStateChanged()
    check(sent.size == 2)

    check(updates.request(ExtractedTextQuery(99, true), GET_EXTRACTED_TEXT_MONITOR)?.text === styled)
    check(updates.request(null, GET_EXTRACTED_TEXT_MONITOR) == state)
    updates.editingStateChanged()
    check(sent.size == 2)

    check(updates.request(ExtractedTextQuery(99, true), GET_EXTRACTED_TEXT_MONITOR) != null)
    val beforeRetirement = reads
    active = false
    updates.editingStateChanged()
    check(updates.request(ExtractedTextQuery(99, false), GET_EXTRACTED_TEXT_MONITOR) == null)
    check(reads == beforeRetirement)
    check(sent.size == 2)

    val replacement = ExtractedTextUpdates({ true }, { state }, { token, payload ->
        sent += token to payload
    })
    replacement.editingStateChanged()
    check(sent.size == 2)
}
