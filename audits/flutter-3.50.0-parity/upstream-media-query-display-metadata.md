# MediaQuery display corners and view snapshots

Pinned media-query cases 149, 588, 613, 677, and 1685 all passed.
The new native coverage verifies a retained MediaQuery snapshot,
display corners, view-owned physical gesture normalization, and
exact field replacements.

Hardware corner radii are optional logical metadata. An update from
33 to 99 or to no radii preserves the rest of the environment, and
does not draw a border or add clipping. Separate consumers of corners
and width rebuild only for their own changes. View metadata is taken
from the chosen view, not parent MediaQuery overrides, including
conversion of a 100-pixel physical gesture slop to 33.33 logical
pixels at device ratio 3.

Rust snapshot cloning and struct updates cover the default-copy
and specified-copy cases. Values from Flutter's fixture, including
3.14 by 2.72 and the distinct insets, are checked individually.
The default direct from-view case verifies size,
scale, all default flags represented by the snapshot, absent display
corners, empty display features and a one-line debug view. A clone of
the direct snapshot now hashes identically before and after changing an
independent copy. All twelve earlier focused native tests passed.

## Platform preferences, text scalers, and gesture settings

The exact pinned cases at 169, 222, 281, 351, 1446, 1471, 1500,
and 1509 passed. Native from-view projection uses a retained view's
dimensions, padding, insets, gestures, features and corners even
when every parent value conflicts. Parent data supplies platform
preferences and a linear text scaler; without it, the view supplies
the settings and a system scaler. Mounted and direct projections
agree. On each side, a snapshot now hashes identically to its own copy,
for the default view and for both platform preference sources.

The scoped flags for disabling animations and reducing motion now
update their own subscribers independently. A host that only
supplies the existing reduced-motion preference retains its fallback
behavior. Equal touch slop values compare and hash alike, including
both signed encodings of zero; different fixture values give
different hashes. All fifteen focused native metadata, view and
lookup tests passed.

## Structural snapshot hashing

All three unchanged originals (:149, :169, and :222) and seventeen
focused native metadata, view, and text-scaler checks passed. Incular
hashes the complete current snapshot without allocating or changing
inherited update behavior. Equal positive- and negative-zero values
produce the same hash in viewport dimensions, insets, fold geometry,
corner radii, gesture slop and optional text spacing. The comparison
checks the equality contract, not identical Dart and Rust hash numbers
or a stable hash value to serialize.

## Legacy window projection and dimension isolation

Exact pinned cases 1480 and 2018 passed. The Rust legacy window
scope takes an explicit view for multi-window safety and otherwise
matches the legacy data source: its direct snapshot and its mounted
scope agree, enclosing platform overrides do not affect it, and
a change to the selected window still triggers an update.

Mounted width and height subscribers observe the exact 800/600,
900/600, and 900/700 sequence. The height reader does not rebuild
for the first change, and the width reader does not rebuild for
the second. All thirteen focused native view and lookup cases passed.

## Full aspect dependency matrix

All 50 exact variants of pinned registration 1773 passed. Incular
now exposes the scoped required and optional accessors for the same
25 fields. Each mounted native reader is checked through its first
build, an equal snapshot copy, an unrelated field change, its own
field change, and another equal copy. Only its own field change
rebuilds it. A separate no-scope check verifies optional absence and
the defined light, false, or unit-scale fallback. All 21 focused
native scope, view, and accessibility-flag tests passed.
