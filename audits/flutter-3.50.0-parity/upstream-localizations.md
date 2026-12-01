# Flutter 3.50 neutral Localizations

## Ancestor lookup and zero-size layout

The pinned `widgets/localizations_test.dart:82,100,214` registrations
passed. The Rust environment target checks the strict ancestor lookup
fails with the intended diagnostic, the optional lookup returns no
locale outside the scope, and an actual centered zero-size scope has
zero geometry without exposing its child to a missing locale at build
or paint time. Descendants also inherit directionality from the resolved
locale, as Flutter's Localizations supplies through its widgets delegate.

The Rust strict accessor panics rather than raising a Dart assertion.
The loader and dispatcher tests are not covered by these comparisons.

## Local pronunciation scopes

Both pinned Flutter `Semantics` registrations passed. As in
`widgets/localizations_test.dart:157`, the labels `1` and `2` inherit
Faroese from the outer Localizations, while `3` inherits Chinese from
the nested one. The Rust test also updates the outer locale to Spanish
and checks the labels retain their platform-independent identities.
As in :189, application-level Localizations exposes the locale to
builders but does not set per-node pronunciation overrides.

The AccessKit test additionally verifies that a native node keeps its
identity when its pronunciation language changes or clears. The
application-wide engine/dispatcher notification and mobile native
pronunciation injection are not part of this comparison.

## English defaults and live app locale selection

Pinned `widgets/localizations_test.dart:14` passes. The native fixture
compares all fifteen exact strings, including directional reorder labels,
search announcements, and selection menu labels.

A supplemental pinned app fixture changes host preferences from en-US to
ar-EG and then to an unsupported locale. The same keyed child switches
x from 0 to 70 and back in a 110 px view while the resolved locale and
localized label switch together. A second unsupported preference keeps
the same resolved fallback and does not rebuild its readers.

Previously, only a generated title or a custom resolver subscribed to
host locale changes, so the ordinary app left both its label and
direction stale. The shell now follows the host also when the default
resolution can change and reuses the existing locale scope when the
effective locale is unchanged. The single-locale default still needs
no subscription. These controls do not cover asynchronous delegate
loading or platform dispatcher notifications.

Seventeen focused runtime and startup-title checks passed.

## Effective locale observation

Pinned `widgets/localizations_test.dart:109,131` both passed. The
retained native resolver publishes a new effective locale before
notifying, and a freshly constructed supported list with the same
effective result is silent. A mounted reader additionally observes
only en-US, ar-EG, and the en-US fallback as host preferences vary.
Sixteen focused resolver and environment tests passed. Host adapters
supply locale preferences explicitly; this does not compare the
Dart binding's global observer registration or asynchronous delegates.

## Deferred catalogs and the first frame

Pinned `widgets/localizations_test.dart:36,64` both ran successfully.
The native :36 comparison mounts a real Application with a pending
UI-thread catalog future. The localized child is not built and its
first native frame is withheld. Completion publishes the Faroese
locale while the hold is still active, then releases it. The first
submitted frame reads both the resolved locale and its loaded label.

Incular also verifies that replacing a pending catalog cancels the
old delivery without weakening the hold, removing the scope releases
the hold, and a catalog error frees the hold and reports once. Four
locale startup tests and three adjacent native first-frame tests
passed.

## Host view application locale

Pinned `widgets/localizations_test.dart:64` now has a native
comparison at the actual host-view boundary. Resolving a top-level
Faroese catalog publishes to the application's own runtime locale
property and supplies one drainable host update. The value survives
a draw and reading the update does not clear it. No user callback
stands in for the host property. Nested localization does not
overwrite it, and separate runtime owners keep separate values.
The earlier frame-hold and widget-locale comparisons remain green:
seventeen focused native tests passed. No claim is made about
changing the operating system's language.
