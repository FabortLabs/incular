# Focused editable character deletion shortcuts

Five pinned Backspace registrations ran through all 27 of their
platform expansions. Mounted native controls fire physical key down
and up against a focused multiline editor with the same text and
caret. They check that Backspace joins lines, does nothing at the
start or in a read-only editor, deletes a final character at the end,
and removes a whole family emoji at the preceding cluster boundary.
The read-only test also preserves upstream affinity; a successful
edit resets it to downstream. Focus stays attached to the same editor.

The native Fuchsia shortcut policy reuses Android's tested map. The
cluster boundary uses Flutter's equivalent UTF-16 offset and
Incular's UTF-8 byte offset. The exact interior-caret cases are
covered separately below.

Five forward Delete registrations ran through all 26 platform
expansions. They cover deleting at the start of a line or document,
preserving selection in a read-only editor, keeping upstream affinity
when Delete has nothing to remove at the end of the document, and
removing the entire following family emoji at a cluster boundary.

The document-end regression reproduced on Android: a zero-length
deletion reset upstream affinity even though the text had not changed.
The runtime now deletes the range in one controller transaction,
without first changing the selection, so an empty range is a no-op.

An additional pinned registration ran across five platform variants
and confirms that forward Delete removes exactly one fully selected
family emoji. The paired authored probe
`editable_partial_grapheme_deletion_test.dart` uses base letters and
combining marks to put the selection endpoints inside graphemes
without splitting UTF-16 surrogate pairs. Both directions of selection,
as well as Backspace and Delete from inside a grapheme, now remove
every touched grapheme without leaving an orphaned combining mark.
Obscured fields still delete by code point. These authored probes do
not receive credit for the upstream cases that use an interior
UTF-16 surrogate offset.

## Word-modified Backspace and Delete

Ten pinned registrations ran across all 54 platform expansions.
Mounted native editors use Alt on the Apple policy and Control on
the common policy. Both directions delete the same middle word
without removing unrelated text; the end-of-document Backspace
also includes terminal punctuation. At a whole-family emoji
boundary the command removes only the neighboring cluster.
Read-only editors and commands with nothing to delete preserve
both their caret and its affinity. The interior-surrogate cases
remain unpaired.

## Line-modified Backspace and Delete

Fourteen pinned cases ran across all 84 platform expansions. The
native test uses the pinned FlutterTest face at 10 px and the
original 201 px viewport with zero cursor width, so exactly 20
characters fit on each soft-wrapped line. At offset 40, upstream
Backspace removes the preceding visual line and downstream Delete
removes the following one; the opposite pair are no-ops and preserve
affinity. The hard-break checks confirm that the newline is not
deleted with the rest of its line. The document edges, readonly
selection and whole emoji boundaries also match.

## Deletion and the visible selection toolbar

Three authored Flutter controls show a mounted context toolbar
before a key press. With nothing to remove at either document
edge, Backspace and Delete preserve it. A Delete that really
removes a character closes it and leaves focus and the caret in
the same editor. The reference uses handle-capable selection
controls so Flutter recognizes the context toolbar as visible.

The native Backspace control initially hid the toolbar despite
changing nothing. Deletion now dismisses only the toolbar and only
for a nonempty replacement range, leaving handle lifetime to
selection geometry. Other editing shortcuts keep their existing
overlay behavior. These authored comparisons do not add original
registration credit.

## Caret inside a surrogate pair

All 32 pinned variants of :203, :320, :493, :608, :759 and :911 passed
(plain, word and line modifiers in both directions). The native fixture
sets the actual Flutter UTF-16 caret at 1, inside the leading scalar of
three family emoji, and drives physical key-down and key-up on the real
focused editor. Backspace previously did nothing because the byte
projection of the caret was 0. Deletion now uses the actual containing
scalar to identify the affected grapheme.

Plain deletion in either direction, word deletion in either direction,
and line-backward deletion leave exactly the two following families.
Line-forward deletion leaves the line empty. The final UTF-16 selection
is collapsed at 0 with downstream affinity, and the same editor remains
focused. All 21 targeted native checks passed. Native uses the Android
shortcut map for Fuchsia.

## Selected ranges inside and across emoji clusters

All 20 pinned platform variants of :355, :367, :379 and :391 passed.
The retained editor receives each original oriented UTF-16 selection
and actual Delete key-down and key-up. A visible range inside the second
family or spanning exactly its boundaries deletes that family and
collapses at offset 8. A visible range intersecting the first two
families deletes both and collapses at offset 0. In the obscured
single-line editor, the same selection removes the scalars it
touches, leaving the second family's remaining ZWJ sequence and the
third family: `‍👩‍👦👨‍👩‍👦`. Reversing the selection is covered
by additional native controls. Focus stays on the same editor.

The Flutter boundary preserves the original UTF-16 coordinates until
the edit. The native value cannot hold a lone surrogate, so a byte
selection covers any scalar cut by an endpoint. All four originals here
expect valid Unicode output; the audit does not claim equivalence for
Dart operations that leave a lone surrogate.
