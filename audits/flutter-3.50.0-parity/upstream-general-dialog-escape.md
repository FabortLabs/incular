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

## Mounted barrier fade and dismissal

Pinned original `routes_test.dart:974,1010,1049,1661,1723,1786`
all passed. Native mounted popup barriers previously painted fully
opaque on their initial frame and vanished immediately on pop. They now
sample the route's controller in both directions, using `Curves.ease`
by default and an independent configurable curve. While reversing, a
veil keeps painting below its former dialog content but cannot receive
pointer events. A fully transparent barrier intercepts input without
painting a fill. Barrier taps use the current route's `maybe_pop` so
they cannot bypass mounted PopScope or pop a different route.

Native tests checked real outlet paint commands at 0%, 25%, 50%,
75%, and completion, with packed alpha within one byte of the Flutter
expectation and preserved white RGB. They also drove transparent and
locked barriers with real pointer down/up events, verified the default
barrier has no label/dismiss action and disappears on explicit pop,
and checked a mounted PopScope veto. All 13 focused cases and 36
nearby controls passed. These cases verify sampled paint commands, not
GPU blend rounding, native accessibility order, or predictive back.

## Custom barrier builder

Pinned original `routes_test.dart:2821` passed. The native public
helper now exposes the mounted barrier builder with its own context,
the live route animation, color, label and dismissibility. It can keep
the supplied barrier as a child, wrap it, or replace it. The native
counterpart wraps the original green barrier in 12 logical pixels of
padding, verifies the paint, details and actual accessibility bounds,
then taps both outside and inside the inset to check that only the
inside tap dismisses the route. All 14 dialog and barrier checks passed.

## Placement on a split display

Pinned original `routes_test.dart:1208,1246,1283` and all 17
native dialog cases passed. The actual dialog content is now laid out
within the selected `DisplayFeatureSubScreen`; the anchor does not
shrink the independent modal barrier. For an 800-by-600 view with a
vertical hinge spanning x=390 to x=410, an explicit far-right anchor
or mounted RTL direction places the content in x=[410,800], and LTR
places it in x=[0,390]. When the display feature is removed while the
dialog remains open, that same mounted child expands to the full view.

As with the underlying Flutter widget, an omitted anchor requires a
mounted Directionality. An explicit anchor does not need one.

## Mounted editor focus and content fade

The pinned `routes_test.dart:2776` case passed again and is now also
tested through the public helper with a real native `EditableText`.
Explicit focus and the inherited default both focus the dialog's own
scope and stop text input reaching the editor. Dismissal restores the
original editor. A dialog that opts out leaves both focus and input at
that editor. The new fixture exposed a missing mounted focus scope
when the dialog inherited its preference rather than specifying it.

Both authored Flutter probes also passed. They independently sample
the default content fade at 50, 100 and 150 ms in each direction and
check inherited focus/restoration. The native fixture checks the
actual ordered compositor opacity commands and the content's removal
at 201 ms, separately from the barrier's eased opacity. All 19 native
dialog tests passed. These are supplemental checks; the original
focus case was already counted and is not credited twice.

## Screen-reader order and route semantics

The unchanged iOS variant of `routes_test.dart:1849` passed. The native
baseline exposed the barrier's dismissal before the dialog's contents.
The mounted outlet now presents the route scope and its text before
the labeled dismissal for semantic traversal, while retaining physical
point order and keeping the background page out of the semantic tree.
The dialog's actual barrier exposes activation and dismissal, the
correct text direction, and the full 800-by-600 bounds. The public
`GeneralDialog` also supplies the explicit route scope for its content.

All 21 native dialog cases and six traversal/point-order controls
passed. Twenty additional standalone modal-barrier checks passed
with the same traversal implementation. The iOS target is emulated
in the native semantic tree, not tested on a physical VoiceOver device.

## Restoring a raw dialog after restart

The unchanged Linux original `routes_test.dart:2646` passed. The
registry formerly rebuilt only a Page, which could not preserve all
of a low-level dialog's route-owned configuration. It now accepts a
fresh Route factory under the same stable recipe IDs and validates
the same serialized arguments. The public neutral `RawDialogRoute`
is dismissible by default, unlike the general-dialog convenience
helper, and uses the shared fade, focus and semantic scope.

The native counterpart saves the open dialog's real navigator
snapshot as JSON, drops the old runtime, and mounts a new runtime
from the deserialized snapshot. The dialog is rebuilt from its
registered title, visibly dismisses on a tap outside its content,
and is rebuilt again when the original snapshot is restored. The
factory ran three times and no widget instance was serialized.
All 22 dialog cases and 126 selected registry, route-result and
runtime restoration controls passed. This exercise tests restoration
through the navigator snapshot, not a native OS killing the process.
