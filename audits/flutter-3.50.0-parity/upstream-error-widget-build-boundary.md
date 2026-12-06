# ErrorWidget fallback at a mounted build boundary

## A focused editor beside a default fallback

The pinned `error_fallback_keeps_editor_focus_test.dart` and its mounted
Rust counterpart click a real `EditableText`, then fail its neighboring
builder. The ordinary error box paints, the failure is reported once,
and the same editor keeps primary focus and its selected 1–3 range.
Backspace still deletes that range from `draft`, producing `dft` with
the caret at 1. Replacing the failed neighbor removes the error surface
without remounting or blurring the editor. No error-factory override or
rethrow is installed. Six existing boundary tests and three native
editor checks passed. This authored scenario adds no upstream credit.

## Original build boundary checks

The three originals in `widgets/error_widget_test.dart` passed on
pinned Flutter 3.50.0. Before the fix, a panic from a native regular
Builder propagated out of layout instead of recovering the failed child.

- **:13:** the original diagnostic is reported through the scoped
  FlutterError handler. The displayed fallback receives that same
  message and submits actual glyphs. The red ancestor and independent
  green sibling both paint. An unchanged frame does not report the error
  again. A subsequent valid build removes only the fallback while keeping
  both surrounding elements. This retains a paired language difference:
  Dart reports a typed UnsupportedError; the Rust callback panics with a
  message in an unwind-enabled build.
- **:49:** when a custom error-widget factory also fails, Incular reports
  the original and the secondary failures once each, then renders the
  secondary message with the standard fallback without re-entering the
  custom factory. The actual glyph sequence is compared to a separately
  painted standard ErrorWidget, along with the live parent and sibling.
  This is a paired difference because Flutter's secondary fault occurs
  in a custom Element's debugFillProperties, not a Rust error factory.
- **:85:** a real ErrorWidget in a tight zero-sized box lays out at 0 × 0
  and completes painting without a crash. The upstream case makes no
  assertion about whether the painter records text commands.

Recovery catches the mounted build callback and, if needed, the
error-widget factory. Framework validation and reconciliation stay
outside that boundary, and an aborting panic profile cannot unwind.
Thirty-one focused Incular build, fallback, ancestor, and sliver cases
passed.

## Custom replacement and intentional silence

Both unchanged `widgets/error_widget_builder_test.dart` registrations
(:9 and :28) passed on pinned Flutter. The tests have the same description,
but assert different behavior. A custom fallback can render ordinary
explicitly left-to-right text, or keep the error surface with an empty
message and no paragraph. Both leave the original "test" report intact.

The native mounted tests verify the real replacement glyph sequence against
independently mounted text, and verify that the empty fallback still draws
its full paint rect but emits no glyphs. The native override is scoped to
the UI thread, and a Rust panic supplies the original report instead of a
Dart thrown string. This comparison is about the observable replacement
and paint, not the signature or global lifetime of Dart's override.

## Narrow source attribution for failed builders

The unchanged pinned `widgets/binding_test.dart:808` passed. Flutter
shortens a nested failing build's Dart framework-mount frames to
one diagnostic marker. The native Rust recovery boundary now carries
the application call site captured when a Builder or LayoutBuilder
was created. A failure includes the correct file, line and column
once as a distinct diagnostic property. It does not change the
reported panic message, substitute a misleading post-unwind stack,
or need a process-wide panic hook. Metadata stays outside descriptor
equality and release builds do not store it.

A test runs actual nested ordinary and constraint-dependent builders
through recovery. Their structured JSON contains the corresponding
exact construction line, and the unaffected sibling still paints.
All 15 focused error recovery, builder and preview controls passed.
This comparison is partial: native constructor attribution is not
Flutter's compression of the original Dart call stack.

## Failure inside the focused editor's own builder

The pinned and native fixtures also fail the builder that actually
owns the focused editor, rather than its neighbor. The error surface
replaces the editor, its focus is cleared, and the old text-input
client is disconnected. A late editing message for that old client
cannot change the draft, either while the fallback is visible or
after tapping the rebuilt editor. The replacement receives a fresh
client ID. Both focused Flutter and both focused Rust tests passed;
this authored scenario does not add an original registration.

## A failed focus notification does not strand keyboard input

The pinned probe installs a throwing ancestor focus callback and a
healthy listener on the same node. Both listeners run, the error is
reported, and the focused editable can still receive text from the
connected input client. The native mounted baseline unwound on the
pointer event before finishing the focus transaction or queuing the
client attachment. FocusNode and FocusScopeNode now isolate individual
listener failures and report them to the framework error handler.
The native test checks the foundation diagnostic, subsequent listener,
primary focus, the actual SetClient command, and typed text. This is
authored coverage, not a new original registration.

Three pinned probes and all 15 focused native runtime and focus-scope
checks passed. Native scope coverage also verifies that a failed
listener neither blocks a later listener nor undoes a settled focus.

An additional pinned probe uses a window-level primary focus listener.
It verifies that a later healthy listener observes the settled focus
and that the keyboard connection stays live even when the first
callback throws. Incular now reports that same failure through the
framework handler instead of only logging it. Four pinned probes and
nine focused native runtime checks passed; the original tally is
unchanged.

With Android keyboard policy and an externally retained controller,
both implementations keep the existing composing range while the
failed editor is absent and when its replacement opens a fresh client
by programmatic focus. The old client still cannot send edits. A
subsequent tap outside that range ends composition but preserves
the actual text, including the multibyte character. This distinguishes
programmatic attachment from a pointer-driven caret move. All four
pinned probes and three native tests passed; no original credit or
device IME claim was added.
