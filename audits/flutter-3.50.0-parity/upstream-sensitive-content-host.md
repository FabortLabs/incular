# SensitiveContent host and capture-policy restoration

Reference: Flutter 3.50.0 `packages/flutter/test/widgets/sensitive_content_host_test.dart`.
The upstream test binary mocks the native channel with an existing
`autoSensitive` policy. Incular's test drives keyed widgets through full retained
application frames and records the real window operations against a supported
in-memory platform adapter with the same observed baseline. This does not
establish OS screenshot, screen recording, or Android API behavior.

- Lines 53–1017: 35 scenarios cover one or more siblings, all three policy
  priorities, removal, the remaining most protective policy, and restoration of
  the policy the adapter reported before the override. The command is emitted
  only when the active policy changes.
- Lines 1051–1311: all 9 single-widget policy transitions are exercised on the
  same retained key, including unchanged settings.
- Lines 2060, 2079, 2101: nested requests aggregate across ancestors. Line 2060
  actually mounts the sensitive parent outside the automatic child, despite
  its upstream description.
- Lines 2123 and 2146: both requests now match on a supporting host. See
  [Managed nested registration](#managed-nested-registration) below.
- Line 2037: the upstream disjunction exits its loop before mounting anything.
  Independent native probes cover three concrete settings but the vacuous
  source registration is not counted as paired.

Unscoped Incular content no longer initializes native capture policy to a
value the application did not request, or overwrites a manual host setting on
subsequent frames. The backend may report its pre-existing policy explicitly.
Seven adjacent operation-bridge tests passed, including typed native
unsupported responses for explicitly requested operations.

## Multiple retained registrations

The second original-matrix run covers all 18 keyed changes at lines
1343–1995, with one unchanged sibling in each mounted case. Four cases
(1787, 1829, 1871, 1914) originally compared only a subset of the managed
behavior; the exact command and visibility comparison is now below. The
other 14 matched both the policy and the command sequence.

Incular now maintains policy counts at mount, update, and unmount instead
of scanning every live element during frame submission. A focused regression
moves a live global key between parents without remounting, removes it,
then replaces a sensitivity scope with an unrelated environment value.
The six sensitivity tests, seven adjacent native-operations tests, and two
autofill-lifecycle neighbors passed.

## SensitiveContent before the native reply

All four unchanged pinned registrations in `sensitive_content_test.dart`
passed. The Incular fixture separately verified that a real sensitive
widget mounts and paints without a platform handler (:23), and that the
scope under a Center lays out to zero in a zero-sized surface (:138).

Initial registration (:33) and a retained policy change (:74) originally
diverged: Flutter built a zero-sized placeholder while Incular painted
the child before the supported backend completed. The original comparison
used real retained display lists and a delayed in-memory backend, not a
screen-capture or Android-device test.

The fixed runtime separates requested, in-flight, and applied policy.
While a supporting backend has not confirmed a required change, the
retained scope mounts a real zero-sized placeholder, not the child's
element or render object. The exact acknowledgement schedules the next
frame to restore the child; subsequent frames do not repeat the request.
Unsupported hosts still mount the content without claiming capture
protection. Only registered sensitivity scopes are rebuilt as native
state changes.

The native tests cover stale and duplicate replies, wrong window and
generation, native rejection, and a stronger replacement arriving during
an outstanding downgrade. A potential unacknowledged downgrade constrains
the safe policy without being mistaken for acknowledgement of that
downgrade. Both the initial and changed policy now match the corresponding
pinned Flutter behavior.

## Managed nested registration

Both unchanged pinned cases (:2123, :2146) passed. Beginning with an
AutoSensitive native window, a NotSensitive outer scope registers and
waits before its inner scope is built. The inner scope then independently
applies either Sensitive or AutoSensitive. In both variants the native
request order exactly matches the originals. The child glyphs are absent
from both pending frames and appear only after the inner reply. Neither
callback emits a duplicate request. The non-supporting path still resolves
mounted policies without waiting for native protection it cannot provide.

Manual window capture settings also use the same acknowledgement boundary
on supporting hosts. An explicit weaker policy cannot bypass a mounted
scope, and an accepted earlier manual operation stays ordered even if
its caller drops the future. Replacing a native baseline retires the old
queued or dispatched registration; a late reply cannot unhide the child.
The 12 widget cases, six supporting runtime cases and seven general
native-operation cases passed.

## A sensitive parent with any nested policy

The unchanged :2037 registration reports a pass without mounting any
widget. Its three not-equal checks are joined by OR, so the loop always
breaks before the first assertion. No paired registration was added.
The authored `sensitive_content_nested_gate_test.dart` runs all three
public child policies with a controlled platform acknowledgement. The
pinned and native managed fixtures show the same outcomes: the child is
absent until the initial Sensitive operation is acknowledged, no nested
policy issues a weaker or duplicate request, and removing the subtree
restores AutoSensitive exactly once. The Rust checks inspect the actual
display list, not just the requested policy. The three authored Flutter
checks and 22 focused Rust host/widget tests passed. The host is mocked;
this does not claim an operating-system capture result.

## Atomic managed siblings

Four unchanged originals (:1787, :1829, :1871, :1914) passed. The
supporting-host Incular fixture mounts the same ordered pair
(NotSensitive first) and applies the same keyed update with AutoSensitive
as the starting window policy. Flutter emits NotSensitive before registering
the second sibling; Incular instead commits the two mounted siblings'
most protective setting as one transaction. Its command sequence is
Sensitive, Sensitive, Sensitive (only after the update), and no command,
respectively. The final settings agree, the unchanged sibling stays visible
during each policy update, and the upgraded child's glyphs are absent while
new protection is pending. No duplicate or transient weaker command is
sent. These are paired mismatches for the exact native command sequence,
not regressions to reproduce by adding a weaker transient policy.

## Rejected native policy changes and retained registrations

All four unchanged registrations in `sensitive_content_error_handling_test.dart`
and `sensitive_content_unknown_test.dart` passed. The three native
application comparisons use the same AutoSensitive baseline and inject a
real rejection into the matching request ID. They verify the retained
calculation independently of the effective window diagnostic:

- The initial Sensitive request is rejected. The backend remains
  AutoSensitive, the tree still calculates Sensitive, and protected
  glyphs do not enter the display list.
- Restoring AutoSensitive after the final scope unmounts is rejected.
  The backend remains Sensitive and there are no registered requests.
- Restoring AutoSensitive with a surviving AutoSensitive scope is
  rejected. The backend remains Sensitive and the tree still calculates
  AutoSensitive. The retained scene withholds the surviving child on
  the unconfirmed delivery state.

The rejection is exposed as a typed window error rather than Flutter's
global error hook. No rejected request is silently treated as applied,
and quiet frames do not continually retry it. The three error cases are
paired with that reporting difference.

## Unknown Android sensitivity reported by the host

The unchanged `sensitive_content_unknown_test.dart:11` passed. The native
comparison uses Flutter's StandardMethodCodec channel with the same
support reply and enum index 3, then mounts a real NotSensitive scope.
Incular reports one typed FlutterError and the mounted scope calculates
NotSensitive, matching both original assertions. It does not treat that
fallback as a native acknowledgement. Further focused assertions verify
that rediscovery does not repeat the error, stronger protection can still
be requested, and removing that scope does not automatically send a
weaker policy to an unrecognized native mode. The Linux comparison uses
an explicit adapter initialization at the embedding boundary rather than
Flutter's first-registration discovery; it does not check physical Android
capture behavior. All 24 Rust host/widget tests passed.

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_sensitive_content_widget --test flutter350_sensitive_content_host \
  -- --test-threads=1
```
