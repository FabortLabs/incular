package dev.incular

/**
 * Joins an accent typed on its own key with the letter after it, as Flutter's
 * `KeyboardManager.CharacterCombiner`. [combine] is `KeyCharacterMap.getDeadChar`.
 */
internal class DeadKeys(private val combine: (accent: Int, letter: Int) -> Int) {
    private var accent = 0

    /** Takes a `KeyEvent.getUnicodeChar` value. Returns the character to type, 0 for none yet. */
    fun type(unicode: Int): Int {
        // Shift and the like type nothing and leave the accent waiting.
        if (unicode == 0) return 0
        if (unicode and COMBINING_ACCENT != 0) {
            val next = unicode and COMBINING_ACCENT.inv()
            accent = if (accent == 0) next else combine(accent, next)
            return 0
        }
        val joined = if (accent == 0) 0 else combine(accent, unicode)
        accent = 0
        return if (joined > 0) joined else unicode
    }

    private companion object {
        /** `KeyCharacterMap.COMBINING_ACCENT`. */
        const val COMBINING_ACCENT = Int.MIN_VALUE
    }
}
