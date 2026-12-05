package dev.incular

fun main() {
    val mirror = EditingHarness()
    val composing = MirrorState("POWERRRRR", 9, 9, 0, 9)
    mirror.imeEdit(composing)
    val initial = mirror.connection

    // Flutter's TextInputPluginTest: a change outside the marked text
    // moves its UTF-16 range but does not replace the IME connection.
    val prepended = composing.copy(text = "UNLIMITED POWERRRRR", selStart = 0, selEnd = 0, compStart = 10, compEnd = 19)
    mirror.frameworkEdit(prepended)
    check(mirror.calls == listOf("mirror", "selection", "monitor")) { mirror.calls }
    check(mirror.connection === initial && initial.state == prepended)

    val finished = prepended.copy(compStart = -1, compEnd = -1)
    mirror.imeEdit(finished)
    mirror.frameworkEdit(finished)
    check(mirror.calls == listOf("mirror", "selection"))
    check(mirror.connection === initial)

    mirror.imeEdit(composing)
    val cleared = composing.copy(compStart = -1, compEnd = -1)
    mirror.frameworkEdit(cleared)
    check(mirror.calls == listOf("retire", "mirror", "restart"))
    check(mirror.connection !== initial && mirror.connection.state == cleared)
    check(initial.state == composing) // a retired adapter cannot alter the replacement mirror

    // UTF-16 length alone is not enough to determine whether composition changed.
    val emoji = MirrorState("a😀b", 3, 3, 1, 3)
    mirror.imeEdit(emoji)
    mirror.frameworkEdit(emoji.copy(text = "a😇b"))
    check(mirror.calls == listOf("retire", "mirror", "restart"))
    val longer = MirrorState("a😇bc", 4, 4, 1, 4)
    mirror.frameworkEdit(longer)
    check(mirror.calls == listOf("retire", "mirror", "restart"))

    // Selection-only changes, unrelated whole-text replacements, and a newly
    // marked range with no prior composition do not invalidate a live adapter.
    mirror.imeEdit(MirrorState("ab", 0, 0, -1, -1))
    val idle = mirror.connection
    val reversed = MirrorState("ab", 2, 0, -1, -1)
    mirror.frameworkEdit(reversed)
    check(mirror.calls == listOf("mirror", "selection", "monitor") && mirror.connection === idle)
    val replacement = reversed.copy(text = "cd")
    mirror.frameworkEdit(replacement)
    check(mirror.calls == listOf("mirror", "selection", "monitor") && mirror.connection === idle)
    mirror.frameworkEdit(replacement.copy(compStart = 0, compEnd = 2))
    check(mirror.calls == listOf("mirror", "selection", "monitor") && mirror.connection === idle)
}

private class EditingHarness {
    class Buffer(var state: MirrorState)

    var connection = Buffer(MirrorState("", 0, 0, -1, -1))
        private set
    val calls = mutableListOf<String>()

    fun imeEdit(next: MirrorState) {
        connection.state = next
    }

    fun frameworkEdit(next: MirrorState) {
        calls.clear()
        applyFrameworkEditingState(
            connection.state,
            next,
            retire = {
                calls += "retire"
                connection = Buffer(MirrorState("", 0, 0, -1, -1))
            },
            applyMirror = {
                calls += "mirror"
                connection.state = it
            },
            restart = {
                check(connection.state == next)
                calls += "restart"
            },
            notify = { changed ->
                check(connection.state == next)
                calls += "selection"
                if (changed) calls += "monitor"
            },
        )
    }
}
