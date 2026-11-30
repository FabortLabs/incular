# Auxiliary windows and Flutter controller boundaries

All remaining original registrations in Flutter's
`widgets/windowing_test.dart` ran on the pinned SDK. The native test
opens four independent side views through the actual application
window registry and adapter creation commands. It does not substitute
a Flutter subtype with a test-only Rust enum.

## Common window state

Each side view resolves its own retained window ID and its own
optionally-present scope. The required and optional readers agree on
title, content size, activation, min/max/fullscreen, and destruction.
Content size starts at zero before the host publishes metrics. Titles
are explicit: the two empty-title configurations remain empty. A
metrics acknowledgment for one side view produces a real logical
72 × 50 viewport for that window alone. A native focus acknowledgment
activates that same window; closing it does not update a sibling.

Flutter supplies separate regular, dialog, tooltip, popup, and
satellite controller classes. Incular has a generic native auxiliary
view rather than those four public auxiliary controller families.
Views are configured individually through the native window host.
Equivalent aspects of generic side views are partial comparisons,
not proof of subtype constructors, modal behavior, focusability,
or authority over one of the special controllers. In particular,
some pinned stub controllers are already activated, whereas Incular
awaits a native focus event instead of synthesizing activation.

## Disabled windowing and missing scope

A standalone native anchor on an unsupported host retains its local
child, reports typed `AuxiliaryViewError::Unsupported`, and never
mounts or allocates a side view. A required `WindowScope.of` lookup
outside a native window fails with an explicit diagnostic; the optional
lookup returns no snapshot. Flutter's global experimental feature
switch instead throws an `UnsupportedError` even at the required
lookup and at the class-specific constructors. That distinction is
recorded as a mismatch where it was exercised. There is no exact
native public counterpart for Flutter's standalone WindowingOwner
factory or its controller-creation methods.

The original native scope tests separately cover regular windows,
hosted metrics and a confirmed destruction notification in
[upstream-native-window-scope.md](upstream-native-window-scope.md).
