# Custom single-child layout and asset invalidation

Pinned Flutter 3.50.0 `ab2912035e`; unchanged Incular production `c647cb85`.

Four original CustomSingleChildLayout tests pass on Flutter.
Control parent/child dimensions (:100) and a real size change (:144)
match. The newest delegate should receive shouldRelayout against
the previous delegate (:121). Incular calls it on the previous
delegate with the replacement and does not perform the requested
layout. Initial receiver logs [2,3]; replacements see no call, and
the expected new layout does not occur. Zero-area layout (:172)
matches through an inert required Rust child and fixed-size
delegate, not identical notifier/no-child APIs; partial.
See `flutter_custom_single_layout_parity`.

AssetBundle clear and targeted eviction (:116, :147) clear cached
plain and pre-parsed text as intended; evict leaves the unselected
key live. Both original registrations pass on Flutter and their
Rust text subsets pass. Flutter's structured-binary branch has no
public Rust equivalent and is excluded from these partial results.
See `flutter350_asset_cache_invalidation_parity`.

## Current replacement delegate direction

The replacement instance, not the previous one, receives the relayout
question. A no-relayout result preserves the measured geometry but still
installs the new instance, so the next comparison sees that replacement.
The exact single-child :121 and multi-child :182 originals both passed
on the pinned SDK. The two focused native counterparts and eight adjacent
custom-layout checks also passed.

## Listenable relayout and a genuinely absent child

The exact pinned listener (:156) and zero-area (:172) originals passed.
A native delegate subscribed to `LayoutRelayout` changes the parent and
child to 150 × 240, from 100 × 200, with no descriptor replacement and no
application builder rerun. An unchanged frame has no repeat child layout.

Incular now supports `CustomSingleChildLayout::without_child`. This no
longer needs a synthetic shrink box. The same notifier-backed delegate
produces exact zero area at zero viewport size, then grows with relaxed
constraints and follows a later notification without measuring a child.
The pinned authored control also changes the real no-child delegate and
verifies retained element/render identity and no child callback. This
supersedes the earlier partial comparison for :172. Eighteen focused
native checks passed.

## Explicit dry measurement for custom single-child layout

The authored pinned `custom_single_child_dry_size_test.dart` gives the
delegate nominal bounds of 50 × 40. A dry query under a tighter 32 × 25
cap reports 32 × 25 without calling the child-constraint policy or
changing the previously laid-out parent or its child. Flutter calls
the delegate's ordinary size policy to do this.

Incular exposes the same dry sizing geometry through the delegate's
opt-in `get_dry_size`. The previously missing size query now uses that
path without running the delegate's live size, layout, or placement
callbacks. A delegate that declines dry measurement still returns
no size, rather than speculatively executing application code.
This authored comparison adds no original registration.

The paired multi-child probe exercises the same two outer bounds.
Only the dry size policy runs for a dry request; neither slot layout
nor positioning runs. The new optional multi-child delegate hook
mirrors the single-child hook and defaults to unavailable. An actual
layout still visits its named slot once with the real delegate result.

## Custom intrinsic queries do not perform a speculative layout

The authored reference varies the cross-axis constraint given to a
custom sizing delegate. At finite cross extents of 60 and 120 px, the
queries return 30 px. An infinite cross extent stays unbounded rather
than becoming a tight zero. An IntrinsicWidth wrapping the same live
delegate sizes to 30 × 7.5, with only one real child layout.

The native intrinsic query now offers the opt-in dry delegate those
same bounds. If it declines during a live IntrinsicWidth or
IntrinsicHeight layout, Incular queries only the delegate's size policy
and does not run child sizing or placement until the actual layout.
Explicit dry queries still never fall back to the live delegate.
This authored case adds no original registration.
All three pinned authored tests and 30 focused native tests passed.
