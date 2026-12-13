package dev.incular

/** Moves an Android IME fallback caret, keeping the direction of an extended range. */
internal inline fun moveImeHorizontalSelection(
    base: Int,
    extent: Int,
    shift: Boolean,
    nextBoundary: (Int) -> Int,
    moveSelection: (base: Int, extent: Int) -> Unit,
): Boolean {
    if (base < 0 || extent < 0) return false
    val next = nextBoundary(extent)
    // Without Shift only an already collapsed range moves as a caret.
    // An existing range keeps its anchor and moves its active endpoint.
    moveSelection(if (base == extent && !shift) next else base, next)
    return true
}
