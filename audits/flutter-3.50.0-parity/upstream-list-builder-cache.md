# Finite ListView builders and separators

The four pinned originals at `widgets/list_view_builder_test.dart:237,
333,372,411` passed in Flutter and the native tree.

- The fixed 300px rows build exactly [0, 1, 2] at zero, then only
  [3], [4], and [5] at offsets 150, 600, and 750 respectively.
  Visible rows are distinguished from merely cached rows.
- Zero or one item produces no separator. At two items there is
  exactly one; at 25, the viewport has five visible separators
  between its six visible items, with none after the last.
- The accessibility count is 0, 1, 2, 3, 4 for those item counts,
  not the number of alternating physical slots. An authored pinned
  comparison also verifies that separator labels remain accessible
  without item indices. Only items are indexed, consecutively.
- A shrink-wrapping list inside a SingleChildScrollView relayouts
  from 35px to 70px when a second 35px row is added. Both rows
  remain mounted at their real positions.

Incular previously exported three accessible items for a two-item
list because it counted the separator slot and restored its index
via a fallback. The viewport now remaps physical slots to logical
item indices and keeps separator semantics unindexed, leaving paint,
hit testing, and widget keys unchanged.

All 27 focused native tests passed. The 31 existing broader-list
failures were unchanged and were not credited.

## Open-ended builders

All three original fixed-extent open-ended fixtures passed on the
pinned Flutter revision and in Incular (`:11`, `:66`, `:151`).
The test uses no substitute count.

- Mounting and remounting a list of 100-pixel rows both invoke builders
  0–8, paint rows 0–5, and omit rows 6–8 from paint. The detached frame
  invokes no builders.
- Vertical and horizontal 200-pixel rows use their declared
  `itemExtent` even when the builder asks for 400 pixels on the main axis
  and 500 on the cross axis. After jumps to 400 and 500, a rebuilt
  descriptor with a fresh controller preserves the mounted scroll
  position instead of returning to the new controller's 300-pixel
  initial offset. Rows visible in the original Flutter checks match
  the actual paint commands.
- The replacement delegate first invokes the previously cached builders,
  then adds new rows during layout. At 500 pixels it still calls row
  zero for the preceding window, then evicts it. The native tests
  verify the exact callback order and that the evicted row is not
  mounted or painted.

The cache rebuild adjustment applies to required, open-ended,
fixed-extent ListView callbacks. It does not change nullable builders'
early-end contract, fixed-size prototype measurement, Open GridView
behavior, or the fast path for a scroll without a delegate replacement.
Existing explicit storage and restoration paths keep their separate
ownership rules. The variable-extent positive-offset cases in
`list_view_viewporting_test.dart` are separate from these fixed extents.

The three direct tests, plus 38 controls for viewport directions,
scroll page storage, controller lifecycle, sliver geometry, and
variable ListView cold layout passed.


## Mounted ListView controls

Flutter's explicit ListView drag control reaches 4,000 px and puts
Massachusetts at (400, 100), where a second tap reaches that row.
Incular already matched the CustomScrollView version but its ListView
went to 4,760 px: the gesture wrappers hid the rows' exact declared
heights from the static prefix. A gesture wrapper passes its constraints
and size through unchanged, so trailing geometry can use the declared
extent without speculative builds. The native ListView now matches the
drag, visible row location and both tap targets.

Three additional mounted ListView controls pass on both sides: each
non-null divider occupies an actual between-item slot with no trailing
divider, itemExtent = 30 gives each 20/30/40-declared row a 30px text
bounds height, and rebuilding a separated list preserves each keyed
item's independently allocated mounted value. The analogous
SliverList.separated registration is tracked separately below.

The three focused suites passed all 59 tests. The wider list target
retained exactly the same 31 older failures.


## Separated slivers

A finite SliverList.separated now alternates physical item and
separator slots, and translates a logical findItemIndexCallback
result to the correct even slot. A rebuild of the original keyed
A/B/C configuration retains all three independently allocated mounted
values. The original Flutter registration and its native counterpart
both passed.

Authored controls in both runtimes also reverse the declaration while
preserving keyed values, and verify that the labelled separators stay
accessible without receiving an automatic collection index. Rows are
indexed contiguously; the CustomScrollView fixture sets the logical
semantic child count explicitly instead of inferring it from physical
slots. The native semantics control also covers empty and single-item
lists. This does not cover nullable, unbounded builders or wrapping
policy overrides.

Nine list controls and 21 sliver semantics controls passed. The wider
sliver suite retained the same six older transfer failures.


## Nullable finite builders

A finite ListView.builder or ListView.separated item callback now accepts
an optional widget. The first missing item ends the materialized range;
the framework never inserts an empty substitute or invokes later callbacks
in that window. An ordinary widget-returning callback keeps the single-pass
layout path. Existing extent strategies cap their geometry at the discovered
end without losing the previously measured prefix.

The two original Flutter ListView registrations now match the native
mounted controls. A 42-item declaration returning null at item 5 shows only
five items. The separated version retains exactly five separators,
including the separator immediately before the missing item. Native controls
record callback indices and verify the same early end for fixed, prototype,
and layout-dependent extent strategies. All 12 narrow tests passed. The
wider list and sliver targets retained the same 31 and 6 older failures.

The bounded GridView and PageView originals also match. A 42-column
grid stops partway through its first row at index 5. A five-page view
with a one-fifth viewport fraction stops at index 2, leaving exactly
two reachable pages and a 160px maximum offset. Their lower-level
SliverGrid and SliverFillViewport paths share the same early-end
handling. Neither adds placeholders or runs later builders. All 63
focused widget tests passed and the wider sliver target retained
exactly six older failures.

The separate opt-in fractional-page reveal control failed both at
the preceding verified commit and with this change (0px rather than a
100px immediate reveal). This is not a builder regression. It is
tracked for repair independently. These registrations do not address
unbounded builders.


## Child builder error recovery

The two pinned originals passed: a failing item builder or separator
builder reports the exception and returns a single ErrorWidget in its
own physical slot. Native tests originally unwound from each callback,
losing the frame. The list now contains application callback unwinds,
reports them through the scoped framework error handler, and paints the
existing ErrorWidget without dropping unaffected rows or confusing an
error with a nullable end. The mounted tests see no fallback before
failure, one report and one painted ErrorWidget after, and no repeat
from the retained cache. The two exact fixture assertions were updated
after the default ErrorWidget switched to Flutter-style custom paint:
an accessibility label is not part of the Flutter assertion and both
label checks failed on the unchanged native baseline. When the callback
recovers, normal rows return and the fallback disappears. Core coverage
checks nested recovery scopes restore their predecessor on unwind.

All 25 narrow tests passed, and the broader list suite retained the
same 31 older failures. The boundary does not catch layout or
reconciliation invariants, and applies when Rust is built to unwind.


### GridView and PageView use the same indexed boundary

Pinned Flutter's `SliverChildBuilderDelegate.build` turns a throwing builder
into an `ErrorWidget` at the same index; a null result instead terminates
the sequence. The authored grid reference built indices 0 through 3 once:
index 1 reported and occupied one tile, index 2 was 200 pixels after index
0, and null at index 3 stopped the unbounded grid. The page reference
visited 0, then the failing page 1, then healthy page 2, without repeating
the error on an unchanged frame.

Both native counterparts used to unwind out of layout. They now draw the
fallback while preserving the later tile or page and report once while
the fallback is retained. Counted and unbounded constructors reuse the
indexed recovery helper. Custom delegates retain their existing boundary
without wrapping the same callback twice. Static children, slot geometry,
and genuine nullable exhaustion are unchanged. The two authored Flutter
references do not add upstream registrations. Six new and adjacent narrow
grid/page checks passed. Wider controls matched the unchanged parent:
15 grid, 18 page/reorder, and 8 page/wheel passes, with the same 7 grid
and 1 reorder failures on both revisions.

### Recovery also applies to direct sliver builders

The pinned authored probe repeats the error comparison with a direct
`SliverGrid` and a direct `SliverFillViewport` inside real scroll views.
In the grid, index 1 reports one error, index 2 remains 200 pixels from
index 0, and null at index 3 ends the sequence. In the fill viewport,
the 400-pixel failing page renders the fallback. At 800 pixels the
later page is visible, and an idle frame does not report the error again.

Incular's two direct constructors unwound out of the frame even though
GridView and PageView already recovered. They now use the same scoped
error boundary at their entry points without wrapping existing delegate
or high-level callbacks twice. Both direct native cases, the two earlier
widget comparisons, six child-builder neighbors, and 13 runtime grid
and viewport geometry checks passed. The four pinned probes are authored
and add no upstream registration credit.

### Required direct list callbacks reserve their failed row

The pinned authored fixed, prototype and varied-extent lists report
one failure and paint it at its original row. The next row remains at
80, 90 and 90 pixels respectively. The four native entry points
(fixed, prototype, varied, and varied with live layout dimensions) had
all propagated the callback panic before layout could reach that row.
They now use the shared required-child boundary without catching
geometry callbacks or adding an extra source allocation. Neighboring
rows keep their offsets; idle frames keep the fallback without another
report. Seven authored Flutter cases and 31 focused Rust checks passed.
The two original ListView cases also reran, but their coverage was
already counted.

## Constructor validation

Flutter rejects incompatible fixed, prototype, and callback sizing
policies instead of silently choosing one. Explicit, builder-backed,
and delegate-backed ListView now reject conflicting fixed/prototype
configuration before any rows build. The custom declaration stores
its delegate without invoking it during configuration. This moves
validation ahead of estimation but does not implement an unbounded
list during layout.

The optional logical semantic child count rejects a count greater than
the declared item count. For separated lists the comparison uses the
number of items, not items plus separators. A legal override is actually
published on the scrollable semantics node.

All six reference registrations passed. Four have matching native
debug assertions. The two negative-count registrations are partial:
Rust's public unsigned counts reject those arguments at compile time,
verified by two compile-fail doctests, rather than by Flutter's runtime
assertions. All 38 narrow tests passed; the wider list target retained
the same 31 older failures.

## Exact scroll limits after keyed rebuilds

The focused transfer suite had six open failures. A pinned, mounted
reference compares real scroll position, visible origins, and lazily
materialized keys after no-op, insertion, removal, reorder, total
replacement, and an offscreen prefix change. The older native assertions
used a constant unknown-row size. Flutter actually extrapolates from the
current laid-out sample: at 150px the 40-row control estimates a 1,900px
maximum; a 50px inserted row produces 1,875.454545px; deleting the first
row produces 1,928px. After revealing a changed prefix with 14 measured
rows, the correct (still provisional) maximum is 2,700px. Explicit
Incular index extents remain authoritative, not silently replaced with
the sampled estimate.

The probe also exposed a real divergence: fully replacing the row
identities moved the native position from 150px to 138px to preserve an
estimated slot. Flutter keeps 150px, with the new rows at y = -18, 26,
and 70. The viewport now distinguishes a replacement at an existing
generated slot from a genuinely new cache entry, so no correction
anchors to an identity that was replaced. Keyed transfer, paint, hit,
semantics, laziness, and explicit-count checks remain in the native tests.

All 12 reference checks and 172 focused native tests passed, including
all 39 tests in the prior failing sliver transfer suite and all 100
viewport list tests. No original registration was added to the ledger.

## A fixed-extent shrink-wrapping ListView in an unbounded parent

The unchanged `widgets/list_view_test.dart:351` passed in pinned Flutter.
A vertical `SingleChildScrollView` gives a shrink-wrapping `ListView` an
unbounded main axis. With 20 text rows and `itemExtent: 100.0`, both the
first and last rows are present. The native mounted counterpart verifies
all twenty laid-out rows, their exact 100 px extent, and the distinction
between the inner position (no scroll extent) and the outer position
(1400 px on an 800×600 surface). Moving the outer position to the end keeps
the same last element and moves its top to y=500. This is a finite list
in an unbounded layout, not an unbounded item builder.

The focused ListView cache, viewport constraint, and semantics targets
passed 16 native tests.

## GridView and AnimatedGrid fixture revalidation

The seven older grid failures noted above were assertions against the
viewport's mounting wrappers, not against its grid children. The fixtures
now locate actual mounted tiles by key and verify their geometry across
vertical/horizontal, reversed, padded, resized-delegate, and animated
cases. Cache widening and narrowing check 4 → 24 → 4 actual tiles,
including the unmount count. Animated reflow checks retained identity
as well as the 200/3 position of the second tile.

Two pinned authored controls independently check real GridView and
AnimatedGrid tile geometry and retained animated identity. The entire
focused grid target now passes all 22 checks, plus six adjacent
clip/error checks. No production change or upstream registration
credit was added for these fixture corrections.

### Scrollable builder rows and the default cache

The pinned authored test mounts a real Scrollable and Viewport with both
an explicit and an implicit controller. At 40 px the same first two row
elements remain at y=-40 and y=0; at 400 px both are released beyond
the 250 px leading cache. Native matches the controller, retained
identities and geometry. The former native test assumed the rows were
immediate children of Scrollable and picked a nonexistent second child.
The test now finds the actual mounted rows without imposing a particular
wrapper hierarchy. The authored reference adds no registration credit.

The earlier grid and page/reorder target results above are historical:
at `ef54ae290` the focused grid/single-child target passed all 22 cases
and the page/reorder target passed all 19.
