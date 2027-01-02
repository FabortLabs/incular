# Incular architecture

Incular is a retained-mode Rust GUI framework. This document defines ownership,
dependency direction, and runtime boundaries. Public API shape is defined in
[API_DESIGN.md](API_DESIGN.md). The machine-checked package graph lives in
`../specs/architecture.json`.

## Layering

```text
application
  -> incular facade
     -> runtime
     -> widgets
     -> controls / material (optional)

material -> controls -> widgets
runtime -> widgets + accessibility + platform
host -> runtime + incular-wgpu + platform
desktop -> host + runtime + incular-wgpu (WGPU or Windows D3D11) + platform
mobile -> host + runtime + incular-wgpu + platform (+ devtools when requested)
windows / macos / linux / web -> desktop
wgpu -> rendering + image/assets + platform
accessibility -> semantics -> core
text -> rendering + assets + config + segmenter -> core
layout -> config -> core
animation / gestures / scroll -> core/config
devtools -> runtime + protocol
incular-cli -> protocol (MCP client, browser relay and mobile discovery; no runtime/renderer dependency)
testing -> runtime + wgpu + widgets
```

Re-exporting a type never transfers ownership.

## Ownership

- **core**: identities, geometry, low-level reactive/context primitives.
- **config**: constraints, alignment, insets, locale and shared policy values.
- **layout**: pure layout algorithms over measured data.
- **assets**: shared font/resource bytes and identities.
- **image**: raster decoding, identities and CPU image caching.
- **text**: shaping, line layout, editing values and text metrics.
- **segmenter**: ICU word and line segmenters whose dictionaries unpack on
  first use; shared by text and the vendored `parley_engine`.
- **rendering**: display lists, paint commands and compositor structures.
- **wgpu**: GPU device/resource ownership and command execution. Textures that
  an application makes on the renderer's device cross `rendering` as opaque
  producers (`ExternalTexture`); only this crate looks inside, and it asks
  them for their texture while it draws.
- **semantics**: platform-neutral accessibility tree and actions.
- **accessibility**: projection into native/mobile accessibility systems.
- **widgets**: neutral retained UI, reconciliation, layout/paint/input/semantics.
- **controls**: Incular-styled controls over widget behavior.
- **material**: Material presentation/composition over widgets and controls.
- **runtime**: scheduling, application/window state, tasks and service lifetimes.
  It also decides what windows mean to each other: parents, modal dialogs,
  shared activation, and which popups close. Hosts only carry that out.
- **platform**: portable native IDs, capabilities, operations and errors.
- **sensors**: optional native/wasm sensor adapters and latest-only foreground streams over platform device lifecycle; no renderer dependency.
- **host**: the shell-independent core every shell drives: per-window
  presentation, retry pacing, renderer creation and GPU diagnostics.
- **desktop**: the single Winit host (native windows and browser canvases) and
  native-service coordination.
- **OS crates**: Win32/AppKit/Linux-specific integration; `web` binds browser
  canvases and page services on `wasm32`.
- **testing**: headless apps and picture checks for application tests, on the
  real runtime and renderer with bundled fonts and a clock the test moves.
- **devtools**: bounded diagnostic transport and tooling, never app-state ownership.

## Hard rules

1. **One reactive engine.** Do not introduce parallel signal/dependency systems.
2. **One host core, one Winit shell.** Every shell presents through
   `incular-host`, so there is one presentation and retry path. All desktop and
   browser entry paths share one Winit event loop, input path, accessibility
   path and teardown model. The Android/iOS embedder shell
   ([MOBILE.md](MOBILE.md)) drives the same host core instead of Winit. Browser
   differences (asynchronous GPU setup, `spawn_app`, unsupported native
   services) are target branches inside that host, not a second host.
   Native desktop windows render and present on one compositor thread owned
   by the host core (`incular_host::Compositor`); the UI thread hands over
   finished display lists and settles their outcomes, and keeps at most two
   frames per window in flight. Browsers, transient popups and the mobile
   embedder present inline.
3. **Portable platform contracts.** Winit/raw handles/native APIs stay behind
   desktop or OS boundaries; `platform` remains portable.
4. **One behavioral owner.** Visual wrappers must not duplicate focus, input,
   editing, scrolling, selection or semantics.
5. **One invalidation model.** Build, layout, paint, composite, semantics and
   hit-test invalidation use one authoritative contract.
6. **Typed native outcomes.** Queued, applied, unsupported, cancelled, stopped,
   stale and failed are distinct states.
7. **Real cache ownership.** Budget, eviction and lifetime belong to the actual
   CPU/GPU owner; local cache removal must not pretend shared resources were freed.
8. **Rust-first design.** Flutter is a vocabulary/reference, not an architecture
   or a requirement to reproduce Dart lifecycle patterns.
9. **No boundary bypasses.** Do not add crates, bridges or re-exports solely to
   circumvent dependency rules.

## API classes

- **application**: supported application-facing APIs.
- **backend**: renderer/platform/native integration APIs with explicit lifetime,
  thread and identity rules.
- **bridge**: internal cross-crate transport with no application compatibility
  promise.

Re-exports retain the defining API's class. `#[doc(hidden)] pub` is still public
Rust API; prefer `pub(crate)` when external visibility is unnecessary.

## Runtime ownership rules

- Widget descriptors configure future reconciliation; mutating a descriptor does
  not mutate an already mounted tree.
- Controllers/signals own persistent state outside descriptors.
- Registration/task lifetime is owned by a returned token or containing scope.
- Never hold mutable domain state across user callbacks; revalidate after
  reentrant callbacks before committing an outer operation.
- Native requests belong to the originating application/window generation.
- Backend failures are typed runtime errors. Panics are reserved for documented
  programmer-invariant violations.

## Compatibility

- Keep one implementation per concept. Aliases/re-exports are acceptable only
  when semantics and ownership are identical.
- Unsupported platform behavior must be explicit; never fabricate success.
- Material remains optional.
- `incular::painting` is an application-facing alias of `incular-rendering`; it
  does not require a separate compatibility crate.
- Do not reserve empty crates for hypothetical future features. Add a crate only
  when a concrete ownership boundary exists.

Any new dependency edge must update `../specs/architecture.json` and pass the
architecture contract tests.

## Test boundaries

The shared `incular-tests` binary exercises public integration behavior. A
private-state check can access the owning module's internals through a
test-gated path declaration pointing to `tests/unit/`. This keeps test
implementations out of production files and avoids public diagnostic hooks
solely for testing. The `cargo test-all` alias runs both types of checks.
