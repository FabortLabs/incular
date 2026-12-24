package dev.incular

private const val ACCENT = Int.MIN_VALUE
private const val ACUTE = 0xB4
private const val TILDE = 0x7E

fun main() {
    fun keys() = DeadKeys { accent, letter ->
        when {
            accent == ACUTE && letter == 'e'.code -> 'é'.code
            accent == TILDE && letter == 'n'.code -> 'ñ'.code
            else -> 0
        }
    }

    // An accent types nothing until its letter comes, and joins only one.
    keys().run {
        check(type(ACUTE or ACCENT) == 0)
        check(type('e'.code) == 'é'.code)
        check(type('e'.code) == 'e'.code)
    }
    // Holding Shift for the letter keeps the accent.
    keys().run {
        check(type(TILDE or ACCENT) == 0)
        check(type(0) == 0)
        check(type('n'.code) == 'ñ'.code)
    }
    // A letter that takes no such accent comes out plain.
    keys().run {
        check(type(TILDE or ACCENT) == 0)
        check(type('x'.code) == 'x'.code)
        check(type('n'.code) == 'n'.code)
    }
}
