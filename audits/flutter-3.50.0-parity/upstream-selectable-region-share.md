# SelectableRegion sharing

Pinned `widgets/selectable_region_test.dart:5698` is paired. The native
test mounts the public SelectableRegion with a context menu builder,
touch-holds the letter “r” in “How are you?” for 500 ms, and checks
selection offsets 4 through 7. Share is the second Android button.
It emits the selected string `are` on the same modeled host route as
editable sharing, clears the region selection and highlights, and dismisses
the toolbar without stealing focus. The captured button cannot share again.
The Flutter fixture checks the real method call using a mock messenger;
the Rust context-menu suite separately verifies that the typed Share
command encodes as `Share.invoke` on `flutter/platform`.

Pinned `widgets/selectable_region_test.dart:5761` is paired across all six
unchanged Flutter variants. On a mounted Incular region in each target
policy, the custom toolbar is absent initially, a 500 ms touch hold selects
offsets 4 through 7 before releasing, and the toolbar builder receives the
same exact button kinds in the same order. Android yields Copy, Share,
Select All; iOS, Fuchsia, Linux, macOS, and Windows yield Copy, Select All.
The Fuchsia check sets the real Fuchsia text target policy rather than
selecting Android by shortcut family: sharing remains Android-only.

All six Flutter variants and 39 focused Rust context-menu and mounted
selection/handle tests passed. These are framework target-policy checks,
not physical-device or native share-sheet execution.
