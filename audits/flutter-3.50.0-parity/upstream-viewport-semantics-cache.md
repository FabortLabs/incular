# Viewport semantics cache clips

Seven pinned `rendering/viewport_caching_test.dart` numeric cases pair.
For an 800×600 vertical viewport, the default extends the semantic
clip by 250 logical pixels before and after. Explicit pixel extents
0 and 500 are unchanged by size. Viewport factors 0, 0.5, 1 and 2.5
expand by exactly 0, 300, 600 and 1500 pixels on each end. The cross
axis does not expand. A horizontal control resizes the main-axis
viewport from 800 to 600 and the 0.5 cache shrinks from 400 to 300.

The shared clip is used for real semantic tree culling. In the retained
control, the offscreen label inside the cache is present, a farther
label is excluded, and setting the cache to zero removes the cached
label without scrolling. Existing pixel configuration on CustomScrollView
continues to work alongside the typed pixel-or-viewport policy.

Flutter's separate null factor in viewport mode throws. A Rust
`ScrollCacheExtent::Viewport` must contain a numeric factor; leaving the
property unset chooses the normal pixel default. The exact :64 Flutter
assertion passed again; the real Rust compiler rejects an optional
factor at the typed API, and the retained viewport uses the default
250px when the setting is omitted. It matches under the
[error-shape decision](upstream-error-shape.md).

Three direct and 15 adjacent native viewport and semantics checks passed.

## Unbounded shrink-wrapping paint clip

The separate pinned `rendering/viewport_caching_test.dart:128` case
passes: a shrink-wrapping viewport reports the full finite 800×600
paint clip when the main-axis constraint is infinite, even with one
pixel of preceding overlap. A mounted reference probe supplies that
overlap through a preceding sliver and checks all four axis directions.
It switches from bounded to unbounded and back at the same final size:
only the finite layout insets the physical leading edge by one pixel.

The mounted native test initially reproduced the one-pixel crop under
unbounded constraints. The retained clip query and the accessibility
projection now share the same rule. It reads the incoming limit, not
the finite working extent that native shrink-wrap uses to lay out children.
The fix does not change sliver sizing, actual viewport overflow layers,
or scroll metrics.


## Stationary resize changes the accessibility window

Two authored Flutter probes resize a live 800 × 600 view to 800 × 400
and back without scrolling. A raw sliver viewport at factor 0.5
drops labels outside its reduced cache; removing the factor restores
the 250px default and the corresponding labels. The always-visible
node keeps its identity. A non-lazy SingleChildScrollView instead
keeps all five labels and marks its third tile hidden in the shorter
view, restoring it on growth with the same semantic IDs.

The native baseline computed the new clip but left stale descendants:
the label at y=820 remained published beyond the reduced cache, and
the third ordinary scroll tile stayed visibly accessible at height
400. Layout now republishes the affected viewport's semantics subtree
when its size changes, even when child geometry and scroll offset do
not. The fix does not add work to unchanged-size layout or alter the
paint clip. Both pinned authored probes and all 12 focused native
viewport/scroll cases passed. The authored resize tests add no
separate registration credit.

## Unrepresentable cache geometry

A bounded viewport previously panicked when an explicit infinite pixel
cache reached the semantics rectangle's finite size constructor. A
finite input that overflows during multiplication or when both ends
are added has the same risk. The shared resolver now treats such a
configuration as no offscreen cache before it reaches layout or
accessibility. A mounted test covers infinity, both forms of f32
overflow, and NaN, then returns to the normal 250px cache. The visible
node stays accessible; a farther node reappears only when the valid
cache returns. Eleven focused native tests passed. This is a defensive
native bounds check, not a new original Flutter registration.

## Live clip changes do not require layout

The pinned authored probe changes a mounted SingleChildScrollView from
HardEdge to None to AntiAlias without scrolling. All four semantic IDs
survive; only the labels below the viewport change their hidden flags.
Flutter's clip setter invalidates paint and semantics, not layout.

The native visibility flags already matched, but the first clip-only
transition performed four extra layouts (13 to 17). Incular now updates
the retained clip from the measured child and its current offset rather
than laying out the viewport again. The native probe checks that a paint
clip is present, absent, and present across the three states, without
changing the layout count, semantic IDs, or scroll position. The pinned
probe and nine focused native cases passed. No upstream registration
credit is added for this authored probe.
