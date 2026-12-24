package dev.incular

import android.graphics.Rect
import android.os.Build
import android.util.SparseArray
import android.view.View
import android.view.ViewStructure
import android.view.autofill.AutofillManager
import android.view.autofill.AutofillValue

/**
 * Shows password managers the fields of the form being filled in, as the autofill part of
 * Flutter's `TextInputPlugin` does. Each field is a virtual view below [view].
 *
 * Rust knows the fields. It names them when a field takes the keyboard and again when a
 * password manager asks, since they may have moved or changed by then.
 */
internal class AutofillFields(private val view: View) {
    private class Field(
        val id: Long,
        val isActive: Boolean,
        val hints: Array<String>,
        val placeholder: String?,
        val text: String,
        val bounds: Rect,
    ) {
        /** Android names a virtual view by an `Int`. */
        val virtualId = id.hashCode()
    }

    private val manager =
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) null
        else view.context.getSystemService(AutofillManager::class.java)
    private val fields = mutableListOf<Field>()
    private val active get() = fields.find { it.isActive }

    /** The field the manager was told of, until it is told that the field was left. */
    private var entered: Int? = null

    init {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            view.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_YES
        }
    }

    /** One of the fields [collect] asked for. */
    fun add(id: Long, isActive: Boolean, hints: String, placeholder: String?, text: String, bounds: Rect) {
        fields += Field(id, isActive, if (hints.isEmpty()) emptyArray() else hints.split('\n').toTypedArray(), placeholder, text, bounds)
    }

    private fun collect() {
        fields.clear()
        IncularNative.nativeAutofillFields()
    }

    /** Another field takes the keyboard, or the same one with other settings. */
    fun attach() {
        if (manager == null || Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        collect()
        if (entered != active?.virtualId) leave()
        // Their texts may have changed since the manager last saw them.
        for (field in fields) report(field)
    }

    private fun report(field: Field) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        manager?.notifyValueChanged(view, field.virtualId, AutofillValue.forText(field.text))
    }

    /** The field has the keyboard: the manager may offer to fill the form. */
    fun enter() {
        if (manager == null || Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val field = active?.takeIf { it.virtualId != entered } ?: return
        val onScreen = IntArray(2).also(view::getLocationOnScreen)
        entered = field.virtualId
        manager.notifyViewEntered(
            view, field.virtualId, Rect(field.bounds).apply { offset(onScreen[0], onScreen[1]) },
        )
    }

    /** The field let the keyboard go. */
    fun leave() {
        if (manager == null || Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        entered?.let { manager.notifyViewExited(view, it) }
        entered = null
    }

    /** No field has the keyboard any more. */
    fun detach() {
        leave()
        fields.clear()
    }

    fun textChanged(text: String) {
        if (manager == null || Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        active?.let { manager.notifyValueChanged(view, it.virtualId, AutofillValue.forText(text)) }
    }

    /** Describes the form to the manager (`View.onProvideAutofillVirtualStructure`). */
    fun describe(structure: ViewStructure) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O || fields.isEmpty()) return
        collect()
        val parent = structure.autofillId ?: return
        val first = structure.addChildCount(fields.size)
        fields.forEachIndexed { index, field ->
            structure.newChild(first + index).apply {
                setAutofillId(parent, field.virtualId)
                // Android takes a field with an empty list for one that wants nothing.
                if (field.hints.isNotEmpty()) setAutofillHints(field.hints)
                setAutofillType(View.AUTOFILL_TYPE_TEXT)
                setVisibility(View.VISIBLE)
                field.placeholder?.let(::setHint)
                setDimens(field.bounds.left, field.bounds.top, 0, 0, field.bounds.width(), field.bounds.height())
                setAutofillValue(AutofillValue.forText(field.text))
            }
        }
    }

    /** Hands Rust what the user picked (`View.autofill`). */
    fun fill(values: SparseArray<AutofillValue>) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        for (field in fields.toList()) {
            val value = values[field.virtualId]?.takeIf(AutofillValue::isText) ?: continue
            IncularNative.nativeAutofill(field.id, value.textValue.toString())
        }
        // The manager hears of the active field anyway. Without a word on the others it takes
        // them for empty and offers to save nothing.
        collect()
        for (field in fields) if (!field.isActive) report(field)
    }
}
