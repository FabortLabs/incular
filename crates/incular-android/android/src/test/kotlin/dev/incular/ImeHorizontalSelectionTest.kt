package dev.incular

fun main() {
    fun move(base: Int, extent: Int, left: Boolean, shift: Boolean = false): Pair<Int, Int>? {
        var result: Pair<Int, Int>? = null
        val consumed = moveImeHorizontalSelection(
            base, extent, shift,
            nextBoundary = { (it + if (left) -1 else 1).coerceIn(0, 42) },
            moveSelection = { anchor, active -> result = anchor to active },
        )
        check(consumed == (result != null))
        return result
    }

    // Android InputConnectionAdaptorTest: a plain arrow moves the active
    // endpoint of an existing range even without Shift.
    check(move(5, 40, left = true) == (5 to 39))
    check(move(5, 40, left = false) == (5 to 41))
    check(move(5, 5, left = true) == (4 to 4))
    check(move(5, 5, left = false) == (6 to 6))
    check(move(5, 5, left = true, shift = true) == (5 to 4))
    check(move(5, 5, left = false, shift = true) == (5 to 6))

    // Preserve the anchor for a reverse selection, even at a text boundary.
    check(move(40, 5, left = true) == (40 to 4))
    check(move(40, 5, left = false) == (40 to 6))
    check(move(10, 0, left = true) == (10 to 0))
    check(move(0, 42, left = false) == (0 to 42))
    check(move(5, 4, left = false) == (5 to 5))
    check(move(-1, 2, left = true) == null)
    check(move(2, -1, left = false) == null)
}
