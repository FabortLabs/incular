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
The default direct from-view case is partial: native verifies size,
scale, all default flags represented by the snapshot, absent display
corners, empty display features and a one-line debug view. Raw native
environment snapshots are structurally comparable, but do not expose
Dart's hashCode contract or separate default motion values on the
same platform preference. All twelve focused native tests passed.
