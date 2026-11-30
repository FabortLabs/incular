# Primary scroll controller selection

The provider defaults to the three mobile variants, Android, iOS,
and Fuchsia. A vertical ListView lacking an explicit controller
uses the inherited position in those variants, and not on Linux,
macOS, or Windows. Explicit primary attaches to a supplied scope
even on desktop. A nested view beneath that attachment sees no
primary controller to inherit and uses its own local position.

Five original registrations passed on pinned Flutter, including
all six platform variants of the mobile and desktop cases.
Incular previously published an unused environment value;
neither mobile nor forced-desktop ListViews attached to it.
The native selection now resolves against the inherited policy
during viewport lowering, without adding a render wrapper.
The descendants of a view that inherits it receive the masked
scope, and a change in eligibility rebinds the retained contexts.

Additional native controls switch Linux → Android → Windows,
exercise an explicitly eligible horizontal scope on Linux, and
verify an explicitly supplied position wins. For a fixed-extent
primary list, PageStorage restores and subsequently writes the
selected position, not the unused local controller. Restoring
into a still-provisional variable extent is a separate open case.
CustomScrollView selection, default drag physics,
and multi-position controller support are not credited here.

Seven focused primary controls, the finite builder and storage
targets passed. The broader list target had the same 31 older
failures and no new ones.

## GridView

A default GridView leaves the primary request unset. It now applies
the same inherited selection as ListView: all three mobile variants
attach to the supplied scope, all three desktop variants leave it
local, and an explicit primary attaches even on Linux. Before the
change neither the Android default nor the forced choice attached.

All four original registrations, including their six exact Flutter
platform variants, and 63 focused native tests passed.
