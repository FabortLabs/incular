package dev.incular

/** Applies a framework edit before notifying the IME that its mirror has changed. */
internal inline fun applyFrameworkEditingState(
    previous: MirrorState?,
    next: MirrorState,
    retire: () -> Unit,
    applyMirror: (MirrorState) -> Unit,
    restart: () -> Unit,
    notify: (changed: Boolean) -> Unit,
) {
    val needsRestart = previous != null && previous.composingWasChangedBy(next)
    if (needsRestart) retire()
    applyMirror(next)
    if (needsRestart) restart() else notify(next != previous)
}


// Compare composing UTF-16 code units, not the full text or the span's
// absolute offset. The IME already knows about changes it made itself.
private fun MirrorState.composingWasChangedBy(next: MirrorState): Boolean {
    val oldLength = composingLength()
    if (oldLength == 0) return false
    return oldLength != next.composingLength() ||
        !text.regionMatches(compStart, next.text, next.compStart, oldLength)
}

private fun MirrorState.composingLength(): Int =
    if (compStart >= 0 && compStart < compEnd && compEnd <= text.length) compEnd - compStart else 0
