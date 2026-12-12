# Plain selectable paragraphs are not accessibility focus stops

In the pinned `widgets/selectable_region_test.dart:450` tree, "Line one"
and "Line two" remain separate LTR text nodes with no Focus action. The
native comparison showed each plain text node gained an unintended Focus
action only when mounted inside a selection region. This is now fixed
without removing the runtime's internal pointer/keyboard focus routing.

The first pass left the registration as a partial mismatch. The
control's inner label and its focus/tap actions were separate in
Incular, both with and without a selection region. The follow-up below
resolves that remaining discrepancy.

The pinned test passed. Three focused native targets passed 59 tests,
including the exact plain-text regression and focus and label semantics.

## Focus and tap belong to the labeled node

The remaining control mismatch was reproduced in the pinned original
`SelectableRegion does not merge semantics node of the children`
(`widgets/selectable_region_test.dart:450`). The source test has two
button-related nodes: an outer explicit, enabled `button` annotation
with its own Focus and Tap handlers, and a child labeled `Button` with
the detector's native Focus and gesture Tap. Before the fix Incular
inserted an unnamed Tap node and a separate, non-actionable text node.

Incular retains the explicit outer Focus action as an independent
boundary. A single unannotated text label under a default tap gesture
shares one accessible node with its enclosing Focus. Extra semantic
annotations, competing focus targets and branches
with siblings are not collapsed by this rule.

The mounted test checks the two separate plain labels, in order, with
no Focus action, the outer and inner actions in their proper nodes,
and real dispatch to the two separate Tap callbacks and the inner
Focus node. App-route wrapper nodes are outside this standalone
widget fixture. A pinned authored probe also rebuilds the inner label
and tap callback in place and checks its semantic ID and focus persist,
and that activation dispatches the replacement callback.

### More than one gesture action

The pinned Flutter follow-up exposes Focus, Tap and LongPress on a
single labeled node and invokes the two gesture callbacks independently.
The native baseline lost Focus on the labeled node when the second
gesture action appeared. The retained merge now carries the gesture
detector's supported action set, not just Tap, and resolves each
action against the currently mounted gesture source. It still stops
at explicit semantic boundaries and branching content. The authored
probe and 70 targeted native cases passed.

### Gesture labels without keyboard focus

The pinned Flutter gesture probe confirms a plain, standalone gesture
combines its RTL text label and Tap without advertising Focus.
Excluding the gesture from semantics removes the Tap action, not the
label or physical tap handler. Incular now treats this as the same
single-label semantic chain even without a Focus ancestor. The probe
passed on both sides with 71 targeted native focus, selection, and raw
gesture tests. A broader native editing target had two existing
failures (mixed-direction drag without explicit direction and an older
restoration JSON expectation), reproduced unchanged on the previous
published commit.

The two pinned raw-recognizer probes verify the same labeled Tap with
and without an enclosing FocusableActionDetector. Raw recognizers now
share the label merge while retaining their own factory handlers.
Exclusion removes the semantic Tap, preserves any separate Focus
action, and leaves physical taps working. Both Flutter probes and 54
neighboring native gesture, focus, and editing cases passed.
