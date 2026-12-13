# LayoutBuilder: retained constraints and public harness boundaries

All six named originals below passed with the pinned Flutter 3.50.0 snapshot via the exact-name upstream runner. The Incular comparisons use the current public APIs.

| Flutter registration | Incular verification |
| --- | --- |
| :452 | Paired. The callback reads MediaQuery despite the test title. The native context-aware sliver builder reruns once for the change from 400×300 to 300×400 at unchanged real SliverConstraints. |
| :490 | Paired. Two native sliver-returning builders receive the same 800×600 constraints and delegate the complete geometry of empty asymmetric padding, including its 6-pixel scroll extent. |
| :698 | Paired difference. Direct native parent and leaf layout invalidation, descriptor replacement, and changed constraints reproduce builder counts 1/1/2/2/3 and child layout counts 1/1/1/2/3. Rust's measured leaf does not have Flutter's separate `performResize` hook. |
| :779 | Paired. A rebuilding layout callback can inspect its still-retained descendant's prior measured size. First build has no such size; second build at the same constraints reads 10×10. |
| :864 | Paired. The same unbounded Overlay retains a never-laid-out LayoutBuilder entry behind an opaque sizing entry, while two successive runtime hot reassemblies and frames complete without error. |
| :1007 | Paired. The globally keyed parent and its focused editor survive the same frame that changes the preceding item from 60 to 6000 pixels. Removing focus allows eviction. |

Focused Incular targets: incular-widgets / flutter350_layoutbuilder_dependencies (9 passed); incular-runtime / flutter350_sliver_layoutbuilder_parity (6 passed). No framework changes.

### Direct layout invalidation at equal constraints

The unchanged :698 original passed. The native test uses the real dirty
queue and records a mounted custom layout callback, not a simulated
revision. Dirtying the LayoutBuilder at 10×10 reuses the generated child
and its cached measurement. Replacing the descriptor at 10×10 invokes
the builder without remeasuring the child. Dirtying just that child lays
it out once without rebuilding. At 20×20 both run once and its same
element and render object now measure 20×20. Unlike Flutter's separate
sized-by-parent resize hook, the native callback measures as part of the
leaf's requested layout, even when the size is unchanged.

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
Reading inherited context when returning an arbitrary sliver is still open.

### Nested sliver geometry

The unchanged pinned :490 passed. In the mounted native viewport, the
outer and inner callbacks observe identical constraints (800 cross-axis,
600 remaining paint extent). With insets (1, 2, 3, 4) and no padding child,
the inner renderer, outer renderer and padding report the same complete
geometry and the same 6-pixel scroll extent. The following mounted child
starts at y=6 and its builder sees 594 remaining paint pixels. A second
case switches from empty padding to a real box sliver when the scroll
offset changes and checks the resulting child and sibling placement. It
does not re-invoke the callback under unchanged constraints. All 12
focused native tests passed.

### Keep a focused, globally keyed builder alive

The unchanged pinned :1007 passed. The native viewport first lays out
the globally keyed SizedBox and its LayoutBuilder after a 60-pixel
item. It requests focus on the mounted EditableText and replaces the
list with a 6000-pixel predecessor in the same frame, as upstream does.
The scroll offset remains zero and the editor is beyond the cache
window. Both element identities and primary focus are retained. On
return to 60 pixels, the same editor is visible and focused. Repeating
the offscreen move after explicitly releasing focus evicts the editor
and its globally keyed parent. All 12 focused native tests passed.

### Read the previous descendant measurement during layout

The unchanged pinned :779 passed. The native LayoutBuilder wraps a
sizing leaf in a ColoredBox, mounts it at 10×10, and then replaces the
builder descriptor at the same constraints. A first build has no
retained measurement. The second reads 10×10 inside its callback,
before child reconciliation. When the constraints grow to 20×20 the
builder still reads the previous 10×10, not the upcoming size. A later
zero-size measurement is distinct from a missing descendant. The
same leaf identity survives each frame. Native uses a GlobalKey rather
than Flutter's tester render-object finder. All 11 focused tests passed.
