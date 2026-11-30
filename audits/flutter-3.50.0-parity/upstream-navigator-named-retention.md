# Retaining covered named routes

The unchanged Flutter 3.50.0 `navigator_test.dart` registrations
:3007 (pushing an opaque route does not rebuild the page below) and
:3037 (covered initial routes are mounted offstage) both passed.

Before the fix, the named `WidgetsApp` retained route information but
mounted only the last page. Pushing lost the previous page's element,
and opening `/a/b` left the `/` and `/a` elements absent. The result did
not distinguish a hidden page from a new page rebuilt on Back.

Each admitted entry now has independent identity and owns its lazily
built named widget. Covered entries remain mounted without layout,
paint, hit testing, semantics, ticker activity or focus eligibility.
Only the active page participates in TapRegion outside callbacks.
The route visibility wrapper owns the key, rather than overwriting the
page's key. Registry edits invalidate the relevant cached factories
without changing the entry identity.

Mounted tests count actual page builds and compare element IDs across
push, idle and Back. They also verify the initial three-entry stack
shows one page at a time and removes popped pages, and verify pushing
the same name twice yields two independent entries with no new factory
call on Back. These passed with 34 nearby named-app, input and tap-region
controls.
