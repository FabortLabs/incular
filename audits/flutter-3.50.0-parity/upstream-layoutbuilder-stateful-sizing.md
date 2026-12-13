# LayoutBuilder stateful sizing and unmatched debug hooks

Pinned Flutter 3.50.0 `ab2912035e`; unchanged Incular production `c647cb85`.

All five selected originals passed. A stateful child can resize
its retained LayoutBuilder from 10×20 to 100×200 (:109).
A stateful parent changing its tight size gives the same successive
limits and child geometries (:216). Both are fully paired.

Changing only DefaultTextStyle (:378) rescales the text and its
LayoutBuilder without re-running the non-reading inner Builder.
The focused Rust test now registers the pinned checkout's Ahem
through `INCULAR_FLUTTER_TEST_FONT_PATH` and checks exact dimensions:
10×10 to 100×100 at a constant callback count of one. It still checks
the retained behavior with the default font when the reference font
is unavailable. All ten targeted widget tests passed with pinned Ahem.

### Idle marking leaves the render subtree clean

In :352, the already-laid-out Placeholder is marked for build in the
idle phase. Incular's test uses that real mounted descendant, marks it
for build without pumping another frame, and recursively checks the
layout-dirty flag on every retained render node before and afterwards.
The element's own build flag becomes true, ruling out a no-op. The
unchanged Flutter original also passed.

The :813 case now pairs; see Rebuild policy independent of paint below.

### Rebuild policy independent of paint

In the pinned :813 scene the paint offset changes to (20,20), then
(40,40), then (60,60), while the builder runs once until the text
changes. The native counterpart composes a paint delegate and a
retained child transform with a LayoutBuilder keyed by build inputs.
It paints the real text at the corresponding locations, records all
three paint callbacks, builds only for aaa and bbb, and retains the
same element and render ID throughout.

An equal key accepts the newest callback without invoking it
immediately. Changed constraints and an inherited direction change
still invoke that callback on the next appropriate layout. This
uses a value key rather than Dart subclass overrides. The pinned
original and all 26 focused native tests passed.
