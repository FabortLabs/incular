package dev.incular

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.icu.text.BreakIterator
import android.os.Build
import android.os.Bundle
import android.os.LocaleList
import android.text.Editable
import android.text.InputType
import android.text.Selection
import android.util.SparseArray
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.SurfaceView
import android.view.ViewStructure
import android.view.accessibility.AccessibilityNodeProvider
import android.view.autofill.AutofillValue
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.CursorAnchorInfo
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.ExtractedText
import android.view.inputmethod.ExtractedTextRequest
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputContentInfo
import android.view.inputmethod.InputMethodManager
import java.io.IOException

/**
 * The [SurfaceView] Incular draws into, which is also the text editor the soft keyboard
 * talks to.
 *
 * As in Flutter's `TextInputPlugin`, the Rust engine owns the focused field's value. This
 * view keeps a mirror [Editable] for the input method: [IncularInputConnection] applies the
 * keyboard's edits to it and reports its whole state to Rust, and Rust sends the field's
 * state back ([update]) when the app changed it. Hardware keys go to Rust as key events.
 */
internal class IncularInputView(context: Context) : SurfaceView(context) {
    internal val accessibility = AccessibilityBridge(this)
    internal val autofill = AutofillFields(this)
    private val imm = context.getSystemService(InputMethodManager::class.java)
    private var inputType = InputType.TYPE_NULL
    private var imeOptions = 0
    private var languageTags: String? = null
    /** The MIME types of the pictures the field takes from the keyboard. */
    private var contentTypes: Array<String>? = null
    private var client: Long? = null
    /**
     * The open connections of this input session. Android may ask for a second one and then keep
     * the first, so each of them edits the same mirror until the session ends.
     */
    private val connections = mutableListOf<IncularInputConnection>()
    private var editable: Editable = Editable.Factory.getInstance().newEditable("")
    private val cursorAnchorBuilder by lazy { CursorAnchorInfo.Builder() }
    // This installs Android's own marker without routing the framework's
    // update back through the active IME connection or notifying Rust.
    private val composingWriter by lazy {
        object : BaseInputConnection(this, true) {
            override fun getEditable(): Editable = this@IncularInputView.editable
        }
    }

    /** The last mirror state Rust knows: pushed from Rust, or reported by the input connection. */
    internal var reported: MirrorState? = null

    init {
        isFocusable = true
        isFocusableInTouchMode = true
        // Android would tint the whole app grey as the focused view of a hardware keyboard's user.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) defaultFocusHighlightEnabled = false
    }

    /** Null while nothing listens, so Android keeps to the plain view. */
    override fun getAccessibilityNodeProvider(): AccessibilityNodeProvider? =
        if (accessibility.isEnabled) accessibility else null

    override fun onCheckIsTextEditor(): Boolean = client != null

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection? {
        val activeClient = client?.takeIf { IncularNative.isCurrentInput(this) } ?: run {
            outAttrs.inputType = InputType.TYPE_NULL
            return null
        }
        outAttrs.inputType = inputType
        outAttrs.imeOptions = imeOptions
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
            outAttrs.hintLocales = languageTags?.let { LocaleList.forLanguageTags(it) }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N_MR1) outAttrs.contentMimeTypes = contentTypes
        outAttrs.initialSelStart = Selection.getSelectionStart(editable)
        outAttrs.initialSelEnd = Selection.getSelectionEnd(editable)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) outAttrs.setInitialSurroundingText(editable)
        return IncularInputConnection(this, activeClient, editable, inputType, imeOptions)
            .also(connections::add)
    }

    /**
     * Attaches the input method to a field (`TextInput.setClient`). It does not show the
     * keyboard: a following [showKeyboard] does (`TextInput.show`), so a configuration change
     * the user did not ask for never reopens a keyboard they dismissed.
     */
    fun attach(client: Long, inputType: Int, imeOptions: Int, text: String, selStart: Int, selEnd: Int, compStart: Int, compEnd: Int, languageTags: String?, contentTypes: String?) {
        this.inputType = inputType
        this.imeOptions = imeOptions
        this.languageTags = languageTags
        this.contentTypes = contentTypes?.split(',')?.toTypedArray()
        this.client = client
        retireConnection()
        setMirror(frameworkMirror(text, selStart, selEnd, compStart, compEnd))
        requestFocus()
        imm.restartInput(this)
        autofill.attach()
    }

    /** The app changed the field (`TextInput.setEditingState`). */
    fun update(text: String, selStart: Int, selEnd: Int, compStart: Int, compEnd: Int) {
        if (client == null) return
        applyFrameworkEditingState(
            reported,
            frameworkMirror(text, selStart, selEnd, compStart, compEnd),
            retire = ::retireConnection,
            applyMirror = ::setMirror,
            restart = { imm.restartInput(this) },
            notify = { changed ->
                reportSelection()
                if (changed) editingStateChanged()
                autofill.textChanged(text)
            },
        )
    }

    fun showKeyboard() {
        if (client == null) return
        requestFocus()
        imm.showSoftInput(this, 0)
        autofill.enter()
    }

    /** Hides the keyboard; [detach] also ends the field's input session (`TextInput.clearClient`). */
    fun hide(detach: Boolean) {
        // A native view that took the focus over has the keyboard now.
        if (!PlatformViewHost.hasFocus) imm.hideSoftInputFromWindow(windowToken, 0)
        if (!detach) autofill.leave()
        if (detach && client != null) {
            client = null
            autofill.detach()
            languageTags = null
            contentTypes = null
            retireConnection()
            reported = null
            imm.restartInput(this)
        }
    }

    internal fun owns(input: IncularInputConnection, client: Long): Boolean =
        this.client == client && input in connections && IncularNative.isCurrentInput(this)

    internal fun release(input: IncularInputConnection) {
        connections.remove(input)
    }

    /** Sends the input method the updates it asked its connections for. */
    internal fun editingStateChanged() = connections.toList().forEach { it.editingStateChanged() }

    // A retired adapter may still hold its Editable until queued IME calls
    // finish. It must never share storage with the replacement connection.
    private fun retireConnection() {
        connections.clear()
        editable = Editable.Factory.getInstance().newEditable("")
    }

    /** Tells the input method where the selection and composition are, as `EditText` does. */
    fun reportSelection() {
        imm.updateSelection(
            this,
            Selection.getSelectionStart(editable),
            Selection.getSelectionEnd(editable),
            BaseInputConnection.getComposingSpanStart(editable),
            BaseInputConnection.getComposingSpanEnd(editable),
        )
    }

    internal fun publishExtractedText(token: Int, snapshot: ExtractedTextSnapshot) {
        imm.updateExtractedText(this, token, snapshot.toAndroid())
    }

    internal fun publishCursorAnchor(snapshot: CursorAnchorSnapshot) {
        val builder = cursorAnchorBuilder
        builder.reset()
        builder.setSelectionRange(snapshot.selectionStart, snapshot.selectionEnd)
        builder.setComposingText(snapshot.composingStart, snapshot.composingText)
        // Flutter's pinned Android adaptor publishes selection/composition
        // here, without an insertion marker or a projected view matrix.
        imm.updateCursorAnchorInfo(this, builder.build())
    }

    /**
     * Replaces the mirror with the state Rust pushed. That state is what Rust already has, so
     * it becomes the dedupe baseline: an input method edit that lands on it is not echoed back.
     */
    private fun setMirror(state: MirrorState) {
        editable.replace(0, editable.length, state.text)
        Selection.setSelection(editable, state.selStart, state.selEnd)
        if (state.compStart >= 0) {
            composingWriter.setComposingRegion(state.compStart, state.compEnd)
        } else {
            BaseInputConnection.removeComposingSpans(editable)
        }
        reported = state
    }

    private fun frameworkMirror(text: String, selStart: Int, selEnd: Int, compStart: Int, compEnd: Int): MirrorState {
        val length = text.length
        val composing = compStart >= 0 && compStart < compEnd && compEnd <= length
        return MirrorState(
            text,
            selStart.coerceIn(0, length),
            selEnd.coerceIn(0, length),
            if (composing) compStart else -1,
            if (composing) compEnd else -1,
        )
    }

    override fun onProvideAutofillVirtualStructure(structure: ViewStructure, flags: Int) {
        super.onProvideAutofillVirtualStructure(structure, flags)
        autofill.describe(structure)
    }

    override fun autofill(values: SparseArray<AutofillValue>) = autofill.fill(values)

    /** The accent typed last, which waits for its letter. */
    private val deadKeys = DeadKeys(KeyCharacterMap::getDeadChar)

    /** The character [event] types, joined with the accent typed before it; 0 for none. */
    internal fun character(event: KeyEvent): Int = deadKeys.type(event.getUnicodeChar(event.metaState))

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean =
        forwardKey(event, true) || super.onKeyDown(keyCode, event)

    override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean =
        forwardKey(event, false) || super.onKeyUp(keyCode, event)

    /** Hardware keys. Back stays with the activity, which asks Rust through `nativeBack`. */
    private fun forwardKey(event: KeyEvent, down: Boolean): Boolean {
        if (event.keyCode == KeyEvent.KEYCODE_BACK) return false
        val character = if (down) character(event) else event.getUnicodeChar(event.metaState).coerceAtLeast(0)
        return IncularNative.nativeKey(
            down, event.keyCode, character, event.metaState,
            event.repeatCount > 0, event.flags, event.deviceId,
        )
    }
}

/**
 * Flutter's `InputConnectionAdaptor`: the soft keyboard edits the mirror through
 * [BaseInputConnection], and each finished edit (outside a batch) is reported to Rust.
 */
internal class IncularInputConnection(
    private val view: IncularInputView,
    private val client: Long,
    private val mirror: Editable,
    private val inputType: Int,
    private val imeOptions: Int,
) : BaseInputConnection(view, true) {
    private var batchDepth = 0

    private fun active() = view.owns(this, client)
    private val cursorUpdates = CursorAnchorUpdates(::active, ::mirrorState, view::publishCursorAnchor)
    private val extractedUpdates = ExtractedTextUpdates(
        ::active,
        ::extractedTextSnapshot,
        view::publishExtractedText,
    )

    override fun getExtractedText(request: ExtractedTextRequest?, flags: Int): ExtractedText? {
        val query = request?.let {
            ExtractedTextQuery(it.token, it.flags and InputConnection.GET_TEXT_WITH_STYLES != 0)
        }
        return extractedUpdates.request(query, flags)?.toAndroid()
    }

    private fun extractedTextSnapshot(withStyles: Boolean): ExtractedTextSnapshot =
        ExtractedTextSnapshot(
            if (withStyles) mirror else mirror.toString(),
            Selection.getSelectionStart(mirror),
            Selection.getSelectionEnd(mirror),
        )

    override fun requestCursorUpdates(cursorUpdateMode: Int): Boolean =
        cursorUpdates.request(cursorUpdateMode)

    internal fun editingStateChanged() {
        extractedUpdates.editingStateChanged()
        cursorUpdates.editingStateChanged()
    }

    override fun getEditable(): Editable? = mirror.takeIf { active() }

    override fun closeConnection() {
        try {
            super.closeConnection()
        } finally {
            view.release(this)
        }
    }

    override fun beginBatchEdit(): Boolean {
        if (!active()) return false
        batchDepth++
        return true
    }

    override fun endBatchEdit(): Boolean {
        if (!active()) return false
        batchDepth = (batchDepth - 1).coerceAtLeast(0)
        if (batchDepth == 0) report()
        return batchDepth > 0
    }

    private inline fun change(edit: () -> Boolean): Boolean {
        if (!active()) return false
        val result = edit()
        if (batchDepth == 0) report()
        return result
    }

    override fun commitText(text: CharSequence?, newCursorPosition: Int) =
        change { super.commitText(text, newCursorPosition) }
    override fun setComposingText(text: CharSequence?, newCursorPosition: Int) =
        change { super.setComposingText(text, newCursorPosition) }
    override fun setComposingRegion(start: Int, end: Int) =
        change { super.setComposingRegion(start, end) }
    override fun finishComposingText() = change { super.finishComposingText() }
    override fun deleteSurroundingText(beforeLength: Int, afterLength: Int) =
        change { super.deleteSurroundingText(beforeLength, afterLength) }
    override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int) =
        change { super.deleteSurroundingTextInCodePoints(beforeLength, afterLength) }
    override fun setSelection(start: Int, end: Int) = change { super.setSelection(start, end) }

    override fun performEditorAction(actionCode: Int): Boolean {
        if (!active()) return false
        IncularNative.nativeEditorAction(client, actionCode)
        return true
    }

    /** A picture from the keyboard. The app gets its bytes, since the permission ends here. */
    override fun commitContent(content: InputContentInfo, flags: Int, options: Bundle?): Boolean {
        if (!active() || flags and InputConnection.INPUT_CONTENT_GRANT_READ_URI_PERMISSION == 0) return false
        if (content.description.mimeTypeCount == 0) return false
        try {
            content.requestPermission()
        } catch (_: RuntimeException) {
            return false
        }
        try {
            val data = view.context.contentResolver.openInputStream(content.contentUri)?.use { it.readBytes() }
                ?: return false
            return IncularNative.nativeKeyboardContent(
                client, content.description.getMimeType(0), content.contentUri.toString(), data,
            )
        } catch (_: IOException) {
            return false
        } catch (_: RuntimeException) {
            // The provider's own errors, such as a refused permission, arrive here.
            return false
        } finally {
            content.releasePermission()
        }
    }

    override fun performContextMenuAction(id: Int): Boolean {
        if (!active()) return false
        val start = Selection.getSelectionStart(mirror).coerceAtLeast(0)
        val end = Selection.getSelectionEnd(mirror).coerceAtLeast(0)
        val (from, to) = minOf(start, end) to maxOf(start, end)
        val clipboard = view.context.getSystemService(ClipboardManager::class.java)
        when (id) {
            android.R.id.selectAll -> Selection.setSelection(mirror, 0, mirror.length)
            android.R.id.copy, android.R.id.cut -> {
                if (from == to) return true
                clipboard.setPrimaryClip(ClipData.newPlainText("text", mirror.subSequence(from, to)))
                if (id == android.R.id.cut) mirror.delete(from, to)
            }
            android.R.id.paste -> {
                val clip = clipboard.primaryClip ?: return true
                if (clip.itemCount == 0) return true
                val text = SystemClipboard.text(view.context, clip.getItemAt(0)) ?: return true
                mirror.replace(from, to, text)
                // Replacing a selection would leave the new text selected.
                Selection.setSelection(mirror, from + text.length)
            }
            else -> return false
        }
        return change { true }
    }

    /**
     * Keys the input method sends (`InputConnectionAdaptor.handleKeyEvent`): deletion, caret
     * moves, Enter and characters edit the mirror; anything else goes to the view as a
     * hardware key.
     */
    override fun sendKeyEvent(event: KeyEvent): Boolean {
        if (!active()) return false
        val left = event.keyCode == KeyEvent.KEYCODE_DPAD_LEFT
        val horizontal = left || event.keyCode == KeyEvent.KEYCODE_DPAD_RIGHT
        val down = event.action == KeyEvent.ACTION_DOWN
        if (horizontal && (down || event.action == KeyEvent.ACTION_UP)) {
            val handled = IncularNative.nativeImeHorizontalKey(
                client, left, down, event.metaState, event.repeatCount > 0,
            )
            // Applying the framework's commands inside JNI may retire this
            // connection, even when the key listener returned Ignored.
            if (handled || !active()) return true
        }
        if (!down) {
            return if (handles(event)) true else super.sendKeyEvent(event)
        }
        val start = Selection.getSelectionStart(mirror)
        val end = Selection.getSelectionEnd(mirror)
        val from = minOf(start, end).coerceAtLeast(0)
        val to = maxOf(start, end).coerceAtLeast(0)
        when (event.keyCode) {
            KeyEvent.KEYCODE_DEL -> {
                if (from != to) mirror.delete(from, to)
                else if (from > 0) mirror.delete(previousBoundary(from), from)
            }
            KeyEvent.KEYCODE_FORWARD_DEL -> {
                if (from != to) mirror.delete(from, to)
                else if (to < mirror.length) mirror.delete(to, nextBoundary(to))
            }
            KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT -> {
                val moved = moveImeHorizontalSelection(
                    start, end, event.isShiftPressed,
                    nextBoundary = { if (left) previousBoundary(it) else nextBoundary(it) },
                    moveSelection = { base, extent -> Selection.setSelection(mirror, base, extent) },
                )
                if (!moved) return false
            }
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> {
                if (inputType and InputType.TYPE_TEXT_FLAG_MULTI_LINE == 0) {
                    return performEditorAction(imeOptions and EditorInfo.IME_MASK_ACTION)
                }
                mirror.replace(from, to, "\n")
            }
            else -> {
                val typed = event.getUnicodeChar(event.metaState)
                if (typed == 0) return super.sendKeyEvent(event)
                val character = view.character(event)
                // An accent waits for its letter.
                if (character == 0) return true
                mirror.replace(from, to, String(Character.toChars(character)))
            }
        }
        return change { true }
    }

    private fun handles(event: KeyEvent) = when (event.keyCode) {
        KeyEvent.KEYCODE_DEL, KeyEvent.KEYCODE_FORWARD_DEL, KeyEvent.KEYCODE_DPAD_LEFT,
        KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> true
        else -> event.getUnicodeChar(event.metaState) != 0
    }

    private fun previousBoundary(offset: Int): Int =
        characters().preceding(offset).takeIf { it != BreakIterator.DONE } ?: 0

    private fun nextBoundary(offset: Int): Int =
        characters().following(offset).takeIf { it != BreakIterator.DONE } ?: mirror.length

    private fun characters() = BreakIterator.getCharacterInstance().apply { setText(mirror.toString()) }

    /** Sends the mirror's state to Rust once per change and tells the input method. */
    private fun mirrorState() = MirrorState(
        mirror.toString(),
        Selection.getSelectionStart(mirror),
        Selection.getSelectionEnd(mirror),
        getComposingSpanStart(mirror),
        getComposingSpanEnd(mirror),
    )

    private fun report() {
        if (!active()) return
        val state = mirrorState()
        if (state == view.reported) return
        val changed = state.text != view.reported?.text
        view.reported = state
        view.reportSelection()
        if (changed) view.autofill.textChanged(state.text)
        view.editingStateChanged()
        IncularNative.nativeEditingState(client, state.text, state.selStart, state.selEnd, state.compStart, state.compEnd)
    }
}

private fun ExtractedTextSnapshot.toAndroid(): ExtractedText = ExtractedText().also {
    it.startOffset = 0
    it.partialStartOffset = -1
    it.partialEndOffset = -1
    it.selectionStart = selectionStart
    it.selectionEnd = selectionEnd
    it.text = text
}
