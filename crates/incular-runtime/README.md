# incular-runtime

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Application lifecycle, scheduling, reactive dispatch, tasks and frame coordination. |
| API class | application; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Available; shared reactive engine and native request lifecycle infrastructure. |

Application lifecycle and scheduling foundations for Incular, including frame
scheduling, widget-tree updates, input dispatch, animation ticking, resource
coordination, and rendering orchestration.
# incular-runtime

Owns the controlled frame queue, declarative `Application` roots, callback
lifetimes, and `Signal<T>` dependency scheduler.
`schedule_update` coalesces direct updates; signal writes queue only Elements
whose registered builders read that signal. `run_frame` processes build updates,
incremental layout, then cached paint generation. It has no platform or GPU
dependency.

It then performs a COMPOSITE phase that writes retained transform properties and
flattens the layer tree. `run_frame_at` accepts a monotonic `Instant` for
deterministic animation tests; ordinary `run_frame` supplies `Instant::now()`.
Idle applications request no recurring frames, while an active compositor
animation requests the next one.

## Production runtime foundation

Tokio is Incular's application async runtime. Each `Application`/`Runtime`
owns one Tokio multi-thread runtime (time and I/O enabled) and exposes a cloned
`TokioHandle` for advanced libraries. Tokio owns futures, Tokio timers, async
I/O, synchronization, and `spawn_blocking`; Incular deliberately does not
implement another executor, timer wheel, or worker pool.

The Incular runtime still owns the UI thread, retained widget/render/layer
trees, frame phases, environment/lifecycle state, and native windows. Tokio
work returns `Send` data through a typed UI message bridge. The bridge wakes
Winit only for newly queued UI-relevant work and coalesces bursts; the UI owner
drains at most 128 messages per native turn. A wake alone never requests a
frame—only an actual `Signal`/widget/compositor mutation does.

Explicit in-process simulation has a non-blocking `Application::async_simulation()`
handle. Its futures deliver the same retained UI input as native blocking
Simulation, share the runtime's completion queue, and use the application's
existing timers. Canceled queued work is discarded rather than injecting
late input. Native async screenshot completion carries a submission cutoff;
browser full-window capture is explicitly unsupported until presented-frame
readback is asynchronous. No timer or additional worker starts for ordinary
applications that never opt into async simulation.

Use `cx.spawn` for a component-owned Tokio task and `cx.spawn_into` when a
completion must update UI-local state. The future and its result are `Send`,
but the completion callback runs solely on the UI thread and can therefore
capture a single-threaded `Signal`. `app.spawn` is application-scoped;
`app.tokio_handle()` is intentionally available for direct Tokio-native use and
does not attach automatic component ownership.

`TaskScope` aborts normal Tokio tasks when an owner unmounts. A pending
completion validates both the scope and its generational `ElementId` before it
can execute, so a stale completion cannot mutate a reused element slot. A
started blocking closure cannot safely be force-stopped; cancellation marks its
result uninterested and the UI bridge discards it. Shutdown aborts tracked work
and calls Tokio's bounded `shutdown_timeout` policy rather than waiting
indefinitely for blocking jobs.

`LatestTasks` runs replaceable work, such as previews while the user types:
new work for a key replaces what the key asked for before, a few jobs run at a
time and the others wait their turn, and only the newest result arrives.

`RuntimeEnvironment` is the normalized logical environment snapshot: viewport,
physical size, DPI, brightness, text scale, logical insets, locale/direction,
motion, and input capability. `BuildContext` records typed field reads so an
unrelated environment change does not rebuild the root just because, for
example, it only reads text scale.

## Flutter system channel

Opt-in Flutter-compatible embedders can register a fully constructed
application with `Application::bind_flutter_system_channel`. Pass the existing
`FlutterInboundMessenger` so packets buffered before startup drain on the
host's microtask queue. The messenger does not keep the application alive.
Use the normal native host events when no Flutter channel is needed.

## Multi-window runtime

An `Application` owns exactly one Tokio runtime and can own many retained
windows. Every `WindowId` is an Incular `(slot, generation)` value; public APIs
never expose Winit IDs, a native window pointer, or a GPU surface.
`Application::open_window` mounts a static root and
`Application::open_window_with` mounts a declarative root. A build may call
`cx.open_window`, while a callback can retain `cx.window_opener()` and queue a
new root later. Native creation is deferred to the desktop adapter's active
event-loop callback.

Each window owns its WidgetTree, input and logical focus, environment,
semantics tree, compositor work, presentation scheduling, and a window
`TaskScope`. The hierarchy is application → window → component: application
tasks survive a window close, while window/component completions are cancelled
and generationally rejected once their root closes. `WindowHandle` operations
are data-only messages, so a Tokio worker cannot mutate a native window.

`WindowHandle` distinguishes command transport from native execution. Ordinary
setters return `Result<(), WindowCommandEnqueueError>`, which only reports
whether the command crossed the runtime/UI bridge. Operations that require a
native outcome return `NativeOperationRequest`, an awaitable request completed
by the platform backend. Completion is keyed by both `NativeRequestId` and the
generational `WindowId`; a close/reused slot cannot consume an old result, and
each request resolves at most once. Dropping the request detaches result
delivery without trying to undo an operation that may already have executed.

`Application::platform_capabilities` and per-window capability snapshots expose
what the active backend/session can actually honor. Before a backend attaches,
capabilities are `Unknown`; explicit headless/unsupported backends publish
`Unsupported` rather than pretending an operation succeeded. Native failures
are normalized to stable platform-error categories and the last per-window
failure is visible through `WindowDiagnostics` without retaining native error
objects.

Transient hosting has a separate resolved-state diagnostic because capability
does not imply that one concrete popup was successfully presented. A
`WindowHandle` exposes `transient_presentations()`, and the same snapshot appears
in `WindowDiagnostics`. Each visible retained `TransientSurfaceId` reports its
requested presentation, actual `Native`/`Overlay` result, and an optional stable
fallback reason. Native adapters replace the complete snapshot after host
negotiation; closing a window clears it before the generational window record is
released, so an old handle cannot claim that a destroyed popup is still live.

Logical transient focus and dismissal stay inside the owning runtime even when
presentation is native. Popup-local input is normalized back to owner-local
coordinates before retained dispatch; pointer-down can dismiss unrelated
transient chains, focus movement preserves the chain containing the new focus,
Escape applies role policy, and native parent deactivation closes interactive
transients without transferring semantic ownership to a second native window.
If a focused popup subtree disappears, stale focus is cleared in the same frame
before text-input synchronization.

Window control stays semantic and native-handle free. `WindowHandle` can ask
the compositor/window manager to begin an interactive move or edge/corner
resize and can change minimize/maximize/fullscreen, decorations, resizability,
size limits, level, icon, and attention policy. Interactive move/resize returns
`NativeOperationRequest` because the OS may reject the gesture. Other setters
remain enqueue operations; callers can inspect capabilities before requesting
them and `WindowDiagnostics` records any backend failure. `requested_state` and
`observed_state` remain distinct so asynchronous window-manager behavior is not
mistaken for immediate acknowledgement.

`BuildContext::window_handle()` gives a declarative window root access to its
own command handle without exposing Winit. This is the intended boundary for
custom title-bar controls and other window-local actions.

Display topology uses the same stale-identity discipline as windows. The native
adapter publishes immutable `DisplaySnapshot` values keyed by generational
`DisplayId`; a removed monitor disappears immediately, and a later monitor
reusing the registry slot receives a newer generation. `Application` and every
live `WindowHandle` can read the same thread-safe snapshot catalog, including
primary/current-display association. `WindowHandle::center_on_display` and
`move_relative_to_display` operate only when both capability and required
geometry are present; they never synthesize Wayland global coordinates.

Window outer position/size are observed native state, not requested state.
Moving a window between displays continues through the ordinary native metrics
event path, so scale-factor/environment changes occur on the existing
generational `WindowId` and renderer surface rather than replacing the window.

Desktop pointer routing preserves raw information without changing ordinary UI
semantics. `Listener` and raw recognizers receive every representable mouse
button plus the complete chord/changed-button metadata. Ordinary buttons,
`GestureDetector`, text editing, scrollbars, custom window chrome, and
`TapRegion` remain primary-button interactions; pressing or releasing a
secondary button during a primary drag does not restart or finish that primary
sequence. Native surface exit clears retained hover deterministically without
blurring focused editors.

The runtime resolves one effective `MouseCursor` from the retained hit route and
the desktop adapter applies it only when it changes. `WindowHandle` exposes
result-bearing `set_cursor_grab`, `set_cursor_visible`, and
`set_cursor_position` operations so enqueue success is never mistaken for
native cursor-control success.

`Signal` subscriptions are retained per root. A shared signal rebuilds only
the roots that read it; a signal read only by one window leaves every other
window idle. Physical metrics, DPI, safe/view insets, and native activation are
window fields. Locale, direction, and text scale may still originate from an
application default but resolve through the owning `BuildContext`.

## Shared application state

`Store<T>` keeps each field of `T` in its own `Signal`, so a write rebuilds only
the readers of that field. `T` implements `StoreState` through the facade's
`#[derive(Store)]`. `Store::provide` publishes the store to a subtree and
`Store::of` finds the nearest one; replacing the provided store rebuilds its
readers. The state is dropped with the last clone and provider. Stores compare by
identity, so a store can be a field of another.

`Preferences<T>` is a `Store<T>` for settings. `Preferences::open` loads it
synchronously from `preferences.json` next to the restoration snapshot, or from
`localStorage`. A changed field is merged into the stored document after at
most 250 ms on a short-lived thread, and by the runtime on suspend and shutdown.
In browsers it is written in the next microtask. Fields another process or
version saved are kept: `RestorationStore::exclusively` lets processes take turns,
and `RestorationStore::keep_damaged` copies content that is not JSON before it is
replaced. A value that does not serialize costs only its own field. Changes are
saved for as long as a signal of the settings lives, also after the last
`Preferences` is dropped.

## Server data

`Query<T, E>` describes how to load a value and the JSON key it is shared under;
`QueryCache` holds the values and is provided like a store. `Query::watch`
subscribes the running builder and starts a load on the application's Tokio
runtime if the data is missing, invalidated, or stale and new to that builder.
Loads belong to the cache, not to a window or builder. A value that compares
equal to the one before notifies nobody.

Only a load that succeeds, or `set`, makes data fresh. A failure is tried again
by the next builder that starts to watch, by `load` and on `Resumed`, but not by
a rebuild, nor within `retry_delay` of the failure, so that a view of the error
cannot cause endless loads. `QueryCache::clear` loads nothing itself: it
invalidates the watching builders, which load with the loaders of their next
build. The data `keep_previous` shows belongs to the handle, never to the shared
value.

A handle can also change data. An optimistic change is kept as a function until
it and all older changes are saved, and the shown value is the server's with
those functions applied in order, so a refused change can be taken back without
touching the others. Loaded data is not loaded again meanwhile.

A paged query loads either the whole list or one more page. A page that was
asked for during a load of the list, or cancelled by one, follows it. A page
that failed waits for `retry` or a load of the list.

`Application::handle_app_lifecycle` reloads stale or failed watched data on
`Resumed`. There are no timers: data that nobody uses is dropped when a new key
is added or the application resumes, once `keep_for` has passed.

## Typed forms

`TypedForm<T>` edits a struct that implements `TypedFormState` through the
facade's `#[derive(TypedForm)]`. Each field is a `Field<Value, Error>`, which
runs its checks after every edit and holds the error, the text controller and
the focus node; the latter two exist once a control asks for them. Asynchronous
checks run in a scope that ends with the form. The first builder that reads the
form gives it the application to run them in, and work from before then waits.
Changes to a form never subscribe the effect that makes them.

## Translated texts

`Translations` keeps the languages of one `translations!` on the UI thread.
`Translations::of` resolves the locale around a builder and subscribes it to
that. A language that is not in the program loads from the asset bundle when it
is first wanted, and the previous one shows until then. A failure is tried again
after ten seconds, or with `Translations::load`.

## Derived values and asynchronous reactive work

`Memo<T>` is the opt-in graph path for an expensive or shared derived value. It
is created like a `Signal`, without a `BuildContext`, and attaches lazily when
its `get` method is first read by a builder. Its computation tracks signals and
other memos dynamically; a dirty memo is evaluated once per queued runtime
phase, or at once when something reads it before, and only notifies consumers
when its output changes. A memo without readers is not evaluated and releases
its sources. A computation that panics does so again in the builder that reads
it, so the builder shows its error widget; on `wasm32` a panic ends the
application. Cheap expressions
should remain ordinary Rust expressions because a memo has bookkeeping and
comparison overhead.

`Effect` is an owner-mounted side effect. Create a stable handle outside a
rebuilding builder, call `mount` from that builder, and the initial run is
queued for the reactive phase rather than executing during build. Mounting is
idempotent, source reads are retracked after every run, and the effect ends
with the last builder that mounted it. An effect that keeps changing what it
reads is reported and stopped for the frame after 100 runs. Memos, effects and
actions work alike in the root builder and in builders nested below it, and stay
usable when one of several windows that share them closes. List item builders run
during layout, where `mount` returns false: wrap the item in a `Builder`.

`Action<I, O, E>` is an explicitly dispatched asynchronous operation. Reading
its state binds it to the current owner; constructing it never starts work.
`dispatch` marks the state as loading, runs through the existing Tokio/UI task
bridge, and exposes success, application failure, or runtime cancellation.
Dispatches are latest-wins, so a late completion cannot overwrite a newer
request. The public facade exposes these names under `incular::reactive` so
they do not collide with the rendering `Effect` or widget `Action` types.

## Native accessibility

The runtime keeps the retained `SemanticsTree` independent of paint and native
accessibility. A desktop runner owns one `incular-accessibility::AccessKitProjection`
and one `accesskit_winit::Adapter` for each live `WindowId`; it calls
`Application::sync_accessibility` only after native AccessKit activation. The
tree revision makes unchanged/compositor-only frames a zero-update path. A
native action is translated by the adapter to an owned Incular semantic action,
then `Application::dispatch_accessibility_action` resolves it against that
same window's retained tree on the UI thread. Generational semantic IDs reject
stale actions before a reused element can be touched.

`WindowDiagnostics::accessibility` exposes value-free, per-window bridge
health. Closing a window removes its native adapter/projection record only;
other windows keep independent semantic and native trees. The runtime does not
construct an additional async executor for accessibility.

The default `LastWindowPolicy::ExitOnLastWindow` exits when no visible retained
window remains, so a hidden auxiliary window cannot accidentally keep a desktop
application alive. Applications that intentionally provide background/headless
service lifetime must opt into `KeepRunning`. `Application::debug_dump` and
per-window diagnostics expose frame, input, metric, retained-tree, semantics,
and stale-command state without leaking native details.

## Flutter-compatible text input

Flutter-compatible embedders can route complete editing-state updates to
`Runtime::handle_flutter_text_input_editing_call`. It checks the active
client and converts valid UTF-16 boundaries before applying a native edit.
Malformed ranges never change stored text, selection, or composition.

## Opt-in state restoration

The default file-backed restoration store resolves its persistent location with
`directories::ProjectDirs` through `incular-platform`. It uses the OS local
application-data directory, never the cache directory; explicit file and
in-memory stores remain available for embedding and tests.

Restoration persists small, declarative application values—not a live widget,
element, render, layer, semantics, native-window, WGPU, gesture, callback, or
Tokio-task graph. It is disabled unless the application uses
`Application::new_with_restoration` or `Application::new_restorable` with a
`RestorationConfig`. `RestorationConfig::file_backed` stores a versioned JSON
snapshot under the stable application ID's platform state directory; tests and
embedders can use `InMemoryRestorationStore` or supply a narrow custom
`RestorationStore` instead.

Each value and scope uses an explicit `RestorationKey` segment. The runtime
escapes segments deterministically for its internal path map, never derives
identity from an element slot or child position, and rejects concurrently
mounted duplicate restorable-window IDs. A builder obtains its scope from
`BuildContext::restoration_scope`, then opts in with
`cx.restorable(key, default)`/`cx.restored_signal(key, default)`. Mutate the
returned `Restorable<T>` rather than a plain `Signal` to capture updates; plain
signals remain deliberately non-persistent.

Text editing, form fields, scroll/page controllers, and navigator snapshots
can bind a scope explicitly. Text stores committed text plus a normalized
selection, never IME composition; forms recompute validation; scroll restores
only a logical offset after layout and clamps it; navigation stores only stable
registered route IDs plus JSON arguments/state. Dialogs and arbitrary overlays
are transient by default.

Snapshots carry distinct framework and application schema versions. A supplied
migration runs before the first UI build observes values. Corrupt, future, or
unmigratable files leave the original file available for debugging and start
from defaults. Saves are coalesced for 250ms by default, serialize/write on
Tokio's blocking pool, enforce an 8 MiB default limit, flush a sibling temporary
file, sync it, then rename it. A failed replacement leaves the previous valid
snapshot untouched; actual power-loss durability is the filesystem's guarantee,
not a stronger framework claim. `flush_restoration`, app stopping, and platform
suspension bypass the ordinary debounce; shutdown waits only a bounded 100ms
for the normal save completion.

Restorable windows use `WindowRestorationId`, not `WindowId`. Register each
auxiliary kind with `register_restorable_window_factory`, then call
`restore_restorable_windows` before entering the native runner. Incular
restores validated logical size/maximized/fullscreen state and skips unknown
factories safely; it does not restore arbitrary window position or DPI. A user
closing an auxiliary restorable window removes it from the next session, while
application shutdown preserves active descriptors. Restoration storage is not
encrypted: never place passwords, tokens, or other secrets in it.

`Runtime::hardware_keyboard()` reports physical positions, portable logical
keys, and lock toggles observed so far. The runtime updates it before routing
the event to the widget tree.

Register a window-wide handler with `Runtime::add_hardware_key_handler` and
keep its subscription alive. Every handler and the focused keyboard scope
receive the event before unhandled events fall back to editing or traversal.

`Runtime::set_keyboard_event_debug_listener` enables diagnostics for delivered
key events, including pressed state before/after and irregular transitions.

## Accessibility demand

Debug builds, and release builds with the `devtools` feature, answer Flutter's
service extensions. `Application::call_service_extension` takes a name and
string parameters and replies with a JSON object; `reassemble`,
`platformOverride` and `brightnessOverride` reply with the frame that shows
the result. `on_service_event` delivers `Flutter.ServiceExtensionStateChanged`
for each write, and `register_service_extension` adds an application's own.
With `devtools`, the `inspector.*` extensions browse, select and edit the live
widget tree. An application pays nothing for any of it until a tool calls, and
other release builds do not contain it: they register and answer nothing.

Native hosts request semantics per window. An application or inspector can
call `Application::ensure_semantics(window)` and keep the returned handle to
request the same tree. Dropping one handle does not override another handle or
a native request. `on_semantics_enabled_changed` reports transitions of the
combined state. The next accessibility frame publishes or releases nodes.

## Adaptive UI cache budget

`Application::set_ui_cache_budget(bytes)` sets one envelope on the calling
UI thread (192 MiB by default), not one per window. It applies to decoded
bundle/file images, memory providers (including encoded keys) and text
layout pools of applications rendering on that thread. Use
`Application::ui_cache_usage()` for a fresh sample. Provider amounts are
ordered bundle then memory. Explicit provider limits remain upper bounds.
The setting follows the shared providers and survives dropping an app;
dead window registries are weak and stop participating.

Every 32 completed frames, smoothed cache hits change the relative grants.
A hot window has at most twice a cold sibling's weight. A warning first
drops disposable entries without detaching active loads, then permits 25%
of the configured limit. Another quarter returns every 128 completed frames.
No timer or background frame is requested. Zero disables optional retention,
not rendering, stream delivery, or the reuse of a live document's pinned
paragraphs. Estimates charge layout pool references separately. They do not
count mounted layouts, application-owned caches or codec workspaces.
Root-bundle strings and opaque structured values have no reliable size;
the host still clears them on a warning. Device caches have a separate
budget owned by `SharedGpuContext`.

### Application error reporting

Use `Application::on_error` to collect recoverable framework errors for the
lifetime of the UI-thread host, including after the Android/web run wrapper
returns. `Application::with_error_handler` covers constructor-time reports.
For `FlutterError::report_error`, a temporary scoped FlutterError handler takes
precedence over the latest live application hook, then the presenter is the
fallback. Dropping an application hook restores the next live hook. Ordinary
returned Results and uncaught process panics are not automatically reported. Typed local
observers remain available; the app callback is invoked once at the recovery
boundary, not at panic initiation.
