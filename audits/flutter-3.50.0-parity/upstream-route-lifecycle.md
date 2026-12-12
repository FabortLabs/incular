# Installed route lifecycle and disposal

The pinned `widgets/routes_test.dart` tests override Route lifecycle hooks.
The native comparison uses `Route::on_lifecycle` and the existing route
neighbor callbacks. Routes use real mounted outlet widgets; their opaque
presentation deliberately does not keep their visual while covered. The tests
assert the complete ordered log both synchronously at each navigation and
again after the subsequent frame. Observing Navigator events alone would not
test the Route's own installation or visual disposal.

| Original line and registration | Native test | Comparison |
| --- | --- | --- |
| 137 `Route management - push, replace, pop sequence` | `pushed_replaced_and_popped_routes_report_lifecycle_before_visual_disposal` | Initial install/add, two installs/pushes, replacement below the top, synchronous neighbor notifications and covered retirement, typed pop payloads, then visual retirement on the following frame. |
| 227 `Route management - push, remove, pop` | `removing_a_covered_route_notifies_its_new_neighbor_and_disposes_without_a_pop` | Removing below an anchor disposes a covered route without reporting a pop; changing its surviving predecessor emits the exact new neighbor before disposal. |
| 325 `Route management - push, replace, popUntil` | `replace_below_and_pop_until_uses_the_actual_replacement_lifetime` | Replacing B immediately below C preserves C's route, associates the replacement with C's pop, and disposes remaining routes from the top down when the host is destroyed. |
| 377 `Route localHistory - popUntil` | `pop_until_notifies_each_local_pop_before_removing_its_local_entry` | Each accepted pop attempt is reported before removing local entries in LIFO order. A repeated already-satisfied pop leaves the route present and adds no notifications. |

- Pinned originals: `run-reference-linux.sh upstream widgets/routes_test.dart`
  with the four exact registrations above.
- Native: `cargo test --locked --offline -j1 -p incular-runtime --test flutter350_route_lifecycle -- --test-threads=1`.
