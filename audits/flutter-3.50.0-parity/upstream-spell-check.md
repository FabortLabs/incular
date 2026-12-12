# Spell check services and spans

Both original registrations in pinned `services/spell_check_test.dart`
pass. The focused Rust tests compare the full printable value of a
suggestion span and a result containing checked text and ordered spans,
including exact delimiters, field names, and unquoted suggestions.
Empty and multiple-suggestion controls cover the same formatting path.
The surrounding service tests verify fallback, forwarding, saved results,
ordered merge and caret containment. These comparisons do not claim
native spell checker dictionaries or underline rendering.

## Retained widget span comparisons

All 13 registrations in pinned `widgets/spell_check_test.dart` ran
successfully, including every Android and iOS expansion. Incular's focused
`flutter350_spell_check_spans` test compares the public retained text span
tree: complete ordered text pieces, base style, red wavy misspelling style,
plain and composing underlines, and their platform-specific placement.
Cases include regions spanning or interrupting misspellings, and corrections
to stale results after insertions, deletions, or changes in whole-word matches.

Before the fix, five cases failed on Android: a missing composing range was
treated as a zero-length range at offset zero, adding empty children and a
spurious composing marker. The same tests now pass on both platform policies.
The existing focused spell-check tests also pass, including painted
misspellings. This does not verify native dictionaries or OS pixel output.

Two additional Incular regressions cover the UTF-8 service boundary. Invalid,
empty, reversed, overlapping, and out-of-text ranges from a custom checker
must not drop or repeat visible characters. An otherwise valid range with
an oversized end still clamps to the text boundary. These checks are not
additional Flutter registrations.

## Selection gestures on Android and iOS

The pinned Android variant at `widgets/text_selection_test.dart:762`
and iOS variant at :782 pass unchanged. The mounted Android test
touches a good word, a misspelling, then another good word; only
the misspelling presents suggestion items, while the good words
use ordinary selection handles. Focus stays on the same editor.

On iOS the first isolated touch on the marked word selects it and
shows suggestions. Additional isolated taps toggle the ordinary
selection toolbar without calling the suggestion builder again.
The mounted check includes off/on/off toolbar transitions, preserves
the marked range during touch, and then confirms a mouse tap only
places the caret. All eight targeted spell-check toolbar tests pass.
