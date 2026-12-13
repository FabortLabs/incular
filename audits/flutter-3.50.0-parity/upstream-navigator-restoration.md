# Navigator restoration

Flutter's pinned `packages/flutter/test/widgets/navigator_restoration_test.dart`
uses neutral route widgets with tappable per-route counters. The Incular
counterparts mount a real `RouteOutlet` with a native pointer hit target and
check the current route's settings, mounted identity, and visible semantics.
They dispose and recreate both navigation and the widget tree, backed by the
application restoration store. For Flutter's `restoreFrom` step, the
counterpart reopens from a byte-for-byte earlier store checkpoint; it does not
claim support for replacing the engine restoration bucket in a running app.

| Original line and registration | Native test | Comparison |
| --- | --- | --- |
| 13 `Restoration Smoke Test` | `restoration_smoke_restarts_and_rolls_back_the_live_route_counter` | Root counter advances by taps, survives a fresh launch, and reopens at 2 rather than the later 3. |
| 35 `restorablePushNamed` | `restorable_named_push_preserves_covered_route_state_and_argument` | Covered Home stays mounted with count 1 and is absent from visible semantics. Foo is rebuilt with argument 3 and its own count 1. Rolling back removes Bar (argument 4) and reverts Foo from 2 to 1. Popping Foo reveals the original Home count. |
| 142 `restorablePushNamedAndRemoveUntil` | `restorable_named_push_and_remove_until_does_not_resurrect_the_root` | A predicate that always rejects removes the root from the live and restored history. Foo's argument and counter survive; rolling back discards the later Bar entry. |

Incular opts in with a stable application `RestorationScope` and
`NavigatorRestoration::bind`, rather than a Dart widget constructor parameter.
Factories are declared in `RouteRegistry`; the binding now reads and writes the
stack automatically. Counter values are independently bound to restoration,
not smuggled into the route arguments. An Incular-only control verifies saving
route recipe updates and replacing/dropping a binding without continuing to
write to a retired scope; it adds no upstream count.

Evidence:

- Unmodified pinned Flutter: `run-reference-linux.sh upstream widgets/navigator_restoration_test.dart`
  with the exact titles above (five registrations passed in the initial run,
  including two not credited by this comparison).
- Native: `cargo test --locked --offline -j1 -p incular-runtime --test flutter350_navigator_restoration -- --test-threads=1`.

## Push replacement, pop-and-push, and registered factories

| Original line and registration | Native test | Comparison |
| --- | --- | --- |
| 72 `restorablePushReplacementNamed` | `restorable_named_replacement_keeps_only_the_incoming_counter` | The displaced root never reappears. The named replacement restarts with its argument and count, and the checkpoint discards the later route. |
| 107 `restorablePopAndPushNamed` | `restorable_named_pop_and_push_removes_the_previous_root` | Pop removes the old root and the subsequent named push becomes the new restorable root. |
| 177 `restorablePush` | `restorable_factory_push_keeps_the_factory_argument_out_of_route_settings` | A registered factory consumes the string argument on every build without assigning a route name or exposing the factory argument in its route settings. Both counters and the covered root survive restoration. |
| 216 `restorablePush adds route on all platforms` | `restorable_factory_push_also_mounts_immediately` | A factory route actually becomes visible after presentation with the older route mounted underneath. |
| 228 `restorablePushReplacement` | `restorable_factory_replacement_restores_the_same_anonymous_route` | The anonymous replacement and its counter survive restart and earlier checkpoint recovery, unlike its displaced predecessor. |
| 263 `restorablePushReplacement adds route on all platforms` | `restorable_factory_replacement_also_mounts_immediately` | The factory replacement mounts immediately and removes the previously tapped root. |
| 275 `restorablePushAndRemoveUntil` | `restorable_factory_bulk_push_does_not_restore_a_retired_root` | A factory-produced new root restores correctly when the predicate removes all preceding routes. |

The separate operations preserve the Flutter push-replacement vs. pop-and-push
lifecycle distinction. Incular additionally validates the registered recipe
before a pop and respects its explicit pop guard; a native-only control checks
that invalid arguments and a veto do not change saved history. The pinned
Linux reference and native comparison do not imply that browser or other
platform binaries were exercised by the three platform-independent registration
variants.

## Immediate replacement and positioning below an anchor

| Original line and registration | Native test | Comparison |
| --- | --- | --- |
| 310 `restorablePushAndRemoveUntil adds route on all platforms` | `restorable_factory_bulk_push_mounts_the_new_root` | A tapped old root disappears; the new factory route is visible with count 0. |
| 324 `restorableReplace` | `a_factory_route_replaced_in_place_is_restorable` | Replacing the identified root in place creates an anonymous restorable route. On restart and checkpoint recovery, the old root remains absent and the new counter is restored. |
| 362 `restorableReplace adds route on all platforms` | `a_factory_route_replaced_in_place_mounts_without_a_push` | The named root's live identity is the explicit replacement target; the replacement is immediately visible. |
| 376 `restorableReplaceRouteBelow` | `replacing_below_an_anchor_keeps_its_live_element_and_restores_both_counters` | The anonymous predecessor replaces the root without moving/recreating the mounted Anchor. Anchor's counter restores to 2 instead of the later 3, the temporary Bar disappears, and popping Anchor reveals the new predecessor at 0. |
| 428 `restorableReplaceRouteBelow adds route on all platforms` | `replacing_below_an_anchor_also_mounts_the_new_predecessor` | The new predecessor remains mounted offstage at replacement, then becomes visible when the unchanged Anchor pops. |

All five original registrations passed in a focused Linux run. Browser/device
execution remains separate from this neutral native comparison.

## Restoring retired routes and stack order

| Original line and registration | Native test | Comparison |
| --- | --- | --- |
| 456 `restoring a popped route` | `a_snapshot_from_before_the_pop_can_restore_the_route_and_its_old_counter` | Saving with Foo at 2 before popping it at 3 allows the older checkpoint to reopen Foo at 2; the covered Home stays at 1. |
| 484 `popped routes are not restored` | `restarting_after_a_pop_does_not_restore_the_retired_top_route` | A checkpoint taken after Bar is popped restores Foo above the still-mounted Home, without Bar. |
| 577 `routes are restored in the right order` | `a_restored_stack_reveals_each_mounted_predecessor_in_order` | Four restored routes and Home mount in the original order, and sequential pops reveal each predecessor in reverse order. |


## Non-restorable routes in the stack

| Original line and registration | Native test | Comparison |
| --- | --- | --- |
| 615 `all routes up to first unrestorable are restored` | `restoration_truncates_a_stack_at_an_ordinary_route` | A named ordinary route truncates the saved prefix. The ordinary route and the named and factory routes above it mounted initially, but stay absent on restart. |
| 647 `removing unrestorable routes restores all of them` | `removing_an_ordinary_route_makes_the_routes_above_it_restorable` | Removing the exact offstage break retains the actual upper element, extends the saved stack, and restarts all surviving routes in order. |

Both originals passed in a focused reference run. No registration credit is
claimed here for the route future or its argument-validation scenarios.


## Restoration during a transition

| Original line and registration | Native test | Comparison |
| --- | --- | --- |
| 509 `routes that are in the process of push are restored` | `a_restored_push_is_presented_settled_not_replayed` | At a sampled instant the mounted incoming route is active with its animation strictly between 0 and 1. After relaunch, a new route/controller bears the same automatic restoration ID and starts completed. |
| 538 `routes that are in the process of pop are not restored` | `a_popping_route_loses_its_id_before_its_exit_animation_ends` | Pop immediately clears the observable ID and emits exactly one listener notification. The inactive route is still mounted partway through its exit animation, but a relaunch brings back only Home and its counter. |

The unchanged Flutter registrations passed in the transition reference run.
Additional native checks cover generation of a fresh scope ID after popping
and restarting, and show that removing a non-restorable gap re-enables the
currently mounted route's ID without replacing its element.

## Restorable route result

| Original line and registration | Native test | Comparison |
| --- | --- | --- |
| 683 `RestorableRouteFuture` | `a_mounted_restorable_route_future_reconnects_and_delivers_a_typed_pop` | The mounted owner starts idle, presents Foo, and reconnects to Foo when the original window and tree are recreated. Popping with integer 10 updates the actual mounted owner's label and clears the future's route/present/enabled state. |
| 723 `RestorableRouteFuture in unrestorable context` | `a_route_future_without_a_restorable_target_is_present_but_not_enabled` | The same mount and presentation are usable in the session, but the ordinary predecessor disables persistence. The pending route has no saved handle and relaunch begins at Home. |

The original Flutter cases passed in the focused Linux reference run. A
native-only control verifies that a conflicting consumer cannot erase the
active link, and that a replacement owner can reattach to the live typed
result without consuming it early. Window shutdown is not treated as a user
pop and does not complete the retired owner or erase its saved link.

## Moving a mounted Navigator between restoration scopes

| Original line and registration | Native test | Comparison |
| --- | --- | --- |
| 894 `Moving scopes` | `moving_a_navigator_in_and_out_of_a_scope_keeps_live_routes_but_changes_restart` | Starting without a Navigator scope loses the stack and the Home counter on relaunch. Attaching a fresh scope preserves both live route element IDs, persists covered and visible counters, and reconstructs them on relaunch. Detaching disables the observable route ID without replacing its mounted element or resetting its live counter. Without a scope at the next launch the count resets and Foo is absent. |
| 754 `Illegal arguments throw` | `failed_restorable_replacement_and_pop_and_push_leave_the_saved_history_unchanged` (partial) | The public Rust recipes accept JSON values only and use stable registry IDs rather than serializing a Dart function tear-off. A mounted native control checks application-invalid recipes do not mutate either live or stored history. The Dart assertions about arbitrary objects, StandardMessageCodec, and static functions have no exact Rust equivalent and are not counted as paired. |

The original moving-scope and illegal-argument registrations passed in
focused Flutter runs. Native route scope changes are scheduled through
`Restorable::bind_to_ambient_scope` outside Incular's pure builders; a
different stored value is available on the following frame. All 29 current
mounted Navigator tests and all 23 tests in the dedicated runtime restoration
target passed. No full-workspace tests were run.

## Declarative pages and their pageless routes

| Original line and registration | Native test | Comparison |
| --- | --- | --- |
| 938 `Restoring pages` | `restoring_a_declarative_page_reconnects_its_own_pageless_routes` | The mounted Home counter restores at 1 and the attached Foo at 2. A new Bar has its own counter and the next Foo starts at 0. Reopening the older checkpoint drops Bar, returns Foo at 2, and resets a re-added Bar. |
| 980 `Unrestorable pages` | `following_a_non_restoring_page_a_new_page_can_restore_its_pageless_routes` | A declarative page without a restoration ID remains in the app's independently saved page list but not in Navigator state. Its counter resets and its pageless child is absent. The next restorable anchor starts a new group; ordinary pops reveal every remaining counter in order. |
| 1036 `removed page is not restored` | `removing_a_page_retires_its_pageless_stack_and_its_restoration_bucket` | Removing p1 also removes the actual mounted r1 underneath p2, without disturbing p2's counter. Neither reappears on restart, and adding p1 again creates a fresh count 0 under the same public Page restoration ID. |

The paged fixture persists its own app-owned list of Page descriptors, just
as the pinned Flutter fixture does. Navigator owns only the pageless recipes
anchored to those pages. Page and imperative route storage namespaces are
independent, and retired page buckets are cleaned without deleting siblings.
All three original registrations passed unchanged in the focused Flutter run.

## Generated startup routes

| Original line and registration | Native test | Comparison |
| --- | --- | --- |
| 1076 `Helpful assert thrown all routes in onGenerateInitialRoutes are not restorable` | `reinitializing_a_generated_anonymous_root_reports_the_restorable_name_requirement` | A custom anonymous route mounts on first launch. With its actual stored history on relaunch, it cannot be reconstructed, the generator is not silently run again, and the framework reports the named-route requirement. Rust returns a typed initialization failure as well as reporting a debug assertion. |

The pinned original passed in the focused Flutter run. A native positive
control mounts a custom named route successfully on the first launch; the
registered factory reconstructs it on relaunch without rerunning the
initial generator. With this entry recorded, 29 of this file's 30 cases are
paired and the one Dart-specific argument/closure assertion is explicitly
partial.

### Authored regression: reopening an empty page checkpoint

An initialized checkpoint containing a declarative Home page and no pageless
routes must retire a Foo attached afterwards. A previously unused scope, in
contrast, must take the live stack as its initial state without remounting Foo.
The native control verifies both on a live outlet, transfers an earlier actual
application checkpoint, and reopens it a second time to rule out accidentally
writing the discarded route back. The native test failed on the prior code
because a group with zero reconstructible routes was treated as uninitialized.
It passes after distinguishing checkpoint presence from route count.

- Native: `an_initialized_empty_page_checkpoint_removes_live_attachments_but_an_unused_scope_does_not` (35 tests passed in the focused Navigator restoration target).
- Reference: `run-reference-linux.sh probe navigator_empty_page_checkpoint_test.dart` (passed).
- An authored regression does not add an upstream registration.
