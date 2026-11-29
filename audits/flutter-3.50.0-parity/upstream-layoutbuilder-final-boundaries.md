# LayoutBuilder: retained constraints and public harness boundaries

All six named originals below passed with the pinned Flutter 3.50.0 snapshot via the exact-name upstream runner. The Incular comparisons use the current public APIs.

| Flutter registration | Incular verification |
| --- | --- |
| :452 | Paired. The callback reads MediaQuery despite the test title. The native context-aware sliver builder reruns once for the change from 400×300 to 300×400 at unchanged real SliverConstraints. |
| :490 | Reference only. Flutter nests sliver builders and the inner result remains a sliver. The Rust callback returns a box Widget, so it cannot reproduce that configuration. |
| :698 | Partial match. Resizing the host ancestor from 800x600 to 700x500 with identical inner 10x10 constraints does not rerun the builder. Replacing the descriptor reruns it even with identical constraints, and a later 20x20 size updates the measured geometry. This does not reproduce manually marking the Flutter render box or count the low-level child layout/resize hooks. |
| :779 | Reference only. The Flutter build callback inspects the previously laid-out child RenderBox size; the Rust public build context does not expose equivalent access. |
| :864 | Paired. The same unbounded Overlay retains a never-laid-out LayoutBuilder entry behind an opaque sizing entry, while two successive runtime hot reassemblies and frames complete without error. |
| :1007 | Partial match. A host pointer tap first gives a real keyed EditableText focus; repumping its preceding sliver item from 60 to 6000 logical pixels moves the editor offscreen without crashing. The controller text remains intact. This does not assert Flutter GlobalKey semantics or the mechanism of AutomaticKeepAlive. |

Focused Incular targets: incular-widgets / flutter350_layoutbuilder_dependencies (9 passed); incular-runtime / flutter350_sliver_layoutbuilder_parity (6 passed). No framework changes.

### Reassemble a never-laid-out entry

The selected pinned :864 registration passed again. In the native
`hot_reload` fixture the 800×600 frame mounts an UnconstrainedBox with
the same two entries. Each call to `Application::reassemble` requests
a frame and rebuilds the root, while the retained lower entry stays
mounted and its LayoutBuilder has never run. Removing the cover with
the lower entry eligible for sizing then invokes the same callback
once. The native fixture uses the actual application reassembly path,
not a manually overwritten widget or a simulated layout skip.

### Dependencies read from a sliver builder

`SliverLayoutBuilder::with_context` retains a normal dependency-tracking
builder for its box child at the current sliver constraints. The
unchanged Flutter :452 passed. The native viewport runs zero callbacks
before mounting, one at first layout, and one after the read MediaQuery
changes without any change in SliverConstraints (800 cross-axis, 600
remaining paint extent). An otherwise identical context-aware callback
that ignores MediaQuery stays at one call. The Flutter fixture returns
a SliverToBoxAdapter; the native builder supplies that box directly.
Returning arbitrary or nested slivers remains open.
