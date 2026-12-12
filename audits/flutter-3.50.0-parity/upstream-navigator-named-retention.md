# Retaining covered named routes

The unchanged Flutter 3.50.0 `navigator_test.dart` registrations
:3007 (pushing an opaque route does not rebuild the page below) and
:3037 (covered initial routes are mounted offstage) both passed.

Before the fix, the named `WidgetsApp` retained route information but
mounted only the last page. Pushing lost the previous page's element,
and opening `/a/b` left the `/` and `/a` elements absent. The result did
not distinguish a hidden page from a new page rebuilt on Back.

Each admitted entry now has independent identity and owns its lazily
built named widget. Covered entries remain mounted without layout,
paint, hit testing, semantics, ticker activity or focus eligibility.
Only the active page participates in TapRegion outside callbacks.
The route visibility wrapper owns the key, rather than overwriting the
page's key. Registry edits invalidate the relevant cached factories
without changing the entry identity.

Mounted tests count actual page builds and compare element IDs across
push, idle and Back. They also verify the initial three-entry stack
shows one page at a time and removes popped pages, and verify pushing
the same name twice yields two independent entries with no new factory
call on Back. These passed with 34 nearby named-app, input and tap-region
controls.

## Initial generation

The unchanged references :2734, :2765 and :3079 passed. The native
:2734 case verifies that a missing `/A/B` does not prevent the known
`/`, `/A` and `/A/B/C` entries from mounting, and Back reveals the
same intermediate element. For :3079, the custom generator now sees
the literal app-configured `Hello World` rather than the normalized
`/Hello World`. It runs once and its final page is active until Back
reveals its first; ordinary named paths and platform launch priority
are unchanged.

For :2765 Incular discards the unfinished prefix stack if its leaf is
unknown and mounts only the root. Both Navigator and WidgetsApp now emit
Flutter's debug report through the framework handler. The mounted
WidgetsApp test captures the report once across two frames, checks the
full warning's requested path and root fallback, and verifies that
neither discarded page mounts. The handler can also read the admitted
root. Relative startup names fall back without this warning. Seven
WidgetsApp fixtures and eight Navigator settings/startup fixtures passed.

## Replacing a route during its animation

Unchanged Flutter :2394 passed. The mounted Incular reproduction used
three real animated page routes with a context-reading page builder.
Before the fix, the first replacement rebuilt the exiting page under
a different wrapper and dropped its ModalRoute scope, causing the old
builder to fail. The outlet now uses the same retained wrapper and
toggles input and focus exclusion for the exit. The old element stays
mounted during the animation without rebuilding. Each new page builds
once and reads `can_pop == false` in its own route context. Exact 150 ms
and 200 ms checkpoints and an additional animation-completion control
preserve that count and element identity. Thirty-four nearby navigation,
paint, pointer, accessibility-focus and tap-region tests passed.

## A stateful page during push and pop

Unchanged Flutter :148 passed. The mounted native case uses real tap
targets and a page route with the same ease-out slide and first-frame
offstage gate. It confirms that Y is retained but hidden at the zero
sample, X and Y are visible at 10, 20 and 30 ms, and settling the push
only hides X. Tapping Y then shows both pages while the pop animates;
the settled pop removes Y and reveals the original X element. The
mounted builders actually run once each, with no reconstruction of
the retained page. No production change was needed for this match.
