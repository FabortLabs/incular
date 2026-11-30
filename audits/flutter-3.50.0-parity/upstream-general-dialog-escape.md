# Escape in the mounted modal route

Unchanged Flutter `routes_test.dart:2580` and `:2602` passed.
The native mount initially left even its explicitly dismissible
dialog open when Escape was delivered through the real keyboard
path. The fallback covered implicit transients but not an actual
Navigator modal route.

After existing focused-key, editor, tooltip and transient handling,
the hardware Escape fallback now considers the innermost current
mounted dialog. An explicitly nondismissible dialog does not fall
through to dismiss a covering ancestor, and an allowed dismissal
uses the route's guarded maybePop path. Both native configurations
and 31 nearby controls passed. The native fixture explicitly
configures both barrier values here; Flutter's showGeneralDialog
default is not inferred from that fixture.

## Public helper, defaults and navigator selection

The new neutral `GeneralDialog` is separate from the native legacy
`Dialog`, `Route::dialog` and default low-level modal barrier. It selects
the outermost mounted navigator by default, or the nearest one when
explicitly requested. The default barrier is nondismissible, has no
label and is packed ARGB `0x80000000`. The default content transition is
a 200 ms linear fade in either direction. A dismissible barrier without
a label fails before any route is pushed. Automatic focus follows the
chosen navigator unless explicitly overridden.

Pinned original cases `routes_test.dart:1088,1127,1169,2580,2602`
passed. The native counterparts mounted real outlets, observed root
and nested modal pushes, checked exact route metadata/timing, and sent
physical-key Escape down/up to a shown dialog. The nondismissible
Escape counterpart now relies on the public helper's default rather
than passing an explicit false. Two additional native controls check
invalid labels and inherited/overridden route focus policy.

This closes only those original scenarios. Animated barrier color and
barrier behavior during exit, custom barrier builders, and positioning
within display features are separate checks.
