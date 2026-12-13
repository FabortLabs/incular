# AnimatedPositioned and AnimatedPositionedDirectional

Eight pinned registrations passed against real retained layout: the from-rect
constructor, interruption from the displayed midpoint, switching from an
explicit width to a trailing edge, and the zero-area directional case.
Interrupted and variable-switching cases run in physical, LTR, and RTL
coordinates. The native tests check retained identity, sizes and world-space
positions at every pinned sample, including the immediate 100→700 width
jump while the top edge keeps animating. The three original basics cases
also passed against Flutter, and the native mounted comparison matches
resolved parent data and world-space bounds before change, at the start,
after one second, and after two seconds in physical, LTR and RTL mode.
The originals also assert render-tree diagnostics. See the measured
[parent-data comparison](#retained-stack-parent-data-diagnostics) for
the paired presentation results.

`AnimatedPositioned::from_rect` now copies all four inputs and leaves right
and bottom unset. One-line diagnostics and accessors expose the configured
values. Supplemental paired checks establish that three populated values on
one axis are invalid in debug builds and that an explicit direction on a Stack
does not provide an inherited Directionality to an animated descendant.
The native directional variant no longer silently assumes LTR there.

All eleven native comparisons and fourteen existing shared completion-timing
regressions passed in the named targets.


## Retained stack parent data diagnostics

The three unchanged basics originals (:23, :111, :203) passed. The
native inspector reads actual resolved Stack parent data at each
animation sample, not the destination widget descriptor. The final
LTR and physical cases report left 37 and top 31. RTL reports right 37,
top 31 and a stack-local offset of (704,31). All report a 59×71 tight
constraint and measured child size. Unset sides remain absent.
The authored padded-stack Dart and Rust cases independently distinguish
local offsets (5,7) and (761,7) from their world coordinates after
11 pixels of ancestor padding.

These are paired diagnostic presentation mismatches: Flutter dumps a
LimitedBox around an expanding ConstrainedBox; Incular's empty
Container uses a single fractional fill with both factors 1.0. The
native inspector exposes the measured size, actual constraints, and
resolved parent data without inventing the extra Dart render object.
All 22 focused position and inspection tests passed.
