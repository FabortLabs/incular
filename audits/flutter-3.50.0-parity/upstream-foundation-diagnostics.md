# Foundation service extensions: focus and semantics dumps

The pinned Flutter tests verify the callback registered under each service
extension name, not just the existence of diagnostic methods.

| Original line in `foundation/service_extensions_test.dart` | Native observation | Disposition |
| --- | --- | --- |
| 294, focus tree | A mounted runtime without focus widgets reports exactly one root scope, no primary focus, and the same snapshot on repeated reads. | Partial: native typed method, not a VM service response; the synthetic scope has no separately formatted object hash. |
| 363, semantics in traversal order | With platform semantics disabled, a drawn view reports no generated tree and explains how to enable collection. Querying doesn't schedule a frame. Once requested, the next frame supplies actual labels. | Partial: native per-window diagnostics and application handles, not the VM extension and its exact response text. |
| 382, semantics in inverse hit-test order | The inverse query reports the identical missing-tree notice. With real nodes, it lists a pair of overlapping semantic children in the opposite order from traversal. | Partial for the same transport and wording differences. |

The first exact-name run against the untouched file passed the three test
bodies and failed the suite-wide teardown's coverage count (6 versus 31).
The focused reference runner uses a scratch copy and changes only that
assertion, to the number of selected tests plus three bookkeeping entries.
It keeps the assertion for the full number of extensions registered by the
binding, every selected test body, and the rest of setup/teardown. This
rerun passed all three. The five-callback rerun below records the interface differences for this group.

```sh
bash audits/flutter-3.50.0-parity/run-service-extension-reference-linux.sh \
  'Service extensions - debugDumpFocusTree' \
  'Service extensions - debugDumpSemanticsTreeInTraversalOrder' \
  'Service extensions - debugDumpSemanticsTreeInInverseHitTestOrder'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_focus_debug_trace --test flutter350_rendering_pipeline \
  --test flutter350_semantic_point_paint_order -- --test-threads=1
```

## Rendering and scheduler switches

All three selected Flutter callback tests passed with the same isolated
runner. The nine native tests across the corresponding diagnostic targets
also passed.

| Original line | Native behavior verified | Remaining gap |
| --- | --- | --- |
| 545, invert oversized images | Default is ordinary paint. Turning the diagnostic on requests a frame, flips the oversized decoded image within its original paint bounds, and inverts color. Turning it off requests one frame and restores the paint. Writing the already-off state does not wake the view. | A typed per-view configuration and warning callback replace the string-valued VM service. |
| 1214, disable opacity layers | Default retains Flutter's rounded 128/255 group opacity. The native switch requests a frame, preserves the retained boundary and position, and lets the actual paint bypass the opacity. Repeating the same value does not schedule a frame; disabling it restores the group. | The VM service callback and response are not present. |
| 1359, time dilation | The mounted view stays idle while diagnostic reads and writes run in the original order. Two write notifications observe the committed values 100 then 1; reads emit none. Adjacent mounted ticker tests verify actual advancement at 0.5× and 2×. | Typed, UI-thread subscriptions replace the Dart VM service map and event envelope. |

All three are paired interface differences. The isolated pinned time-dilation original passed; its native run also guards duplicate diagnostic writes (one notification without waking the view), invalid values (rejected without notifying), direct scheduler setters (no diagnostic notification), listener disposal, and reporting a failed listener without skipping the next.

```sh
bash audits/flutter-3.50.0-parity/run-service-extension-reference-linux.sh \
  'Service extensions - invertOversizedImages' \
  'Service extensions - debugDisableOpacityLayers' \
  'Service extensions - timeDilation'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_image_paint_diagnostics --test flutter350_debug_opacity \
  --test flutter350_scheduler_dilation_exact -- --test-threads=1
```

## Repaint rainbow, performance overlay, and structured-cache eviction

The three pinned Foundation test bodies passed using the isolated runner.
The untouched filtered run also passed the bodies, but its global teardown
still expected the full suite's extension-coverage count.

| Original line | Native behavior verified | Remaining gap |
| --- | --- | --- |
| 839, evict | The real root caching bundle loads all five zero bytes and parses once. Repeated reads retain the original bool without loading or parsing. Evicting the named key does no eager I/O; the next read reloads those same bytes and returns the new parsed value. | A typed root-bundle operation replaces the VM extension. See [the root comparison](#named-eviction-on-the-actual-root-asset-bundle). |
| 1020, repaint rainbow | On a mounted idle window the typed flag defaults off, reads report its actual value, and enabling, disabling, and duplicate writes do not request an application frame or a fade redraw. On actual repaints the overlay rotates colors, persists at rest, and is removed when disabled. | The native desktop overlay and typed setting are not the Dart VM service callback or response map. |
| 1309, performance overlay | The mounted idle window stays unscheduled on query and toggle. The real display list is empty by default; when enabled, it shows sampled CPU/GPU history bounded to 120 frames. | Native desktop DevTools handles the toggle; this comparison does not claim the VM extension or its web-specific registration behavior. |

The two diagnostic overlays remain partial. Named root eviction pairs
with the interface difference above.

```sh
bash audits/flutter-3.50.0-parity/run-service-extension-reference-linux.sh \
  'Service extensions - evict' 'Service extensions - repaintRainbow' \
  'Service extensions - showPerformanceOverlay'
cargo test --locked --offline -j1 -p incular-assets \
  --test flutter350_asset_cache_invalidation_parity -- --test-threads=1
cargo test --locked --offline -j1 -p incular-desktop --features devtools \
  --test devtools_inspect -- --test-threads=1
```

## App, render and layer tree diagnostics; reassemble

The pinned isolated runner passed all four selected callbacks. Six
focused native tests passed, covering typed snapshots and real hot
reassembly.

| Original line | Native behavior verified | Remaining gap |
| --- | --- | --- |
| 281, debugDumpApp | The live widget tree provides a parentless Padding root and its linked child. Closing the only window leaves no tree, the application dump contains just its header, and querying the old ID reports that it is stale. | Incular builds its root during construction. Its empty state after closure is not Flutter's initial boot state, and the Dart VM service's diagnostic string is absent. |
| 312, debugDumpRenderTree | A mounted view agrees on 2,400×1,800 physical pixels, 800×600 logical pixels, device scale 3, and exact logical parent and child layout bounds. Repeated diagnostics do not request frames. | Typed runtime snapshots replace Flutter's RenderView and its formatted debug text. |
| 335, debugDumpLayerTree | Reads return the same actual retained picture geometry and bidirectional parent/child links, with no view wake. | Incular retains logical picture geometry and reports device scale separately. There is no Flutter RenderView-owned root TransformLayer/engine-layer pair or string dump. |
| 1277, reassemble | Reassembly queues each retained root and doesn't run either synchronously. Drawing only the primary leaves the second queued; each window rebuilds exactly once when drawn. The other native tests check live signal state, preview and pointer behavior. | The hot-reload feature exposes a synchronous scheduling API, not a Dart service future that completes after its scheduled frame. |

All four are partial matches, not paired credit.

```sh
bash audits/flutter-3.50.0-parity/run-service-extension-reference-linux.sh \
  'Service extensions - debugDumpApp' 'Service extensions - debugDumpRenderTree' \
  'Service extensions - debugDumpLayerTree' 'Service extensions - reassemble'
cargo test --locked --offline -j1 -p incular-runtime --features devtools,hot-reload \
  --test flutter350_debug_tree_diagnostics --test hot_reload -- --test-threads=1
```

## Opt-in build, layout and paint profiling

All four pinned callbacks passed in isolation. In the mounted Incular
comparison, enabling profiling twice and arming the bounded deep trace
do not wake the view. A real signal changes padding and color on the next
frame; actual Build, Layout and Paint events are present with valid
parent indices, no drops, and nonzero layout and repaint work counts.
Reading consumes the one-frame trace. Disabling profiling does not wake
the view. The next real update still renders but adds no trace or
profiler history entry. Frame history is completed by the host's normal
render-metrics handoff; no GPU timings are asserted by this test.

The native profiler doesn't offer independent identical Flutter timeline
flags. In particular, it doesn't have Flutter's application-source-only
build filter. The results at lines 612, 658, 704 and 750 are partial,
not paired credit.

```sh
bash audits/flutter-3.50.0-parity/run-service-extension-reference-linux.sh \
  'Service extensions - profileWidgetBuilds' 'Service extensions - profileUserWidgetBuilds' \
  'Service extensions - profileRenderObjectPaints' 'Service extensions - profileRenderObjectLayouts'
cargo test --locked --offline -j1 -p incular-runtime --features devtools,hot-reload \
  --test flutter350_debug_profile_phases -- --test-threads=1
```

## Visual defaults, platform overrides and exit availability

All five pinned callbacks passed using the focused service-extension
runner. Incular's visual-control, typed-undo and application-exit
targets passed two, eleven and four native tests, respectively.

| Original line | Native result and remaining gap |
| --- | --- |
| 241, debugAllowBanner | A bare mounted application paints only its content. Explicitly mounting the checked-mode banner paints one diagnostic-colored ribbon alongside the same content in a debug build. Incular has no shared opt-out switch or process-wide banner default like Flutter's WidgetsApp. Partial. |
| 796, profilePlatformChannels | The native profiler can be enabled and disabled without changing the actual transport. See [platform channel profiling](#platform-channel-profiling). | Compared; typed transport opt-in instead of the Dart VM extension. |
| 884, exit | The native services channel handles the exit request and cancellation response without running a real process exit in the test harness. This is not Flutter's native-only Dart VM exit callback registration. Partial. |
| 892, platformOverride | Focused editor tests drive the expected per-platform keyboard undo on Android, Fuchsia, iOS, Linux, macOS and Windows using real mounted editors and platform configurations. This exercises the per-runtime editor override, not a process-wide override with Flutter's exact reassembly and state-change events. Partial. |
| 1423, brightnessOverride | A mounted brightness consumer renders light by default, renders dark on a typed window environment change, stays idle when the same value is reported again, then renders light again. The Flutter VM response `Brightness.light` is not part of the native typed API. Partial. |

Only platform-channel profiling has a paired disposition here; the other four comparisons are partial.

```sh
bash audits/flutter-3.50.0-parity/run-service-extension-reference-linux.sh \
  'Service extensions - debugAllowBanner' 'Service extensions - profilePlatformChannels' \
  'Service extensions - exit' 'Service extensions - platformOverride' \
  'Service extensions - brightnessOverride'
cargo test --locked --offline -j1 -p incular-runtime --features devtools,hot-reload \
  --test flutter350_debug_visual_controls --test flutter350_typed_undo_history -- --test-threads=1
cargo test --locked --offline -j1 -p incular-platform --test flutter350_app_exit -- --test-threads=1
```

## Binding, typed state, live stack overflow and DevTools discovery

The pinned references passed all six registrations below. The two
targeted compile-fail doctests and three native discovery tests passed.
The discovery test isolated its data directory and exercised a live local
agent, not a hard-coded endpoint response.

| Original registration | Native result and remaining gap |
| --- | --- |
| `binding_2_test.dart:13`, debugCheckZone | Moving an actual mounted application into a worker closure is rejected at compile time. Dart's distinct forked async zones and configurable fatal/warning handler aren't Rust thread confinement. Partial. |
| `binding_test.dart:31`, debugBindingType | No process-global initialized mixin-composed binding type on the native API. Reference only. |
| `covariant_templates_test.dart:16` | A writable native `Signal<&'static str>` cannot be aliased as a shorter-lifetime signal and written with a short borrow. Rust rejects the alias before any write; it does not reproduce the Dart runtime TypeError. Partial. |
| `stack_frame_test.dart:48`, live stack overflow | Flutter catches the live VM exception and sees its special elision frame. Incular does not expose a recoverable native stack overflow, and no native process was deliberately overflowed for this comparison. Reference only. |
| `service_extensions_test.dart:1436`, activeDevToolsServerAddress | A real native agent is absent before spawn, publishes its own reachable loopback endpoint, and removes that entry on drop. This is target-owned discovery, not Flutter's independently settable DevTools server address. Partial. |
| `service_extensions_test.dart:1460`, connectedVmServiceUri | No Dart VM service URI setting. Incular's agent and endpoint discovery are not a substitute for this callback. Reference only. |

No paired credit was added.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream foundation/binding_2_test.dart 'BindingBase.debugCheckZone'
bash "$r" upstream foundation/binding_test.dart 'BindingBase.debugBindingType'
bash "$r" upstream foundation/covariant_templates_test.dart 'Assignment through a covariant template throws exception'
bash "$r" upstream foundation/stack_frame_test.dart 'Live handling of Stack Overflows'
bash audits/flutter-3.50.0-parity/run-service-extension-reference-linux.sh \
  'Service extensions - activeDevToolsServerAddress' 'Service extensions - connectedVmServiceUri'
cargo test --locked --offline -j1 -p incular-runtime --features devtools,hot-reload \
  --doc 'application::Application::new' -- --test-threads=1
cargo test --locked --offline -j1 -p incular-runtime --features devtools,hot-reload \
  --doc 'environment::Signal' -- --test-threads=1
cargo test --locked --offline -j1 -p incular-devtools --test discovery -- --test-threads=1
```

## Platform channel profiling

The exact Flutter callback at line 796 defaulted to disabled, reported its
enabled state without toggling on a read, and returned to disabled. The
focused runner passed after adjusting only the suite-wide selected count;
the unchanged original also passed the case body before its separate
31-extension bookkeeping assertion failed.

Incular's opt-in, per-messenger profiler passed the same state sequence with
real JSON method encoding and an in-process host. It counted two requests on
the command channel (one encoded request and one zero-byte send), the encoded
success reply, and one transport error. A successful absent payload was
preserved and counted as a zero-byte completion, not a transport error.
The snapshot stores only channel names and aggregates, not message contents.
Other focused tests verified that late completions cannot contaminate the
next interval and that all 132 requests still reach the host when stats are
bounded to 128 distinct channel entries. The three profiler tests and twelve
JSON method and basic message channel regression tests passed.

This is a paired mismatch: Incular exposes a typed outbound transport
wrapper and explicit snapshots, not Flutter's process-wide VM-service
extension or its automatic console reporting.

```sh
bash audits/flutter-3.50.0-parity/run-service-extension-reference-linux.sh \
  'Service extensions - profilePlatformChannels'
cargo test --locked --offline -j1 -p incular-platform \
  --test flutter350_channel_profiler --test flutter350_json_method_channel \
  --test flutter350_basic_message_channel -- --test-threads=1
```


## Verified native diagnostic interface differences

Reran all five pinned callbacks below with only the shared teardown's test
count adapted for filtering. All five and the 17 focused native tests
passed. These are paired mismatches, not five claims of Flutter parity:

- **294:** With no focus widgets, the mounted focus tree consistently
  contains just the default root scope and no primary focus. The native
  response is a typed debug snapshot, not the Flutter text containing a
  debug hash from its root focus scope.
- **363 and 382:** The mounted view starts with no collected semantics,
  reports the same disabled diagnostic in either order, and does not wake
  on a read. After enabling semantics, the next frame generates labels.
  Overlapping descendants have forward traversal and inverse hit-test
  order. The native diagnostic and activation APIs are not the Flutter
  VM callback or its exact text.
- **545:** The default produces no debug effect. Enabling schedules a
  frame and draws an oversized decoded image vertically inverted with
  inverted color, without changing its existing paint bounds. Disabling
  restores the ordinary drawing; a repeated disabled write is idle.
  Incular's typed policy is view-local rather than a Flutter global flag.
- **1214:** The default fractional opacity retains its 128/255 group.
  Enabling bypasses the group effect without moving or remounting the
  child, and disabling restores it. A duplicate value does not queue a
  frame. The switch is native per view and has no Flutter VM response.

```sh
bash audits/flutter-3.50.0-parity/run-service-extension-reference-linux.sh \
  'Service extensions - debugDumpFocusTree' \
  'Service extensions - debugDumpSemanticsTreeInTraversalOrder' \
  'Service extensions - debugDumpSemanticsTreeInInverseHitTestOrder' \
  'Service extensions - invertOversizedImages' \
  'Service extensions - debugDisableOpacityLayers'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_focus_debug_trace --test flutter350_rendering_pipeline \
  --test flutter350_semantic_point_paint_order --test flutter350_image_paint_diagnostics \
  --test flutter350_debug_opacity -- --test-threads=1
```

### Live WidgetsApp performance overlay override

The isolated :1309 Flutter extension passed again. An authored
[mounted reference](reference-probes/test/live_performance_overlay_reference_test.dart)
then exercises its source-side reassembly with a real WidgetsApp.
The panel is absent, appears on enable, and disappears on disable;
the application body is visible throughout.

Incular previously exposed a static flag for new builds and a separate
desktop diagnostics panel. The new
`WidgetsApp::update_show_performance_overlay_override` invalidates only
mounted app shells that depend on the override. Reading or reapplying the
current value does not wake an idle window. A stable passthrough body slot
holds the route in place; the mounted native test verifies actual panel
paint and an editor's focus, caret, and unchanged mount count across both
toggles. The older static setter remains non-scheduling. All 20 focused
native visual, overlay, app-context and text-focus tests passed. The Dart
VM service response encoding is not a Rust API, so :1309 remains partial.

The isolated :241 debug-banner extension and a mounted Flutter
override/reassembly probe also pass. Incular uses the same live
override path for the ribbon, with a passive layer after the
performance display. The native test toggles it in an already
mounted app, verifies real paint, and clicks through its painted
corner. The route mounts only once. Neither an opted-out root nor
a standalone CheckedModeBanner wakes or changes when the app override
changes. Both mounted Flutter overrides and nine focused native debug
paint/overlay tests passed; the :241 VM extension remains partial.

### Named eviction on the actual root asset bundle

The pinned :839 body passes. An Incular app gets its root as an erased
asset bundle; the concrete caching bundle could previously cache the
parsed value, but the erased path always ran the parser again. The
root regression failed when its second parser was deliberately not
usable. Cached structured text and binary reads now work on the erased
handle as well as on the concrete bundle. Both paths share the same
entries and retain the independent text and binary namespaces. The
existing explicitly uncached methods still read and parse each call.

On the native root, five zero bytes are read and parsed on the first
request. Repeated reads return the same value object. Evicting the
named key does no work until the next read, which loads the same bytes
and then returns the newly parsed value. Already-held values remain
valid. The native window memory-pressure test also reads through the
root handle rather than retaining an otherwise inaccessible concrete
bundle. This pairs the observed behavior with an interface difference:
native takes a typed root-bundle operation, not the Dart VM callback
and its response map.
