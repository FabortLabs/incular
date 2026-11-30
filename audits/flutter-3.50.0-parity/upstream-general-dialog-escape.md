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
