# EditableText custom spell-check toolbar

A neutral Flutter probe exercises an actual custom suggestions toolbar
without either design system. The toolbar stays closed without focus,
results, or a caret in a misspelling. Pressing a suggestion through the
custom toolbar replaces the word, keeps focus, preserves the composing
range under an equal-length replacement, and closes the toolbar.

The focused Incular runtime tests additionally exercise read-only
transitions, retained callbacks from a prior dismissal, and a valid
span with an empty replacement list. A custom builder still runs for
that empty span; the host application supplies the presentation. A
retained button is invalid once its menu closes, a new menu opens, or
the relevant editing state changes.

The original results-toolbar registration (:16633) pairs for raw
EditableText behavior. The same original passed in both pinned Flutter
Linux and Flutter in headless Chromium. An actual mounted Incular
WebAssembly editor has focus and the current `0..4` result with
`test`, `sets`, and `set`, but it never calls the custom toolbar
builder on the web. On native the corresponding menu requires focus,
current results, and a caret in the misspelled range, and sends exactly
the available options to the builder. The Delete option is covered by an
explicitly opted-in native configuration.

The original iOS empty-suggestions case (:16693) also pairs for the raw
editor: a valid result span with no replacements still opens the custom
menu, with zero actionable replacements. Rendering a disabled Cupertino
button or the Material/Cupertino toolbar artwork is outside scope.

## Alternate selection paint

The neutral Flutter fixture inspects the actual RenderEditable selection
color after rebuilding the open and then dismissed toolbar. It uses the
alternate ARGB value only while the spell-check toolbar is visible.
The Incular focused display-list test compares the same selection
rectangles before, during, and after the toolbar. Only their color
changes; the range, geometry, and original highlight are preserved.
The Incular visibility transition invalidates selection paint without
requesting editor layout on its own. This authored control does not add
an upstream registration.

## Android single-tap handles

The pinned Android test and the native runtime pointer sequence compare
three transitions: a correctly spelled word shows the caret handle;
a misspelled word opens suggestions and hides the handle; another tap on
a correctly spelled word restores the handle. The original designer toolbar
presentation is outside scope. The native test now uses the exact
`test test testt` fixture, taps UTF-8 offsets 0, 12, and 5, and
verifies the single available `test` replacement for span 10..15.
The handle/toolbar lifecycle in :16997 is paired.

The neighboring Android first-drag focus expectation also failed with
this change reverted. That baseline issue is separate from spelling and
is not marked as fixed by the passing pointer sequence.

## iOS precise and touch taps

The authored Flutter fixture attaches the neutral selection gesture builder
to an EditableText. A finger tap inside a misspelling selects the word and
opens the suggestions toolbar at gesture completion. A later tap on the
same already selected word hides the open toolbar without dropping the
selection. The fixture explicitly reopens the toolbar if caret-reveal work
hides it before that second press, keeping the repeated-tap assertion
independent of the animation. A mouse tap places a collapsed caret and
does not open suggestions.

The Incular fixture drives actual pointer events under the iOS runtime
policy. Touch-down alone does not select the word before the tap wins.
This is an authored comparison, not a physical-device run or a new row
in the upstream registration count.

## Replacement caret policy

Both pinned mobile variants of `widgets/editable_text_test.dart:16888`
passed. Both intentionally supply a toolbar builder that moves the caret
to the end of the accepted word, independent of the target platform.
Incular exposes that editing behavior to a neutral toolbar without
importing a design system. Its default still adjusts the existing
selection, as the earlier neutral fixture verifies.

The mounted native editor uses a live spell service and real pointer
events at character offsets to select each misspelling. Its configured
toolbar action replaces equal-length, shorter, and longer words and
places the caret at 4, 9, and 14 respectively while keeping focus and
closing the toolbar. The new text and selection commit atomically
through the controller's user-edit path. All seven focused native
toolbar tests passed.


The browser suppression test can be repeated with:

```sh
bash audits/flutter-3.50.0-parity/native-probes/browser-spell-toolbar/run.sh /path/to/chrome
```

Eight focused native toolbar checks, the pinned native originals, and both
browser observations passed.
